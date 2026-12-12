use crate::book::{AcademicMetadata, BookType, Contributor, Progress};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub struct AddBookPayload {
    pub file_path: PathBuf,
    pub cover_source_path: Option<PathBuf>,
    pub title: String,
    pub authors: Vec<String>,

    #[serde(default)]
    pub contributors: Vec<Contributor>,

    #[serde(default)]
    pub genres: Vec<String>,

    pub language: String,
    pub year: Option<i32>,
    pub pages: Option<u32>,
    pub book_type: BookType,
    pub academic_meta: Option<AcademicMetadata>,
}

fn deserialize_double_option<'de, T, D>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateBookPayload {
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub contributors: Option<Vec<Contributor>>,
    pub genres: Option<Vec<String>>,
    pub language: Option<String>,

    #[serde(
        default,
        deserialize_with = "deserialize_double_option"
    )]
    pub year: Option<Option<i32>>,

    #[serde(
        default,
        deserialize_with = "deserialize_double_option"
    )]
    pub pages: Option<Option<u32>>,

    pub book_type: Option<BookType>,

    #[serde(
        default,
        deserialize_with = "deserialize_double_option"
    )]
    pub academic_meta: Option<Option<AcademicMetadata>>,

    #[serde(
        default,
        deserialize_with = "deserialize_double_option"
    )]
    pub cover_source_path: Option<Option<PathBuf>>,

    pub read: Option<bool>,
    pub progress: Option<Progress>,
}
