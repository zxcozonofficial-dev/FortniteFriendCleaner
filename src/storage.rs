use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::epic_api::{DeviceAuth, FriendEntry};

/// What is remembered between launches to sign in again without the browser.
/// Stored DPAPI-encrypted in `session.dat`; never written in plain text.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedLogin {
    DeviceAuth {
        display_name: String,
        auth: DeviceAuth,
    },
    /// Fallback when Epic refuses to create a device auth: works until the refresh token expires.
    Refresh {
        display_name: String,
        account_id: String,
        refresh_token: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct WhitelistFile {
    updated_at: String,
    protected_account_ids: Vec<String>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
struct BackupOwner<'a> {
    account_id: &'a str,
    display_name: &'a str,
}

#[derive(Debug, Serialize)]
struct BackupPayload<'a> {
    created_at: String,
    owner: BackupOwner<'a>,
    dry_run: bool,
    total_loaded: usize,
    queued_count: usize,
    queued_for_removal: &'a [FriendEntry],
    all_entries_snapshot: &'a [FriendEntry],
}

/// Persisted UI preferences (`settings.json`). Every field has a default so old/partial
/// files keep loading.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub delay_ms: u32,
    pub dry_run: bool,
    pub protect_favorites: bool,
    pub show_log: bool,
    pub check_updates: bool,
    /// Outer window position (logical points) and inner size.
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            delay_ms: 350,
            dry_run: false,
            protect_favorites: true,
            show_log: true,
            check_updates: true,
            window_pos: None,
            window_size: None,
            maximized: false,
        }
    }
}

/// A removal backup on disk, as offered by the Restore dialog.
#[derive(Debug, Clone)]
pub struct BackupInfo {
    pub created_at: String,
    pub owner_account_id: String,
    pub dry_run: bool,
    pub removed: Vec<FriendEntry>,
}

#[derive(Debug, Deserialize)]
struct BackupFileOwned {
    #[serde(default)]
    created_at: String,
    owner: BackupOwnerOwned,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    queued_for_removal: Vec<FriendEntry>,
}

#[derive(Debug, Deserialize)]
struct BackupOwnerOwned {
    account_id: String,
}

#[derive(Debug, Clone)]
pub struct CleanerStorage {
    pub base_dir: PathBuf,
    pub whitelist_path: PathBuf,
    pub backups_dir: PathBuf,
    pub settings_path: PathBuf,
    pub session_path: PathBuf,
}

impl CleanerStorage {
    pub fn new(base_dir: PathBuf) -> Self {
        let whitelist_path = base_dir.join("whitelist.json");
        let backups_dir = base_dir.join("backups");
        let settings_path = base_dir.join("settings.json");
        let session_path = base_dir.join("session.dat");
        Self {
            base_dir,
            whitelist_path,
            backups_dir,
            settings_path,
            session_path,
        }
    }

    pub fn load_login(&self) -> Option<SavedLogin> {
        let cipher = fs::read(&self.session_path).ok()?;
        let plain = crate::secure_store::unprotect(&cipher)?;
        serde_json::from_slice(&plain).ok()
    }

    pub fn save_login(&self, login: &SavedLogin) -> io::Result<()> {
        fs::create_dir_all(&self.base_dir)?;
        let plain =
            serde_json::to_vec(login).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let cipher = crate::secure_store::protect(&plain)
            .ok_or_else(|| io::Error::other("DPAPI encryption failed"))?;
        let tmp = self.session_path.with_extension("dat.tmp");
        fs::write(&tmp, cipher)?;
        fs::rename(&tmp, &self.session_path)
    }

    pub fn clear_login(&self) {
        let _ = fs::remove_file(&self.session_path);
    }

