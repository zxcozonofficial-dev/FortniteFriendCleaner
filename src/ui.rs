use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Utc};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

use crate::anim;
use crate::epic_api::{
    AuthSession, DeviceAuthPrompt, EpicFriendsClient, FriendCategory, FriendEntry, FriendsSummary,
};
use crate::storage::{BackupInfo, CleanerStorage, SavedLogin, Settings};
use crate::theme::{self, BG_ELEVATED, BG_OBSIDIAN, BG_ROW_PROTECTED, BG_ROW_SELECTED, BG_SURFACE};
use crate::updates::{self, UpdateInfo};
use crate::window_fx;

const TOAST_SECS: f32 = 3.0;
/// Intro timeline (seconds): crowd → sweep → gather → mark → wordmark, then at INTRO_FLY the
/// mark flies into the title bar and the app is revealed; everything is done by INTRO_TOTAL.
const INTRO_FLY: f32 = 2.15;
const INTRO_TOTAL: f32 = 2.8;
/// Outro length before the window actually closes (seconds).
const OUTRO_TOTAL: f32 = 0.66;

/// A tiny "friend" glyph (head + shoulders) used by the intro crowd.
fn paint_tiny_friend(p: &egui::Painter, pos: egui::Pos2, scale: f32, color: Color32) {
    p.circle_filled(pos + Vec2::new(0.0, -3.2 * scale), 2.6 * scale, color);
    p.rect_filled(
        egui::Rect::from_center_size(
            pos + Vec2::new(0.0, 3.0 * scale),
            Vec2::new(9.0, 4.4) * scale,
        ),
        CornerRadius {
            nw: (2.2 * scale) as u8,
            ne: (2.2 * scale) as u8,
            sw: 1,
            se: 1,
        },
        color,
    );
}

