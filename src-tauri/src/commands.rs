use crate::book::{
    compute_book_id, with_progress, Book, FileType, PdfDarkMode, Progress,
};
use crate::citations::{format_citation, CitationFormat};
use crate::config::{self, Config};
use crate::extract::{extract_metadata, ExtractedMetadata};
use crate::metadata::MetadataStore;
use crate::notes::{self, HighlightColor, HighlightRect, Note, NoteFile};
use crate::reader::{extract_book_chapters, BookChapter};
use crate::types::{AddBookPayload, UpdateBookPayload};
use serde::Serialize;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{ipc::Response, State};

pub struct AppState {
    pub config: Mutex<Config>,
    pub metadata: Mutex<MetadataStore>,
}

#[derive(Debug, Serialize)]
pub struct LibraryStatus {
    pub config: Config,
    pub nix_managed_config: bool,
    pub books: Vec<Book>,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d: Duration| -> i64 { d.as_secs() as i64 })
        .unwrap_or(0)
}

#[tauri::command]
pub async fn get_library_status(
    state: State<'_, AppState>,
) -> Result<LibraryStatus, String> {
    let cfg: Config = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".into()
            },
        )?
        .clone();

    let books: Vec<Book> = state
        .metadata
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?
        .books
        .clone();

    let nix_managed_config: bool = config::is_nix_managed(&cfg.data_dir);

    Ok(LibraryStatus {
        config: cfg,
        nix_managed_config,
        books,
    })
}

#[tauri::command]
pub async fn open_library(
    state: State<'_, AppState>,
    folder_path: PathBuf,
) -> Result<LibraryStatus, String> {
    let cfg: Config = config::load_config(&folder_path)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    let store: MetadataStore = MetadataStore::load(&folder_path)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    let nix_managed_config: bool = config::is_nix_managed(&folder_path);

    let books: Vec<Book> = store.books.clone();

    *state.config.lock().map_err(
        |_: PoisonError<MutexGuard<'_, Config>>| -> String {
            "Config lock poisoned".to_string()
        },
    )? = cfg.clone();
    *state.metadata.lock().map_err(
        |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
            "Metadata lock poisoned".to_string()
        },
    )? = store;

    Ok(LibraryStatus {
        config: cfg,
        nix_managed_config,
        books,
    })
}

#[tauri::command]
pub async fn save_config(
    state: State<'_, AppState>,
    mut new_config: Config,
) -> Result<Config, String> {
    let mut cfg_guard: MutexGuard<'_, Config> = state.config.lock().map_err(
        |_: PoisonError<MutexGuard<'_, Config>>| -> String {
            "Config lock poisoned".to_string()
        },
    )?;

    new_config.data_dir = cfg_guard.data_dir.clone();

    config::save_config(&new_config)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    *cfg_guard = new_config.clone();

    Ok(new_config)
}

#[tauri::command]
pub async fn preview_metadata(
    state: State<'_, AppState>,
    file_path: PathBuf,
) -> Result<Option<ExtractedMetadata>, String> {
    if !(|auto_extract: bool| -> bool { auto_extract })(
        state
            .config
            .lock()
            .map_err(
                |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                    "Config lock poisoned".to_string()
                },
            )?
            .auto_extract_metadata,
    ) {
        return Ok(None);
    }

    extract_metadata(&file_path)
        .map(Some)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })
}

