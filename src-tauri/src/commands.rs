use crate::book::{
    compute_book_id, with_progress, AcademicMetadata, Book, BookType,
    Contributor, FileType, PdfDarkMode, Progress,
};
use crate::citations::{format_citation, CitationFormat, GeneratedCitation};
use crate::config::{self, Config, LoadedLibrary};
use crate::extract::{
    detect_page_count, detect_page_count_from_path, extract_metadata,
    ExtractedMetadata,
};
use crate::metadata::MetadataStore;
use crate::notes::{self, HighlightColor, HighlightRect, Note, NoteFile};
use crate::reader::{extract_book_chapters, BookChapter};
use crate::sync::{self, CompactResult, ResolvedSyncTarget, SyncError};
use crate::types::{AddBookPayload, UpdateBookPayload};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{ipc::Response, State};

pub struct AppState {
    pub config: Mutex<Config>,
    pub libraries: Mutex<HashMap<String, MetadataStore>>,
}

#[derive(Debug, Serialize)]
pub struct LibraryStatus {
    pub config: Config,
    pub nix_managed_config: bool,
    pub libraries: Vec<LoadedLibrary>,
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d: Duration| -> i64 { d.as_secs() as i64 })
        .unwrap_or(0)
}

fn clone_config(state: &State<'_, AppState>) -> Result<Config, String> {
    Ok(state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone())
}

fn lock_libraries<'a>(
    state: &'a State<'_, AppState>,
) -> Result<MutexGuard<'a, HashMap<String, MetadataStore>>, String> {
    state.libraries.lock().map_err(
        |_: PoisonError<MutexGuard<'_, HashMap<String, MetadataStore>>>| -> String {
            "Libraries lock poisoned".to_string()
        },
    )
}

fn resolve_target_library(
    state: &State<'_, AppState>,
    library_id: Option<String>,
) -> Result<(String, PathBuf), String> {
    let cfg: Config = clone_config(state)?;
    let lib_id: String =
        config::normalize_library_id(library_id.as_deref()).to_string();
    let dir: PathBuf = config::resolve_library_path(&cfg, &lib_id)?;
    Ok((lib_id, dir))
}

#[tauri::command]
pub async fn get_library_status(
    state: State<'_, AppState>,
) -> Result<LibraryStatus, String> {
    let cfg: Config = clone_config(&state)?;
    let stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let libraries: Vec<LoadedLibrary> =
        config::build_loaded_libraries(&cfg, &stores);
    let nix_managed_config: bool = config::is_nix_managed(&cfg.data_dir);

    Ok(LibraryStatus {
        config: cfg,
        nix_managed_config,
        libraries,
    })
}

#[tauri::command]
pub async fn open_library(
    state: State<'_, AppState>,
    folder_path: PathBuf,
) -> Result<LibraryStatus, String> {
    let cfg: Config = config::load_config(&folder_path)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    let loaded_stores: HashMap<String, MetadataStore> =
        config::load_all_stores(&cfg);
    let nix_managed_config: bool = config::is_nix_managed(&folder_path);
    let libraries: Vec<LoadedLibrary> =
        config::build_loaded_libraries(&cfg, &loaded_stores);

    *state.config.lock().map_err(
        |_: PoisonError<MutexGuard<'_, Config>>| -> String {
            "Config lock poisoned".to_string()
        },
    )? = cfg.clone();
    *lock_libraries(&state)? = loaded_stores;

    Ok(LibraryStatus {
        config: cfg,
        nix_managed_config,
        libraries,
    })
}

#[tauri::command]
pub async fn save_config(
    state: State<'_, AppState>,
    mut new_config: Config,
) -> Result<LibraryStatus, String> {
    config::validate_config(&new_config)?;

    {
        let mut cfg_guard: MutexGuard<'_, Config> =
            state.config.lock().map_err(
                |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                    "Config lock poisoned".to_string()
                },
            )?;
        new_config.data_dir = cfg_guard.data_dir.clone();
        config::save_config(&new_config)
            .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
        *cfg_guard = new_config.clone();
    }

    let reloaded_stores: HashMap<String, MetadataStore> =
        config::load_all_stores(&new_config);
    let libraries: Vec<LoadedLibrary> =
        config::build_loaded_libraries(&new_config, &reloaded_stores);
    *lock_libraries(&state)? = reloaded_stores;

    let nix_managed_config: bool = config::is_nix_managed(&new_config.data_dir);

    Ok(LibraryStatus {
        config: new_config,
        nix_managed_config,
        libraries,
    })
}

