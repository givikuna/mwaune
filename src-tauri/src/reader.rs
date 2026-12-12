use crate::book::FileType;
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use epub::doc::EpubDoc;
use mobi::Mobi;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::BufReader,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BookChapter {
    pub index: u32,
    pub title: String,
    pub html: String,
}

pub fn extract_book_chapters(
    path: &Path,
    file_type: FileType,
) -> Result<Vec<BookChapter>> {
    match file_type {
        | FileType::Epub => extract_epub_chapters(path),
        | FileType::Mobi => extract_mobi_chapters(path),
        | FileType::Pdf => Err(anyhow!(
            "PDF files are rendered natively via pdf.js"
        )),
    }
}

fn normalize_zip_path(path: &Path) -> PathBuf {
    let mut out: PathBuf = PathBuf::new();

    for comp in path.components() {
        match comp {
            | Component::CurDir => {},
            | Component::ParentDir => {
                out.pop();
            },
            | Component::Normal(part) => out.push(part),
            | Component::RootDir | Component::Prefix(_) => {},
        }
    }

    out
}

fn resolve_epub_asset_path(chapter_path: &Path, href: &str) -> PathBuf {
    let clean_href: &str = href
        .split('#')
        .next()
        .unwrap_or(href)
        .split('?')
        .next()
        .unwrap_or(href)
        .trim();

    if let Some(stripped) = clean_href.strip_prefix('/') {
        return normalize_zip_path(Path::new(stripped));
    }

    let base_dir: &Path = chapter_path
        .parent()
        .unwrap_or_else(|| -> &Path { Path::new("") });
    normalize_zip_path(&base_dir.join(clean_href))
}

fn extract_heading_title(raw_html: &str, fallback_index: u32) -> String {
    let heading_re: Regex = Regex::new(
        r"(?is)<(?:h1|h2|h3|title)\b[^>]*>(.*?)</(?:h1|h2|h3|title)>",
    )
    .expect("valid heading regex");
    let tag_re: Regex = Regex::new(r"(?s)<[^>]+>").expect("valid tag regex");

    heading_re
        .captures(raw_html)
        .and_then(|caps: Captures| caps.get(1))
        .map(|m| {
            let stripped: String =
                tag_re.replace_all(m.as_str(), "").into_owned();
            stripped.split_whitespace().collect::<Vec<&str>>().join(" ")
        })
        .filter(|s: &String| !s.is_empty())
        .unwrap_or_else(|| format!("Chapter {fallback_index}"))
}

pub fn sanitize_chapter_html(raw_html: &str) -> String {
    let body_re: Regex = Regex::new(r"(?is)<body\b[^>]*>(.*?)</body>")
        .expect("valid body regex");

    let extracted: String = body_re
        .captures(raw_html)
        .and_then(|c: Captures| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| raw_html.to_string());

    let strip_blocks: [&str; 5] = [
        r"(?is)<script\b[^>]*>.*?</script>",
        r"(?is)<style\b[^>]*>.*?</style>",
        r"(?is)<iframe\b[^>]*>.*?</iframe>",
        r"(?is)<object\b[^>]*>.*?</object>",
        r"(?is)<embed\b[^>]*>",
    ];

    let mut cleaned: String = extracted;
    for pattern in strip_blocks {
        let re: Regex = Regex::new(pattern).expect("valid strip regex");
        cleaned = re.replace_all(&cleaned, "").into_owned();
    }

    let event_attr_re: Regex =
        Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#)
            .expect("valid event regex");
    cleaned = event_attr_re.replace_all(&cleaned, "").into_owned();

    let style_attr_re: Regex =
        Regex::new(r#"(?i)\s+style\s*=\s*(?:"[^"]*"|'[^']*')"#)
            .expect("valid style attr regex");
    cleaned = style_attr_re.replace_all(&cleaned, "").into_owned();

    cleaned
}

fn inline_epub_images(
    doc: &mut EpubDoc<BufReader<File>>,
    chapter_path: &Path,
    html: &str,
) -> String {
    Regex::new(
        r#"(?i)(<(?:img|image)\b[^>]*?\b(?:src|xlink:href|href)\s*=\s*["'])([^"']+)(["'])"#,
    )
    .expect("valid img regex")
        .replace_all(html, |caps: &Captures| {
            let prefix: &str = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let href: &str = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let suffix: &str = caps.get(3).map(|m| m.as_str()).unwrap_or("");

            if href.starts_with("data:")
                || href.starts_with("http://")
                || href.starts_with("https://")
            {
                return format!("{prefix}{href}{suffix}");
            }

            let resolved: PathBuf = resolve_epub_asset_path(chapter_path, href);
            let bytes_opt: Option<Vec<u8>> = doc
                .get_resource_by_path(&resolved)
                .or_else(|| doc.get_resource_by_path(href));

            match bytes_opt {
                | Some(bytes) => {
                    let mime: String = mime_guess::from_path(&resolved)
                        .first_or_octet_stream()
                        .essence_str()
                        .to_string();
                    let encoded: String = STANDARD.encode(&bytes);
                    format!("{prefix}data:{mime};base64,{encoded}{suffix}")
                },
                | None => format!("{prefix}{href}{suffix}"),
            }
        })
        .into_owned()
}

fn extract_epub_chapters(path: &Path) -> Result<Vec<BookChapter>> {
    let mut doc: EpubDoc<BufReader<File>> = EpubDoc::new(path)?;
    let mut chapters: Vec<BookChapter> = Vec::new();
    let mut idx: u32 = 1;

    loop {
        if let Some((raw_html, _mime)) = doc.get_current_str() {
            let chapter_path: PathBuf =
                doc.get_current_path().unwrap_or_default();
            let title: String = extract_heading_title(&raw_html, idx);
            let sanitized: String = sanitize_chapter_html(&raw_html);
            let with_images: String =
                inline_epub_images(&mut doc, &chapter_path, &sanitized);

            if !with_images.trim().is_empty() {
                chapters.push(BookChapter {
                    index: idx,
                    title,
                    html: with_images,
                });
                idx += 1;
            }
        }

        if !doc.go_next() {
            break;
        }
    }

    if chapters.is_empty() {
        return Err(anyhow!("EPUB contains no readable chapters"));
    }

    Ok(chapters)
}

fn extract_mobi_chapters(path: &Path) -> Result<Vec<BookChapter>> {
    let mobi_doc: Mobi = Mobi::from_path(path)?;
    let raw_html: String = mobi_doc.content_as_string_lossy();
    let pagebreak_re: Regex =
        Regex::new(r"(?i)<mbp:pagebreak\s*/?>").expect("valid pagebreak regex");

    let raw_sections: Vec<&str> = pagebreak_re
        .split(&raw_html)
        .filter(|s: &&str| !s.trim().is_empty())
        .collect();

    let parts: Vec<&str> = if raw_sections.is_empty() {
        vec![raw_html.as_str()]
    } else {
        raw_sections
    };

    let chapters: Vec<BookChapter> = parts
        .into_iter()
        .enumerate()
        .map(|(i, section): (usize, &str)| -> BookChapter {
            let idx: u32 = (i + 1) as u32;
            let title: String = extract_heading_title(section, idx);
            let html: String = sanitize_chapter_html(section);

            BookChapter {
                index: idx,
                title,
                html,
            }
        })
        .filter(|c: &BookChapter| -> bool { !c.html.trim().is_empty() })
        .collect();

    if chapters.is_empty() {
        return Err(anyhow!("MOBI contains no readable content"));
    }

    Ok(chapters)
}