#[tauri::command]
pub async fn add_book(
    state: State<'_, AppState>,
    payload: AddBookPayload,
) -> Result<Book, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let ext: &str = payload
        .file_path
        .extension()
        .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
        .ok_or("Missing file extension")?;
    let file_type: FileType =
        FileType::from_ext(ext).ok_or("Unsupported file type")?;

    let id: String = compute_book_id(&payload.title, &payload.authors);
    let book_file: String = format!("{id}.{}", file_type.ext());

    let books_dir: PathBuf = data_dir.join("books");

    std::fs::create_dir_all(&books_dir)
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;
    std::fs::copy(&payload.file_path, books_dir.join(&book_file))
        .map_err(|e: std::io::Error| -> String { e.to_string() })?;

    let cover_file: Option<String> =
        if let Some(src_cover) = payload.cover_source_path {
            let covers_dir: PathBuf = data_dir.join("covers");

            std::fs::create_dir_all(&covers_dir)
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;

            let cover_ext: &str = src_cover
                .extension()
                .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
                .unwrap_or("jpg");

            let name: String = format!("{id}.{cover_ext}");

            std::fs::copy(&src_cover, covers_dir.join(&name))
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;

            Some(name)
        } else {
            None
        };

    let book: Book = Book {
        id,
        title: payload.title,
        authors: payload.authors,
        contributors: payload.contributors,
        genres: payload.genres,
        language: payload.language,
        year: payload.year,
        pages: payload.pages,
        cover_file,
        book_file,
        file_type,
        book_type: payload.book_type,
        read: false,
        progress: Progress::default(),
        pdf_dark_mode: PdfDarkMode::Default,
        academic_meta: payload.academic_meta,
    };

    let mut store: MutexGuard<'_, MetadataStore> =
        state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?;

    store.upsert_book(book.clone());
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(book)
}

#[tauri::command]
pub async fn update_book(
    state: State<'_, AppState>,
    id: String,
    payload: UpdateBookPayload,
) -> Result<Book, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let mut store: MutexGuard<'_, MetadataStore> =
        state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?;

    let book: &mut Book = store
        .find_book_mut(&id)
        .ok_or_else(|| -> String { format!("Book not found: {id}") })?;

    if let Some(year_patch) = payload.year {
        book.year = year_patch;
    }
    if let Some(pages_patch) = payload.pages {
        book.pages = pages_patch;
    }
    if let Some(book_type) = payload.book_type {
        book.book_type = book_type;
    }
    if let Some(meta_patch) = payload.academic_meta {
        book.academic_meta = meta_patch;
    }
    if let Some(cover_patch) = payload.cover_source_path {
        if let Some(old_cover) = book.cover_file.take() {
            let _ =
                std::fs::remove_file(data_dir.join("covers").join(old_cover));
        }

        if let Some(src_cover) = cover_patch {
            let covers_dir: PathBuf = data_dir.join("covers");
            std::fs::create_dir_all(&covers_dir)
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;
            let cover_ext: &str = src_cover
                .extension()
                .and_then(|e: &OsStr| -> Option<&str> { e.to_str() })
                .unwrap_or("jpg");
            let name: String = format!("{}.{cover_ext}", book.id);
            std::fs::copy(&src_cover, covers_dir.join(&name))
                .map_err(|e: std::io::Error| -> String { e.to_string() })?;
            book.cover_file = Some(name);
        }
    }
    if let Some(read) = payload.read {
        book.read = read;
    }
    if let Some(progress) = payload.progress {
        book.progress = progress;
    }

    let updated: Book = book.clone();

    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;

    Ok(updated)
}

#[tauri::command]
pub async fn delete_book(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let mut store: MutexGuard<'_, MetadataStore> =
        state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?;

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
) -> Result<Response, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let book_file: String = state
        .metadata
        .lock()
        .map_err(|_: PoisonError<MutexGuard<'_, MetadataStore>>| {
            "Metadata lock poisoned".to_string()
        })?
        .find_book(&id)
        .map(|b: &Book| b.book_file.clone())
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
) -> Result<Progress, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let mut store: MutexGuard<'_, MetadataStore> =
        state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?;

    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| -> String { format!("Book not found: {book_id}") })?;

    let updated: Book = with_progress(book, page, unix_now());

    let progress: Progress = updated.progress.clone();

    *book = updated;
    store
        .save(&data_dir)
        .map_err(|e: anyhow::Error| -> String { e.to_string() })?;
    Ok(progress)
}