#[tauri::command]
pub async fn preview_metadata(
    state: State<'_, AppState>,
    file_path: PathBuf,
) -> Result<Option<ExtractedMetadata>, String> {
    let auto_extract: bool = clone_config(&state)?.auto_extract_metadata;
    if !auto_extract {
        return Ok(None);
    }

    extract_metadata(&file_path)
        .map(Some)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

fn resolve_file_type(file_path: &Path) -> Result<FileType, String> {
    let ext: &str = file_path
        .extension()
        .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
        .ok_or_else(|| -> String { "Missing file extension".to_string() })?;

    FileType::from_ext(ext)
        .ok_or_else(|| -> String { format!("Unsupported file type: .{ext}") })
}

fn build_new_book(
    payload: AddBookPayload,
    id: String,
    book_file: String,
    file_type: FileType,
    cover_file: Option<String>,
    pages: Option<u32>,
) -> Result<Book, String> {
    let title: String = payload.title.trim().to_string();
    if title.is_empty() {
        return Err("Title cannot be empty".to_string());
    }

    let language_trimmed: &str = payload.language.trim();
    let language: String = if language_trimmed.is_empty() {
        "en".to_string()
    } else {
        language_trimmed.to_string()
    };

    Ok(Book {
        id,
        title,
        authors: payload.authors,
        contributors: payload.contributors,
        genres: payload.genres,
        language,
        year: payload.year,
        pages,
        cover_file,
        book_file,
        file_type,
        book_type: payload.book_type,
        read: false,
        progress: Progress::default(),
        pdf_dark_mode: PdfDarkMode::Default,
        academic_meta: payload.academic_meta,
    })
}

#[tauri::command]
pub async fn add_book(
    state: State<'_, AppState>,
    payload: AddBookPayload,
    library_id: Option<String>,
) -> Result<Book, String> {
    if payload.title.trim().is_empty() {
        return Err("Title cannot be empty".to_string());
    }

    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let file_type: FileType = resolve_file_type(&payload.file_path)?;
    let id: String = compute_book_id(&payload.title, &payload.authors);
    let book_file: String = format!("{id}.{}", file_type.ext());

    let books_dir: PathBuf = data_dir.join("books");
    std::fs::create_dir_all(&books_dir)
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    let dest_book_path: PathBuf = books_dir.join(&book_file);
    let _: u64 = std::fs::copy(&payload.file_path, &dest_book_path)
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    let resolved_pages: Option<u32> = match payload.pages {
        | Some(p) if p > 0 => Some(p),
        | _ => {
            let path_for_count: PathBuf = dest_book_path.clone();
            tokio::task::spawn_blocking(move || -> Option<u32> {
                detect_page_count(&path_for_count, file_type).ok()
            })
            .await
            .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
        },
    };

    let cover_file: Option<String> = match &payload.cover_source_path {
        | Some(src_cover) => {
            let covers_dir: PathBuf = data_dir.join("covers");
            std::fs::create_dir_all(&covers_dir)
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;

            let cover_ext: &str = src_cover
                .extension()
                .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
                .unwrap_or("jpg");

            let name: String = format!("{id}.{cover_ext}");
            let dest_cover_path: PathBuf = covers_dir.join(&name);

            let _: u64 = std::fs::copy(src_cover, &dest_cover_path)
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;

            Some(name)
        },
        | None => None,
    };

    let book: Book = build_new_book(
        payload,
        id,
        book_file,
        file_type,
        cover_file,
        resolved_pages,
    )?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores.entry(lib_id).or_default();

    store.upsert_book(book.clone());
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(book)
}

fn apply_book_update(
    book: &Book,
    payload: &UpdateBookPayload,
    next_cover: Option<Option<String>>,
) -> Result<Book, String> {
    let title: String = match &payload.title {
        | Some(raw) => {
            let trimmed: &str = raw.trim();
            if trimmed.is_empty() {
                return Err("Title cannot be empty".to_string());
            }
            trimmed.to_string()
        },
        | None => book.title.clone(),
    };

    let authors: Vec<String> = payload
        .authors
        .clone()
        .unwrap_or_else(|| -> Vec<String> { book.authors.clone() });

    let contributors: Vec<Contributor> = payload
        .contributors
        .clone()
        .unwrap_or_else(|| -> Vec<Contributor> { book.contributors.clone() });

    let genres: Vec<String> = payload
        .genres
        .clone()
        .unwrap_or_else(|| -> Vec<String> { book.genres.clone() });

    let language: String = match &payload.language {
        | Some(raw) => {
            let trimmed: &str = raw.trim();
            if trimmed.is_empty() {
                "en".to_string()
            } else {
                trimmed.to_string()
            }
        },
        | None => book.language.clone(),
    };

    let year: Option<i32> = payload.year.unwrap_or(book.year);
    let pages: Option<u32> = payload.pages.unwrap_or(book.pages);
    let book_type: BookType = payload
        .book_type
        .clone()
        .unwrap_or_else(|| -> BookType { book.book_type.clone() });
    let academic_meta: Option<AcademicMetadata> =
        payload.academic_meta.clone().unwrap_or_else(
            || -> Option<AcademicMetadata> { book.academic_meta.clone() },
        );
    let cover_file: Option<String> = next_cover
        .unwrap_or_else(|| -> Option<String> { book.cover_file.clone() });
    let read: bool = payload.read.unwrap_or(book.read);
    let progress: Progress = payload
        .progress
        .clone()
        .unwrap_or_else(|| -> Progress { book.progress.clone() });

    Ok(Book {
        id: book.id.clone(),
        title,
        authors,
        contributors,
        genres,
        language,
        year,
        pages,
        cover_file,
        book_file: book.book_file.clone(),
        file_type: book.file_type,
        book_type,
        read,
        progress,
        pdf_dark_mode: book.pdf_dark_mode,
        academic_meta,
    })
}

#[tauri::command]
pub async fn update_book(
    state: State<'_, AppState>,
    id: String,
    payload: UpdateBookPayload,
    library_id: Option<String>,
) -> Result<Book, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores
        .get_mut(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;

    let existing: Book = store
        .find_book(&id)
        .cloned()
        .ok_or_else(|| -> String { format!("Book not found: {id}") })?;

    let _: Book = apply_book_update(&existing, &payload, None)?;

    let next_cover: Option<Option<String>> = match &payload.cover_source_path {
        | Some(cover_patch) => {
            if let Some(ref old_cover) = existing.cover_file {
                let _: Result<(), std::io::Error> = std::fs::remove_file(
                    data_dir.join("covers").join(old_cover),
                );
            }

            match cover_patch {
                | Some(src_cover) => {
                    let covers_dir: PathBuf = data_dir.join("covers");
                    std::fs::create_dir_all(&covers_dir).map_err(
                        |e: std::io::Error| -> String { e.to_string() },
                    )?;
                    let cover_ext: &str = src_cover
                        .extension()
                        .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
                        .unwrap_or("jpg");
                    let name: String = format!("{}.{cover_ext}", existing.id);
                    let _: u64 =
                        std::fs::copy(src_cover, covers_dir.join(&name))
                            .map_err(|e: std::io::Error| -> String {
                                e.to_string()
                            })?;
                    Some(Some(name))
                },
                | None => Some(None),
            }
        },
        | None => None,
    };

    let updated: Book = apply_book_update(&existing, &payload, next_cover)?;
    let book_slot: &mut Book = store
        .find_book_mut(&id)
        .ok_or_else(|| -> String { format!("Book not found: {id}") })?;

    *book_slot = updated.clone();

    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(updated)
}

#[tauri::command]
pub async fn delete_book(
    state: State<'_, AppState>,
    id: String,
    library_id: Option<String>,
) -> Result<(), String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores
        .get_mut(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;

    let book: Book = store
        .remove_book(&id)
        .ok_or_else(|| -> String { format!("Book not found: {id}") })?;

    let _: Result<(), std::io::Error> =
        std::fs::remove_file(data_dir.join("books").join(&book.book_file));

    if let Some(cover) = book.cover_file {
        let _: Result<(), std::io::Error> =
            std::fs::remove_file(data_dir.join("covers").join(cover));
    }

    let _: Result<(), std::io::Error> =
        std::fs::remove_file(notes::notes_file_path(&data_dir, &id));

    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn read_book_bytes(
    state: State<'_, AppState>,
    id: String,
    library_id: Option<String>,
) -> Result<Response, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let book_file: String = lock_libraries(&state)?
        .get(&lib_id)
        .and_then(|s: &MetadataStore| -> Option<&Book> { s.find_book(&id) })
        .map(|b: &Book| -> String { b.book_file.clone() })
        .ok_or_else(|| -> String { format!("Book not found: {id}") })?;

    let bytes: Vec<u8> = std::fs::read(data_dir.join("books").join(book_file))
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn update_progress(
    state: State<'_, AppState>,
    book_id: String,
    page: u32,
    total_units: Option<u32>,
    library_id: Option<String>,
) -> Result<Progress, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores
        .get_mut(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;

    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    let updated: Book = with_progress(book, page, total_units, unix_now());
    let progress: Progress = updated.progress.clone();

    *book = updated;
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
    Ok(progress)
}

#[tauri::command]
pub async fn generate_citation(
    state: State<'_, AppState>,
    book_id: String,
    format: CitationFormat,
    library_id: Option<String>,
) -> Result<GeneratedCitation, String> {
    let (lib_id, _): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;
    let stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &MetadataStore = stores
        .get(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;

    let book: &Book = store
        .find_book(&book_id)
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    Ok(format_citation(book, format))
}

#[tauri::command]
pub async fn set_pdf_dark_mode(
    state: State<'_, AppState>,
    book_id: String,
    mode: PdfDarkMode,
    library_id: Option<String>,
) -> Result<(), String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores
        .get_mut(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;

    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    book.pdf_dark_mode = mode;
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn get_notes(
    state: State<'_, AppState>,
    book_id: String,
    library_id: Option<String>,
) -> Result<Vec<Note>, String> {
    let (_, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    notes::load_notes(&data_dir, &book_id)
        .map(|nf: NoteFile| -> Vec<Note> { nf.notes })
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn add_note(
    state: State<'_, AppState>,
    book_id: String,
    page: u32,
    quote: Option<String>,
    text: String,
    color: HighlightColor,
    rects: Vec<HighlightRect>,
    library_id: Option<String>,
) -> Result<Note, String> {
    let (_, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut note_file: NoteFile = notes::load_notes(&data_dir, &book_id)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
    let note: Note = notes::make_note(
        uuid::Uuid::new_v4().to_string(),
        page,
        quote,
        text,
        color,
        rects,
        unix_now(),
    );

    note_file.notes.push(note.clone());
    notes::save_notes(&data_dir, &note_file)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(note)
}

#[tauri::command]
pub async fn delete_note(
    state: State<'_, AppState>,
    book_id: String,
    note_id: String,
    library_id: Option<String>,
) -> Result<(), String> {
    let (_, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let mut note_file: NoteFile = notes::load_notes(&data_dir, &book_id)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    note_file
        .notes
        .retain(|n: &Note| -> bool { n.id != note_id });
    notes::save_notes(&data_dir, &note_file)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn save_book_cover(
    state: State<'_, AppState>,
    book_id: String,
    bytes: Vec<u8>,
    library_id: Option<String>,
) -> Result<String, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let covers_dir: PathBuf = data_dir.join("covers");
    std::fs::create_dir_all(&covers_dir)
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    let cover_name: String = format!("{book_id}.jpg");
    std::fs::write(covers_dir.join(&cover_name), bytes)
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;
    let store: &mut MetadataStore = stores
        .get_mut(&lib_id)
        .ok_or_else(|| -> String { format!("Library not loaded: {lib_id}") })?;
    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    book.cover_file = Some(cover_name.clone());
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(cover_name)
}

#[tauri::command]
pub async fn read_book_cover(
    state: State<'_, AppState>,
    book_id: String,
    library_id: Option<String>,
) -> Result<Response, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let cover_file: String = lock_libraries(&state)?
        .get(&lib_id)
        .and_then(|s: &MetadataStore| -> Option<&Book> {
            s.find_book(&book_id)
        })
        .and_then(|b: &Book| -> Option<String> { b.cover_file.clone() })
        .ok_or_else(|| -> String {
            format!("Cover not found for book: {book_id}")
        })?;

    let bytes: Vec<u8> =
        std::fs::read(data_dir.join("covers").join(cover_file))
            .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn get_book_chapters(
    state: State<'_, AppState>,
    book_id: String,
    library_id: Option<String>,
) -> Result<Vec<BookChapter>, String> {
    let (lib_id, data_dir): (String, PathBuf) =
        resolve_target_library(&state, library_id)?;

    let (book_file, file_type): (String, FileType) = lock_libraries(&state)?
        .get(&lib_id)
        .and_then(|s: &MetadataStore| -> Option<&Book> {
            s.find_book(&book_id)
        })
        .map(|b: &Book| -> (String, FileType) {
            (b.book_file.clone(), b.file_type)
        })
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    let full_path: PathBuf = data_dir.join("books").join(book_file);

    tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<BookChapter>> {
        extract_book_chapters(&full_path, file_type)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn detect_file_pages(file_path: PathBuf) -> Result<u32, String> {
    tokio::task::spawn_blocking(move || -> anyhow::Result<u32> {
        detect_page_count_from_path(&file_path)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn backfill_missing_pages(
    state: State<'_, AppState>,
) -> Result<Vec<LoadedLibrary>, String> {
    let cfg: Config = clone_config(&state)?;

    let targets: Vec<(String, String, PathBuf, FileType)> = {
        let stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
            lock_libraries(&state)?;
        let mut out: Vec<(String, String, PathBuf, FileType)> = Vec::new();

        for (lib_id, store) in stores.iter() {
            let Ok(lib_dir) = config::resolve_library_path(&cfg, lib_id) else {
                continue;
            };
            for book in &store.books {
                if book.pages.is_none() {
                    out.push((
                        lib_id.clone(),
                        book.id.clone(),
                        lib_dir.join("books").join(&book.book_file),
                        book.file_type,
                    ));
                }
            }
        }
        out
    };

    if targets.is_empty() {
        let stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
            lock_libraries(&state)?;
        return Ok(config::build_loaded_libraries(&cfg, &stores));
    }

    let detected: Vec<(String, String, u32)> =
        tokio::task::spawn_blocking(move || -> Vec<(String, String, u32)> {
            targets
                .into_iter()
                .filter_map(
                    |(lib_id, book_id, path, ft): (
                        String,
                        String,
                        PathBuf,
                        FileType,
                    )|
                     -> Option<(String, String, u32)> {
                        detect_page_count(&path, ft).ok().map(
                            |p: u32| -> (String, String, u32) {
                                (lib_id, book_id, p)
                            },
                        )
                    },
                )
                .collect()
        })
        .await
        .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?;

    let mut stores: MutexGuard<'_, HashMap<String, MetadataStore>> =
        lock_libraries(&state)?;

    if !detected.is_empty() {
        let mut modified_libs: HashSet<String> = HashSet::new();
        for (lib_id, book_id, count) in detected {
            if let Some(store) = stores.get_mut(&lib_id) {
                if let Some(book) = store.find_book_mut(&book_id) {
                    book.pages = Some(count);
                    let _: bool = modified_libs.insert(lib_id);
                }
            }
        }

        for lib_id in modified_libs {
            if let (Some(store), Ok(lib_dir)) = (
                stores.get(&lib_id),
                config::resolve_library_path(&cfg, &lib_id),
            ) {
                store
                    .save(&lib_dir)
                    .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
            }
        }
    }

    Ok(config::build_loaded_libraries(&cfg, &stores))
}

#[tauri::command]
pub async fn compact_library_sync(
    state: State<'_, AppState>,
    library_id: Option<String>,
) -> Result<CompactResult, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .clone();

    let target: ResolvedSyncTarget =
        sync::resolve_sync_target(&cfg, library_id.as_deref())
            .map_err(|e: SyncError| -> String { e.to_string() })?;

    tokio::task::spawn_blocking(move || -> Result<CompactResult, SyncError> {
        sync::compact_library_history(&target)
    })
    .await
    .map_err(|e: tokio::task::JoinError| -> String { e.to_string() })?
    .map_err(|e: SyncError| -> String { e.to_string() })
}
