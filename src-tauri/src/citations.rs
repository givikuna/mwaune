use crate::book::{AcademicMetadata, Book, BookType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
pub enum CitationFormat {
    Bibtex,
    Apa,
    Mla,
    Chicago,
}

pub fn format_citation(book: &Book, format: CitationFormat) -> String {
    match format {
        | CitationFormat::Bibtex => to_bibtex(book),
        | CitationFormat::Apa => to_apa(book),
        | CitationFormat::Mla => to_mla(book),
        | CitationFormat::Chicago => to_chicago(book),
    }
}

fn bibtex_key(book: &Book) -> String {
    let surname: String = book
        .authors
        .first()
        .and_then(|a: &String| -> Option<&str> { a.split_whitespace().last() })
        .unwrap_or("anon")
        .chars()
        .filter(|c: &char| -> bool { c.is_ascii_alphanumeric() })
        .collect::<String>()
        .to_lowercase();

    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "nd".into() });

    format!(
        "{surname}{year}_{}",
        &book.id[..6.min(book.id.len())]
    )
}

fn to_bibtex(book: &Book) -> String {
    let entry_type: &str = match book.book_type {
        | BookType::AcademicPaper | BookType::Paper => "article",
        | BookType::Book | BookType::Other(_) => "book",
    };

    let mut fields: Vec<String> = vec![
        format!("  title = {{{}}}", book.title),
        format!("  author = {{{}}}", book.authors.join(" and ")),
    ];

    if let Some(year) = book.year {
        fields.push(format!("  year = {{{year}}}"));
    }

    if let Some(meta) = &book.academic_meta {
        if let Some(j) = &meta.journal {
            fields.push(format!("  journal = {{{j}}}"));
        }
        if let Some(v) = &meta.volume {
            fields.push(format!("  volume = {{{v}}}"));
        }
        if let Some(i) = &meta.issue {
            fields.push(format!("  number = {{{i}}}"));
        }
        if let Some(p) = &meta.publisher {
            fields.push(format!("  publisher = {{{p}}}"));
        }
        if let Some(inst) = &meta.institution {
            fields.push(format!("  institution = {{{inst}}}"));
        }
        if let Some(doi) = &meta.doi {
            fields.push(format!("  doi = {{{doi}}}"));
        }
        if let Some(isbn) = &meta.isbn {
            fields.push(format!("  isbn = {{{isbn}}}"));
        }
    }

    format!(
        "@{entry_type}{{{},\n{}\n}}",
        bibtex_key(book),
        fields.join(",\n")
    )
}

fn to_apa(book: &Book) -> String {
    let authors: String = if book.authors.is_empty() {
        "Unknown".to_string()
    } else {
        book.authors.join(", ")
    };

    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "n.d.".into() });

    let venue: String = book
        .academic_meta
        .as_ref()
        .and_then(|m: &AcademicMetadata| -> Option<&String> {
            m.journal
                .as_ref()
                .or(m.publisher.as_ref())
                .or(m.institution.as_ref())
        })
        .map(|v: &String| -> String { format!(" {v}.") })
        .unwrap_or_default();

    let doi: String = book
        .academic_meta
        .as_ref()
        .and_then(|m: &AcademicMetadata| -> Option<&String> { m.doi.as_ref() })
        .map(|d: &String| -> String { format!(" https://doi.org/{d}") })
        .unwrap_or_default();

    format!(
        "{authors} ({year}). {}.{}{}",
        book.title, venue, doi
    )
}

fn to_mla(book: &Book) -> String {
    let authors: String = if book.authors.is_empty() {
        "Unknown".to_string()
    } else {
        book.authors.join(", ")
    };

    let year: String = book
        .year
        .map(|y: i32| -> String { format!(", {y}") })
        .unwrap_or_default();

    let pub_name: String = book
        .academic_meta
        .as_ref()
        .and_then(|m: &AcademicMetadata| -> Option<&String> {
            m.publisher.as_ref().or(m.journal.as_ref())
        })
        .map(|p: &String| -> String { format!(" {p}") })
        .unwrap_or_default();

    format!(
        "{authors}. \"{}\".{}{}.",
        book.title, pub_name, year
    )
}

fn to_chicago(book: &Book) -> String {
    let authors: String = if book.authors.is_empty() {
        "Unknown".to_string()
    } else {
        book.authors.join(", ")
    };

    format!(
        "{authors}. {}{}.",
        book.title,
        book.year
            .map(|y: i32| -> String { format!(" ({y})") })
            .unwrap_or_default()
    )
}