    pub fn load_settings(&self) -> Settings {
        fs::read_to_string(&self.settings_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.base_dir)?;
        let json = serde_json::to_string_pretty(settings)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = self.settings_path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &self.settings_path)
    }

    /// Real (non-dry-run) removal backups, newest first. Unreadable files are skipped.
    pub fn list_backups(&self) -> Vec<BackupInfo> {
        let Ok(dir) = fs::read_dir(&self.backups_dir) else {
            return Vec::new();
        };
        let mut out: Vec<BackupInfo> = dir
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "json")
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("friends_backup_"))
            })
            .filter_map(|path| {
                let raw = fs::read_to_string(&path).ok()?;
                let f: BackupFileOwned = serde_json::from_str(&raw).ok()?;
                Some(BackupInfo {
                    created_at: f.created_at,
                    owner_account_id: f.owner.account_id,
                    dry_run: f.dry_run,
                    removed: f.queued_for_removal,
                })
            })
            .filter(|b| !b.dry_run && !b.removed.is_empty())
            .collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        out
    }

    pub fn load_whitelist(&self) -> HashSet<String> {
        let Ok(raw) = fs::read_to_string(&self.whitelist_path) else {
            return HashSet::new();
        };
        let Ok(parsed) = serde_json::from_str::<WhitelistFile>(&raw) else {
            return HashSet::new();
        };
        parsed
            .protected_account_ids
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn save_whitelist(
        &self,
        protected_ids: &HashSet<String>,
        labels_by_id: &HashMap<String, String>,
    ) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.base_dir)?;
        let mut sorted: Vec<String> = protected_ids
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        sorted.sort();
        sorted.dedup();

        let mut labels = BTreeMap::new();
        for id in &sorted {
            if let Some(lbl) = labels_by_id.get(id) {
                labels.insert(id.clone(), lbl.clone());
            }
        }

        let payload = WhitelistFile {
            updated_at: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
            protected_account_ids: sorted,
            labels,
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        let tmp_path = self.whitelist_path.with_extension("json.tmp");
        fs::write(&tmp_path, json)?;
        fs::rename(&tmp_path, &self.whitelist_path)?;
        Ok(self.whitelist_path.clone())
    }

    pub fn write_backup(
        &self,
        owner_account_id: &str,
        owner_display_name: &str,
        all_entries: &[FriendEntry],
        queued_for_removal: &[FriendEntry],
        dry_run: bool,
    ) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.backups_dir)?;
        let stamp = Local::now().format("%Y%m%d_%H%M%S");
        let suffix = if dry_run { "_dryrun" } else { "" };
        let out_path = self
            .backups_dir
            .join(format!("friends_backup_{stamp}{suffix}.json"));

        let payload = BackupPayload {
            created_at: Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
            owner: BackupOwner {
                account_id: owner_account_id,
                display_name: owner_display_name,
            },
            dry_run,
            total_loaded: all_entries.len(),
            queued_count: queued_for_removal.len(),
            queued_for_removal,
            all_entries_snapshot: all_entries,
        };
        let json = serde_json::to_string_pretty(&payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&out_path, json)?;
        Ok(out_path)
    }

    pub fn export_csv(
        &self,
        entries: &[FriendEntry],
        protected_ids: &HashSet<String>,
        protect_favorites: bool,
    ) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.backups_dir)?;
        let stamp = Local::now().format("%Y%m%d_%H%M%S");
        let out_path = self.backups_dir.join(format!("friends_export_{stamp}.csv"));

        let mut csv = String::from(
            "\u{FEFF}AccountID,EpicName,Alias,Platforms,Favorite,Protected,Mutual,AddedDate\r\n",
        );
        for e in entries {
            let is_prot =
                protected_ids.contains(&e.account_id) || (protect_favorites && e.favorite);
            let row = [
                csv_escape(&e.account_id),
                csv_escape(&e.display_name),
                csv_escape(&e.alias),
                csv_escape(&e.external_summary()),
                if e.favorite { "true" } else { "false" }.to_string(),
                if is_prot { "true" } else { "false" }.to_string(),
                e.mutual.to_string(),
                csv_escape(e.created_date()),
            ]
            .join(",");
            csv.push_str(&row);
            csv.push_str("\r\n");
        }
        fs::write(&out_path, csv)?;
        Ok(out_path)
    }

    pub fn open_backups_dir(&self) -> io::Result<()> {
        fs::create_dir_all(&self.backups_dir)?;
        open::that(&self.backups_dir)?;
        Ok(())
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Where whitelist, settings and backups live.
///
/// Portable by default: next to the executable, as long as that folder is writable.
/// When it isn't (e.g. `C:\Program Files`), falls back to `%APPDATA%\FortniteFriendCleaner`.
pub fn resolve_app_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    if is_writable_dir(&exe_dir) {
        return exe_dir;
    }
    match std::env::var_os("APPDATA") {
        Some(appdata) => {
            let dir = PathBuf::from(appdata).join("FortniteFriendCleaner");
            let _ = fs::create_dir_all(&dir);
            dir
        }
        None => exe_dir,
    }
}