/// App mark for the splash: paper tile, obsidian figure; the minus bar "draws" in with `bar`.
fn paint_splash_mark(p: &egui::Painter, rect: egui::Rect, alpha: f32, bar: f32) {
    if alpha <= 0.0 {
        return;
    }
    let s = rect.width() / 22.0;
    let fg = theme::INVERTED_FG;
    p.rect_filled(
        rect,
        CornerRadius::same((6.0 * s).round().clamp(2.0, 255.0) as u8),
        theme::INVERTED_BG.gamma_multiply(alpha),
    );
    let x0 = rect.left();
    let y0 = rect.top();
    let col = anim::lerp_color(theme::INVERTED_BG, fg, alpha);
    p.circle_filled(egui::Pos2::new(x0 + 8.8 * s, y0 + 8.0 * s), 2.8 * s, col);
    p.rect_filled(
        egui::Rect::from_min_max(
            egui::Pos2::new(x0 + 4.2 * s, y0 + 12.2 * s),
            egui::Pos2::new(x0 + 13.4 * s, y0 + 17.0 * s),
        ),
        CornerRadius {
            nw: (3.0 * s) as u8,
            ne: (3.0 * s) as u8,
            sw: s as u8,
            se: s as u8,
        },
        col,
    );
    if bar > 0.0 {
        let x1 = x0 + 14.0 * s;
        let x2 = x1 + 4.4 * s * bar;
        p.line_segment(
            [
                egui::Pos2::new(x1, y0 + 10.8 * s),
                egui::Pos2::new(x2, y0 + 10.8 * s),
            ],
            egui::Stroke::new(1.9 * s, col),
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Protected,
    Name,
    Platforms,
    Mutual,
    Added,
    AccountId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum QuickFilter {
    All,
    ZeroMutual,
    OlderThanYear,
    ProtectedOnly,
    UnprotectedOnly,
}

enum WorkerEvent {
    UpdateAvailable(UpdateInfo),
    RestoreItemDone {
        log_line: String,
    },
    RestoreFinished {
        sent: usize,
        failed: usize,
        stopped_early: bool,
        dry_run: bool,
        session: AuthSession,
    },
    LoginStatus(String),
    LoginPrompt(DeviceAuthPrompt),
    LoginSucceeded(AuthSession),
    LoginFailed(String),

    LoadProgress(String),
    LoadSucceeded {
        summary: FriendsSummary,
        session: AuthSession,
    },
    LoadFailed(String),

    DeleteItemDone {
        account_id: String,
        success: bool,
        log_line: String,
        dry_run: bool,
    },
    DeleteProgress {
        done: usize,
        total: usize,
        eta: String,
    },
    DeleteLog(String),
    DeleteFinished {
        removed: usize,
        failed: usize,
        stopped_early: bool,
        dry_run: bool,
        session: AuthSession,
    },
}

struct PendingConfirm {
    /// Set when the dialog is animating out; `true` = user confirmed.
    closing: Option<bool>,
    queue: Vec<FriendEntry>,
    protected_count: usize,
    dry_run: bool,
}

pub struct CleanerApp {
    client: EpicFriendsClient,
    storage: CleanerStorage,
    session: Option<AuthSession>,
    summary: Option<FriendsSummary>,

    active_category: FriendCategory,
    quick_filter: QuickFilter,
    search_query: String,
    protect_favorites: bool,
    protected_ids: HashSet<String>,
    selected_ids: HashSet<String>,

    sort_col: SortColumn,
    sort_asc: bool,
    visible_indices: Vec<usize>,
    view_dirty: bool,

    delay_ms: u32,
    dry_run: bool,
    show_log: bool,
    logs: Vec<String>,

    // Async state
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,

    login_in_progress: bool,
    login_cancel: Option<Arc<AtomicBool>>,
    login_prompt: Option<DeviceAuthPrompt>,
    login_status: String,

    loading_friends: bool,
    load_status: String,

    deleting: bool,
    delete_stop: Option<Arc<AtomicBool>>,
    delete_paused: Option<Arc<AtomicBool>>,
    delete_paused_ui: bool,
    progress_frac: f32,
    progress_text: String,

    pending_confirm: Option<PendingConfirm>,
    toast_msg: Option<(String, Instant)>,
    /// Debug-only offline preview: fake data, never saves whitelist or sends DELETE.
    preview_mode: bool,
    /// DWM draws rounded corners + shadow (Windows 11).
    native_frame: bool,

    // Window-level motion
    hwnd: Option<window_fx::Hwnd>,
    motion: bool,
    start_time: Option<f64>,
    layered: bool,
    closing_since: Option<f64>,
    close_done: bool,

    // Persistence
    settings: Settings,
    settings_dirty_at: Option<Instant>,
    update: Option<UpdateInfo>,

    // Selection helpers
    /// Visible-row position of the last plain click, anchor for Shift-click ranges.
    anchor_pos: Option<usize>,

    // Restore
    restore: Option<RestoreDialog>,
    restoring: bool,
}

struct RestoreDialog {
    closing: Option<bool>,
    backups: Vec<BackupInfo>,
    chosen: usize,
    picked: HashSet<String>,
}

impl CleanerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        storage: CleanerStorage,
        settings: Settings,
    ) -> Self {
        theme::configure_fonts_and_style(&cc.egui_ctx);
        let client = EpicFriendsClient::new().expect("Failed to initialize HTTP client");
        let protected_ids = storage.load_whitelist();
        let (tx, rx) = mpsc::channel();

        let mut logs = Vec::new();
        if !protected_ids.is_empty() {
            logs.push(format!(
                "[INIT] Loaded {} protected accounts from whitelist.json.",
                protected_ids.len()
            ));
        }

        let hwnd = window_fx::hwnd_of(cc);
        let motion = window_fx::system_animations_enabled();
        if let (Some(h), true) = (hwnd, motion) {
            // Start fully transparent; the intro fades the whole window in.
            window_fx::set_alpha(h, 0);
        }

        #[allow(unused_mut)]
        let mut app = Self {
            client,
            storage,
            session: None,
            summary: None,
            active_category: FriendCategory::Friend,
            quick_filter: QuickFilter::All,
            search_query: String::new(),
            protect_favorites: settings.protect_favorites,
            protected_ids,
            selected_ids: HashSet::new(),
            sort_col: SortColumn::Name,
            sort_asc: true,
            visible_indices: Vec::new(),
            view_dirty: true,
            delay_ms: settings.delay_ms.clamp(150, 2000),
            dry_run: settings.dry_run,
            show_log: settings.show_log,
            logs,
            tx,
            rx,
            login_in_progress: false,
            login_cancel: None,
            login_prompt: None,
            login_status: "Not signed in".into(),
            loading_friends: false,
            load_status: String::new(),
            deleting: false,
            delete_stop: None,
            delete_paused: None,
            delete_paused_ui: false,
            progress_frac: 0.0,
            progress_text: "Ready".into(),
            pending_confirm: None,
            toast_msg: None,
            preview_mode: false,
            native_frame: hwnd.map(window_fx::apply_native_frame).unwrap_or(false),
            hwnd,
            motion,
            start_time: None,
            layered: false,
            closing_since: None,
            close_done: false,
            settings: settings.clone(),
            settings_dirty_at: None,
            update: None,
            anchor_pos: None,
            restore: None,
            restoring: false,
        };
        app.layered = hwnd.is_some() && motion;
        app.push_log(format!(
            "[INIT] Data folder: {}",
            app.storage.base_dir.display()
        ));

        if std::env::var_os("FFC_PREVIEW").is_none() || !cfg!(debug_assertions) {
            app.start_saved_login(&cc.egui_ctx);
        }

        if settings.check_updates && !cfg!(debug_assertions) {
            let tx = app.tx.clone();
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || {
                if let Some(info) = updates::check_latest() {
                    let _ = tx.send(WorkerEvent::UpdateAvailable(info));
                    ctx.request_repaint();
                }
            });
        }

        #[cfg(debug_assertions)]
        if let Ok(mode) = std::env::var("FFC_PREVIEW") {
            // Screenshot-friendly log: no real paths or usernames.
            app.logs.clear();
            app.preview_mode = true;
            if mode == "signin" {
                return app;
            }
            app.dry_run = true;
            app.session = Some(crate::preview::session());
            app.summary = Some(crate::preview::summary());
            app.login_status = "PreviewPlayer".into();
            app.push_log("[INIT] Loaded 9 protected accounts from whitelist.json.");
            app.push_log("[AUTH] Signed in as PreviewPlayer.");
            app.push_log("[LOAD] 140 friends, 12 incoming, 38 outgoing, 3 blocked.");
            if mode == "queue" || mode == "modal" {
                let ids: Vec<String> = app
                    .summary
                    .as_ref()
                    .unwrap()
                    .friends
                    .iter()
                    .filter(|e| e.mutual == 0 && !e.favorite)
                    .map(|e| e.account_id.clone())
                    .collect();
                app.selected_ids.extend(ids);
                app.progress_frac = 0.42;
                app.progress_text = "17 / 40  ·  ETA ~9s".into();
            }
            if mode == "restore" {
                let sum = app.summary.as_ref().unwrap();
                let removed: Vec<FriendEntry> = sum
                    .friends
                    .iter()
                    .take(12)
                    .cloned()
                    .map(|mut e| {
                        e.account_id = format!("gone{}", &e.account_id[4..]);
                        e
                    })
                    .chain(sum.friends.iter().skip(20).take(2).cloned())
                    .collect();
                app.restore = Some(RestoreDialog {
                    closing: None,
                    backups: vec![
                        BackupInfo {
                            created_at: "2026-12-14T21:03:17".into(),
                            owner_account_id: "preview".into(),
                            dry_run: false,
                            removed: removed.clone(),
                        },
                        BackupInfo {
                            created_at: "2026-12-02T18:44:05".into(),
                            owner_account_id: "preview".into(),
                            dry_run: false,
                            removed: removed[..5].to_vec(),
                        },
                    ],
                    chosen: 0,
                    picked: HashSet::new(),
                });
                let mut dlg = app.restore.take().unwrap();
                app.repick_restore(&mut dlg);
                app.restore = Some(dlg);
            }
            if mode == "modal" {
                app.rebuild_visible_indices();
                app.open_delete_confirmation();
            }
        }
        app
    }

    fn is_busy(&self) -> bool {
        self.login_in_progress || self.loading_friends || self.deleting
    }

    fn push_log(&mut self, line: impl Into<String>) {
        self.logs.push(line.into());
        if self.logs.len() > 2000 {
            let drain = self.logs.len() - 1500;
            self.logs.drain(0..drain);
        }
    }

    /// A refresh-token sign-in gets a brand-new refresh token on every refresh, which quietly
    /// invalidates the previous one. Every friend operation refreshes the token mid-flight, so
    /// save the newest one to disk the moment it comes back — not only on a clean exit. Otherwise
    /// a crash or a force-close leaves the already-dead previous token on disk and the next launch
    /// has to sign in again.
    fn persist_refresh(&self) {
        if self.preview_mode {
            return;
        }
        if let Some(sess) = self.session.as_ref() {
            persist_refresh_token(&self.storage, sess);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast_msg = Some((
            msg.into(),
            Instant::now() + Duration::from_secs_f32(TOAST_SECS),
        ));
    }

    fn current_entries(&self) -> &[FriendEntry] {
        let Some(sum) = self.summary.as_ref() else {
            return &[];
        };
        match self.active_category {
            FriendCategory::Friend => &sum.friends,
            FriendCategory::Incoming => &sum.incoming,
            FriendCategory::Outgoing => &sum.outgoing,
        }
    }

    fn is_protected(&self, entry: &FriendEntry) -> bool {
        self.protected_ids.contains(&entry.account_id) || (self.protect_favorites && entry.favorite)
    }

    fn all_labels_map(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Some(sum) = self.summary.as_ref() {
            for e in sum
                .friends
                .iter()
                .chain(sum.incoming.iter())
                .chain(sum.outgoing.iter())
            {
                map.insert(e.account_id.clone(), e.display_label().to_string());
            }
        }
        map
    }

    fn save_whitelist(&mut self) {
        if self.preview_mode {
            return;
        }
        let labels = self.all_labels_map();
        if let Err(e) = self.storage.save_whitelist(&self.protected_ids, &labels) {
            self.push_log(format!("[ERROR] Failed to save whitelist.json: {e}"));
        }
    }

    fn rebuild_visible_indices(&mut self) {
        self.view_dirty = false;
        let query_lower = self.search_query.trim().to_lowercase();
        let cutoff_date = (Utc::now() - ChronoDuration::days(365))
            .format("%Y-%m-%d")
            .to_string();

        let entries = self.current_entries();
        let mut indices: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if !e.matches_query(&query_lower) {
                    return false;
                }
                match self.quick_filter {
                    QuickFilter::All => true,
                    QuickFilter::ZeroMutual => e.mutual == 0,
                    QuickFilter::OlderThanYear => {
                        let d = e.created_date();
                        !d.is_empty() && d < cutoff_date.as_str()
                    }
                    QuickFilter::ProtectedOnly => self.is_protected(e),
                    QuickFilter::UnprotectedOnly => !self.is_protected(e),
                }
            })
            .map(|(idx, _)| idx)
            .collect();

        let sort_col = self.sort_col;
        let asc = self.sort_asc;
        let protected_ids = &self.protected_ids;
        let protect_favorites = self.protect_favorites;

        indices.sort_by(|&a, &b| {
            let ea = &entries[a];
            let eb = &entries[b];
            let prot_a =
                protected_ids.contains(&ea.account_id) || (protect_favorites && ea.favorite);
            let prot_b =
                protected_ids.contains(&eb.account_id) || (protect_favorites && eb.favorite);

            let ord = match sort_col {
                SortColumn::Protected => {
                    let pa = if protected_ids.contains(&ea.account_id) {
                        2
                    } else if prot_a {
                        1
                    } else {
                        0
                    };
                    let pb = if protected_ids.contains(&eb.account_id) {
                        2
                    } else if prot_b {
                        1
                    } else {
                        0
                    };
                    pa.cmp(&pb)
                }
                SortColumn::Name => ea
                    .display_label()
                    .to_lowercase()
                    .cmp(&eb.display_label().to_lowercase()),
                SortColumn::Platforms => ea
                    .external_summary()
                    .to_lowercase()
                    .cmp(&eb.external_summary().to_lowercase()),
                SortColumn::Mutual => ea.mutual.cmp(&eb.mutual),
                SortColumn::Added => ea.created_date().cmp(eb.created_date()),
                SortColumn::AccountId => ea.account_id.cmp(&eb.account_id),
            };
            let final_ord = if asc { ord } else { ord.reverse() };
            // Protected / favorite accounts are always pinned to the top, whatever the sort.
            prot_b
                .cmp(&prot_a)
                .then(final_ord)
                .then_with(|| ea.account_id.cmp(&eb.account_id))
        });

        self.visible_indices = indices;
    }

    fn toggle_sort(&mut self, col: SortColumn) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = matches!(
                col,
                SortColumn::Name | SortColumn::Added | SortColumn::AccountId
            );
        }
        self.view_dirty = true;
    }

    fn start_login(&mut self, ctx: &egui::Context) {
        if self.is_busy() {
            return;
        }
        self.login_in_progress = true;
        self.login_prompt = None;
        self.login_status = "Requesting Epic device code...".into();

        let cancel = Arc::new(AtomicBool::new(false));
        self.login_cancel = Some(cancel.clone());
        let client = self.client.clone();
        let storage = self.storage.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let prompt = match client.start_device_login() {
                Ok(p) => p,
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LoginFailed(format!("Epic API error: {e}")));
                    ctx.request_repaint();
                    return;
                }
            };
            let _ = open::that(&prompt.verification_uri_complete);
            let _ = tx.send(WorkerEvent::LoginPrompt(prompt.clone()));
            ctx.request_repaint();

            let deadline = Instant::now() + Duration::from_secs(prompt.expires_in);
            while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(Instant::now()).as_secs();
                let _ = tx.send(WorkerEvent::LoginStatus(format!(
                    "Waiting for browser confirmation · {} · {}s",
                    prompt.user_code, rem
                )));
                ctx.request_repaint();

                let next_poll = Instant::now() + Duration::from_secs(prompt.interval);
                while Instant::now() < next_poll {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(WorkerEvent::LoginFailed("Sign-in cancelled.".into()));
                        ctx.request_repaint();
                        return;
                    }
                    thread::sleep(Duration::from_millis(200));
                }

                match client.poll_device_login_once(&prompt.device_code) {
                    Ok(Some(sess)) => {
                        remember_login(&client, &storage, &sess, &tx);
                        let _ = tx.send(WorkerEvent::LoginSucceeded(sess));
                        ctx.request_repaint();
                        return;
                    }
                    Ok(None) => continue,
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::LoginFailed(format!("Sign-in failed: {e}")));
                        ctx.request_repaint();
                        return;
                    }
                }
            }

            let msg = if cancel.load(Ordering::Relaxed) {
                "Sign-in cancelled."
            } else {
                "Activation code expired. Try again."
            };
            let _ = tx.send(WorkerEvent::LoginFailed(msg.into()));
            ctx.request_repaint();
        });
    }

    /// Signs in silently with the credential saved by a previous run, if any.
    fn start_saved_login(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.storage.load_login() else {
            return;
        };
        self.login_in_progress = true;
        self.login_status = "Signing in…".into();
        let client = self.client.clone();
        let storage = self.storage.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = match &saved {
                SavedLogin::DeviceAuth { auth, .. } => client.login_with_device_auth(auth),
                SavedLogin::Refresh {
                    display_name,
                    account_id,
                    refresh_token,
                } => client
                    .refresh_session(&AuthSession {
                        access_token: String::new(),
                        refresh_token: refresh_token.clone(),
                        account_id: account_id.clone(),
                        display_name: display_name.clone(),
                        expires_at_unix: 0.0,
                    })
                    .inspect(|sess| {
                        let _ = storage.save_login(&SavedLogin::Refresh {
                            display_name: sess.display_name.clone(),
                            account_id: sess.account_id.clone(),
                            refresh_token: sess.refresh_token.clone(),
                        });
                    }),
            };
            match result {
                Ok(sess) => {
                    let _ = tx.send(WorkerEvent::DeleteLog(
                        "[AUTH] Restored saved sign-in.".into(),
                    ));
                    let _ = tx.send(WorkerEvent::LoginSucceeded(sess));
                }
                Err(e) if e.is_auth_rejected() => {
                    storage.clear_login();
                    let _ = tx.send(WorkerEvent::DeleteLog(format!(
                        "[AUTH] Saved sign-in is no longer valid ({e}); it was removed."
                    )));
                    let _ = tx.send(WorkerEvent::LoginFailed(
                        "Saved sign-in expired. Sign in again.".into(),
                    ));
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LoginFailed(format!(
                        "Couldn't reach Epic: {e}. Saved sign-in kept, press Sign in to retry."
                    )));
                }
            }
            ctx.request_repaint();
        });
    }

    fn cancel_login(&mut self) {
        if let Some(flag) = &self.login_cancel {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn start_load_friends(&mut self, ctx: &egui::Context) {
        let Some(mut sess) = self.session.clone() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        self.loading_friends = true;
        self.load_status = "Loading friends...".into();
        self.progress_frac = 0.0;
        self.progress_text = "Loading friends...".into();

        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let storage = self.storage.clone();

        thread::spawn(move || {
            let res = client.fetch_friends_summary(&mut sess, |msg| {
                let _ = tx.send(WorkerEvent::LoadProgress(msg));
                ctx.request_repaint();
            });
            // The fetch may have rotated the refresh token before failing; save it now so a
            // failed load never leaves a dead token on disk.
            persist_refresh_token(&storage, &sess);
            match res {
                Ok(summary) => {
                    let _ = tx.send(WorkerEvent::LoadSucceeded {
                        summary,
                        session: sess,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LoadFailed(format!("Failed to load list: {e}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn sign_out(&mut self) {
        if self.is_busy() {
            return;
        }
        let saved = self.storage.load_login();
        self.storage.clear_login();
        if let Some(sess) = self.session.take() {
            let client = self.client.clone();
            thread::spawn(move || {
                if let Some(SavedLogin::DeviceAuth { auth, .. }) = saved {
                    client.delete_device_auth(&sess, &auth.device_id);
                }
                client.logout(&sess.access_token);
            });
        }
        self.summary = None;
        self.selected_ids.clear();
        self.visible_indices.clear();
        self.login_status = "Not signed in".into();
        self.progress_frac = 0.0;
        self.progress_text = "Signed out".into();
        self.push_log("[AUTH] Signed out of Epic Games.");
    }

    fn queued_entries(&self) -> Vec<FriendEntry> {
        self.current_entries()
            .iter()
            .filter(|e| self.selected_ids.contains(&e.account_id) && !self.is_protected(e))
            .cloned()
            .collect()
    }

    fn open_delete_confirmation(&mut self) {
        if self.session.is_none()
            || self.summary.is_none()
            || self.is_busy()
            || self.pending_confirm.is_some()
        {
            return;
        }
        let queue = self.queued_entries();
        if queue.is_empty() {
            return;
        }
        let protected_count = self
            .current_entries()
            .iter()
            .filter(|e| self.is_protected(e))
            .count();
        self.pending_confirm = Some(PendingConfirm {
            queue,
            protected_count,
            dry_run: self.dry_run || self.preview_mode,
            closing: None,
        });
    }

    fn start_confirmed_deletion(&mut self, confirm: PendingConfirm, ctx: &egui::Context) {
        let (Some(mut sess), Some(sum)) = (self.session.clone(), self.summary.as_ref()) else {
            return;
        };

        let mut all_entries =
            Vec::with_capacity(sum.friends.len() + sum.incoming.len() + sum.outgoing.len());
        all_entries.extend(sum.friends.iter().cloned());
        all_entries.extend(sum.incoming.iter().cloned());
        all_entries.extend(sum.outgoing.iter().cloned());

        match self.storage.write_backup(
            &sess.account_id,
            &sess.display_name,
            &all_entries,
            &confirm.queue,
            confirm.dry_run,
        ) {
            Ok(path) => self.push_log(format!("[BACKUP] Saved snapshot: {}", path.display())),
            Err(e) => self.push_log(format!("[WARN] Failed to write backup: {e}")),
        }

        self.deleting = true;
        self.delete_paused_ui = false;
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        self.delete_stop = Some(stop.clone());
        self.delete_paused = Some(paused.clone());

        let total = confirm.queue.len();
        self.progress_frac = 0.0;
        self.progress_text = format!("0 / {total}");

        let delay_ms = self.delay_ms.clamp(150, 2000) as u64;
        let dry_run = confirm.dry_run;
        let queue = confirm.queue;
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let mut removed = 0usize;
            let mut failed = 0usize;
            let started = Instant::now();

            for (idx0, entry) in queue.iter().enumerate() {
                let idx = idx0 + 1;
                while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(120));
                }
                if stop.load(Ordering::Relaxed) {
                    let _ = tx.send(WorkerEvent::DeleteLog(format!(
                        "[STOP] Cancelled by user at {}/{total}.",
                        idx - 1
                    )));
                    let _ = tx.send(WorkerEvent::DeleteFinished {
                        removed,
                        failed,
                        stopped_early: true,
                        dry_run,
                        session: sess,
                    });
                    ctx.request_repaint();
                    return;
                }

                let label = entry.display_label().to_string();
                if dry_run {
                    removed += 1;
                    let _ = tx.send(WorkerEvent::DeleteItemDone {
                        account_id: entry.account_id.clone(),
                        success: true,
                        log_line: format!(
                            "[DRY RUN {idx}/{total}] Would remove: {label} ({})",
                            entry.account_id
                        ),
                        dry_run: true,
                    });
                } else {
                    let res = client.remove_friend_or_request(
                        &mut sess,
                        &entry.account_id,
                        |wait_s, att| {
                            let _ = tx.send(WorkerEvent::DeleteLog(format!(
                                "[429 RATE LIMIT] Waiting {wait_s:.1}s (attempt {att})..."
                            )));
                            ctx.request_repaint();
                        },
                    );
                    match res {
                        Ok(()) => {
                            removed += 1;
                            let _ = tx.send(WorkerEvent::DeleteItemDone {
                                account_id: entry.account_id.clone(),
                                success: true,
                                log_line: format!(
                                    "[OK {idx}/{total}] Removed: {label} ({})",
                                    entry.account_id
                                ),
                                dry_run: false,
                            });
                        }
                        Err(e) if e.status_code == Some(404) => {
                            removed += 1;
                            let _ = tx.send(WorkerEvent::DeleteItemDone {
                                account_id: entry.account_id.clone(),
                                success: true,
                                log_line: format!("[OK {idx}/{total}] Already removed: {label}"),
                                dry_run: false,
                            });
                        }
                        Err(e) => {
                            failed += 1;
                            let _ = tx.send(WorkerEvent::DeleteItemDone {
                                account_id: entry.account_id.clone(),
                                success: false,
                                log_line: format!("[ERR {idx}/{total}] {label}: {e}"),
                                dry_run: false,
                            });
                        }
                    }
                }

                let elapsed = started.elapsed().as_secs_f64().max(0.01);
                let rate = idx as f64 / elapsed;
                let eta_sec = ((total - idx) as f64 / rate.max(0.01)) as u64;
                let eta = if eta_sec >= 60 {
                    format!("~{}m {}s", eta_sec / 60, eta_sec % 60)
                } else {
                    format!("~{eta_sec}s")
                };
                let _ = tx.send(WorkerEvent::DeleteProgress {
                    done: idx,
                    total,
                    eta,
                });
                ctx.request_repaint();

                if idx < total && !stop.load(Ordering::Relaxed) {
                    let sleep_ms = if dry_run { 20 } else { delay_ms };
                    let until = Instant::now() + Duration::from_millis(sleep_ms);
                    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(25));
                    }
                }
            }

            let _ = tx.send(WorkerEvent::DeleteFinished {
                removed,
                failed,
                stopped_early: false,
                dry_run,
                session: sess,
            });
            ctx.request_repaint();
        });
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::UpdateAvailable(info) => {
                    self.push_log(format!(
                        "[UPDATE] Version {} is available: {}",
                        info.version, info.url
                    ));
                    self.update = Some(info);
                }
                WorkerEvent::RestoreItemDone { log_line } => self.push_log(log_line),
                WorkerEvent::RestoreFinished {
                    sent,
                    failed,
                    stopped_early,
                    dry_run,
                    session,
                } => {
                    self.deleting = false;
                    self.restoring = false;
                    self.delete_stop = None;
                    self.delete_paused = None;
                    self.delete_paused_ui = false;
                    self.session = Some(session);
                    self.persist_refresh();
                    let tag = if stopped_early {
                        "Restore stopped"
                    } else {
                        "Restore finished"
                    };
                    let suffix = if dry_run { " (Dry Run)" } else { "" };
                    let msg =
                        format!("{tag}{suffix}: {sent} friend requests sent, {failed} failed.");
                    self.progress_text = msg.clone();
                    self.push_log(format!("[DONE] {msg}"));
                    self.set_toast(msg);
                    if !dry_run && sent > 0 {
                        self.start_load_friends(ctx);
                    }
                }
                WorkerEvent::LoginStatus(s) => self.login_status = s,
                WorkerEvent::LoginPrompt(p) => {
                    self.push_log(format!(
                        "[AUTH] Activation code: {} | {}",
                        p.user_code, p.verification_uri_complete
                    ));
                    self.login_prompt = Some(p);
                }
                WorkerEvent::LoginSucceeded(sess) => {
                    self.login_in_progress = false;
                    self.login_cancel = None;
                    self.login_prompt = None;
                    self.login_status = sess.display_name.clone();
                    self.push_log(format!(
                        "[AUTH] Signed in as {} ({}).",
                        sess.display_name, sess.account_id
                    ));
                    self.session = Some(sess);
                    self.persist_refresh();
                    self.start_load_friends(ctx);
                }
                WorkerEvent::LoginFailed(reason) => {
                    self.login_in_progress = false;
                    self.login_cancel = None;
                    self.login_prompt = None;
                    self.login_status = reason.clone();
                    self.push_log(format!("[AUTH] {reason}"));
                }
                WorkerEvent::LoadProgress(msg) => {
                    self.load_status = msg.clone();
                    self.progress_text = msg.clone();
                    self.push_log(format!("[LOAD] {msg}"));
                }
                WorkerEvent::LoadSucceeded { summary, session } => {
                    self.loading_friends = false;
                    self.session = Some(session);
                    self.persist_refresh();
                    self.selected_ids.clear();
                    self.progress_frac = 1.0;
                    self.progress_text = "List loaded".into();
                    self.push_log(format!(
                        "[READY] Friends: {}, Incoming: {}, Outgoing: {}, Blocked: {}.",
                        summary.friends.len(),
                        summary.incoming.len(),
                        summary.outgoing.len(),
                        summary.blocklist_count
                    ));
                    self.summary = Some(summary);
                    self.view_dirty = true;
                }
                WorkerEvent::LoadFailed(msg) => {
                    self.loading_friends = false;
                    self.progress_frac = 0.0;
                    self.progress_text = "Load failed".into();
                    self.push_log(format!("[ERROR] {msg}"));
                    self.set_toast(msg);
                }
                WorkerEvent::DeleteItemDone {
                    account_id,
                    success,
                    log_line,
                    dry_run,
                } => {
                    self.push_log(log_line);
                    if success && !dry_run {
                        self.selected_ids.remove(&account_id);
                        if let Some(sum) = self.summary.as_mut() {
                            match self.active_category {
                                FriendCategory::Friend => {
                                    sum.friends.retain(|e| e.account_id != account_id)
                                }
                                FriendCategory::Incoming => {
                                    sum.incoming.retain(|e| e.account_id != account_id)
                                }
                                FriendCategory::Outgoing => {
                                    sum.outgoing.retain(|e| e.account_id != account_id)
                                }
                            }
                            self.view_dirty = true;
                        }
                    }
                }
                WorkerEvent::DeleteProgress { done, total, eta } => {
                    self.progress_frac = if total > 0 {
                        done as f32 / total as f32
                    } else {
                        1.0
                    };
                    self.progress_text = format!("{done} / {total}  ·  ETA {eta}");
                }
                WorkerEvent::DeleteLog(line) => self.push_log(line),
                WorkerEvent::DeleteFinished {
                    removed,
                    failed,
                    stopped_early,
                    dry_run,
                    session,
                } => {
                    self.deleting = false;
                    self.delete_stop = None;
                    self.delete_paused = None;
                    self.delete_paused_ui = false;
                    self.session = Some(session);
                    self.persist_refresh();
                    let tag = if stopped_early {
                        "Stopped"
                    } else {
                        "Completed"
                    };
                    let suffix = if dry_run { " (Dry Run)" } else { "" };
                    let msg = format!("{tag}{suffix}: {removed} processed, {failed} failed.");
                    self.progress_text = msg.clone();
                    self.push_log(format!("[DONE] {msg}"));
                    self.set_toast(msg);
                    self.view_dirty = true;
                }
            }
        }
    }

    /// Account ids for a click at visible position `pos`: just that row, or with Shift the
    /// whole range from the anchor. Protected rows are skipped unless `include_protected`.
    fn range_ids(&self, pos: usize, shift: bool, include_protected: bool) -> Vec<String> {
        let entries = self.current_entries();
        let (lo, hi) = match (shift, self.anchor_pos) {
            (true, Some(a)) if a < self.visible_indices.len() => (a.min(pos), a.max(pos)),
            _ => (pos, pos),
        };
        self.visible_indices
            .get(lo..=hi.min(self.visible_indices.len().saturating_sub(1)))
            .unwrap_or(&[])
            .iter()
            .map(|&i| &entries[i])
            .filter(|e| include_protected || !self.is_protected(e) || lo == hi)
            .map(|e| e.account_id.clone())
            .collect()
    }

    /// Moves every queued account into the whitelist (bulk protect).
    fn protect_selected(&mut self) {
        let ids: Vec<String> = self.selected_ids.drain().collect();
        let n = ids.len();
        self.protected_ids.extend(ids);
        self.save_whitelist();
        self.view_dirty = true;
        self.set_toast(format!("Protected {n} accounts"));
    }

    fn reset_filters(&mut self) {
        self.search_query.clear();
        self.quick_filter = QuickFilter::All;
        self.view_dirty = true;
    }

    /// Big centered empty / onboarding state inside the table card.
    fn render_empty_state(&mut self, ui: &mut egui::Ui, height: f32, ctx: &egui::Context) {
        let mut do_login = false;
        let mut do_copy = false;
        let mut do_open = false;
        let mut do_reset = false;

        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(width, height),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_min_size(Vec2::new(width, height));
                let state_key = if self.summary.is_some() {
                    0u8
                } else if self.loading_friends {
                    1
                } else if self.login_prompt.is_some() {
                    2
                } else if self.login_in_progress {
                    3
                } else {
                    4
                };
                let age = anim::since_change(ui.ctx(), egui::Id::new("empty_state_key"), state_key);
                let e = anim::ease_out_cubic(age / 0.4);
                if e < 1.0 {
                    ui.ctx().request_repaint();
                }
                ui.set_opacity(e);
                ui.add_space(12.0 * (1.0 - e));
                let block_h = if self.login_prompt.is_some() {
                    250.0
                } else {
                    170.0
                };
                ui.add_space(((height - block_h) / 2.0).max(16.0));

                if self.summary.is_some() {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    let p = ui.painter();
                    p.circle_stroke(
                        icon_rect.center() - Vec2::splat(3.0),
                        11.0,
                        Stroke::new(2.0_f32, theme::TEXT_MUTED),
                    );
                    p.line_segment(
                        [
                            icon_rect.center() + Vec2::splat(5.0),
                            icon_rect.center() + Vec2::splat(13.0),
                        ],
                        Stroke::new(2.4_f32, theme::TEXT_MUTED),
                    );
                    ui.add_space(10.0);
                    ui.label(theme::sb("No accounts match", 17.0).color(theme::TEXT_WHITE));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Try a different search term or quick filter.")
                            .color(theme::TEXT_MUTED)
                            .size(13.0),
                    );
                    ui.add_space(14.0);
                    if theme::outline_button(ui, "Reset filters", true).clicked() {
                        do_reset = true;
                    }
                } else if self.loading_friends {
                    theme::paint_spinner(ui, 34.0);
                    ui.add_space(14.0);
                    ui.label(theme::sb("Loading your friends list", 17.0).color(theme::TEXT_WHITE));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&self.load_status)
                            .color(theme::TEXT_MUTED)
                            .size(13.0),
                    );
                } else if let Some(prompt) = self.login_prompt.as_ref() {
                    ui.label(
                        theme::sb("Confirm sign-in in your browser", 17.0).color(theme::TEXT_WHITE),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "If the page didn't open, go to the link below and enter this code:",
                        )
                        .color(theme::TEXT_MUTED)
                        .size(13.0),
                    );
                    ui.add_space(16.0);
                    egui::Frame::new()
                        .fill(theme::BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_DEFAULT))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(26, 12))
                        .show(ui, |ui| {
                            let spaced: String = prompt
                                .user_code
                                .chars()
                                .map(|c| c.to_string())
                                .collect::<Vec<_>>()
                                .join(" ");
                            ui.label(
                                RichText::new(spaced)
                                    .monospace()
                                    .size(28.0)
                                    .color(theme::TEXT_WHITE),
                            );
                        });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(&prompt.verification_uri)
                            .color(theme::TEXT_SECONDARY)
                            .monospace()
                            .size(11.5),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        // Center the two buttons.
                        let w = 230.0;
                        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                        if theme::inverted_button(ui, "Copy code", true).clicked() {
                            do_copy = true;
                        }
                        if theme::outline_button(ui, "Open browser", true).clicked() {
                            do_open = true;
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let w = 180.0;
                        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                        theme::paint_spinner(ui, 14.0);
                        ui.label(
                            RichText::new(&self.login_status)
                                .color(theme::TEXT_MUTED)
                                .size(11.5),
                        );
                    });
                } else if self.login_in_progress {
                    theme::paint_spinner(ui, 34.0);
                    ui.add_space(14.0);
                    ui.label(theme::sb("Contacting Epic Games", 17.0).color(theme::TEXT_WHITE));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&self.login_status)
                            .color(theme::TEXT_MUTED)
                            .size(13.0),
                    );
                } else {
                    theme::paint_app_mark_sized(ui, 52.0, false);
                    ui.add_space(16.0);
                    ui.label(
                        theme::sb("Clean up your Epic friends list", 19.0).color(theme::TEXT_WHITE),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(
                            "Sign in to load friends, incoming and outgoing requests. \
                             Nothing is removed until you confirm.",
                        )
                        .color(theme::TEXT_MUTED)
                        .size(13.0),
                    );
                    ui.add_space(18.0);
                    if theme::inverted_button(ui, "   Sign in with Epic Games   ", true).clicked() {
                        do_login = true;
                    }
                    if self.login_status != "Not signed in" {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(&self.login_status)
                                .color(theme::TEXT_SECONDARY)
                                .size(12.0),
                        );
                    }
                }
            },
        );

        if do_login {
            self.start_login(ctx);
        }
        if do_reset {
            self.reset_filters();
        }
        if do_copy {
            if let Some(p) = &self.login_prompt {
                ctx.copy_text(p.user_code.clone());
                self.set_toast(format!("Copied activation code {}", p.user_code));
            }
        }
        if do_open {
            if let Some(p) = &self.login_prompt {
                let _ = open::that(&p.verification_uri_complete);
            }
        }
    }

    fn render_table(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let can_edit = self.session.is_some() && !self.is_busy() && self.summary.is_some();
        let avail_h = ui.available_height();

        let sort_col = self.sort_col;
        let sort_asc = self.sort_asc;
        let mut clicked_header: Option<SortColumn> = None;
        // (account id, visible-row position) of the row the user clicked this frame.
        let mut toggle_del_id: Option<(String, usize)> = None;
        let mut toggle_prot_id: Option<(String, usize)> = None;
        let shift = ctx.input(|i| i.modifiers.shift);
        let mut copied_id: Option<String> = None;
        let mut select_all_visible: Option<bool> = None;

        let show_empty = self.summary.is_none() || self.visible_indices.is_empty();

        egui::Frame::new()
            .fill(BG_OBSIDIAN)
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                if show_empty && self.summary.is_none() {
                    self.render_empty_state(ui, (avail_h - 10.0).max(160.0), ctx);
                    return;
                }

                // Header "select all visible" state
                let (vis_unprot, vis_selected) = {
                    let entries = self.current_entries();
                    let mut u = 0usize;
                    let mut s = 0usize;
                    for &i in &self.visible_indices {
                        let e = &entries[i];
                        if !self.is_protected(e) {
                            u += 1;
                            if self.selected_ids.contains(&e.account_id) {
                                s += 1;
                            }
                        }
                    }
                    (u, s)
                };
                let all_checked = vis_unprot > 0 && vis_selected == vis_unprot;
                let partial = vis_selected > 0 && !all_checked;

                let cat_key = match self.active_category {
                    FriendCategory::Friend => 0u8,
                    FriendCategory::Incoming => 1,
                    FriendCategory::Outgoing => 2,
                };
                let view_age = anim::since_change(
                    ctx,
                    egui::Id::new("table_view_key"),
                    (cat_key, self.quick_filter, self.summary.is_some()),
                );
                if view_age < 0.6 {
                    ctx.request_repaint();
                }
                let entries = self.current_entries();
                let visible = &self.visible_indices;
                let protected_ids = &self.protected_ids;
                let selected_ids = &self.selected_ids;
                let protect_favs = self.protect_favorites;
                let body_h = if show_empty { 0.0 } else { avail_h - 50.0 };

                let header_cell =
                    |ui: &mut egui::Ui, label: &str, col: SortColumn, right: bool| -> bool {
                        let gap = ui.spacing().item_spacing * 0.5;
                        let r = ui.max_rect().expand2(gap);
                        ui.painter()
                            .rect_filled(r, CornerRadius::ZERO, theme::BG_OBSIDIAN);
                        ui.painter().line_segment(
                            [r.left_bottom(), r.right_bottom()],
                            Stroke::new(1.0_f32, theme::BORDER_DEFAULT),
                        );
                        let active = sort_col == col;
                        let arrow = if active {
                            if sort_asc { "  ↑" } else { "  ↓" }
                        } else {
                            ""
                        };
                        let color = if active {
                            theme::TEXT_WHITE
                        } else {
                            theme::TEXT_MUTED
                        };
                        let layout = if right {
                            Layout::right_to_left(Align::Center)
                        } else {
                            Layout::left_to_right(Align::Center)
                        };
                        ui.with_layout(layout, |ui| {
                            if right {
                                ui.add_space(10.0);
                            }
                            let resp = ui.add(
                                egui::Label::new(
                                    theme::sb(format!("{label}{arrow}"), 10.5).color(color),
                                )
                                .selectable(false)
                                .sense(Sense::click()),
                            );
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            resp.clicked()
                        })
                        .inner
                    };

                // Shrink platforms / account-id columns on narrow windows so nothing overflows.
                let spare = ui.available_width() - (34.0 + 64.0 + 70.0 + 96.0 + 7.0 * 8.0 + 200.0);
                let id_w = (spare * 0.55).clamp(120.0, 250.0);
                let plat_w = (spare - id_w).clamp(120.0, 210.0);
                let mut table = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(false)
                    .sense(Sense::click())
                    .cell_layout(Layout::left_to_right(Align::Center))
                    .min_scrolled_height(0.0)
                    .max_scroll_height(body_h.max(0.0))
                    .column(Column::exact(34.0)) // select
                    .column(Column::exact(64.0)) // lock
                    .column(Column::remainder().at_least(180.0).clip(true)) // name
                    .column(Column::exact(plat_w).clip(true)) // platforms
                    .column(Column::exact(70.0)) // mutual
                    .column(Column::exact(96.0)) // added
                    .column(Column::exact(id_w).clip(true)); // account id
                if show_empty {
                    table = table.vscroll(false);
                }

                table
                    .header(34.0, |mut header| {
                        header.col(|ui| {
                            let gap = ui.spacing().item_spacing * 0.5;
                            let r = ui.max_rect().expand2(gap);
                            ui.painter()
                                .rect_filled(r, CornerRadius::ZERO, theme::BG_OBSIDIAN);
                            ui.painter().line_segment(
                                [r.left_bottom(), r.right_bottom()],
                                Stroke::new(1.0_f32, theme::BORDER_DEFAULT),
                            );
                            ui.add_space(8.0);
                            let mut chk = all_checked;
                            let resp =
                                theme::mono_checkbox(ui, &mut chk, can_edit && vis_unprot > 0);
                            if partial {
                                let bar = egui::Rect::from_center_size(
                                    resp.rect.center(),
                                    Vec2::new(8.0, 2.0),
                                );
                                ui.painter().rect_filled(
                                    bar,
                                    CornerRadius::same(1),
                                    theme::TEXT_WHITE,
                                );
                            }
                            if resp.changed() {
                                select_all_visible = Some(!all_checked);
                            }
                            resp.on_hover_text("Select / clear all visible unprotected accounts");
                        });
                        header.col(|ui| {
                            if header_cell(ui, "LOCK", SortColumn::Protected, false) {
                                clicked_header = Some(SortColumn::Protected);
                            }
                        });
                        header.col(|ui| {
                            if header_cell(ui, "EPIC NAME", SortColumn::Name, false) {
                                clicked_header = Some(SortColumn::Name);
                            }
                        });
                        header.col(|ui| {
                            if header_cell(ui, "PLATFORMS", SortColumn::Platforms, false) {
                                clicked_header = Some(SortColumn::Platforms);
                            }
                        });
                        header.col(|ui| {
                            if header_cell(ui, "MUTUAL", SortColumn::Mutual, true) {
                                clicked_header = Some(SortColumn::Mutual);
                            }
                        });
                        header.col(|ui| {
                            if header_cell(ui, "ADDED", SortColumn::Added, false) {
                                clicked_header = Some(SortColumn::Added);
                            }
                        });
                        header.col(|ui| {
                            if header_cell(ui, "ACCOUNT ID", SortColumn::AccountId, false) {
                                clicked_header = Some(SortColumn::AccountId);
                            }
                        });
                    })
                    .body(|body| {
                        body.rows(34.0, visible.len(), |mut row| {
                            let row_pos = row.index();
                            let idx = visible[row_pos];
                            let entry = &entries[idx];
                            let is_wl = protected_ids.contains(&entry.account_id);
                            let is_prot = is_wl || (protect_favs && entry.favorite);
                            let is_del = !is_prot && selected_ids.contains(&entry.account_id);

                            let row_bg = if is_del {
                                Some(BG_ROW_SELECTED)
                            } else if is_prot {
                                Some(BG_ROW_PROTECTED)
                            } else {
                                None
                            };
                            let delay = (row.index() as f32 * 0.016).min(0.28);
                            let row_a = anim::ease_out_cubic((view_age - delay) / 0.22);
                            let paint_bg = |ui: &mut egui::Ui| {
                                if row_a < 1.0 {
                                    ui.set_opacity(row_a.max(0.0));
                                }
                                if let Some(bg) = row_bg {
                                    // Cell UIs clip tightly; widen the clip horizontally so the
                                    // row fill is seamless across column gaps.
                                    let gap = ui.spacing().item_spacing * 0.5;
                                    let r = ui.max_rect().expand2(gap);
                                    let clip = ui.clip_rect();
                                    let mut painter = ui.painter().clone();
                                    painter.set_clip_rect(egui::Rect::from_min_max(
                                        egui::Pos2::new(r.left(), clip.top().max(r.top())),
                                        egui::Pos2::new(r.right(), clip.bottom().min(r.bottom())),
                                    ));
                                    painter.rect_filled(r, CornerRadius::ZERO, bg);
                                }
                            };

                            // Col 0: queue checkbox (+ white accent bar when queued)
                            row.col(|ui| {
                                paint_bg(ui);
                                if is_del {
                                    let r = ui.max_rect();
                                    let bar = egui::Rect::from_min_max(
                                        egui::Pos2::new(r.left() - 2.0, r.top() + 6.0),
                                        egui::Pos2::new(r.left(), r.bottom() - 6.0),
                                    );
                                    ui.painter().rect_filled(
                                        bar,
                                        CornerRadius::same(1),
                                        theme::TEXT_WHITE,
                                    );
                                }
                                ui.add_space(8.0);
                                if is_prot {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    ui.painter().line_segment(
                                        [
                                            r.left_center() + Vec2::new(4.0, 0.0),
                                            r.right_center() - Vec2::new(4.0, 0.0),
                                        ],
                                        Stroke::new(1.0_f32, theme::TEXT_DIM),
                                    );
                                } else {
                                    let mut chk = is_del;
                                    if theme::mono_checkbox(ui, &mut chk, can_edit).changed() {
                                        toggle_del_id = Some((entry.account_id.clone(), row_pos));
                                    }
                                }
                            });

                            // Col 1: lock toggle + FAV pill
                            row.col(|ui| {
                                paint_bg(ui);
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(24.0, 24.0),
                                    if can_edit {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    },
                                );
                                if resp.hovered() && can_edit {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(6),
                                        theme::BG_HOVER,
                                    );
                                }
                                let col = if is_wl {
                                    theme::TEXT_WHITE
                                } else if resp.hovered() && can_edit {
                                    theme::TEXT_SECONDARY
                                } else {
                                    theme::TEXT_DIM
                                };
                                let lock_t = anim::tween(
                                    ui.ctx(),
                                    egui::Id::new(("lock", &entry.account_id)),
                                    if is_wl { 1.0 } else { 0.0 },
                                    0.28,
                                    anim::ease_out_back,
                                );
                                theme::paint_lock(ui.painter(), rect.center(), lock_t, col);
                                let resp = resp.on_hover_text(if is_wl {
                                    "Protected (whitelist) — click to unprotect"
                                } else {
                                    "Click to protect this account"
                                });
                                if can_edit && resp.clicked() {
                                    toggle_prot_id = Some((entry.account_id.clone(), row_pos));
                                }
                                if !is_wl && is_prot {
                                    theme::tag_pill(ui, "FAV", false)
                                        .on_hover_text("Protected because it's a favorite");
                                }
                            });

                            // Col 2: name + alias + star
                            row.col(|ui| {
                                paint_bg(ui);
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let name_col = if is_del {
                                    theme::TEXT_WHITE
                                } else if is_prot {
                                    theme::TEXT_SECONDARY
                                } else {
                                    theme::TEXT_PRIMARY
                                };
                                let mut job = egui::text::LayoutJob::default();
                                job.append(
                                    entry.display_label(),
                                    0.0,
                                    egui::TextFormat::simple(
                                        egui::FontId::proportional(13.0),
                                        name_col,
                                    ),
                                );
                                if !entry.alias.is_empty() && entry.alias != entry.display_label() {
                                    job.append(
                                        &entry.alias,
                                        6.0,
                                        egui::TextFormat::simple(
                                            egui::FontId::proportional(12.0),
                                            theme::TEXT_MUTED,
                                        ),
                                    );
                                }
                                if entry.favorite {
                                    job.append(
                                        "★",
                                        6.0,
                                        egui::TextFormat::simple(
                                            egui::FontId::proportional(12.0),
                                            theme::TEXT_SECONDARY,
                                        ),
                                    );
                                }
                                job.wrap = egui::text::TextWrapping::truncate_at_width(
                                    ui.available_width(),
                                );
                                ui.add(egui::Label::new(job).selectable(false));
                            });

                            // Col 3: platforms
                            row.col(|ui| {
                                paint_bg(ui);
                                let ext = entry.external_summary();
                                let (txt, col) = if ext.is_empty() {
                                    ("—".to_string(), theme::TEXT_DIM)
                                } else {
                                    (ext, theme::TEXT_SECONDARY)
                                };
                                ui.add(
                                    egui::Label::new(RichText::new(txt).color(col).size(12.0))
                                        .selectable(false)
                                        .truncate(),
                                );
                            });

                            // Col 4: mutual (right aligned)
                            row.col(|ui| {
                                paint_bg(ui);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(10.0);
                                    let col = if entry.mutual == 0 {
                                        theme::TEXT_DIM
                                    } else {
                                        theme::TEXT_PRIMARY
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(entry.mutual.to_string())
                                                .color(col)
                                                .monospace()
                                                .size(12.0),
                                        )
                                        .selectable(false),
                                    );
                                });
                            });

                            // Col 5: added date
                            row.col(|ui| {
                                paint_bg(ui);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(entry.created_date())
                                            .color(theme::TEXT_MUTED)
                                            .monospace()
                                            .size(11.5),
                                    )
                                    .selectable(false),
                                );
                            });

                            // Col 6: account id (click to copy)
                            row.col(|ui| {
                                paint_bg(ui);
                                let id_resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.account_id)
                                            .color(theme::TEXT_DIM)
                                            .monospace()
                                            .size(11.0),
                                    )
                                    .selectable(false)
                                    .truncate()
                                    .sense(Sense::click()),
                                );
                                if id_resp.hovered() {
                                    ui.painter().text(
                                        id_resp.rect.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        &entry.account_id,
                                        egui::FontId::monospace(11.0),
                                        theme::TEXT_PRIMARY,
                                    );
                                }
                                if id_resp.on_hover_text("Click to copy Account ID").clicked() {
                                    copied_id = Some(entry.account_id.clone());
                                }
                            });

                            // Clicking anywhere else on the row toggles it in the queue.
                            if can_edit && !is_prot && row.response().clicked() {
                                toggle_del_id = Some((entry.account_id.clone(), row_pos));
                            }
                        });
                    });

                if show_empty {
                    self.render_empty_state(ui, (avail_h - 50.0).max(160.0), ctx);
                }
            });

        if let Some(col) = clicked_header {
            self.toggle_sort(col);
        }
        if let Some(select) = select_all_visible {
            let ids: Vec<String> = {
                let entries = self.current_entries();
                self.visible_indices
                    .iter()
                    .map(|&i| &entries[i])
                    .filter(|e| !self.is_protected(e))
                    .map(|e| e.account_id.clone())
                    .collect()
            };
            for id in ids {
                if select {
                    self.selected_ids.insert(id);
                } else {
                    self.selected_ids.remove(&id);
                }
            }
        }
        if let Some((id, pos)) = toggle_del_id {
            let select = !self.selected_ids.contains(&id);
            let ids = self.range_ids(pos, shift, false);
            for rid in ids {
                if select {
                    self.selected_ids.insert(rid);
                } else {
                    self.selected_ids.remove(&rid);
                }
            }
            if !shift {
                self.anchor_pos = Some(pos);
            }
        }
        if let Some((id, pos)) = toggle_prot_id {
            let protect = !self.protected_ids.contains(&id);
            let ids = self.range_ids(pos, shift, true);
            for rid in ids {
                if protect {
                    self.selected_ids.remove(&rid);
                    self.protected_ids.insert(rid);
                } else {
                    self.protected_ids.remove(&rid);
                }
            }
            if !shift {
                self.anchor_pos = Some(pos);
            }
            self.save_whitelist();
            // Protected rows are pinned to the top, so the order changes.
            self.view_dirty = true;
        }
        if let Some(aid) = copied_id {
            ctx.copy_text(aid.clone());
            self.set_toast(format!("Copied Account ID {aid}"));
        }
    }

    fn open_restore_dialog(&mut self) {
        let Some(sess) = self.session.as_ref() else {
            return;
        };
        if self.is_busy() || self.pending_confirm.is_some() || self.restore.is_some() {
            return;
        }
        let me = sess.account_id.clone();
        let backups: Vec<BackupInfo> = self
            .storage
            .list_backups()
            .into_iter()
            .filter(|b| b.owner_account_id == me || self.preview_mode)
            .collect();
        let mut dlg = RestoreDialog {
            closing: None,
            backups,
            chosen: 0,
            picked: HashSet::new(),
        };
        self.repick_restore(&mut dlg);
        self.restore = Some(dlg);
    }

    /// Accounts already back in friends / requests — nothing to restore for them.
    fn already_present(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        if let Some(sum) = self.summary.as_ref() {
            for e in sum.friends.iter().chain(&sum.incoming).chain(&sum.outgoing) {
                set.insert(e.account_id.clone());
            }
        }
        set
    }

    fn repick_restore(&self, dlg: &mut RestoreDialog) {
        let present = self.already_present();
        dlg.picked = dlg
            .backups
            .get(dlg.chosen)
            .map(|b| {
                b.removed
                    .iter()
                    .filter(|e| !present.contains(&e.account_id))
                    .map(|e| e.account_id.clone())
                    .collect()
            })
            .unwrap_or_default();
    }

    fn render_restore_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.restore.take() else {
            return;
        };
        let closing = dlg.closing.is_some();
        let t = anim::tween_from(
            ctx,
            egui::Id::new("restore_modal_t"),
            0.0,
            if closing { 0.0 } else { 1.0 },
            if closing { 0.16 } else { 0.28 },
            anim::ease_out_cubic,
        );
        if closing && t <= 0.01 {
            if dlg.closing == Some(true) {
                if let Some(b) = dlg.backups.get(dlg.chosen) {
                    let queue: Vec<FriendEntry> = b
                        .removed
                        .iter()
                        .filter(|e| dlg.picked.contains(&e.account_id))
                        .cloned()
                        .collect();
                    self.start_restore(queue, ctx);
                }
            }
            return;
        }

        let mut close: Option<bool> = None;
        let mut rechoose: Option<usize> = None;
        let present = self.already_present();
        let dry_run = self.dry_run || self.preview_mode;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("restore_modal_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let resp = ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha((200.0 * t) as u8),
                );
                if resp.clicked() && !closing {
                    close = Some(false);
                }
            });

        egui::Area::new(egui::Id::new("restore_modal_window"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, 18.0 * (1.0 - t)))
            .interactable(!closing)
            .show(ctx, |ui| {
                ui.set_opacity(t);
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_DEFAULT))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(ctx.style().visuals.window_shadow)
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_width(500.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.label(theme::sb("Restore from backup", 17.0).color(theme::TEXT_WHITE));
                            if dry_run {
                                theme::tag_pill(ui, "DRY RUN", true);
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Re-sends a friend request to accounts you removed. They appear \
                                 under Outgoing until the other player accepts.",
                            )
                            .color(theme::TEXT_SECONDARY)
                            .size(12.5),
                        );
                        ui.add_space(12.0);

                        if dlg.backups.is_empty() {
                            egui::Frame::new()
                                .fill(BG_OBSIDIAN)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(18))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(theme::sb("No removal backups yet", 13.5).color(theme::TEXT_PRIMARY));
                                    ui.label(
                                        RichText::new(
                                            "A backup is saved automatically before every real removal run \
                                             for this account. Dry runs are not listed.",
                                        )
                                        .color(theme::TEXT_MUTED)
                                        .size(12.0),
                                    );
                                });
                        } else {
                            ui.label(theme::sb("BACKUP", 10.0).color(theme::TEXT_DIM));
                            egui::ScrollArea::vertical()
                                .id_salt("restore_backups")
                                .max_height(112.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (i, b) in dlg.backups.iter().enumerate() {
                                        let active = i == dlg.chosen;
                                        let back = b.removed.iter().filter(|e| present.contains(&e.account_id)).count();
                                        let when = b.created_at.replace('T', "  ");
                                        let detail = if back > 0 {
                                            format!("{} removed · {back} already back", b.removed.len())
                                        } else {
                                            format!("{} removed", b.removed.len())
                                        };
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        let hov = ctx.animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                                        let sel = anim::tween(ctx, resp.id.with("s"), if active { 1.0 } else { 0.0 }, 0.2, anim::ease_out_cubic);
                                        let p = ui.painter();
                                        p.rect(
                                            rect.shrink2(Vec2::new(0.0, 2.0)),
                                            CornerRadius::same(8),
                                            anim::lerp_color(anim::lerp_color(BG_OBSIDIAN, theme::BG_HOVER, hov), theme::BG_ROW_SELECTED, sel),
                                            Stroke::new(1.0_f32, anim::lerp_color(theme::BORDER_SUBTLE, theme::TEXT_SECONDARY, sel)),
                                            egui::StrokeKind::Inside,
                                        );
                                        p.text(
                                            rect.left_center() + Vec2::new(12.0, 0.0),
                                            egui::Align2::LEFT_CENTER,
                                            when,
                                            egui::FontId::monospace(12.0),
                                            theme::TEXT_PRIMARY,
                                        );
                                        p.text(
                                            rect.right_center() - Vec2::new(12.0, 0.0),
                                            egui::Align2::RIGHT_CENTER,
                                            detail,
                                            egui::FontId::proportional(12.0),
                                            theme::TEXT_MUTED,
                                        );
                                        if resp.clicked() && !active {
                                            rechoose = Some(i);
                                        }
                                    }
                                });

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(theme::sb("ACCOUNTS", 10.0).color(theme::TEXT_DIM));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if theme::ghost_button(ui, "None").clicked() {
                                        dlg.picked.clear();
                                    }
                                    if theme::ghost_button(ui, "All").clicked() {
                                        if let Some(b) = dlg.backups.get(dlg.chosen) {
                                            dlg.picked = b
                                                .removed
                                                .iter()
                                                .filter(|e| !present.contains(&e.account_id))
                                                .map(|e| e.account_id.clone())
                                                .collect();
                                        }
                                    }
                                });
                            });
                            egui::Frame::new()
                                .fill(BG_OBSIDIAN)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    egui::ScrollArea::vertical()
                                        .id_salt("restore_accounts")
                                        .max_height(190.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.y = 6.0;
                                            if let Some(b) = dlg.backups.get(dlg.chosen) {
                                                for e in &b.removed {
                                                    let is_back = present.contains(&e.account_id);
                                                    let mut on = dlg.picked.contains(&e.account_id);
                                                    ui.horizontal(|ui| {
                                                        let label = if is_back {
                                                            format!("{}   · already back", e.formatted_name())
                                                        } else {
                                                            e.formatted_name()
                                                        };
                                                        if theme::mono_checkbox(ui, &mut on, !is_back).changed() {
                                                            if on {
                                                                dlg.picked.insert(e.account_id.clone());
                                                            } else {
                                                                dlg.picked.remove(&e.account_id);
                                                            }
                                                        }
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(label)
                                                                    .color(if is_back { theme::TEXT_DIM } else { theme::TEXT_PRIMARY })
                                                                    .size(12.5),
                                                            )
                                                            .truncate(),
                                                        );
                                                    });
                                                }
                                            }
                                        });
                                });
                        }

                        ui.add_space(16.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), theme::CONTROL_H),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let n = dlg.picked.len();
                                let label = if dry_run {
                                    format!("Simulate {n} requests")
                                } else {
                                    format!("Send {n} friend requests")
                                };
                                if theme::inverted_button(ui, label, n > 0).clicked() {
                                    close = Some(true);
                                }
                                if theme::outline_button(ui, "Cancel", true).clicked() {
                                    close = Some(false);
                                }
                            },
                        );
                    });
            });

        if !closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = Some(false);
        }
        if let Some(i) = rechoose {
            dlg.chosen = i;
            self.repick_restore(&mut dlg);
        }
        if !closing {
            if let Some(c) = close {
                dlg.closing = Some(c);
            }
        }
        self.restore = Some(dlg);
    }

    fn start_restore(&mut self, queue: Vec<FriendEntry>, ctx: &egui::Context) {
        let Some(mut sess) = self.session.clone() else {
            return;
        };
        if queue.is_empty() || self.is_busy() {
            return;
        }
        self.deleting = true;
        self.restoring = true;
        self.delete_paused_ui = false;
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        self.delete_stop = Some(stop.clone());
        self.delete_paused = Some(paused.clone());

        let total = queue.len();
        let dry_run = self.dry_run || self.preview_mode;
        self.progress_frac = 0.0;
        self.progress_text = format!("Restoring 0 / {total}");
        self.push_log(format!(
            "[RESTORE] Sending {total} friend requests{}.",
            if dry_run { " (Dry Run)" } else { "" }
        ));

        // Friend requests are rate-limited harder than removals: never go below 600 ms.
        let delay_ms = (self.delay_ms as u64).max(600);
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let mut sent = 0usize;
            let mut failed = 0usize;
            let started = Instant::now();
            for (i0, entry) in queue.iter().enumerate() {
                let idx = i0 + 1;
                while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(120));
                }
                if stop.load(Ordering::Relaxed) {
                    let _ = tx.send(WorkerEvent::RestoreFinished {
                        sent,
                        failed,
                        stopped_early: true,
                        dry_run,
                        session: sess,
                    });
                    ctx.request_repaint();
                    return;
                }
                let label = entry.display_label().to_string();
                let line = if dry_run {
                    sent += 1;
                    format!("[DRY RUN {idx}/{total}] Would send friend request: {label}")
                } else {
                    match client.send_friend_request(&mut sess, &entry.account_id, |w, a| {
                        let _ = tx.send(WorkerEvent::DeleteLog(format!(
                            "[429 RATE LIMIT] Waiting {w:.1}s (attempt {a})..."
                        )));
                        ctx.request_repaint();
                    }) {
                        Ok(()) => {
                            sent += 1;
                            format!("[OK {idx}/{total}] Friend request sent: {label}")
                        }
                        Err(e) if e.status_code == Some(409) => {
                            sent += 1;
                            format!("[OK {idx}/{total}] Already friends or pending: {label}")
                        }
                        Err(e) => {
                            failed += 1;
                            format!("[ERR {idx}/{total}] {label}: {e}")
                        }
                    }
                };
                let _ = tx.send(WorkerEvent::RestoreItemDone { log_line: line });

                let elapsed = started.elapsed().as_secs_f64().max(0.01);
                let eta_sec = ((total - idx) as f64 / (idx as f64 / elapsed).max(0.01)) as u64;
                let eta = if eta_sec >= 60 {
                    format!("~{}m {}s", eta_sec / 60, eta_sec % 60)
                } else {
                    format!("~{eta_sec}s")
                };
                let _ = tx.send(WorkerEvent::DeleteProgress {
                    done: idx,
                    total,
                    eta,
                });
                ctx.request_repaint();

                if idx < total {
                    let until =
                        Instant::now() + Duration::from_millis(if dry_run { 20 } else { delay_ms });
                    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(25));
                    }
                }
            }
            let _ = tx.send(WorkerEvent::RestoreFinished {
                sent,
                failed,
                stopped_early: false,
                dry_run,
                session: sess,
            });
            ctx.request_repaint();
        });
    }

    fn render_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.pending_confirm.take() else {
            return;
        };

        let mut keep_open = true;
        let mut proceed = false;
        let mut confirm = confirm;

        let closing = confirm.closing.is_some();
        let t = anim::tween_from(
            ctx,
            egui::Id::new("confirm_modal_t"),
            0.0,
            if closing { 0.0 } else { 1.0 },
            if closing { 0.16 } else { 0.28 },
            anim::ease_out_cubic,
        );
        if closing && t <= 0.01 {
            if confirm.closing == Some(true) {
                confirm.closing = None;
                self.start_confirmed_deletion(confirm, ctx);
            }
            return;
        }

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("confirm_modal_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let resp = ui.allocate_rect(screen, Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha((200.0 * t) as u8),
                );
                if resp.clicked() && !closing {
                    keep_open = false;
                }
            });

        egui::Area::new(egui::Id::new("confirm_modal_window"))
            .order(egui::Order::Tooltip)
            .anchor(
                egui::Align2::CENTER_CENTER,
                Vec2::new(0.0, 18.0 * (1.0 - t)),
            )
            .interactable(!closing)
            .show(ctx, |ui| {
                ui.set_opacity(t);
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_DEFAULT))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(ctx.style().visuals.window_shadow)
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_width(416.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            let heading = if confirm.dry_run {
                                "Simulate removal"
                            } else {
                                "Remove accounts"
                            };
                            ui.label(theme::sb(heading, 17.0).color(theme::TEXT_WHITE));
                            if confirm.dry_run {
                                theme::tag_pill(ui, "DRY RUN", true);
                            }
                        });
                        ui.add_space(2.0);

                        let what = match self.active_category {
                            FriendCategory::Friend => "friends",
                            FriendCategory::Incoming => "incoming requests",
                            FriendCategory::Outgoing => "outgoing requests",
                        };
                        let mut job = egui::text::LayoutJob::default();
                        let fmt = |c: Color32| {
                            egui::TextFormat::simple(egui::FontId::proportional(13.0), c)
                        };
                        let fmt_b = |c: Color32| {
                            egui::TextFormat::simple(
                                egui::FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                                c,
                            )
                        };
                        if confirm.dry_run {
                            job.append(
                                "Nothing will be sent to Epic. The queue of ",
                                0.0,
                                fmt(theme::TEXT_SECONDARY),
                            );
                        } else {
                            job.append(
                                "You are about to permanently remove ",
                                0.0,
                                fmt(theme::TEXT_SECONDARY),
                            );
                        }
                        job.append(
                            &format!("{} {what}", confirm.queue.len()),
                            0.0,
                            fmt_b(theme::TEXT_WHITE),
                        );
                        if confirm.dry_run {
                            job.append(" will only be simulated.", 0.0, fmt(theme::TEXT_SECONDARY));
                        } else {
                            job.append(". This cannot be undone.", 0.0, fmt(theme::TEXT_SECONDARY));
                        }
                        ui.label(job);
                        ui.add_space(12.0);

                        egui::Frame::new()
                            .fill(BG_OBSIDIAN)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .min_scrolled_height(150.0)
                                    .max_height(190.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 5.0;
                                        for e in confirm.queue.iter().take(50) {
                                            ui.horizontal(|ui| {
                                                let (r, _) = ui.allocate_exact_size(
                                                    Vec2::new(10.0, 14.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    r.center(),
                                                    2.0,
                                                    theme::TEXT_MUTED,
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(e.formatted_name())
                                                            .color(theme::TEXT_PRIMARY)
                                                            .size(12.5),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                        }
                                        if confirm.queue.len() > 50 {
                                            ui.label(
                                                RichText::new(format!(
                                                    "+ {} more",
                                                    confirm.queue.len() - 50
                                                ))
                                                .color(theme::TEXT_MUTED)
                                                .size(12.0),
                                            );
                                        }
                                    });
                            });

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            for (k, v) in [
                                ("Protected, skipped", confirm.protected_count.to_string()),
                                ("Backup", "backups/ (JSON)".to_string()),
                            ] {
                                ui.label(RichText::new(k).color(theme::TEXT_MUTED).size(11.5));
                                ui.add_space(-10.0);
                                ui.label(theme::sb(v, 11.5).color(theme::TEXT_SECONDARY));
                            }
                        });

                        ui.add_space(16.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), theme::CONTROL_H),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let ok_label = if confirm.dry_run {
                                    format!("Run simulation ({})", confirm.queue.len())
                                } else {
                                    format!("Back up & remove ({})", confirm.queue.len())
                                };
                                if theme::inverted_button(ui, ok_label, true).clicked() {
                                    proceed = true;
                                    keep_open = false;
                                }
                                if theme::outline_button(ui, "Cancel", true).clicked() {
                                    keep_open = false;
                                }
                            },
                        );
                    });
            });

        if !closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep_open = false;
        }

        if !closing && (proceed || !keep_open) {
            confirm.closing = Some(proceed);
        }
        self.pending_confirm = Some(confirm);
    }

    /// Tracks preference changes + window geometry; writes `settings.json` debounced.
    fn persist_settings(&mut self, ctx: &egui::Context, force: bool) {
        if self.preview_mode {
            return;
        }
        let (outer, inner, maximized) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false))
        });
        let mut next = self.settings.clone();
        next.delay_ms = self.delay_ms;
        next.dry_run = self.dry_run;
        next.protect_favorites = self.protect_favorites;
        next.show_log = self.show_log;
        next.maximized = maximized;
        if !maximized && self.closing_since.is_none() {
            if let (Some(o), Some(i)) = (outer, inner) {
                next.window_pos = Some([o.min.x, o.min.y]);
                next.window_size = Some([i.width(), i.height()]);
            }
        }
        let changed =
            serde_json::to_string(&next).ok() != serde_json::to_string(&self.settings).ok();
        if changed {
            self.settings = next;
            self.settings_dirty_at = Some(Instant::now());
        }
        let due = self
            .settings_dirty_at
            .is_some_and(|t| force || t.elapsed() >= Duration::from_millis(800));
        if due {
            self.settings_dirty_at = None;
            if let Err(e) = self.storage.save_settings(&self.settings) {
                self.push_log(format!("[WARN] Could not save settings.json: {e}"));
            }
        } else if self.settings_dirty_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(850));
        }
    }

    /// 0 → 1 as the intro reveals the main UI (1 immediately when motion is off).
    fn intro_progress(&self, ctx: &egui::Context) -> f32 {
        if !self.motion {
            return 1.0;
        }
        let t = (ctx.input(|i| i.time) - self.start_time.unwrap_or(0.0)) as f32;
        anim::ease_out_cubic(anim::phase(t, INTRO_FLY + 0.1, 0.5))
    }

    /// Startup story: a crowd of friends appears, a scanner sweeps through and clears most of
    /// them, the protected few gather into the app mark, the wordmark types in, and the mark
    /// flies into its title-bar slot as the app is revealed. The outro plays it in reverse.
    fn render_intro_outro(&mut self, ctx: &egui::Context, now: f64) {
        if !self.motion {
            if self.closing_since.is_some() {
                self.close_done = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let mut t = (now - self.start_time.unwrap_or(now)) as f32;

        // Click / key skips straight to the fly-in.
        if self.closing_since.is_none() && t < INTRO_FLY {
            let skip = ctx.input(|i| i.pointer.any_pressed() || !i.keys_down.is_empty());
            if skip && t > 0.15 {
                self.start_time = Some(now - INTRO_FLY as f64);
                t = INTRO_FLY;
            }
        }

        // Whole-window fade (layered alpha), dropped once fully opaque.
        if let Some(h) = self.hwnd {
            if let Some(c0) = self.closing_since {
                let c = (now - c0) as f32;
                let a = 1.0 - anim::ease_in_cubic(anim::phase(c, 0.42, 0.22));
                window_fx::set_alpha(h, (a * 255.0) as u8);
                self.layered = true;
            } else if self.layered {
                let a = anim::ease_out_cubic(anim::phase(t, 0.0, 0.25));
                if a >= 1.0 {
                    window_fx::set_alpha(h, 255);
                    window_fx::clear_layered(h);
                    self.layered = false;
                } else {
                    window_fx::set_alpha(h, (a * 255.0) as u8);
                }
            }
        }

        let screen = ctx.screen_rect();
        let center = screen.center() - Vec2::new(0.0, 22.0);
        // Where the title-bar mark lives (16px inset, 22px tile, vertically centered in the bar).
        let slot = egui::Pos2::new(
            screen.left() + 16.0 + 11.0,
            screen.top() + theme::TITLEBAR_H / 2.0,
        );
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Debug,
            egui::Id::new("intro_outro_overlay"),
        ));

        if let Some(c0) = self.closing_since {
            let c = (now - c0) as f32;
            if c >= OUTRO_TOTAL && !self.close_done {
                self.close_done = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
            let dim = anim::ease_out_cubic(anim::phase(c, 0.0, 0.28));
            painter.rect_filled(screen, CornerRadius::ZERO, BG_OBSIDIAN.gamma_multiply(dim));
            // Mark lifts out of the title bar to the center, then folds away.
            let fly = anim::ease_in_out_cubic(anim::phase(c, 0.0, 0.34));
            let fold = anim::ease_in_cubic(anim::phase(c, 0.36, 0.22));
            let pos = slot.lerp(center, fly);
            let size = anim::lerp(22.0, 72.0, fly) * (1.0 - fold);
            let bar = 1.0 - anim::ease_in_cubic(anim::phase(c, 0.3, 0.12));
            if size > 0.5 {
                paint_splash_mark(
                    &painter,
                    egui::Rect::from_center_size(pos, Vec2::splat(size)),
                    1.0,
                    bar,
                );
            }
            return;
        }

        if t >= INTRO_TOTAL {
            return;
        }
        ctx.request_repaint();

        let overlay = 1.0 - anim::ease_in_out_cubic(anim::phase(t, INTRO_FLY + 0.1, 0.45));
        painter.rect_filled(
            screen,
            CornerRadius::ZERO,
            BG_OBSIDIAN.gamma_multiply(overlay),
        );

        // ── Crowd of friends ─────────────────────────────────────
        const COLS: i32 = 15;
        const ROWS: i32 = 6;
        const GAP: f32 = 38.0;
        const KEEP: [(i32, i32); 5] = [(2, 1), (4, 4), (7, 2), (10, 4), (13, 1)];
        let grid_w = (COLS - 1) as f32 * GAP;
        let grid_h = (ROWS - 1) as f32 * GAP;
        let origin = center - Vec2::new(grid_w / 2.0, grid_h / 2.0);

        let sweep_p = anim::ease_in_out_cubic(anim::phase(t, 0.5, 0.6));
        let sweep_x = anim::lerp(origin.x - 70.0, origin.x + grid_w + 70.0, sweep_p);
        let gather = anim::ease_in_out_cubic(anim::phase(t, 1.02, 0.42));

        for row in 0..ROWS {
            for col in 0..COLS {
                let home = origin + Vec2::new(col as f32 * GAP, row as f32 * GAP);
                let keep = KEEP.contains(&(col, row));
                // Pop in from the center outward.
                let dist = (home - center).length() / (grid_w / 2.0);
                let appear = anim::ease_out_back(anim::phase(t, 0.06 + dist * 0.26, 0.3)) * 1.35;
                if appear <= 0.0 {
                    continue;
                }
                let passed = ((sweep_x - home.x) / 46.0).clamp(0.0, 1.0);
                let (pos, scale, color) = if keep {
                    let lit = anim::ease_out_cubic(passed);
                    let pos = home.lerp(center, gather);
                    let fade = 1.0 - anim::phase(gather, 0.75, 0.25);
                    let col_c = anim::lerp_color(theme::TEXT_MUTED, theme::TEXT_WHITE, lit);
                    (
                        pos,
                        appear * (1.0 + 0.25 * lit) * (1.0 - 0.4 * gather),
                        col_c.gamma_multiply(fade * overlay),
                    )
                } else {
                    let gone = anim::ease_in_cubic(passed);
                    let pos = home + Vec2::new(0.0, 6.0 * gone);
                    (
                        pos,
                        appear * (1.0 - gone),
                        theme::TEXT_MUTED.gamma_multiply((1.0 - gone) * overlay),
                    )
                };
                if scale <= 0.02 || color.a() == 0 {
                    continue;
                }
                paint_tiny_friend(&painter, pos, scale, color);
            }
        }

        // ── Scanner line with a soft trail ───────────────────────
        if sweep_p > 0.0 && sweep_p < 1.0 {
            let top = origin.y - 34.0;
            let bottom = origin.y + grid_h + 34.0;
            let edge = (sweep_p * (1.0 - sweep_p) * 4.0).min(1.0); // fade at both ends
            // Trail + line as meshes that fade out toward the top and bottom.
            let stops = [
                (top, 0.0f32),
                (top + 40.0, 1.0),
                (bottom - 40.0, 1.0),
                (bottom, 0.0),
            ];
            let quad = |x0: f32, x1: f32, a0: f32, a1: f32| {
                let mut mesh = egui::Mesh::default();
                for (y, k) in stops {
                    mesh.colored_vertex(
                        egui::Pos2::new(x0, y),
                        Color32::from_white_alpha((a0 * k * edge) as u8),
                    );
                    mesh.colored_vertex(
                        egui::Pos2::new(x1, y),
                        Color32::from_white_alpha((a1 * k * edge) as u8),
                    );
                }
                for i in 0..3u32 {
                    let b = i * 2;
                    mesh.add_triangle(b, b + 1, b + 3);
                    mesh.add_triangle(b, b + 3, b + 2);
                }
                egui::Shape::mesh(mesh)
            };
            painter.add(quad(sweep_x - 80.0, sweep_x, 0.0, 22.0));
            painter.add(quad(sweep_x - 0.75, sweep_x + 0.75, 235.0, 235.0));
        }

        // ── Mark: assembles, then flies into the title bar ──────
        let pop = anim::ease_out_back(anim::phase(t, 1.3, 0.4));
        if pop > 0.0 {
            let fly = anim::ease_in_out_cubic(anim::phase(t, INTRO_FLY, 0.55));
            let pos = center.lerp(slot, fly);
            let size = anim::lerp(78.0 * pop, 22.0, fly);
            let bar = anim::ease_out_cubic(anim::phase(t, 1.55, 0.25));
            paint_splash_mark(
                &painter,
                egui::Rect::from_center_size(pos, Vec2::splat(size)),
                anim::phase(t, 1.3, 0.12),
                bar,
            );
        }

        // ── Wordmark, letter by letter ───────────────────────────
        let word_out = 1.0 - anim::ease_out_cubic(anim::phase(t, INTRO_FLY, 0.2));
        if t > 1.45 && word_out > 0.0 {
            let text = "Fortnite Friend Cleaner";
            let font = egui::FontId::new(21.0, egui::FontFamily::Name("semibold".into()));
            let full = painter.layout_no_wrap(text.to_string(), font.clone(), theme::TEXT_WHITE);
            let x0 = center.x - full.size().x / 2.0;
            let y = center.y + 58.0;
            let mut prefix = String::new();
            for (i, ch) in text.chars().enumerate() {
                let dx = painter
                    .layout_no_wrap(prefix.clone(), font.clone(), theme::TEXT_WHITE)
                    .size()
                    .x;
                prefix.push(ch);
                let k = anim::ease_out_cubic(anim::phase(t, 1.45 + i as f32 * 0.02, 0.3));
                if k <= 0.0 || ch == ' ' {
                    continue;
                }
                painter.text(
                    egui::Pos2::new(x0 + dx, y + 8.0 * (1.0 - k)),
                    egui::Align2::LEFT_TOP,
                    ch,
                    font.clone(),
                    theme::TEXT_WHITE.gamma_multiply(k * word_out),
                );
            }
        }
    }

    fn render_toast(&self, ctx: &egui::Context) {
        let Some((msg, exp)) = &self.toast_msg else {
            return;
        };
        let remaining = exp.saturating_duration_since(Instant::now()).as_secs_f32();
        let age = TOAST_SECS - remaining;
        let enter = anim::ease_out_back((age / 0.32).clamp(0.0, 1.0));
        let leave = anim::ease_in_cubic(1.0 - (remaining / 0.3).clamp(0.0, 1.0));
        let alpha = ((age / 0.18).clamp(0.0, 1.0) * (1.0 - leave)).clamp(0.0, 1.0);
        let dy = -14.0 * (1.0 - enter) - 8.0 * leave;
        ctx.request_repaint_after(Duration::from_millis(30));
        egui::Area::new(egui::Id::new("toast_area"))
            .order(egui::Order::Tooltip)
            .anchor(
                egui::Align2::CENTER_TOP,
                Vec2::new(0.0, theme::TITLEBAR_H + 12.0 + dy),
            )
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                egui::Frame::new()
                    .fill(theme::INVERTED_BG)
                    .corner_radius(CornerRadius::same(18))
                    .shadow(ctx.style().visuals.popup_shadow)
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(theme::sb(msg, 12.5).color(theme::INVERTED_FG))
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
            });
    }
}

