pub mod book;
pub mod citations;
pub mod commands;
pub mod config;
pub mod extract;
pub mod metadata;
pub mod notes;
pub mod reader;
pub mod search;
pub mod sync;
pub mod types;

use commands::AppState;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Builder;

use crate::{config::Config, metadata::MetadataStore};

pub fn run() {
    let startup_dir: PathBuf = config::resolve_startup_data_dir();
    let cfg: Config = config::load_config(&startup_dir).unwrap_or_else(
        |err: anyhow::Error| -> Config {
            eprintln!(
                "[mwaune] failed to load config at {}: {err}",
                config::library_config_path(&startup_dir).display()
            );
            Config {
                data_dir: startup_dir.clone(),
                ..Config::default()
            }
        },
    );
    let libraries: HashMap<String, MetadataStore> =
        config::load_all_stores(&cfg);

    let state: AppState = AppState {
        config: Mutex::new(cfg),
        libraries: Mutex::new(libraries),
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
            commands::detect_file_pages,
            commands::backfill_missing_pages,
            commands::update_book,
            commands::delete_book,
            commands::read_book_bytes,
            commands::read_book_cover,
            commands::get_book_chapters,
            commands::update_progress,
            commands::set_pdf_dark_mode,
            commands::get_notes,
            commands::add_note,
            commands::delete_note,
            commands::generate_citation,
            commands::save_book_cover,
            commands::compact_library_sync,
            config::get_all_sync_statuses,
            config::get_sync_status,
            config::push_library_sync,
            config::pull_library_sync,
            config::set_sync_password,
            config::clear_sync_password,
            config::sync_auto_pull_libraries,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri app");
}
