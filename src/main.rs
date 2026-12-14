#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod epic_api;
#[cfg(debug_assertions)]
mod preview;
mod secure_store;
mod single_instance;
mod storage;
mod theme;
mod ui;
mod updates;
mod window_fx;

use eframe::egui;

const ICON_PNG: &[u8] = include_bytes!("../assets/icon_64.png");
pub const WINDOW_TITLE: &str = "Fortnite Friend Cleaner";
const DEFAULT_SIZE: [f32; 2] = [1180.0, 760.0];
const MIN_SIZE: [f32; 2] = [960.0, 600.0];

fn main() -> eframe::Result<()> {
    // Debug preview runs (screenshots) may overlap; real runs are single-instance.
    let preview = cfg!(debug_assertions) && std::env::var_os("FFC_PREVIEW").is_some();
    let _instance = if preview {
        None
    } else {
        match single_instance::acquire(WINDOW_TITLE) {
            Some(guard) => Some(guard),
            None => return Ok(()), // focused the already-running copy
        }
    };

    let storage = storage::CleanerStorage::new(storage::resolve_app_dir());
    // Preview runs never read or write the user's real settings.
    let settings = if preview {
        storage::Settings::default()
    } else {
        storage.load_settings()
    };

    let size = settings
        .window_size
        .filter(|s| {
            s[0] >= MIN_SIZE[0] && s[1] >= MIN_SIZE[1] && s[0] < 10_000.0 && s[1] < 10_000.0
        })
        .unwrap_or(DEFAULT_SIZE);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size(size)
        .with_min_inner_size(MIN_SIZE)
        .with_decorations(false)
        .with_resizable(true)
        .with_maximized(settings.maximized);

    let restored_pos = settings
        .window_pos
        .filter(|p| window_fx::is_on_screen(*p, size));
    if let Some(pos) = restored_pos {
        viewport = viewport.with_position(pos);
    }

    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: restored_pos.is_none(),
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(ui::CleanerApp::new(cc, storage, settings)))),
    )
}
