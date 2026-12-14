use std::collections::{HashMap, HashSet};
use std::fmt;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::Method;
use reqwest::blocking::{Client, Response};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, RETRY_AFTER};
use serde::{Deserialize, Serialize};
use serde_json::Value;

// Provenance: verified live against account-public-service-prod.ol.epicgames.com on 2026-12-14.
// fortniteNewSwitchGameClient returned 200 OK for client_credentials and deviceAuthorization.
pub const EPIC_OAUTH_CLIENT_ID: &str = "98f7e42c2e3a4f86a74eb43fbb41ed39";
pub const EPIC_OAUTH_CLIENT_SECRET: &str = "0a2449a2-001a-451e-afec-3e812901c4d7";

pub const ACCOUNT_SERVICE_BASE: &str = "https://account-public-service-prod.ol.epicgames.com";
pub const FRIENDS_SERVICE_BASE: &str = "https://friends-public-service-prod.ol.epicgames.com";

pub const ACCOUNT_LOOKUP_BATCH_SIZE: usize = 100;
const DEFAULT_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone)]
pub struct EpicApiError {
    pub message: String,
    pub status_code: Option<u16>,
    pub error_code: Option<String>,
}

impl fmt::Display for EpicApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for EpicApiError {}

#[derive(Debug, Clone)]
pub struct DeviceAuthPrompt {
    pub user_code: String,
    pub device_code: String,
    #[allow(dead_code)]
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone)]
pub struct AuthSession {
    pub access_token: String,
    pub refresh_token: String,
    pub account_id: String,
    pub display_name: String,
    pub expires_at_unix: f64,
}

impl AuthSession {
    pub fn is_expiring_soon(&self, margin_secs: f64) -> bool {
        now_unix() + margin_secs >= self.expires_at_unix
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FriendCategory {
    Friend,
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendEntry {
    pub account_id: String,
    pub category: FriendCategory,
    pub display_name: String,
    pub alias: String,
    pub note: String,
    pub favorite: bool,
    pub mutual: i32,
    pub created: String,
    pub external_names: Vec<String>,
}

impl FriendEntry {
    pub fn created_date(&self) -> &str {
        if self.created.len() >= 10 {
            &self.created[..10]
        } else {
            &self.created
        }
    }

    pub fn display_label(&self) -> &str {
        if !self.display_name.is_empty() {
            &self.display_name
        } else if !self.alias.is_empty() {
            &self.alias
        } else {
            &self.account_id
        }
    }

    pub fn formatted_name(&self) -> String {
        let label = self.display_label();
        if !self.alias.is_empty() && self.alias != label {
            format!("{label} ({})", self.alias)
        } else {
            label.to_string()
        }
    }

    pub fn external_summary(&self) -> String {
        self.external_names.join(", ")
    }

    pub fn matches_query(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        self.display_name.to_lowercase().contains(query_lower)
            || self.alias.to_lowercase().contains(query_lower)
            || self.note.to_lowercase().contains(query_lower)
            || self.account_id.to_lowercase().contains(query_lower)
            || self
                .external_names
                .iter()
                .any(|n| n.to_lowercase().contains(query_lower))
    }
}

#[derive(Debug, Clone, Default)]
pub struct FriendsSummary {
    pub friends: Vec<FriendEntry>,
    pub incoming: Vec<FriendEntry>,
    pub outgoing: Vec<FriendEntry>,
    pub blocklist_count: usize,
}

pub fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn encode_basic_auth(client_id: &str, client_secret: &str) -> String {
    BASE64.encode(format!("{client_id}:{client_secret}"))
}

pub fn parse_retry_after(headers: &HeaderMap, default_secs: f64) -> f64 {
    let Some(val) = headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()) else {
        return default_secs;
    };
    val.trim()
        .parse::<f64>()
        .map(|secs| secs.clamp(1.0, 120.0))
        .unwrap_or(default_secs)
}

/// Epic's throttling errors say how long to wait, e.g. `errors.com.epicgames.common.throttled`
/// with `messageVars: ["47"]` or "... please try again in 47 second(s).". Returns seconds.
pub fn parse_throttle_wait(body: &str) -> Option<f64> {
    let json: Value = serde_json::from_str(body).ok()?;
    let from_vars = json
        .get("messageVars")
        .and_then(|v| v.as_array())
        .and_then(|vars| {
            vars.iter()
                .find_map(|v| v.as_str()?.trim().parse::<f64>().ok())
        });
    let from_msg = || {
        let msg = json.get("errorMessage")?.as_str()?;
        let idx = msg.find(" in ")?;
        msg[idx + 4..]
            .split_whitespace()
            .next()?
            .parse::<f64>()
            .ok()
    };
    from_vars
        .or_else(from_msg)
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(|s| s.clamp(1.0, 300.0))
}

pub fn parse_external_names(account_payload: &Value) -> Vec<String> {
    let Some(ext_map) = account_payload
        .get("externalAuths")
        .and_then(|v| v.as_object())
    else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for (platform, info) in ext_map {
        if let Some(ext_name) = info
            .get("externalDisplayName")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            names.push(format!("{}:{}", platform.to_uppercase(), ext_name));
        }
    }
    names.sort();
    names
}

pub fn parse_friends_summary(summary_json: &Value) -> FriendsSummary {
    fn parse_list(val: Option<&Value>, category: FriendCategory) -> Vec<FriendEntry> {
        let Some(arr) = val.and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(acc_id) = item
                .get("accountId")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let mutual = item
                .get("mutual")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(0, i32::MAX as i64) as i32;
            out.push(FriendEntry {
                account_id: acc_id.to_string(),
                category,
                display_name: String::new(),
                alias: item
                    .get("alias")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                note: item
                    .get("note")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                favorite: item
                    .get("favorite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                mutual,
                created: item
                    .get("created")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                external_names: Vec::new(),
            });
        }
        out
    }

    let blocklist_count = summary_json
        .get("blocklist")
        .and_then(|v| v.as_array())
        .map(Vec::len)
        .unwrap_or(0);

    FriendsSummary {
        friends: parse_list(summary_json.get("friends"), FriendCategory::Friend),
        incoming: parse_list(summary_json.get("incoming"), FriendCategory::Incoming),
        outgoing: parse_list(summary_json.get("outgoing"), FriendCategory::Outgoing),
        blocklist_count,
    }
}

pub fn enrich_entries_with_accounts(
    entries: &mut [FriendEntry],
    accounts_map: &HashMap<String, Value>,
) {
    for entry in entries {
        if let Some(info) = accounts_map.get(&entry.account_id) {
            if let Some(name) = info
                .get("displayName")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                entry.display_name = name.to_string();
            }
            entry.external_names = parse_external_names(info);
        }
    }
}

