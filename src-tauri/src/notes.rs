use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HighlightColor {
    Yellow,
    Green,
    Blue,
    Pink,
    Orange,
    Red,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HighlightRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Note {
    pub id: String,
    pub page: u32,
    pub quote: Option<String>,
    pub text: String,
    pub color: HighlightColor,
    #[serde(default)]
    pub rects: Vec<HighlightRect>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct NoteFile {
    pub book_id: String,
    pub notes: Vec<Note>,
}

pub fn make_note(
    id: String,
    page: u32,
    quote: Option<String>,
    text: String,
    color: HighlightColor,
    rects: Vec<HighlightRect>,
    now_unix: i64,
) -> Note {
    Note {
        id,
        page,
        quote,
        text,
        color,
        rects,
        created_at: now_unix,
        updated_at: now_unix,
    }
}

pub fn notes_file_path(data_dir: &Path, book_id: &str) -> PathBuf {
    data_dir.join("notes").join(format!("{book_id}.json"))
}

pub fn load_notes(data_dir: &Path, book_id: &str) -> Result<NoteFile> {
    let path: PathBuf = notes_file_path(data_dir, book_id);

    if path.exists() {
        let raw: String = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    } else {
        Ok(NoteFile {
            book_id: book_id.to_string(),
            notes: Vec::new(),
        })
    }
}

pub fn save_notes(data_dir: &Path, note_file: &NoteFile) -> Result<()> {
    let dir: PathBuf = data_dir.join("notes");
    std::fs::create_dir_all(&dir)?;

    let path: PathBuf = notes_file_path(data_dir, &note_file.book_id);
    let tmp_path: PathBuf = dir.join(format!(
        ".{}.json.tmp.{}",
        note_file.book_id,
        uuid::Uuid::new_v4()
    ));
    let payload: String = serde_json::to_string_pretty(note_file)?;

    if let Err(err) = std::fs::write(&tmp_path, payload) {
        let _: Result<(), std::io::Error> = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    if let Err(err) = std::fs::rename(&tmp_path, &path) {
        let _: Result<(), std::io::Error> = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    Ok(())
}
