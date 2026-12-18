use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::book::Book;

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct MetadataStore {
    pub books: Vec<Book>,
}

impl MetadataStore {
    pub fn load(data_dir: &Path) -> Result<Self> {
        let path: PathBuf = data_dir.join("metadata.json");

        if path.exists() {
            Ok(serde_json::from_str(&std::fs::read_to_string(
                &path,
            )?)?)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self, data_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(data_dir)?;

        let path: PathBuf = data_dir.join("metadata.json");
        let tmp_path: PathBuf = data_dir.join(format!(
            ".metadata.json.tmp.{}",
            uuid::Uuid::new_v4()
        ));
        let payload: String = serde_json::to_string_pretty(self)?;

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

    pub fn find_book(&self, id: &str) -> Option<&Book> {
        self.books.iter().find(|b: &&Book| b.id == id)
    }

    pub fn find_book_mut(&mut self, id: &str) -> Option<&mut Book> {
        self.books.iter_mut().find(|b: &&mut Book| b.id == id)
    }

    pub fn upsert_book(&mut self, book: Book) {
        if let Some(existing) = self.find_book_mut(&book.id) {
            *existing = book;
        } else {
            self.books.push(book);
        }
    }

    pub fn remove_book(&mut self, id: &str) -> Option<Book> {
        self.books
            .iter()
            .position(|b: &Book| b.id == id)
            .map(|p: usize| self.books.remove(p))
    }
}