/// Long-lived sign-in credential issued by Epic's `deviceAuth` endpoint.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeviceAuth {
    pub account_id: String,
    pub device_id: String,
    pub secret: String,
}

impl EpicApiError {
    /// True when Epic rejected the credential itself (as opposed to a network / server hiccup).
    pub fn is_auth_rejected(&self) -> bool {
        matches!(self.status_code, Some(400 | 401 | 403 | 404))
    }
}

#[derive(Clone)]
pub struct EpicFriendsClient {
    basic_auth: String,
    http: Client,
}

impl EpicFriendsClient {
    pub fn new() -> Result<Self, EpicApiError> {
        let http = Client::builder()
            .user_agent(concat!("FortniteFriendCleaner/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .build()
            .map_err(|e| EpicApiError {
                message: format!("Failed to initialize HTTP client: {e}"),
                status_code: None,
                error_code: None,
            })?;
        Ok(Self {
            basic_auth: encode_basic_auth(EPIC_OAUTH_CLIENT_ID, EPIC_OAUTH_CLIENT_SECRET),
            http,
        })
    }

    fn map_error_response(resp: Response) -> EpicApiError {
        let status = resp.status().as_u16();
        let body = resp.text().unwrap_or_default();
        if let Ok(json) = serde_json::from_str::<Value>(&body) {
            let err_code = json
                .get("errorCode")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let msg = json
                .get("errorMessage")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .or_else(|| err_code.clone())
                .unwrap_or_else(|| format!("HTTP {status}"));
            return EpicApiError {
                message: msg,
                status_code: Some(status),
                error_code: err_code,
            };
        }
        let snippet = body.trim();
        let msg = if snippet.is_empty() {
            format!("HTTP {status}")
        } else {
            format!("HTTP {status}: {}", &snippet[..snippet.len().min(200)])
        };
        EpicApiError {
            message: msg,
            status_code: Some(status),
            error_code: None,
        }
    }

    fn send_with_retry<F>(
        &self,
        method: Method,
        url: &str,
        auth_header: &str,
        form: Option<&[(&str, &str)]>,
        query: Option<&[(&str, &str)]>,
        max_retries: usize,
        mut on_rate_limit: F,
    ) -> Result<Response, EpicApiError>
    where
        F: FnMut(f64, usize),
    {
        let mut attempt = 0usize;
        loop {
            attempt += 1;
            let mut req = self
                .http
                .request(method.clone(), url)
                .header(AUTHORIZATION, auth_header);
            if let Some(q) = query {
                req = req.query(q);
            }
            if let Some(f) = form {
                req = req
                    .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .form(f);
            }

            let resp = match req.send() {
                Ok(r) => r,
                Err(e) => {
                    if attempt >= max_retries {
                        return Err(EpicApiError {
                            message: format!("Network error: {e}"),
                            status_code: None,
                            error_code: None,
                        });
                    }
                    thread::sleep(Duration::from_secs((attempt as u64 * 2).min(8)));
                    continue;
                }
            };

            let status = resp.status().as_u16();
            if status == 429 && attempt < max_retries {
                // Wait exactly as long as Epic says (header or error body). Without a hint,
                // back off exponentially instead of re-hitting the limit every few seconds.
                let headers = resp.headers().clone();
                let body = resp.text().unwrap_or_default();
                let fallback = (5.0 * 2f64.powi(attempt as i32 - 1)).min(60.0);
                let hinted = parse_retry_after(&headers, -1.0);
                let wait_secs = if hinted > 0.0 {
                    hinted
                } else {
                    parse_throttle_wait(&body).unwrap_or(fallback)
                } + 0.5;
                on_rate_limit(wait_secs, attempt);
                thread::sleep(Duration::from_secs_f64(wait_secs));
                continue;
            }
            if matches!(status, 500 | 502 | 503 | 504) && attempt < max_retries {
                thread::sleep(Duration::from_secs((attempt as u64 * 2).min(10)));
                continue;
            }
            if (200..300).contains(&status) {
                return Ok(resp);
            }
            return Err(Self::map_error_response(resp));
        }
    }

    pub fn start_device_login(&self) -> Result<DeviceAuthPrompt, EpicApiError> {
        let token_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/token");
        let basic = format!("basic {}", self.basic_auth);
        let tok_resp = self.send_with_retry(
            Method::POST,
            &token_url,
            &basic,
            Some(&[("grant_type", "client_credentials")]),
            None,
            3,
            |_, _| {},
        )?;
        let tok_json: Value = tok_resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid token JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;
        let client_token = tok_json
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| EpicApiError {
                message: "Missing access_token in client_credentials response".into(),
                status_code: None,
                error_code: None,
            })?;

        let dev_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/deviceAuthorization");
        let bearer = format!("bearer {client_token}");
        let dev_resp = self.send_with_retry(
            Method::POST,
            &dev_url,
            &bearer,
            Some(&[("prompt", "login")]),
            None,
            3,
            |_, _| {},
        )?;
        let data: Value = dev_resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid deviceAuthorization JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;

        let get_str = |key: &str| -> Result<String, EpicApiError> {
            data.get(key)
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .ok_or_else(|| EpicApiError {
                    message: format!("Missing '{key}' in deviceAuthorization response"),
                    status_code: None,
                    error_code: None,
                })
        };

        Ok(DeviceAuthPrompt {
            user_code: get_str("user_code")?,
            device_code: get_str("device_code")?,
            verification_uri: get_str("verification_uri")?,
            verification_uri_complete: get_str("verification_uri_complete")?,
            expires_in: data
                .get("expires_in")
                .and_then(|v| v.as_u64())
                .unwrap_or(600),
            interval: data
                .get("interval")
                .and_then(|v| v.as_u64())
                .unwrap_or(10)
                .max(5),
        })
    }

    pub fn poll_device_login_once(
        &self,
        device_code: &str,
    ) -> Result<Option<AuthSession>, EpicApiError> {
        let token_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/token");
        let resp = self
            .http
            .post(&token_url)
            .header(AUTHORIZATION, format!("basic {}", self.basic_auth))
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .form(&[("grant_type", "device_code"), ("device_code", device_code)])
            .send()
            .map_err(|e| EpicApiError {
                message: format!("Network error during login poll: {e}"),
                status_code: None,
                error_code: None,
            })?;

        if resp.status().as_u16() == 200 {
            let json: Value = resp.json().map_err(|e| EpicApiError {
                message: format!("Invalid OAuth token JSON: {e}"),
                status_code: None,
                error_code: None,
            })?;
            return Ok(Some(Self::parse_session(&json)?));
        }

        let err = Self::map_error_response(resp);
        if matches!(
            err.error_code.as_deref(),
            Some("errors.com.epicgames.account.oauth.authorization_pending")
                | Some("errors.com.epicgames.not_found")
        ) {
            return Ok(None);
        }
        Err(err)
    }

    pub fn refresh_session(&self, session: &AuthSession) -> Result<AuthSession, EpicApiError> {
        if session.refresh_token.is_empty() {
            return Err(EpicApiError {
                message: "Session expired and no refresh token is available".into(),
                status_code: Some(401),
                error_code: None,
            });
        }
        let token_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/token");
        let basic = format!("basic {}", self.basic_auth);
        let resp = self.send_with_retry(
            Method::POST,
            &token_url,
            &basic,
            Some(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", session.refresh_token.as_str()),
            ]),
            None,
            3,
            |_, _| {},
        )?;
        let json: Value = resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid refresh token JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;
        Self::parse_session(&json)
    }