impl eframe::App for CleanerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        if self.start_time.is_none() {
            self.start_time = Some(now);
        }
        // Intercept every close (title-bar button, Alt+F4, taskbar) to play the outro first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_done && self.motion {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.closing_since.is_none() {
                self.closing_since = Some(now);
            }
        }
        self.drain_events(ctx);
        if self.view_dirty {
            self.rebuild_visible_indices();
        }
        if let Some((_, exp)) = &self.toast_msg {
            if Instant::now() >= *exp {
                self.toast_msg = None;
            }
        }
        if self.loading_friends || self.login_in_progress || self.deleting {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        let connected = self.session.is_some();
        let can_edit = connected && !self.is_busy() && self.summary.is_some();

        // ── Title bar ───────────────────────────────────────────────
        egui::TopBottomPanel::top("custom_titlebar")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(ctx, |ui| {
                let status_str = if let Some(sess) = &self.session {
                    sess.display_name.clone()
                } else if self.login_in_progress {
                    "Signing in…".to_string()
                } else {
                    "Not signed in".to_string()
                };
                let mut do_login = false;
                let mut do_cancel_login = false;
                let mut do_refresh = false;
                let mut do_logout = false;

                let logging_in = self.login_in_progress;
                let busy = self.is_busy();
                let update = self.update.clone();
                let show_mark = !self.motion
                    || (self.closing_since.is_none()
                        && (ctx.input(|i| i.time) - self.start_time.unwrap_or(0.0)) as f32
                            >= INTRO_FLY + 0.55);

                theme::custom_title_bar(ctx, ui, &status_str, connected, busy, show_mark, |ui| {
                    // Right-to-left order!
                    if connected {
                        if theme::outline_button(ui, "Sign out", !busy).clicked() {
                            do_logout = true;
                        }
                        if theme::outline_button(ui, "Refresh", !busy)
                            .on_hover_text("Reload friends and requests from Epic")
                            .clicked()
                        {
                            do_refresh = true;
                        }
                    } else if logging_in {
                        if theme::outline_button(ui, "Cancel sign-in", true).clicked() {
                            do_cancel_login = true;
                        }
                    } else if theme::inverted_button(ui, "Sign in with Epic", true).clicked() {
                        do_login = true;
                    }
                    if let Some(u) = &update {
                        if theme::outline_button(ui, format!("Update to v{}  ↗", u.version), true)
                            .on_hover_text("A new version is available on GitHub — click to open the release page")
                            .clicked()
                        {
                            let _ = open::that(&u.url);
                        }
                    }
                });

                if do_login {
                    self.start_login(ctx);
                }
                if do_cancel_login {
                    self.cancel_login();
                }
                if do_refresh {
                    self.start_load_friends(ctx);
                }
                if do_logout {
                    self.sign_out();
                }
            });

        // ── Bottom dock: stats, actions, progress, log ─────────────
        egui::TopBottomPanel::bottom("bottom_dock")
            .frame(
                egui::Frame::new()
                    .fill(BG_OBSIDIAN)
                    .inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 16 }),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                theme::surface_card().show(ui, |ui| {
                    let entries = self.current_entries();
                    let total_cnt = entries.len();
                    let shown_cnt = self.visible_indices.len();
                    let prot_cnt = entries.iter().filter(|e| self.is_protected(e)).count();
                    let queued_cnt = entries
                        .iter()
                        .filter(|e| self.selected_ids.contains(&e.account_id) && !self.is_protected(e))
                        .count();

                    // Row 1: stats + actions
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.add_space(2.0);
                        theme::stat_block(ui, "TOTAL", total_cnt, false);
                        theme::vertical_divider(ui, 30.0);
                        theme::stat_block(ui, "SHOWN", shown_cnt, false);
                        theme::vertical_divider(ui, 30.0);
                        theme::stat_block(ui, "PROTECTED", prot_cnt, false);
                        theme::vertical_divider(ui, 30.0);
                        theme::stat_block(ui, "QUEUED", queued_cnt, true);

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let del_label = if self.dry_run {
                                format!("Simulate {queued_cnt}")
                            } else if queued_cnt > 0 {
                                format!("Remove {queued_cnt} selected")
                            } else {
                                "Remove selected".to_string()
                            };
                            if theme::inverted_button(ui, del_label, can_edit && queued_cnt > 0).clicked() {
                                self.open_delete_confirmation();
                            }

                            if self.deleting {
                                if theme::outline_button(ui, "Stop", true).clicked() {
                                    if let Some(stop) = &self.delete_stop {
                                        stop.store(true, Ordering::Relaxed);
                                    }
                                    if let Some(p) = &self.delete_paused {
                                        p.store(false, Ordering::Relaxed);
                                    }
                                }
                                let p_lbl = if self.delete_paused_ui { "Resume" } else { "Pause" };
                                if theme::outline_button(ui, p_lbl, true).clicked() {
                                    self.delete_paused_ui = !self.delete_paused_ui;
                                    if let Some(p) = &self.delete_paused {
                                        p.store(self.delete_paused_ui, Ordering::Relaxed);
                                    }
                                    self.push_log(if self.delete_paused_ui {
                                        "[PAUSE] Paused."
                                    } else {
                                        "[RESUME] Resumed."
                                    });
                                }
                            }

                            ui.add_space(4.0);
                            theme::vertical_divider(ui, 22.0);
                            ui.add_space(4.0);

                            theme::labeled_checkbox(ui, &mut self.dry_run, "Dry run", !self.deleting)
                                .on_hover_text("Simulate the queue and write a backup without sending any DELETE request");

                            ui.add_space(6.0);
                            ui.add_enabled_ui(!self.deleting, |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.add_sized(
                                    Vec2::new(76.0, theme::CONTROL_H),
                                    egui::DragValue::new(&mut self.delay_ms)
                                        .range(150..=2000)
                                        .speed(10)
                                        .suffix(" ms"),
                                )
                                .on_hover_text("Delay between DELETE requests (avoids Epic 429 rate limits). Drag or double-click to edit.");
                                ui.label(RichText::new("Delay").color(theme::TEXT_MUTED).size(12.5));
                            });
                        });
                    });

                    ui.add_space(10.0);

                    // Row 2: full-width progress line
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 4.0),
                        Sense::hover(),
                    );
                    let shown_frac = anim::tween(
                        ctx,
                        egui::Id::new("progress_frac"),
                        self.progress_frac,
                        0.45,
                        anim::ease_out_cubic,
                    );
                    {
                        let p = ui.painter();
                        p.rect_filled(bar_rect, CornerRadius::same(2), BG_ELEVATED);
                        if self.loading_friends {
                            let t = (ui.input(|i| i.time) * 0.8) % 1.0;
                            let seg_w = bar_rect.width() * 0.25;
                            let x0 = bar_rect.left() + (bar_rect.width() + seg_w) * t as f32 - seg_w;
                            let seg = egui::Rect::from_min_max(
                                egui::Pos2::new(x0.max(bar_rect.left()), bar_rect.top()),
                                egui::Pos2::new((x0 + seg_w).min(bar_rect.right()), bar_rect.bottom()),
                            );
                            p.rect_filled(seg, CornerRadius::same(2), theme::TEXT_WHITE);
                        } else if self.progress_frac > 0.0 || shown_frac > 0.002 {
                            let frac = shown_frac.clamp(0.0, 1.0);
                            let fill_rect = egui::Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new(bar_rect.width() * frac, bar_rect.height()),
                            );
                            let col = if self.deleting { theme::TEXT_WHITE } else { theme::BORDER_STRONG };
                            p.rect_filled(fill_rect, CornerRadius::same(2), col);
                        }
                    }

                    ui.add_space(6.0);

                    // Row 3: status text + log controls
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 24.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.progress_text)
                                    .color(theme::TEXT_SECONDARY)
                                    .size(12.0),
                            )
                            .truncate(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let log_lbl = if self.show_log { "Hide log" } else { "Show log" };
                            if theme::ghost_button(ui, log_lbl).clicked() {
                                self.show_log = !self.show_log;
                            }
                            if self.show_log && theme::ghost_button(ui, "Copy log").clicked() {
                                ctx.copy_text(self.logs.join("\n"));
                                self.set_toast("Activity log copied");
                            }
                        });
                    },
                    );

                    let log_t = anim::tween(
                        ctx,
                        egui::Id::new("log_open"),
                        if self.show_log { 1.0 } else { 0.0 },
                        0.26,
                        anim::ease_in_out_cubic,
                    );
                    if log_t > 0.01 {
                        ui.add_space(6.0 * log_t);
                        ui.set_opacity(log_t);
                        egui::Frame::new()
                            .fill(BG_OBSIDIAN)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, (8.0 * log_t) as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .max_height(86.0 * log_t)
                                    .auto_shrink([false, true])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        if self.logs.is_empty() {
                                            ui.label(
                                                RichText::new("Activity will appear here.")
                                                    .color(theme::TEXT_DIM)
                                                    .monospace()
                                                    .size(11.0),
                                            );
                                        }
                                        for line in &self.logs {
                                            let col = if line.starts_with("[ERR") || line.starts_with("[ERROR") {
                                                theme::TEXT_WHITE
                                            } else if line.starts_with("[OK")
                                                || line.starts_with("[DONE")
                                                || line.starts_with("[READY")
                                            {
                                                theme::TEXT_PRIMARY
                                            } else {
                                                theme::TEXT_MUTED
                                            };
                                            ui.label(RichText::new(line).color(col).monospace().size(11.0));
                                        }
                                    });
                            });
                    }
                });
            });

        // ── Main: toolbar + table ───────────────────────────────────
        let intro_slide = self.intro_progress(ctx);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_OBSIDIAN)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: (14.0 + 18.0 * (1.0 - intro_slide)).round() as i8,
                        bottom: 12,
                    }),
            )
            .show(ctx, |ui| {
                theme::surface_card().show(ui, |ui| {
                    let (f_cnt, i_cnt, o_cnt) = match &self.summary {
                        Some(s) => (s.friends.len(), s.incoming.len(), s.outgoing.len()),
                        None => (0, 0, 0),
                    };

                    // Row 1: category tabs + search + protect favorites
                    ui.horizontal(|ui| {
                        egui::Frame::new()
                            .fill(BG_OBSIDIAN)
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_DEFAULT))
                            .corner_radius(CornerRadius::same(theme::RADIUS + 1))
                            .inner_margin(egui::Margin::same(3))
                            .show(ui, |ui| {
                                let cats = [
                                    (FriendCategory::Friend, "Friends", f_cnt),
                                    (FriendCategory::Incoming, "Incoming", i_cnt),
                                    (FriendCategory::Outgoing, "Outgoing", o_cnt),
                                ];
                                let items: Vec<theme::PillItem> = cats
                                    .iter()
                                    .map(|(_, l, c)| theme::PillItem {
                                        label: l,
                                        count: Some(*c),
                                        enabled: can_edit,
                                    })
                                    .collect();
                                let active = cats
                                    .iter()
                                    .position(|(c, _, _)| *c == self.active_category)
                                    .unwrap_or(0);
                                if let Some(i) = theme::pill_group(
                                    ui,
                                    egui::Id::new("category_tabs"),
                                    &items,
                                    active,
                                    theme::PillStyle::Tabs,
                                ) {
                                    let cat = cats[i].0;
                                    if self.active_category != cat {
                                        self.active_category = cat;
                                        self.selected_ids.clear();
                                        if cat != FriendCategory::Friend
                                            && self.quick_filter == QuickFilter::ZeroMutual
                                        {
                                            self.quick_filter = QuickFilter::All;
                                        }
                                        self.view_dirty = true;
                                    }
                                }
                            });

                        ui.add_space(6.0);
                        let search_w = (ui.available_width() - 190.0 - 60.0).max(160.0);
                        let search_resp = ui.add_enabled(
                            can_edit,
                            egui::TextEdit::singleline(&mut self.search_query)
                                .desired_width(search_w)
                                .min_size(Vec2::new(search_w, theme::CONTROL_H + 2.0))
                                .vertical_align(Align::Center)
                                .hint_text(
                                    RichText::new(
                                        "Search name, alias, platform or Account ID   (Ctrl+F)",
                                    )
                                    .color(theme::TEXT_DIM),
                                )
                                .margin(egui::Margin {
                                    left: 32,
                                    right: 28,
                                    top: 6,
                                    bottom: 6,
                                }),
                        );
                        // Response rect excludes the text margin; recover the outer frame rect.
                        let r = search_resp.rect;
                        let r = egui::Rect::from_min_max(
                            r.min - Vec2::new(32.0, 0.0),
                            r.max + Vec2::new(28.0, 0.0),
                        );
                        theme::paint_search_icon(
                            ui.painter(),
                            egui::Pos2::new(r.left() + 16.0, r.center().y),
                            if search_resp.has_focus() {
                                theme::TEXT_WHITE
                            } else {
                                theme::TEXT_MUTED
                            },
                        );
                        if !self.search_query.is_empty() {
                            let clear_rect = egui::Rect::from_center_size(
                                egui::Pos2::new(r.right() - 15.0, r.center().y),
                                Vec2::splat(20.0),
                            );
                            let clear = ui.interact(
                                clear_rect,
                                ui.id().with("search_clear"),
                                Sense::click(),
                            );
                            let c = clear_rect.center();
                            let col = if clear.hovered() {
                                theme::TEXT_WHITE
                            } else {
                                theme::TEXT_MUTED
                            };
                            if clear.hovered() {
                                ui.painter().circle_filled(c, 9.0, theme::BG_HOVER);
                            }
                            let st = Stroke::new(1.3_f32, col);
                            ui.painter().line_segment(
                                [c + Vec2::new(-3.5, -3.5), c + Vec2::new(3.5, 3.5)],
                                st,
                            );
                            ui.painter().line_segment(
                                [c + Vec2::new(3.5, -3.5), c + Vec2::new(-3.5, 3.5)],
                                st,
                            );
                            if clear.on_hover_text("Clear search").clicked() {
                                self.search_query.clear();
                                self.view_dirty = true;
                            }
                        }
                        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::F)) {
                            search_resp.request_focus();
                        }
                        // Ctrl+A queues every visible row (when not typing in search).
                        if can_edit
                            && !search_resp.has_focus()
                            && self.pending_confirm.is_none()
                            && self.restore.is_none()
                            && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A))
                        {
                            let ids: Vec<String> = {
                                let entries = self.current_entries();
                                self.visible_indices
                                    .iter()
                                    .map(|&i| &entries[i])
                                    .filter(|e| !self.is_protected(e))
                                    .map(|e| e.account_id.clone())
                                    .collect()
                            };
                            self.selected_ids.extend(ids);
                        }
                        if search_resp.changed() {
                            self.view_dirty = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::labeled_checkbox(
                                ui,
                                &mut self.protect_favorites,
                                "Protect favorites",
                                can_edit,
                            )
                            .on_hover_text("Favorites (★) are never queued for removal")
                            .changed()
                            {
                                if self.protect_favorites {
                                    let fav_ids: Vec<String> = self
                                        .current_entries()
                                        .iter()
                                        .filter(|e| e.favorite)
                                        .map(|e| e.account_id.clone())
                                        .collect();
                                    for fid in fav_ids {
                                        self.selected_ids.remove(&fid);
                                    }
                                }
                                self.view_dirty = true;
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // Row 2: quick filters + bulk actions
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_sized(
                            Vec2::new(38.0, 26.0),
                            egui::Label::new(theme::sb("FILTER", 10.0).color(theme::TEXT_DIM))
                                .selectable(false),
                        );
                        ui.add_space(2.0);
                        let filters = [
                            (QuickFilter::All, "All"),
                            (QuickFilter::ZeroMutual, "0 mutual"),
                            (QuickFilter::OlderThanYear, "> 1 year"),
                            (QuickFilter::UnprotectedOnly, "Unprotected"),
                            (QuickFilter::ProtectedOnly, "Protected"),
                        ];
                        let items: Vec<theme::PillItem> = filters
                            .iter()
                            .map(|(qf, label)| theme::PillItem {
                                label,
                                count: None,
                                enabled: can_edit
                                    && !(*qf == QuickFilter::ZeroMutual
                                        && self.active_category != FriendCategory::Friend),
                            })
                            .collect();
                        let active = filters
                            .iter()
                            .position(|(qf, _)| *qf == self.quick_filter)
                            .unwrap_or(0);
                        if let Some(i) = theme::pill_group(
                            ui,
                            egui::Id::new("quick_filters"),
                            &items,
                            active,
                            theme::PillStyle::Chips,
                        ) {
                            self.quick_filter = filters[i].0;
                            self.view_dirty = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if theme::outline_button(ui, "Backups", true)
                                .on_hover_text(format!(
                                    "Open the backups folder\n{}",
                                    self.storage.backups_dir.display()
                                ))
                                .clicked()
                            {
                                if let Err(e) = self.storage.open_backups_dir() {
                                    self.set_toast(format!("Failed to open folder: {e}"));
                                }
                            }
                            if theme::outline_button(ui, "Restore", can_edit)
                                .on_hover_text(
                                    "Undo a past removal: re-send friend requests from a backup",
                                )
                                .clicked()
                            {
                                self.open_restore_dialog();
                            }
                            if theme::outline_button(ui, "Export", can_edit)
                                .on_hover_text("Export the current list to backups/*.csv")
                                .clicked()
                            {
                                let entries = self.current_entries().to_vec();
                                match self.storage.export_csv(
                                    &entries,
                                    &self.protected_ids,
                                    self.protect_favorites,
                                ) {
                                    Ok(p) => {
                                        self.push_log(format!("[EXPORT] Saved {}", p.display()));
                                        self.set_toast("Exported CSV to backups/");
                                    }
                                    Err(e) => self.set_toast(format!("Export error: {e}")),
                                }
                            }
                            ui.add_space(2.0);
                            theme::vertical_divider(ui, 20.0);
                            ui.add_space(2.0);
                            let has_sel = !self.selected_ids.is_empty();
                            if theme::outline_button(ui, "Clear", can_edit && has_sel)
                                .on_hover_text("Clear the removal queue")
                                .clicked()
                            {
                                self.selected_ids.clear();
                            }
                            if theme::outline_button(ui, "Protect", can_edit && has_sel)
                                .on_hover_text(
                                    "Move every queued account to the protected whitelist",
                                )
                                .clicked()
                            {
                                self.protect_selected();
                            }
                            if theme::outline_button(
                                ui,
                                "Select all",
                                can_edit && !self.visible_indices.is_empty(),
                            )
                            .on_hover_text("Queue every visible, unprotected account  (Ctrl+A)")
                            .clicked()
                            {
                                let to_add: Vec<String> = {
                                    let entries = self.current_entries();
                                    self.visible_indices
                                        .iter()
                                        .map(|&i| &entries[i])
                                        .filter(|e| !self.is_protected(e))
                                        .map(|e| e.account_id.clone())
                                        .collect()
                                };
                                self.selected_ids.extend(to_add);
                            }
                        });
                    });
                });

                ui.add_space(12.0);
                self.render_table(ui, ctx);
            });

        self.render_confirm_modal(ctx);
        self.render_restore_dialog(ctx);
        self.render_toast(ctx);
        theme::handle_frameless_resize_and_border(ctx, self.native_frame);
        self.render_intro_outro(ctx, now);
        self.persist_settings(ctx, self.close_done);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // A refresh-token login rotates its token; keep the newest one for next launch.
        if let (Some(SavedLogin::Refresh { .. }), Some(sess)) =
            (self.storage.load_login(), self.session.as_ref())
        {
            if !sess.refresh_token.is_empty() {
                let _ = self.storage.save_login(&SavedLogin::Refresh {
                    display_name: sess.display_name.clone(),
                    account_id: sess.account_id.clone(),
                    refresh_token: sess.refresh_token.clone(),
                });
            }
        }
        if !self.preview_mode && self.settings_dirty_at.is_some() {
            let _ = self.storage.save_settings(&self.settings);
        }
    }
}