fn is_writable_dir(dir: &Path) -> bool {
    let probe = dir.join(format!(".ffc_write_probe_{}", std::process::id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epic_api::FriendCategory;

    #[test]
    fn whitelist_and_backup_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ffc_rs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let st = CleanerStorage::new(dir.clone());

        let mut ids = HashSet::new();
        ids.insert("acc_2".to_string());
        ids.insert("acc_1".to_string());
        let mut labels = HashMap::new();
        labels.insert("acc_1".to_string(), "Alpha".to_string());
        st.save_whitelist(&ids, &labels).unwrap();

        let loaded = st.load_whitelist();
        assert_eq!(loaded, ids);

        let entry = FriendEntry {
            account_id: "acc_3".into(),
            category: FriendCategory::Friend,
            display_name: "Test, \"User\"".into(),
            alias: String::new(),
            note: String::new(),
            favorite: false,
            mutual: 0,
            created: "2021-01-05T00:00:00Z".into(),
            external_names: vec!["PSN:TestPSN".into()],
        };
        let bp = st
            .write_backup("me", "Owner", &[entry.clone()], &[entry.clone()], true)
            .unwrap();
        assert!(bp.is_file());
        // Dry-run backups are not offered for restore; real ones are.
        assert!(st.list_backups().is_empty());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        st.write_backup("me", "Owner", &[entry.clone()], &[entry.clone()], false)
            .unwrap();
        let backups = st.list_backups();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].owner_account_id, "me");
        assert_eq!(backups[0].removed[0].account_id, "acc_3");

        let mut settings = st.load_settings();
        assert_eq!(settings.delay_ms, 350);
        settings.delay_ms = 777;
        settings.window_size = Some([1000.0, 700.0]);
        st.save_settings(&settings).unwrap();
        let reloaded = st.load_settings();
        assert_eq!(reloaded.delay_ms, 777);
        assert_eq!(reloaded.window_size, Some([1000.0, 700.0]));
        assert!(!reloaded.dry_run);

        assert!(st.load_login().is_none());
        let login = SavedLogin::DeviceAuth {
            display_name: "Owner".into(),
            auth: DeviceAuth {
                account_id: "me".into(),
                device_id: "dev".into(),
                secret: "s3cr3t-token".into(),
            },
        };
        st.save_login(&login).unwrap();
        let raw = fs::read(&st.session_path).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"s3cr3t-token"));
        match st.load_login() {
            Some(SavedLogin::DeviceAuth { auth, .. }) => assert_eq!(auth.secret, "s3cr3t-token"),
            other => panic!("unexpected {other:?}"),
        }
        st.clear_login();
        assert!(st.load_login().is_none());

        let cp = st.export_csv(&[entry], &ids, true).unwrap();
        let csv_text = fs::read_to_string(&cp).unwrap();
        assert!(csv_text.contains("\"Test, \"\"User\"\"\""));

        let _ = fs::remove_dir_all(&dir);
    }
}
