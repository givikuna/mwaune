use blake3::Hasher;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FileType {
    Pdf,
    Epub,
    Mobi,
}

impl FileType {
    pub fn ext(self) -> &'static str {
        match self {
            | Self::Pdf => "pdf",
            | Self::Epub => "epub",
            | Self::Mobi => "mobi",
        }
    }

    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            | "pdf" => Some(Self::Pdf),
            | "epub" => Some(Self::Epub),
            | "mobi" => Some(Self::Mobi),
            | _ => None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BookType {
    Book,
    Paper,
    AcademicPaper,
    Other(String),
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PublicationKind {
    Book,
    JournalArticle,
    ConferencePaper,
    Preprint,
    Thesis,
    BookChapter,
    Report,
}

#[derive(
    Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default,
)]
#[serde(rename_all = "kebab-case")]
pub enum PdfDarkMode {
    #[default]
    Default,
    StandardDark,
    ThemedDark,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ContributorRole {
    Editor,
    Illustrator,
    Translator,
    Contributor,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Contributor {
    pub name: String,
    pub role: ContributorRole,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct AcademicMetadata {
    #[serde(default)]
    pub pub_kind: Option<PublicationKind>,
    pub institution: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub degree: Option<String>,
    pub doi: Option<String>,
    #[serde(default)]
    pub arxiv_id: Option<String>,
    pub journal: Option<String>,
    #[serde(default)]
    pub conference: Option<String>,
    #[serde(default)]
    pub book_title: Option<String>,
    pub volume: Option<String>,
    pub issue: Option<String>,
    #[serde(default)]
    pub month: Option<String>,
    #[serde(default)]
    pub edition: Option<String>,
    pub publisher: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    pub isbn: Option<String>,
    #[serde(default)]
    pub issn: Option<String>,
    pub url: Option<String>,
    pub pages_range: Option<String>,
    #[serde(default)]
    pub accessed_date: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Progress {
    pub page: u32,
    pub percentage: f32,
    pub updated_at: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    #[serde(default)]
    pub contributors: Vec<Contributor>,
    pub genres: Vec<String>,
    pub language: String,
    pub year: Option<i32>,
    pub pages: Option<u32>,
    pub cover_file: Option<String>,
    pub book_file: String,
    pub file_type: FileType,
    pub book_type: BookType,
    pub read: bool,
    pub progress: Progress,

    #[serde(default)]
    pub pdf_dark_mode: PdfDarkMode,
    pub academic_meta: Option<AcademicMetadata>,
}

pub fn compute_book_id(title: &str, authors: &[String]) -> String {
    let mut hasher: Hasher = blake3::Hasher::new();

    hasher.update(title.trim().to_lowercase().as_bytes());
    hasher.update(b"\x1f");

    for author in authors {
        hasher.update(author.trim().to_lowercase().as_bytes());
        hasher.update(b"\x1e");
    }

    hasher.finalize().to_hex()[..16].to_string()
}

pub fn with_progress(
    book: &Book,
    page: u32,
    total_units: Option<u32>,
    now_unix: i64,
) -> Book {
    let denom: Option<u32> = total_units
        .or(book.pages)
        .filter(|&t: &u32| -> bool { t > 0 });
    let pct: f32 = denom
        .map(|t: u32| -> f32 { (page as f32 / t as f32).clamp(0.0, 1.0) })
        .unwrap_or(0.0);

    Book {
        progress: Progress {
            page,
            percentage: pct,
            updated_at: now_unix,
        },
        read: book.read || pct >= 0.99,
        ..book.clone()
    }
}