    pub fn ensure_valid_session(&self, session: &mut AuthSession) -> Result<(), EpicApiError> {
        if session.is_expiring_soon(120.0) {
            *session = self.refresh_session(session)?;
        }
        Ok(())
    }

    pub fn logout(&self, access_token: &str) {
        let url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/sessions/kill/{access_token}");
        let _ = self
            .http
            .delete(&url)
            .header(AUTHORIZATION, format!("bearer {access_token}"))
            .timeout(Duration::from_secs(6))
            .send();
    }

    fn parse_session(payload: &Value) -> Result<AuthSession, EpicApiError> {
        let access_token = payload
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| EpicApiError {
                message: "Missing access_token in OAuth payload".into(),
                status_code: None,
                error_code: None,
            })?
            .to_string();
        let account_id = payload
            .get("account_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| EpicApiError {
                message: "Missing account_id in OAuth payload".into(),
                status_code: None,
                error_code: None,
            })?
            .to_string();
        let display_name = payload
            .get("displayName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&account_id)
            .to_string();
        let refresh_token = payload
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let expires_in = payload
            .get("expires_in")
            .and_then(|v| v.as_f64())
            .unwrap_or(7200.0);

        Ok(AuthSession {
            access_token,
            refresh_token,
            account_id,
            display_name,
            expires_at_unix: now_unix() + expires_in,
        })
    }

    pub fn fetch_friends_summary<F>(
        &self,
        session: &mut AuthSession,
        mut on_progress: F,
    ) -> Result<FriendsSummary, EpicApiError>
    where
        F: FnMut(String),
    {
        self.ensure_valid_session(session)?;
        on_progress("Fetching friends summary from Epic Games...".into());
        let summary_url = format!(
            "{FRIENDS_SERVICE_BASE}/friends/api/v1/{}/summary",
            session.account_id
        );
        let bearer = format!("bearer {}", session.access_token);
        let resp =
            self.send_with_retry(Method::GET, &summary_url, &bearer, None, None, 4, |_, _| {})?;
        let summary_json: Value = resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid summary JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;
        let mut summary = parse_friends_summary(&summary_json);

        let mut seen = HashSet::new();
        let mut unique_ids = Vec::new();
        for e in summary
            .friends
            .iter()
            .chain(summary.incoming.iter())
            .chain(summary.outgoing.iter())
        {
            if seen.insert(e.account_id.clone()) {
                unique_ids.push(e.account_id.clone());
            }
        }

        let mut accounts_map: HashMap<String, Value> = HashMap::with_capacity(unique_ids.len());
        let total_batches = unique_ids.len().div_ceil(ACCOUNT_LOOKUP_BATCH_SIZE).max(1);
        let lookup_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/public/account");

        for (bidx, chunk) in unique_ids.chunks(ACCOUNT_LOOKUP_BATCH_SIZE).enumerate() {
            self.ensure_valid_session(session)?;
            on_progress(format!(
                "Resolving display names ({}/{}, {} accounts)...",
                bidx + 1,
                total_batches,
                unique_ids.len()
            ));
            let query: Vec<(&str, &str)> = chunk
                .iter()
                .map(|aid| ("accountId", aid.as_str()))
                .collect();
            let bearer = format!("bearer {}", session.access_token);
            let acc_resp = self.send_with_retry(
                Method::GET,
                &lookup_url,
                &bearer,
                None,
                Some(&query),
                4,
                |_, _| {},
            )?;
            let arr: Value = acc_resp.json().map_err(|e| EpicApiError {
                message: format!("Invalid account lookup JSON: {e}"),
                status_code: None,
                error_code: None,
            })?;
            if let Some(items) = arr.as_array() {
                for item in items {
                    if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                        accounts_map.insert(id.to_string(), item.clone());
                    }
                }
            }
        }

        enrich_entries_with_accounts(&mut summary.friends, &accounts_map);
        enrich_entries_with_accounts(&mut summary.incoming, &accounts_map);
        enrich_entries_with_accounts(&mut summary.outgoing, &accounts_map);
        Ok(summary)
    }

    pub fn remove_friend_or_request<F>(
        &self,
        session: &mut AuthSession,
        target_account_id: &str,
        on_rate_limit: F,
    ) -> Result<(), EpicApiError>
    where
        F: FnMut(f64, usize),
    {
        self.ensure_valid_session(session)?;
        let url = format!(
            "{FRIENDS_SERVICE_BASE}/friends/api/v1/{}/friends/{}",
            session.account_id, target_account_id
        );
        let bearer = format!("bearer {}", session.access_token);
        let _ =
            self.send_with_retry(Method::DELETE, &url, &bearer, None, None, 10, on_rate_limit)?;
        Ok(())
    }

    /// Creates a long-lived "device auth" credential for this account, so the app can sign in
    /// again after a restart without the browser. Revoked by `delete_device_auth` on sign-out.
    pub fn create_device_auth(&self, session: &AuthSession) -> Result<DeviceAuth, EpicApiError> {
        let url = format!(
            "{ACCOUNT_SERVICE_BASE}/account/api/public/account/{}/deviceAuth",
            session.account_id
        );
        let bearer = format!("bearer {}", session.access_token);
        let resp = self
            .http
            .post(&url)
            .header(AUTHORIZATION, bearer)
            .header(CONTENT_TYPE, "application/json")
            .body("{}")
            .send()
            .map_err(|e| EpicApiError {
                message: format!("Network error: {e}"),
                status_code: None,
                error_code: None,
            })?;
        if !resp.status().is_success() {
            return Err(Self::map_error_response(resp));
        }
        let json: Value = resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid deviceAuth JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;
        let field = |k: &str| {
            json.get(k)
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .ok_or_else(|| EpicApiError {
                    message: format!("Missing '{k}' in deviceAuth response"),
                    status_code: None,
                    error_code: None,
                })
        };
        Ok(DeviceAuth {
            account_id: field("accountId")?,
            device_id: field("deviceId")?,
            secret: field("secret")?,
        })
    }

    /// Signs in with a saved device auth (`grant_type=device_auth`).
    pub fn login_with_device_auth(&self, da: &DeviceAuth) -> Result<AuthSession, EpicApiError> {
        let token_url = format!("{ACCOUNT_SERVICE_BASE}/account/api/oauth/token");
        let basic = format!("basic {}", self.basic_auth);
        let resp = self.send_with_retry(
            Method::POST,
            &token_url,
            &basic,
            Some(&[
                ("grant_type", "device_auth"),
                ("account_id", da.account_id.as_str()),
                ("device_id", da.device_id.as_str()),
                ("secret", da.secret.as_str()),
            ]),
            None,
            3,
            |_, _| {},
        )?;
        let json: Value = resp.json().map_err(|e| EpicApiError {
            message: format!("Invalid OAuth token JSON: {e}"),
            status_code: None,
            error_code: None,
        })?;
        Self::parse_session(&json)
    }

    /// Revokes a device auth on Epic's side (best effort).
    pub fn delete_device_auth(&self, session: &AuthSession, device_id: &str) {
        let url = format!(
            "{ACCOUNT_SERVICE_BASE}/account/api/public/account/{}/deviceAuth/{device_id}",
            session.account_id
        );
        let _ = self
            .http
            .delete(&url)
            .header(AUTHORIZATION, format!("bearer {}", session.access_token))
            .timeout(Duration::from_secs(8))
            .send();
    }

    /// Sends (or accepts) a friend request: `POST /friends/api/v1/{me}/friends/{target}`.
    /// Used by Restore to undo a removal; the other player still has to accept.
    pub fn send_friend_request<F>(
        &self,
        session: &mut AuthSession,
        target_account_id: &str,
        on_rate_limit: F,
    ) -> Result<(), EpicApiError>
    where
        F: FnMut(f64, usize),
    {
        self.ensure_valid_session(session)?;
        let url = format!(
            "{FRIENDS_SERVICE_BASE}/friends/api/v1/{}/friends/{}",
            session.account_id, target_account_id
        );
        let bearer = format!("bearer {}", session.access_token);
        let _ = self.send_with_retry(Method::POST, &url, &bearer, None, None, 10, on_rate_limit)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_summary_and_enriches_accounts() {
        let raw = json!({
            "friends": [
                {"accountId": "aaa", "favorite": true, "mutual": 7, "created": "2020-05-12T10:00:00Z", "alias": "Bestie"},
                {"accountId": "bbb", "favorite": false, "mutual": 0, "created": "2024-01-01T00:00:00Z"}
            ],
            "incoming": [{"accountId": "inc1", "created": "2026-01-02T00:00:00Z"}],
            "outgoing": [{"accountId": "out1", "created": "2025-11-10T00:00:00Z"}],
            "blocklist": [{"accountId": "blk1"}, {"accountId": "blk2"}]
        });
        let mut parsed = parse_friends_summary(&raw);
        assert_eq!(parsed.friends.len(), 2);
        assert_eq!(parsed.incoming.len(), 1);
        assert_eq!(parsed.outgoing.len(), 1);
        assert_eq!(parsed.blocklist_count, 2);

        let mut accs = HashMap::new();
        accs.insert(
            "aaa".to_string(),
            json!({
                "id": "aaa",
                "displayName": "RealBro",
                "externalAuths": {
                    "psn": {"externalDisplayName": "PSN_Bro"},
                    "xbl": {"externalDisplayName": "XBL_Bro"}
                }
            }),
        );
        enrich_entries_with_accounts(&mut parsed.friends, &accs);
        assert_eq!(parsed.friends[0].display_label(), "RealBro");
        assert_eq!(parsed.friends[0].formatted_name(), "RealBro (Bestie)");
        assert_eq!(parsed.friends[0].created_date(), "2020-05-12");
        assert_eq!(
            parsed.friends[0].external_summary(),
            "PSN:PSN_Bro, XBL:XBL_Bro"
        );
        assert_eq!(parsed.friends[1].display_label(), "bbb");
    }

    #[test]
    fn throttle_wait_from_epic_body() {
        let body = r#"{"errorCode":"errors.com.epicgames.common.throttled","errorMessage":"Operation access is limited by throttling policy, please try again in 47 second(s).","messageVars":["47"],"numericErrorCode":1041}"#;
        assert_eq!(parse_throttle_wait(body), Some(47.0));
        let msg_only = r#"{"errorMessage":"please try again in 12 second(s)."}"#;
        assert_eq!(parse_throttle_wait(msg_only), Some(12.0));
        assert_eq!(parse_throttle_wait("not json"), None);
        assert_eq!(parse_throttle_wait(r#"{"errorMessage":"nope"}"#), None);
    }

    #[test]
    fn retry_after_clamps_correctly() {
        let mut hdrs = HeaderMap::new();
        hdrs.insert(RETRY_AFTER, "12".parse().unwrap());
        assert_eq!(parse_retry_after(&hdrs, 5.0), 12.0);

        hdrs.insert(RETRY_AFTER, "9999".parse().unwrap());
        assert_eq!(parse_retry_after(&hdrs, 5.0), 120.0);

        hdrs.insert(RETRY_AFTER, "invalid".parse().unwrap());
        assert_eq!(parse_retry_after(&hdrs, 7.5), 7.5);
    }
}
