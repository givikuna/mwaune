pub mod book;
pub mod citations;
pub mod commands;
pub mod config;
pub mod extract;
pub mod metadata;
pub mod notes;
pub mod search;
pub mod types;

use commands::AppState;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Builder;

use crate::{config::Config, metadata::MetadataStore};

pub fn run() {
    let default_dir: PathBuf = Config::default().data_dir;
    let cfg: Config = config::load_config(&default_dir).unwrap_or_default();
    let metadata: MetadataStore =
        MetadataStore::load(&cfg.data_dir).unwrap_or_default();

    let state: AppState = AppState {
        config: Mutex::new(cfg),
        metadata: Mutex::new(metadata),
    };

    Builder::default()
        .manage(state)
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_library_status,
            commands::open_library,
            commands::save_config,
            commands::preview_metadata,
            commands::add_book,
            commands::update_book,
            commands::delete_book,
            commands::read_book_bytes,
            commands::update_progress,
            commands::set_pdf_dark_mode,
            commands::get_notes,
            commands::add_note,
            commands::delete_note,
            commands::generate_citation,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri app");
}
