use crate::book::FileType;
use anyhow::{anyhow, Result};
use epub::doc::{EpubDoc, MetadataItem};
use lopdf::{Document, Object};
use mobi::Mobi;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{fs::File, io::BufReader, path::Path};

const WORDS_PER_PAGE: usize = 275;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ExtractedMetadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub pages: Option<u32>,
    pub file_type: FileType,
}

fn count_html_words(raw_html: &str) -> usize {
    let strip_blocks: Regex =
        Regex::new(r"(?is)<(?:script|style)\b[^>]*>.*?</(?:script|style)>")
            .expect("valid block regex");
    let strip_tags: Regex =
        Regex::new(r"(?s)<[^>]+>").expect("valid tag regex");
    let without_blocks: String =
        strip_blocks.replace_all(raw_html, " ").into_owned();
    let text: String =
        strip_tags.replace_all(&without_blocks, " ").into_owned();
    text.split_whitespace().count()
}

fn words_to_pages(words: usize, fallback_sections: u32) -> u32 {
    if words == 0 {
        return fallback_sections.max(1);
    }
    ((words + WORDS_PER_PAGE - 1) / WORDS_PER_PAGE).max(1) as u32
}

fn parse_year_from_str(raw: &str) -> Option<i32> {
    let re: Regex = Regex::new(r"\b(1[5-9]\d{2}|20\d{2}|21\d{2})\b")
        .expect("valid year regex");
    re.captures(raw)
        .and_then(|c: regex::Captures| -> Option<&str> {
            c.get(1).map(|m: regex::Match| -> &str { m.as_str() })
        })
        .and_then(|s: &str| -> Option<i32> { s.parse::<i32>().ok() })
}

pub fn detect_page_count(path: &Path, file_type: FileType) -> Result<u32> {
    match file_type {
        | FileType::Pdf => {
            let doc: Document = Document::load(path)?;
            Ok((doc.get_pages().len() as u32).max(1))
        },
        | FileType::Epub => {
            let mut doc: EpubDoc<BufReader<File>> = EpubDoc::new(path)?;
            let chapter_count: u32 = doc.get_num_chapters() as u32;
            let mut total_words: usize = 0;

            loop {
                if let Some((raw_html, _mime)) = doc.get_current_str() {
                    total_words += count_html_words(&raw_html);
                }
                if !doc.go_next() {
                    break;
                }
            }

            Ok(words_to_pages(total_words, chapter_count))
        },
        | FileType::Mobi => {
            let mobi_doc: Mobi = Mobi::from_path(path)?;
            let raw_html: String = mobi_doc.content_as_string_lossy();
            let total_words: usize = count_html_words(&raw_html);
            Ok(words_to_pages(total_words, 1))
        },
    }
}

pub fn detect_page_count_from_path(path: &Path) -> Result<u32> {
    let ext: &str = path
        .extension()
        .and_then(|e: &std::ffi::OsStr| -> Option<&str> { e.to_str() })
        .ok_or_else(|| -> anyhow::Error {
            anyhow!("missing file extension")
        })?;

    let file_type: FileType =
        FileType::from_ext(ext).ok_or_else(|| -> anyhow::Error {
            anyhow!("unsupported file type: .{ext}")
        })?;

    detect_page_count(path, file_type)
}

pub fn extract_metadata(path: &Path) -> Result<ExtractedMetadata> {
    let ext: &str = path
        .extension()
        .and_then(|e: &std::ffi::OsStr| -> Option<&str> { e.to_str() })
        .ok_or_else(|| -> anyhow::Error {
            anyhow!("missing file extension")
        })?;

    match FileType::from_ext(ext) {
        | Some(FileType::Pdf) => extract_pdf(path),
        | Some(FileType::Epub) => extract_epub(path),
        | Some(FileType::Mobi) => extract_mobi(path),
        | None => Err(anyhow!("unsupported file type: .{ext}")),
    }
}

fn extract_pdf(path: &Path) -> Result<ExtractedMetadata> {
    let doc: Document = Document::load(path)?;
    let pages: Option<u32> = Some((doc.get_pages().len() as u32).max(1));
    let mut title: Option<String> = None;
    let mut authors: Vec<String> = Vec::new();
    let mut year: Option<i32> = None;

    if let Ok(info_id) = doc.trailer.get(b"Info").and_then(
        |o: &Object| -> lopdf::Result<lopdf::ObjectId> { o.as_reference() },
    ) {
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
            if let Ok(bytes) =
                dict.get(b"CreationDate").and_then(Object::as_str)
            {
                year = parse_year_from_str(&String::from_utf8_lossy(bytes));
            }
        }
    }

    Ok(ExtractedMetadata {
        title,
        authors,
        year,
        pages,
        file_type: FileType::Pdf,
    })
}

fn extract_epub(path: &Path) -> Result<ExtractedMetadata> {
    let doc: EpubDoc<BufReader<File>> = EpubDoc::new(path)?;
    let title: Option<String> = doc
        .mdata("title")
        .map(|m: &MetadataItem| -> String { m.value.trim().to_string() })
        .filter(|s: &String| -> bool { !s.is_empty() });
    let authors: Vec<String> = doc
        .mdata("creator")
        .map(|m: &MetadataItem| -> Vec<String> { split_authors(&m.value) })
        .unwrap_or_default();
    let year: Option<i32> =
        doc.mdata("date")
            .and_then(|m: &MetadataItem| -> Option<i32> {
                parse_year_from_str(&m.value)
            });
    let pages: Option<u32> = detect_page_count(path, FileType::Epub).ok();

    Ok(ExtractedMetadata {
        title,
        authors,
        year,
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
        .map(|a: String| -> Vec<String> { split_authors(&a) })
        .unwrap_or_default();
    let pages: Option<u32> = detect_page_count(path, FileType::Mobi).ok();

    Ok(ExtractedMetadata {
        title,
        authors,
        year: None,
        pages,
        file_type: FileType::Mobi,
    })
}

fn split_authors(raw: &str) -> Vec<String> {
    raw.split(|c: char| -> bool { c == ';' || c == ',' })
        .map(str::trim)
        .filter(|s: &&str| -> bool { !s.is_empty() })
        .map(String::from)
        .collect()
}