#[tauri::command]
pub async fn set_pdf_dark_mode(
    state: State<'_, AppState>,
    book_id: String,
    mode: PdfDarkMode,
) -> Result<(), String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(
            |_: PoisonError<MutexGuard<'_, Config>>| -> String {
                "Config lock poisoned".to_string()
            },
        )?
        .data_dir
        .clone();

    let mut store: MutexGuard<'_, MetadataStore> =
        state.metadata.lock().map_err(
            |_: PoisonError<MutexGuard<'_, MetadataStore>>| -> String {
                "Metadata lock poisoned".to_string()
            },
        )?;

    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| format!("Book not found: {book_id}"))?;

    book.pdf_dark_mode = mode;
    store.save(&data_dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_notes(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<Note>, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_| "Config lock poisoned".to_string())?
        .data_dir
        .clone();

    notes::load_notes(&data_dir, &book_id)
        .map(|nf: NoteFile| nf.notes)
        .map_err(|e| e.to_string())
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
) -> Result<Note, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_| "Config lock poisoned".to_string())?
        .data_dir
        .clone();
    let mut note_file: NoteFile =
        notes::load_notes(&data_dir, &book_id).map_err(|e| e.to_string())?;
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
    notes::save_notes(&data_dir, &note_file).map_err(|e| e.to_string())?;

    Ok(note)
}

#[tauri::command]
pub async fn delete_note(
    state: State<'_, AppState>,
    book_id: String,
    note_id: String,
) -> Result<(), String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_: PoisonError<MutexGuard<'_, Config>>| {
            "Config lock poisoned".to_string()
        })?
        .data_dir
        .clone();

    let mut note_file: NoteFile =
        notes::load_notes(&data_dir, &book_id).map_err(|e| e.to_string())?;

    note_file.notes.retain(|n| n.id != note_id);
    notes::save_notes(&data_dir, &note_file).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_citation(
    state: State<'_, AppState>,
    book_id: String,
    format: CitationFormat,
) -> Result<String, String> {
    let store: MutexGuard<'_, MetadataStore> = state.metadata.lock().map_err(
        |_: PoisonError<MutexGuard<'_, MetadataStore>>| {
            "Metadata lock poisoned".to_string()
        },
    )?;

    let book: &Book = store
        .find_book(&book_id)
        .ok_or_else(|| format!("Book not found: {book_id}"))?;

    Ok(format_citation(book, format))
}

#[tauri::command]
pub async fn save_book_cover(
    state: State<'_, AppState>,
    book_id: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_: PoisonError<MutexGuard<'_, Config>>| {
            "Config lock poisoned".to_string()
        })?
        .data_dir
        .clone();

    let covers_dir: PathBuf = data_dir.join("covers");
    std::fs::create_dir_all(&covers_dir).map_err(|e| e.to_string())?;

    let cover_name: String = format!("{book_id}.jpg");
    std::fs::write(covers_dir.join(&cover_name), bytes)
        .map_err(|e| e.to_string())?;

    let mut store: MutexGuard<'_, MetadataStore> = state
        .metadata
        .lock()
        .map_err(|_| "Metadata lock poisoned".to_string())?;
    let book: &mut Book = store
        .find_book_mut(&book_id)
        .ok_or_else(|| format!("Book not found: {book_id}"))?;

    book.cover_file = Some(cover_name.clone());
    store.save(&data_dir).map_err(|e| e.to_string())?;

    Ok(cover_name)
}

#[tauri::command]
pub async fn read_book_cover(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Response, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_| "Config lock poisoned".to_string())?
        .data_dir
        .clone();

    let cover_file: String = state
        .metadata
        .lock()
        .map_err(|_| "Metadata lock poisoned".to_string())?
        .find_book(&book_id)
        .and_then(|b: &Book| b.cover_file.clone())
        .ok_or_else(|| format!("Cover not found for book: {book_id}"))?;

    let bytes: Vec<u8> =
        std::fs::read(data_dir.join("covers").join(cover_file))
            .map_err(|e| e.to_string())?;

    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn get_book_chapters(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<BookChapter>, String> {
    let data_dir: PathBuf = state
        .config
        .lock()
        .map_err(|_| "Config lock poisoned".to_string())?
        .data_dir
        .clone();

    let (book_file, file_type): (String, FileType) = state
        .metadata
        .lock()
        .map_err(|_| "Metadata lock poisoned".to_string())?
        .find_book(&book_id)
        .map(|b: &Book| (b.book_file.clone(), b.file_type))
        .ok_or_else(|| format!("Book not found: {book_id}"))?;

    let full_path: PathBuf = data_dir.join("books").join(book_file);

    tokio::task::spawn_blocking(move || {
        extract_book_chapters(&full_path, file_type)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