/// Saves the session's current refresh token when the stored sign-in is a refresh-token one and
/// the token has actually changed. A no-op for device-auth sign-ins (which don't rotate). Each
/// refresh invalidates the previous token, so this must run right after every refresh.
fn persist_refresh_token(storage: &CleanerStorage, sess: &AuthSession) {
    let Some(SavedLogin::Refresh {
        account_id,
        refresh_token,
        ..
    }) = storage.load_login()
    else {
        return;
    };
    if account_id == sess.account_id
        && !sess.refresh_token.is_empty()
        && refresh_token != sess.refresh_token
    {
        let _ = storage.save_login(&SavedLogin::Refresh {
            display_name: sess.display_name.clone(),
            account_id: sess.account_id.clone(),
            refresh_token: sess.refresh_token.clone(),
        });
    }
}

/// After a browser sign-in: save a DPAPI-encrypted credential so the next launch signs in silently.
/// Prefers a device auth (does not expire); falls back to the refresh token.
fn remember_login(
    client: &EpicFriendsClient,
    storage: &CleanerStorage,
    sess: &AuthSession,
    tx: &Sender<WorkerEvent>,
) {
    let saved = match client.create_device_auth(sess) {
        Ok(auth) => SavedLogin::DeviceAuth {
            display_name: sess.display_name.clone(),
            auth,
        },
        Err(e) => {
            let _ = tx.send(WorkerEvent::DeleteLog(format!(
                "[AUTH] Device auth unavailable ({e}); remembering the session token instead."
            )));
            SavedLogin::Refresh {
                display_name: sess.display_name.clone(),
                account_id: sess.account_id.clone(),
                refresh_token: sess.refresh_token.clone(),
            }
        }
    };
    match storage.save_login(&saved) {
        Ok(()) => {
            let _ = tx.send(WorkerEvent::DeleteLog(
                "[AUTH] Sign-in saved (encrypted for this Windows user). Sign out to forget it."
                    .into(),
            ));
        }
        Err(e) => {
            let _ = tx.send(WorkerEvent::DeleteLog(format!(
                "[WARN] Could not save sign-in: {e}"
            )));
        }
    }
}
