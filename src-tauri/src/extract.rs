use crate::book::FileType;
use anyhow::{anyhow, Result};
use epub::doc::{EpubDoc, MetadataItem};
use lopdf::{Document, Object};
use mobi::Mobi;
use serde::{Deserialize, Serialize};
use std::{fs::File, io::BufReader, path::Path};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ExtractedMetadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub pages: Option<u32>,
    pub file_type: FileType,
}

pub fn extract_metadata(path: &Path) -> Result<ExtractedMetadata> {
    let ext: &str = path
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(|| anyhow!("missing file extension"))?;

    match FileType::from_ext(ext) {
        | Some(FileType::Pdf) => extract_pdf(path),
        | Some(FileType::Epub) => extract_epub(path),
        | Some(FileType::Mobi) => extract_mobi(path),
        | None => Err(anyhow!("unsupported file type: .{ext}")),
    }
}

fn extract_pdf(path: &Path) -> Result<ExtractedMetadata> {
    let doc: Document = Document::load(path)?;
    let pages: Option<u32> = Some(doc.get_pages().len() as u32);
    let mut title: Option<String> = None;
    let mut authors: Vec<String> = Vec::new();

    if let Ok(info_id) = doc
        .trailer
        .get(b"Info")
        .and_then(|o: &Object| o.as_reference())
    {
        if let Ok(dict) = doc.get_dictionary(info_id) {
            if let Ok(bytes) = dict.get(b"Title").and_then(Object::as_str) {
                let s: String =
                    String::from_utf8_lossy(bytes).trim().to_string();
                if !s.is_empty() {
                    title = Some(s);
                }
            }
            if let Ok(bytes) = dict.get(b"Author").and_then(Object::as_str) {
                authors = split_authors(&String::from_utf8_lossy(bytes));
            }
        }
    }

    Ok(ExtractedMetadata {
        title,
        authors,
        year: None,
        pages,
        file_type: FileType::Pdf,
    })
}

fn extract_epub(path: &Path) -> Result<ExtractedMetadata> {
    let doc: EpubDoc<BufReader<File>> = EpubDoc::new(path)?;
    let title: Option<String> = doc
        .mdata("title")
        .map(|m: &MetadataItem| m.value.trim().to_string())
        .filter(|s: &String| !s.is_empty());
    let authors: Vec<String> = doc
        .mdata("creator")
        .map(|m: &MetadataItem| split_authors(&m.value))
        .unwrap_or_default();
    let pages: Option<u32> = Some(doc.get_num_chapters() as u32);

    Ok(ExtractedMetadata {
        title,
        authors,
        year: None,
        pages,
        file_type: FileType::Epub,
    })
}

fn extract_mobi(path: &Path) -> Result<ExtractedMetadata> {
    let mobi: Mobi = mobi::Mobi::from_path(path)?;
    let title: Option<String> = {
        let t: String = mobi.title();

        if t.trim().is_empty() {
            None
        } else {
            Some(t)
        }
    };

    let authors: Vec<String> = mobi
        .author()
        .map(|a: String| split_authors(&a))
        .unwrap_or_default();

    Ok(ExtractedMetadata {
        title,
        authors,
        year: None,
        pages: None,
        file_type: FileType::Mobi,
    })
}

fn split_authors(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ';' || c == ',')
        .map(str::trim)
        .filter(|s: &&str| !s.is_empty())
        .map(String::from)
        .collect()
}
