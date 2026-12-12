use crate::book::{
    AcademicMetadata, Book, BookType, Contributor, ContributorRole,
    PublicationKind,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CitationFormat {
    Apa,
    Mla,
    Chicago,
    Ieee,
    Bibtex,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GeneratedCitation {
    pub format: CitationFormat,
    pub resolved_kind: PublicationKind,
    pub reference: String,
    pub in_text: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedName {
    given: Vec<String>,
    family: String,
    suffix: Option<String>,
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value
        .map(|s: &String| -> &str { s.trim() })
        .filter(|s: &&str| -> bool { !s.is_empty() })
}

fn is_suffix(token: &str) -> bool {
    let clean: String = token.trim_end_matches('.').to_ascii_lowercase();
    matches!(
        clean.as_str(),
        "jr" | "sr" | "ii" | "iii" | "iv" | "v"
    )
}

fn parse_name(raw: &str) -> ParsedName {
    let trimmed: &str = raw.trim();
    if trimmed.contains(',') {
        let parts: Vec<&str> = trimmed
            .split(',')
            .map(str::trim)
            .filter(|s: &&str| -> bool { !s.is_empty() })
            .collect();
        let family: String =
            parts.first().copied().unwrap_or(trimmed).to_string();
        let given_tokens: Vec<String> = parts
            .get(1)
            .map(|g: &&str| -> Vec<String> {
                g.split_whitespace().map(String::from).collect()
            })
            .unwrap_or_default();
        let suffix: Option<String> =
            parts.get(2).map(|s: &&str| -> String { (*s).to_string() });
        return ParsedName {
            given: given_tokens,
            family,
            suffix,
        };
    }

    let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.is_empty() {
        return ParsedName {
            given: Vec::new(),
            family: "Unknown".to_string(),
            suffix: None,
        };
    }
    if tokens.len() == 1 {
        return ParsedName {
            given: Vec::new(),
            family: tokens[0].to_string(),
            suffix: None,
        };
    }

    let suffix: Option<String> =
        if tokens.len() >= 3 && is_suffix(tokens[tokens.len() - 1]) {
            tokens.pop().map(String::from)
        } else {
            None
        };

    let family: String = tokens.pop().unwrap_or("Unknown").to_string();
    let given: Vec<String> = tokens.into_iter().map(String::from).collect();

    ParsedName {
        given,
        family,
        suffix,
    }
}

fn initials(given: &[String]) -> String {
    given
        .iter()
        .filter_map(|part: &String| -> Option<String> {
            let trimmed: &str = part.trim();
            if trimmed.is_empty() {
                return None;
            }
            if trimmed.contains('-') {
                let hyph: Vec<String> = trimmed
                    .split('-')
                    .filter_map(|seg: &str| -> Option<String> {
                        seg.chars().next().map(|c: char| -> String {
                            format!("{}.", c.to_ascii_uppercase())
                        })
                    })
                    .collect();
                Some(hyph.join("-"))
            } else {
                trimmed.chars().next().map(|c: char| -> String {
                    format!("{}.", c.to_ascii_uppercase())
                })
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn format_name_apa(n: &ParsedName) -> String {
    let init: String = initials(&n.given);
    let base: String = if init.is_empty() {
        n.family.clone()
    } else {
        format!("{}, {init}", n.family)
    };
    match &n.suffix {
        | Some(s) => format!("{base}, {s}"),
        | None => base,
    }
}

fn format_name_apa_editor(n: &ParsedName) -> String {
    let init: String = initials(&n.given);
    if init.is_empty() {
        n.family.clone()
    } else {
        format!("{init} {}", n.family)
    }
}

fn format_name_inverted_full(n: &ParsedName) -> String {
    let given_str: String = n.given.join(" ");
    let base: String = if given_str.is_empty() {
        n.family.clone()
    } else {
        format!("{}, {given_str}", n.family)
    };
    match &n.suffix {
        | Some(s) => format!("{base}, {s}"),
        | None => base,
    }
}

fn format_name_normal_full(n: &ParsedName) -> String {
    let given_str: String = n.given.join(" ");
    let base: String = if given_str.is_empty() {
        n.family.clone()
    } else {
        format!("{given_str} {}", n.family)
    };
    match &n.suffix {
        | Some(s) => format!("{base}, {s}"),
        | None => base,
    }
}

fn format_name_ieee(n: &ParsedName) -> String {
    let init: String = initials(&n.given);
    let base: String = if init.is_empty() {
        n.family.clone()
    } else {
        format!("{init} {}", n.family)
    };
    match &n.suffix {
        | Some(s) => format!("{base} {s}"),
        | None => base,
    }
}

fn parse_authors(book: &Book) -> Vec<ParsedName> {
    book.authors
        .iter()
        .map(|a: &String| -> ParsedName { parse_name(a) })
        .collect()
}

fn parse_editors(book: &Book) -> Vec<ParsedName> {
    book.contributors
        .iter()
        .filter(|c: &&Contributor| -> bool {
            c.role == ContributorRole::Editor
        })
        .filter(|c: &&Contributor| -> bool { !c.name.trim().is_empty() })
        .map(|c: &Contributor| -> ParsedName { parse_name(&c.name) })
        .collect()
}

fn normalize_pages_en_dash(raw: &str) -> String {
    raw.trim().replace("--", "–").replace('-', "–")
}

fn format_edition_ordinal(raw: &str) -> String {
    let trimmed: &str = raw.trim();
    if trimmed.to_ascii_lowercase().contains("ed") {
        trimmed.to_string()
    } else {
        format!("{trimmed} ed.")
    }
}

fn clean_arxiv(raw: &str) -> String {
    let trimmed: &str = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("arXiv:") {
        rest.trim().to_string()
    } else if let Some(rest) = trimmed.strip_prefix("arxiv:") {
        rest.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn resolve_publication_kind(book: &Book) -> PublicationKind {
    if let Some(meta) = &book.academic_meta {
        if let Some(kind) = meta.pub_kind {
            return kind;
        }
        if non_empty(meta.arxiv_id.as_ref()).is_some() {
            return PublicationKind::Preprint;
        }
        if non_empty(meta.conference.as_ref()).is_some() {
            return PublicationKind::ConferencePaper;
        }
        if non_empty(meta.degree.as_ref()).is_some() {
            return PublicationKind::Thesis;
        }
        if non_empty(meta.book_title.as_ref()).is_some() {
            return PublicationKind::BookChapter;
        }
        if non_empty(meta.journal.as_ref()).is_some() {
            return PublicationKind::JournalArticle;
        }
    }

    match book.book_type {
        | BookType::AcademicPaper | BookType::Paper => {
            PublicationKind::JournalArticle
        },
        | BookType::Book | BookType::Other(_) => PublicationKind::Book,
    }
}

fn collect_warnings(
    book: &Book,
    kind: PublicationKind,
    format: CitationFormat,
) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    let meta: Option<&AcademicMetadata> = book.academic_meta.as_ref();

    if book.authors.is_empty() {
        warnings.push("No authors listed.".to_string());
    }
    if book.year.is_none() {
        warnings.push("Publication year is missing.".to_string());
    }

    match kind {
        | PublicationKind::JournalArticle => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.journal.as_ref())
                })
                .is_none()
            {
                warnings.push("Journal name is missing.".to_string());
            }
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .is_none()
            {
                warnings.push(
                    "Article page range (e.g. 12-28) is missing.".to_string(),
                );
            }
        },
        | PublicationKind::ConferencePaper => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.conference.as_ref())
                })
                .is_none()
            {
                warnings.push(
                    "Conference / proceedings name is missing.".to_string(),
                );
            }
            if format == CitationFormat::Ieee
                && meta
                    .and_then(|m: &AcademicMetadata| -> Option<&str> {
                        non_empty(m.location.as_ref())
                    })
                    .is_none()
            {
                warnings.push(
                    "IEEE recommends conference location (City, Country)."
                        .to_string(),
                );
            }
        },
        | PublicationKind::Preprint => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.arxiv_id.as_ref())
                })
                .is_none()
                && meta
                    .and_then(|m: &AcademicMetadata| -> Option<&str> {
                        non_empty(m.url.as_ref())
                    })
                    .is_none()
            {
                warnings
                    .push("arXiv ID or preprint URL is missing.".to_string());
            }
        },
        | PublicationKind::Thesis => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref())
                })
                .is_none()
            {
                warnings.push(
                    "Degree-granting institution is missing.".to_string(),
                );
            }
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.degree.as_ref())
                })
                .is_none()
            {
                warnings.push(
                    "Degree type (e.g. Ph.D. dissertation) is missing."
                        .to_string(),
                );
            }
        },
        | PublicationKind::BookChapter => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.book_title.as_ref())
                })
                .is_none()
            {
                warnings.push("Parent book title is missing.".to_string());
            }
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                })
                .is_none()
            {
                warnings.push("Publisher is missing.".to_string());
            }
        },
        | PublicationKind::Book => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                })
                .is_none()
            {
                warnings.push("Publisher is missing.".to_string());
            }
            if format == CitationFormat::Ieee
                && meta
                    .and_then(|m: &AcademicMetadata| -> Option<&str> {
                        non_empty(m.location.as_ref())
                    })
                    .is_none()
            {
                warnings.push(
                    "IEEE recommends publisher location (City, Country)."
                        .to_string(),
                );
            }
        },
        | PublicationKind::Report => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.publisher.as_ref()) },
                    )
                })
                .is_none()
            {
                warnings.push(
                    "Issuing institution or publisher is missing.".to_string(),
                );
            }
        },
    }

    warnings
}

pub fn format_citation(
    book: &Book,
    format: CitationFormat,
) -> GeneratedCitation {
    let kind: PublicationKind = resolve_publication_kind(book);
    let warnings: Vec<String> = collect_warnings(book, kind, format);

    let (reference, in_text): (String, String) = match format {
        | CitationFormat::Apa => (to_apa(book, kind), in_text_apa(book)),
        | CitationFormat::Mla => (to_mla(book, kind), in_text_mla(book)),
        | CitationFormat::Chicago => {
            (to_chicago(book, kind), in_text_chicago(book))
        },
        | CitationFormat::Ieee => (to_ieee(book, kind), in_text_ieee(book)),
        | CitationFormat::Bibtex => {
            let key: String = bibtex_key(book);
            (
                to_bibtex(book, kind, &key),
                format!("\\cite{{{key}}}"),
            )
        },
    };

    GeneratedCitation {
        format,
        resolved_kind: kind,
        reference,
        in_text,
        warnings,
    }
}

// ---------- Author list formatters ----------

fn apa_authors(authors: &[ParsedName]) -> String {
    match authors.len() {
        | 0 => "Unknown".to_string(),
        | 1 => format_name_apa(&authors[0]),
        | 2 => format!(
            "{} & {}",
            format_name_apa(&authors[0]),
            format_name_apa(&authors[1])
        ),
        | 3..=20 => {
            let head: Vec<String> = authors[..authors.len() - 1]
                .iter()
                .map(format_name_apa)
                .collect();
            format!(
                "{}, & {}",
                head.join(", "),
                format_name_apa(&authors[authors.len() - 1])
            )
        },
        | _ => {
            let first_19: Vec<String> =
                authors[..19].iter().map(format_name_apa).collect();
            format!(
                "{}, ... {}",
                first_19.join(", "),
                format_name_apa(&authors[authors.len() - 1])
            )
        },
    }
}

fn apa_editors_in(editors: &[ParsedName]) -> String {
    if editors.is_empty() {
        return String::new();
    }
    let list: String = match editors.len() {
        | 1 => format_name_apa_editor(&editors[0]),
        | 2 => format!(
            "{} & {}",
            format_name_apa_editor(&editors[0]),
            format_name_apa_editor(&editors[1])
        ),
        | _ => {
            let head: Vec<String> = editors[..editors.len() - 1]
                .iter()
                .map(format_name_apa_editor)
                .collect();
            format!(
                "{}, & {}",
                head.join(", "),
                format_name_apa_editor(&editors[editors.len() - 1])
            )
        },
    };
    let label: &str = if editors.len() == 1 { "Ed." } else { "Eds." };
    format!("In {list} ({label}), ")
}

fn mla_authors(authors: &[ParsedName]) -> String {
    match authors.len() {
        | 0 => "Unknown".to_string(),
        | 1 => format_name_inverted_full(&authors[0]),
        | 2 => format!(
            "{}, and {}",
            format_name_inverted_full(&authors[0]),
            format_name_normal_full(&authors[1])
        ),
        | _ => format!(
            "{}, et al.",
            format_name_inverted_full(&authors[0])
        ),
    }
}

fn chicago_authors(authors: &[ParsedName]) -> String {
    match authors.len() {
        | 0 => "Unknown".to_string(),
        | 1 => format_name_inverted_full(&authors[0]),
        | 2 => format!(
            "{}, and {}",
            format_name_inverted_full(&authors[0]),
            format_name_normal_full(&authors[1])
        ),
        | 3..=6 => {
            let mut parts: Vec<String> =
                vec![format_name_inverted_full(&authors[0])];
            for a in &authors[1..authors.len() - 1] {
                parts.push(format_name_normal_full(a));
            }
            format!(
                "{}, and {}",
                parts.join(", "),
                format_name_normal_full(&authors[authors.len() - 1])
            )
        },
        | _ => {
            let mut parts: Vec<String> =
                vec![format_name_inverted_full(&authors[0])];
            for a in &authors[1..3] {
                parts.push(format_name_normal_full(a));
            }
            format!("{}, et al.", parts.join(", "))
        },
    }
}

fn ieee_authors(authors: &[ParsedName]) -> String {
    match authors.len() {
        | 0 => "Unknown".to_string(),
        | 1 => format_name_ieee(&authors[0]),
        | 2 => format!(
            "{} and {}",
            format_name_ieee(&authors[0]),
            format_name_ieee(&authors[1])
        ),
        | 3..=6 => {
            let head: Vec<String> = authors[..authors.len() - 1]
                .iter()
                .map(format_name_ieee)
                .collect();
            format!(
                "{}, and {}",
                head.join(", "),
                format_name_ieee(&authors[authors.len() - 1])
            )
        },
        | _ => format!("{} et al.", format_name_ieee(&authors[0])),
    }
}

// ---------- In-text citations ----------

fn in_text_apa(book: &Book) -> String {
    let authors: Vec<ParsedName> = parse_authors(book);
    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "n.d.".to_string() });

    let who: String = match authors.len() {
        | 0 => format!("\"{}\"", book.title),
        | 1 => authors[0].family.clone(),
        | 2 => format!("{} & {}", authors[0].family, authors[1].family),
        | _ => format!("{} et al.", authors[0].family),
    };
    format!("({who}, {year})")
}

fn in_text_mla(book: &Book) -> String {
    let authors: Vec<ParsedName> = parse_authors(book);
    let who: String = match authors.len() {
        | 0 => format!("\"{}\"", book.title),
        | 1 => authors[0].family.clone(),
        | 2 => format!("{} and {}", authors[0].family, authors[1].family),
        | _ => format!("{} et al.", authors[0].family),
    };
    let pages: Option<String> = book
        .academic_meta
        .as_ref()
        .and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.pages_range.as_ref())
        })
        .map(normalize_pages_en_dash);
    match pages {
        | Some(p) => format!("({who} {p})"),
        | None => format!("({who})"),
    }
}

fn in_text_chicago(book: &Book) -> String {
    let authors: Vec<ParsedName> = parse_authors(book);
    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "n.d.".to_string() });
    let who: String = match authors.len() {
        | 0 => format!("\"{}\"", book.title),
        | 1 => authors[0].family.clone(),
        | 2 => format!("{} and {}", authors[0].family, authors[1].family),
        | _ => format!("{} et al.", authors[0].family),
    };
    format!("({who} {year})")
}

fn in_text_ieee(book: &Book) -> String {
    let authors: Vec<ParsedName> = parse_authors(book);
    match authors.len() {
        | 0 => "[1]".to_string(),
        | 1 => format!("{} [1]", authors[0].family),
        | 2 => format!(
            "{} and {} [1]",
            authors[0].family, authors[1].family
        ),
        | _ => format!("{} et al. [1]", authors[0].family),
    }
}

// ---------- APA 7th ----------

fn to_apa(book: &Book, kind: PublicationKind) -> String {
    let authors: String = apa_authors(&parse_authors(book));
    let editors: Vec<ParsedName> = parse_editors(book);
    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "n.d.".to_string() });
    let meta: Option<&AcademicMetadata> = book.academic_meta.as_ref();

    let doi_or_url: String = meta
        .and_then(|m: &AcademicMetadata| -> Option<String> {
            non_empty(m.doi.as_ref())
                .map(|d: &str| -> String { format!(" https://doi.org/{d}") })
                .or_else(|| -> Option<String> {
                    non_empty(m.arxiv_id.as_ref()).map(|a: &str| -> String {
                        format!(" https://arxiv.org/abs/{}", clean_arxiv(a))
                    })
                })
                .or_else(|| -> Option<String> {
                    non_empty(m.url.as_ref())
                        .map(|u: &str| -> String { format!(" {u}") })
                })
        })
        .unwrap_or_default();

    match kind {
        | PublicationKind::JournalArticle => {
            let journal: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.journal.as_ref())
                });
            let vol: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.volume.as_ref())
                });
            let issue: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.issue.as_ref())
                });
            let pages: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .map(normalize_pages_en_dash);

            let mut parts: Vec<String> = Vec::new();
            if let Some(j) = journal {
                parts.push(j.to_string());
            }
            match (vol, issue) {
                | (Some(v), Some(i)) => parts.push(format!("{v}({i})")),
                | (Some(v), None) => parts.push(v.to_string()),
                | _ => {},
            }
            if let Some(p) = pages {
                parts.push(p);
            }
            let tail: String = if parts.is_empty() {
                String::new()
            } else {
                format!(" {}.", parts.join(", "))
            };
            format!(
                "{authors} ({year}). {}.{tail}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::ConferencePaper => {
            let conf: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.conference.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.book_title.as_ref()) },
                    )
                });
            let pages: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .map(|p: &str| -> String {
                    format!(" (pp. {})", normalize_pages_en_dash(p))
                });
            let publisher: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref()).or_else(
                        || -> Option<&str> {
                            non_empty(m.institution.as_ref())
                        },
                    )
                });

            let ed_prefix: String = if editors.is_empty() {
                "In ".to_string()
            } else {
                apa_editors_in(&editors)
            };
            let venue: String = match conf {
                | Some(c) => {
                    format!(" {ed_prefix}{c}{}.", pages.unwrap_or_default())
                },
                | None => String::new(),
            };
            let pub_part: String = publisher
                .map(|p: &str| -> String { format!(" {p}.") })
                .unwrap_or_default();
            format!(
                "{authors} ({year}). {}.{venue}{pub_part}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::Preprint => {
            let repo: &str = if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.arxiv_id.as_ref())
                })
                .is_some()
            {
                " arXiv."
            } else {
                ""
            };
            format!(
                "{authors} ({year}). {}.{repo}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::Thesis => {
            let degree: &str = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.degree.as_ref())
                })
                .unwrap_or("Thesis");
            let inst: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref())
                });
            let bracket: String = match inst {
                | Some(i) => format!(" [{degree}, {i}]."),
                | None => format!(" [{degree}]."),
            };
            format!(
                "{authors} ({year}). {}{bracket}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::BookChapter => {
            let parent: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.book_title.as_ref())
                });
            let ed_str: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.edition.as_ref())
                })
                .map(format_edition_ordinal);
            let pages: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .map(|p: &str| -> String {
                    format!("pp. {}", normalize_pages_en_dash(p))
                });
            let parens: Vec<String> =
                [ed_str, pages].into_iter().flatten().collect();
            let paren_str: String = if parens.is_empty() {
                String::new()
            } else {
                format!(" ({})", parens.join(", "))
            };
            let ed_prefix: String = if editors.is_empty() {
                "In ".to_string()
            } else {
                apa_editors_in(&editors)
            };
            let parent_part: String = parent
                .map(|b: &str| -> String {
                    format!(" {ed_prefix}{b}{paren_str}.")
                })
                .unwrap_or_default();
            let pub_part: String = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                })
                .map(|p: &str| -> String { format!(" {p}.") })
                .unwrap_or_default();
            format!(
                "{authors} ({year}). {}.{parent_part}{pub_part}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::Report => {
            let org: String = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.publisher.as_ref()) },
                    )
                })
                .map(|o: &str| -> String { format!(" {o}.") })
                .unwrap_or_default();
            format!(
                "{authors} ({year}). {}.{org}{doi_or_url}",
                book.title
            )
        },
        | PublicationKind::Book => {
            let ed_str: String = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.edition.as_ref())
                })
                .map(|e: &str| -> String {
                    format!(" ({})", format_edition_ordinal(e))
                })
                .unwrap_or_default();
            let pub_part: String = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                })
                .map(|p: &str| -> String { format!(" {p}.") })
                .unwrap_or_default();
            format!(
                "{authors} ({year}). {}{ed_str}.{pub_part}{doi_or_url}",
                book.title
            )
        },
    }
}

// ---------- MLA 9th ----------

fn to_mla(book: &Book, kind: PublicationKind) -> String {
    let authors: String = mla_authors(&parse_authors(book));
    let editors: Vec<String> = parse_editors(book)
        .iter()
        .map(format_name_normal_full)
        .collect();
    let meta: Option<&AcademicMetadata> = book.academic_meta.as_ref();

    let date_str: Option<String> = match (
        meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.month.as_ref())
        }),
        book.year,
    ) {
        | (Some(mo), Some(y)) => Some(format!("{mo} {y}")),
        | (None, Some(y)) => Some(y.to_string()),
        | _ => None,
    };

    let link: Option<String> =
        meta.and_then(|m: &AcademicMetadata| -> Option<String> {
            non_empty(m.doi.as_ref())
                .map(|d: &str| -> String { format!("https://doi.org/{d}") })
                .or_else(|| -> Option<String> {
                    non_empty(m.arxiv_id.as_ref()).map(|a: &str| -> String {
                        format!("https://arxiv.org/abs/{}", clean_arxiv(a))
                    })
                })
                .or_else(|| -> Option<String> {
                    non_empty(m.url.as_ref()).map(String::from)
                })
        });

    if kind == PublicationKind::Thesis {
        let mut out: String = format!("{authors}. \"{}\".", book.title);
        if let Some(y) = book.year {
            out.push_str(&format!(" {y}."));
        }
        let mut tail: Vec<String> = Vec::new();
        if let Some(inst) =
            meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                non_empty(m.institution.as_ref())
            })
        {
            tail.push(inst.to_string());
        }
        if let Some(deg) =
            meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                non_empty(m.degree.as_ref())
            })
        {
            tail.push(deg.to_string());
        }
        if !tail.is_empty() {
            out.push_str(&format!(" {}.", tail.join(", ")));
        }
        if let Some(l) = link {
            out.push_str(&format!(" {l}."));
        }
        return out;
    }

    let is_standalone: bool = matches!(
        kind,
        PublicationKind::Book | PublicationKind::Report
    );
    let title_part: String = if is_standalone {
        format!("{}.", book.title)
    } else {
        format!("\"{}.\"", book.title)
    };

    let mut segs: Vec<String> = Vec::new();

    match kind {
        | PublicationKind::JournalArticle => {
            if let Some(j) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.journal.as_ref())
                })
            {
                segs.push(j.to_string());
            }
        },
        | PublicationKind::ConferencePaper => {
            if let Some(c) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.conference.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.book_title.as_ref()) },
                    )
                })
            {
                segs.push(c.to_string());
            }
        },
        | PublicationKind::BookChapter => {
            if let Some(b) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.book_title.as_ref())
                })
            {
                segs.push(b.to_string());
            }
        },
        | PublicationKind::Preprint => {
            if meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.arxiv_id.as_ref())
                })
                .is_some()
            {
                segs.push("arXiv".to_string());
            }
        },
        | _ => {},
    }

    if !editors.is_empty() {
        segs.push(format!("edited by {}", editors.join(", ")));
    }
    if let Some(ed) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
        non_empty(m.edition.as_ref())
    }) {
        segs.push(format_edition_ordinal(ed));
    }
    if let Some(v) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
        non_empty(m.volume.as_ref())
    }) {
        segs.push(format!("vol. {v}"));
    }
    if let Some(i) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
        non_empty(m.issue.as_ref())
    }) {
        segs.push(format!("no. {i}"));
    }
    if !matches!(
        kind,
        PublicationKind::JournalArticle | PublicationKind::Preprint
    ) {
        if let Some(p) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.publisher.as_ref()).or_else(|| -> Option<&str> {
                non_empty(m.institution.as_ref())
            })
        }) {
            segs.push(p.to_string());
        }
    }
    if let Some(d) = date_str {
        segs.push(d);
    }
    if kind == PublicationKind::ConferencePaper {
        if let Some(loc) =
            meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                non_empty(m.location.as_ref())
            })
        {
            segs.push(loc.to_string());
        }
    }
    if let Some(pages) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
        non_empty(m.pages_range.as_ref())
    }) {
        segs.push(format!("pp. {}", normalize_pages_en_dash(pages)));
    }
    if let Some(l) = link {
        segs.push(l);
    }
    if let Some(acc) = meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
        non_empty(m.accessed_date.as_ref())
    }) {
        segs.push(format!("Accessed {acc}"));
    }

    if segs.is_empty() {
        format!("{authors}. {title_part}")
    } else {
        format!("{authors}. {title_part} {}.", segs.join(", "))
    }
}

// ---------- Chicago 18th (Notes & Bibliography) ----------

fn to_chicago(book: &Book, kind: PublicationKind) -> String {
    let authors: String = chicago_authors(&parse_authors(book));
    let editors: Vec<String> = parse_editors(book)
        .iter()
        .map(format_name_normal_full)
        .collect();
    let meta: Option<&AcademicMetadata> = book.academic_meta.as_ref();

    let date_str: Option<String> = match (
        meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.month.as_ref())
        }),
        book.year,
    ) {
        | (Some(mo), Some(y)) => Some(format!("{mo} {y}")),
        | (None, Some(y)) => Some(y.to_string()),
        | _ => None,
    };

    let link: Option<String> =
        meta.and_then(|m: &AcademicMetadata| -> Option<String> {
            non_empty(m.doi.as_ref())
                .map(|d: &str| -> String { format!("https://doi.org/{d}") })
                .or_else(|| -> Option<String> {
                    non_empty(m.arxiv_id.as_ref()).map(|a: &str| -> String {
                        format!("https://arxiv.org/abs/{}", clean_arxiv(a))
                    })
                })
                .or_else(|| -> Option<String> {
                    non_empty(m.url.as_ref()).map(String::from)
                })
        });

    let mut sentences: Vec<String> = vec![format!("{authors}.")];

    match kind {
        | PublicationKind::JournalArticle => {
            sentences.push(format!("\"{}.\"", book.title));
            let mut pub_head: String = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.journal.as_ref())
                })
                .unwrap_or("")
                .to_string();
            if let Some(v) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.volume.as_ref())
                })
            {
                if !pub_head.is_empty() {
                    pub_head.push(' ');
                }
                pub_head.push_str(v);
            }
            if let Some(i) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.issue.as_ref())
                })
            {
                pub_head.push_str(&format!(", no. {i}"));
            }
            if let Some(d) = date_str {
                if !pub_head.is_empty() {
                    pub_head.push(' ');
                }
                pub_head.push_str(&format!("({d})"));
            }
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
            {
                pub_head.push_str(&format!(": {}", normalize_pages_en_dash(p)));
            }
            if !pub_head.is_empty() {
                sentences.push(format!("{pub_head}."));
            }
        },
        | PublicationKind::ConferencePaper => {
            sentences.push(format!("\"{}.\"", book.title));
            let conf: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.conference.as_ref())
                });
            let pub_name: Option<&str> =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                });
            let pages: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .map(normalize_pages_en_dash);

            if pub_name.is_some() || pages.is_some() {
                let mut in_clause: Vec<String> = Vec::new();
                if let Some(c) = conf {
                    in_clause.push(format!("In {c}"));
                }
                if !editors.is_empty() {
                    in_clause.push(format!("edited by {}", editors.join(", ")));
                }
                if let Some(p) = pages {
                    in_clause.push(p);
                }
                if !in_clause.is_empty() {
                    sentences.push(format!("{}.", in_clause.join(", ")));
                }
                let mut tail: Vec<String> = Vec::new();
                if let Some(p) = pub_name {
                    tail.push(p.to_string());
                }
                if let Some(y) = book.year {
                    tail.push(y.to_string());
                }
                if !tail.is_empty() {
                    sentences.push(format!("{}.", tail.join(", ")));
                }
            } else {
                let mut parts: Vec<String> = Vec::new();
                if let Some(c) = conf {
                    parts.push(format!("Paper presented at {c}"));
                }
                if let Some(loc) =
                    meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                        non_empty(m.location.as_ref())
                    })
                {
                    parts.push(loc.to_string());
                }
                if let Some(d) = date_str {
                    parts.push(d);
                }
                if !parts.is_empty() {
                    sentences.push(format!("{}.", parts.join(", ")));
                }
            }
        },
        | PublicationKind::Preprint => {
            sentences.push(format!("\"{}.\"", book.title));
            let mut parts: Vec<String> = vec!["Preprint".to_string()];
            if let Some(a) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.arxiv_id.as_ref())
                })
            {
                parts.push(format!("arXiv:{}", clean_arxiv(a)));
            }
            if let Some(d) = date_str {
                parts.push(d);
            }
            sentences.push(format!("{}.", parts.join(", ")));
        },
        | PublicationKind::Thesis => {
            sentences.push(format!("\"{}.\"", book.title));
            let mut parts: Vec<String> = Vec::new();
            parts.push(
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.degree.as_ref())
                })
                .unwrap_or("PhD diss.")
                .to_string(),
            );
            if let Some(inst) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref())
                })
            {
                parts.push(inst.to_string());
            }
            if let Some(y) = book.year {
                parts.push(y.to_string());
            }
            sentences.push(format!("{}.", parts.join(", ")));
        },
        | PublicationKind::BookChapter => {
            sentences.push(format!("\"{}.\"", book.title));
            let mut in_parts: Vec<String> = Vec::new();
            if let Some(b) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.book_title.as_ref())
                })
            {
                in_parts.push(format!("In {b}"));
            }
            if !editors.is_empty() {
                in_parts.push(format!("edited by {}", editors.join(", ")));
            }
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
            {
                in_parts.push(normalize_pages_en_dash(p));
            }
            if !in_parts.is_empty() {
                sentences.push(format!("{}.", in_parts.join(", ")));
            }
            let mut pub_parts: Vec<String> = Vec::new();
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref())
                })
            {
                pub_parts.push(p.to_string());
            }
            if let Some(y) = book.year {
                pub_parts.push(y.to_string());
            }
            if !pub_parts.is_empty() {
                sentences.push(format!("{}.", pub_parts.join(", ")));
            }
        },
        | PublicationKind::Book | PublicationKind::Report => {
            sentences.push(format!("{}.", book.title));
            if !editors.is_empty() {
                sentences.push(format!("Edited by {}.", editors.join(", ")));
            }
            if let Some(ed) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.edition.as_ref())
                })
            {
                sentences.push(format!("{}.", format_edition_ordinal(ed)));
            }
            let mut pub_parts: Vec<String> = Vec::new();
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.publisher.as_ref()).or_else(
                        || -> Option<&str> {
                            non_empty(m.institution.as_ref())
                        },
                    )
                })
            {
                pub_parts.push(p.to_string());
            }
            if let Some(y) = book.year {
                pub_parts.push(y.to_string());
            }
            if !pub_parts.is_empty() {
                sentences.push(format!("{}.", pub_parts.join(", ")));
            }
        },
    }

    if let Some(l) = link {
        // Chicago 18th omits trailing period after URLs/DOIs
        sentences.push(l);
    }

    sentences.join(" ")
}

// ---------- IEEE (2025 Reference Guide v3.28) ----------

fn to_ieee(book: &Book, kind: PublicationKind) -> String {
    let authors: String = ieee_authors(&parse_authors(book));
    let editors: Vec<String> =
        parse_editors(book).iter().map(format_name_ieee).collect();
    let meta: Option<&AcademicMetadata> = book.academic_meta.as_ref();

    let date_str: Option<String> = match (
        meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.month.as_ref())
        }),
        book.year,
    ) {
        | (Some(mo), Some(y)) => Some(format!("{mo} {y}")),
        | (None, Some(y)) => Some(y.to_string()),
        | _ => None,
    };

    let doi_part: Option<String> = meta
        .and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.doi.as_ref())
        })
        .map(|d: &str| -> String { format!("doi: {d}") });

    let online_part: Option<String> = meta
        .and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.url.as_ref())
        })
        .map(|u: &str| -> String {
            match meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                non_empty(m.accessed_date.as_ref())
            }) {
                | Some(acc) => {
                    format!(" [Online]. Available: {u} (accessed {acc}).")
                },
                | None => format!(" [Online]. Available: {u}"),
            }
        });

    match kind {
        | PublicationKind::JournalArticle => {
            let mut parts: Vec<String> =
                vec![authors, format!("\"{},\"", book.title)];
            if let Some(j) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.journal.as_ref())
                })
            {
                parts.push(j.to_string());
            }
            if let Some(v) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.volume.as_ref())
                })
            {
                parts.push(format!("vol. {v}"));
            }
            if let Some(i) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.issue.as_ref())
                })
            {
                parts.push(format!("no. {i}"));
            }
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
            {
                parts.push(format!("pp. {}", normalize_pages_en_dash(p)));
            }
            if let Some(d) = date_str {
                parts.push(d);
            }
            if let Some(doi) = doi_part {
                parts.push(doi);
            }
            let head: String = format!("[1] {}, {}", parts[0], parts[1]);
            let rest: String = if parts.len() > 2 {
                format!(" {}.", parts[2..].join(", "))
            } else {
                ".".to_string()
            };
            format!("{head}{rest}{}", online_part.unwrap_or_default())
        },
        | PublicationKind::ConferencePaper => {
            let mut tail: Vec<String> = Vec::new();
            if let Some(c) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.conference.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.book_title.as_ref()) },
                    )
                })
            {
                let lower: String = c.to_ascii_lowercase();
                if lower.starts_with("proc.")
                    || lower.starts_with("proceedings")
                {
                    tail.push(format!("in {c}"));
                } else {
                    tail.push(format!("in Proc. {c}"));
                }
            }
            if !editors.is_empty() {
                let ed_label: &str =
                    if editors.len() == 1 { "Ed." } else { "Eds." };
                tail.push(format!("{}, {ed_label}", editors.join(", ")));
            }
            if let Some(loc) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.location.as_ref())
                })
            {
                tail.push(loc.to_string());
            }
            if let Some(d) = date_str {
                tail.push(d);
            }
            if let Some(p) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
            {
                tail.push(format!("pp. {}", normalize_pages_en_dash(p)));
            }
            if let Some(doi) = doi_part {
                tail.push(doi);
            }
            let body: String = if tail.is_empty() {
                format!("[1] {authors}, \"{}\".", book.title)
            } else {
                format!(
                    "[1] {authors}, \"{},\" {}.",
                    book.title,
                    tail.join(", ")
                )
            };
            format!("{body}{}", online_part.unwrap_or_default())
        },
        | PublicationKind::Preprint => {
            let mut tail: Vec<String> = Vec::new();
            if let Some(y) = book.year {
                tail.push(y.to_string());
            }
            if let Some(a) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.arxiv_id.as_ref())
                })
            {
                tail.push(format!("arXiv:{}", clean_arxiv(a)));
            }
            if let Some(doi) = doi_part {
                tail.push(doi);
            }
            let body: String = if tail.is_empty() {
                format!("[1] {authors}, \"{}\".", book.title)
            } else {
                format!(
                    "[1] {authors}, \"{},\" {}.",
                    book.title,
                    tail.join(", ")
                )
            };
            format!("{body}{}", online_part.unwrap_or_default())
        },
        | PublicationKind::Thesis => {
            let mut tail: Vec<String> = vec![meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.degree.as_ref())
                })
                .unwrap_or("Ph.D. dissertation")
                .to_string()];
            if let Some(dept) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.department.as_ref())
                })
            {
                tail.push(dept.to_string());
            }
            if let Some(inst) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref())
                })
            {
                tail.push(inst.to_string());
            }
            if let Some(loc) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.location.as_ref())
                })
            {
                tail.push(loc.to_string());
            }
            if let Some(y) = book.year {
                tail.push(y.to_string());
            }
            format!(
                "[1] {authors}, \"{},\" {}.{}",
                book.title,
                tail.join(", "),
                online_part.unwrap_or_default()
            )
        },
        | PublicationKind::BookChapter => {
            let mut head_tail: Vec<String> = Vec::new();
            if let Some(b) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.book_title.as_ref())
                })
            {
                head_tail.push(format!("in {b}"));
            }
            if !editors.is_empty() {
                let ed_label: &str =
                    if editors.len() == 1 { "Ed." } else { "Eds." };
                head_tail.push(format!("{}, {ed_label}", editors.join(", ")));
            }
            if let Some(ed) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.edition.as_ref())
                })
            {
                head_tail.push(format_edition_ordinal(ed));
            }
            let pub_block: String = ieee_publisher_block(meta, book.year);
            let pages: Option<String> = meta
                .and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.pages_range.as_ref())
                })
                .map(|p: &str| -> String {
                    format!(", pp. {}", normalize_pages_en_dash(p))
                });
            let doi_suffix: String = doi_part
                .map(|d: String| -> String { format!(", {d}") })
                .unwrap_or_default();
            let first: String = if head_tail.is_empty() {
                format!("[1] {authors}, \"{}\".", book.title)
            } else {
                format!(
                    "[1] {authors}, \"{},\" {}.",
                    book.title,
                    head_tail.join(", ")
                )
            };
            format!(
                "{first} {pub_block}{}{doi_suffix}.{}",
                pages.unwrap_or_default(),
                online_part.unwrap_or_default()
            )
        },
        | PublicationKind::Report => {
            let mut tail: Vec<String> = Vec::new();
            if let Some(inst) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.institution.as_ref()).or_else(
                        || -> Option<&str> { non_empty(m.publisher.as_ref()) },
                    )
                })
            {
                tail.push(inst.to_string());
            }
            if let Some(loc) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.location.as_ref())
                })
            {
                tail.push(loc.to_string());
            }
            tail.push("Tech. Rep.".to_string());
            if let Some(d) = date_str {
                tail.push(d);
            }
            format!(
                "[1] {authors}, \"{},\" {}.{}",
                book.title,
                tail.join(", "),
                online_part.unwrap_or_default()
            )
        },
        | PublicationKind::Book => {
            let mut title_parts: Vec<String> = vec![book.title.clone()];
            if let Some(ed) =
                meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
                    non_empty(m.edition.as_ref())
                })
            {
                title_parts.push(format_edition_ordinal(ed));
            }
            let pub_block: String = ieee_publisher_block(meta, book.year);
            let doi_suffix: String = doi_part
                .map(|d: String| -> String { format!(", {d}") })
                .unwrap_or_default();
            if pub_block.is_empty() {
                format!(
                    "[1] {authors}, {}{doi_suffix}.{}",
                    title_parts.join(", "),
                    online_part.unwrap_or_default()
                )
            } else {
                format!(
                    "[1] {authors}, {}. {pub_block}{doi_suffix}.{}",
                    title_parts.join(", "),
                    online_part.unwrap_or_default()
                )
            }
        },
    }
}

fn ieee_publisher_block(
    meta: Option<&AcademicMetadata>,
    year: Option<i32>,
) -> String {
    let loc: Option<&str> =
        meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.location.as_ref())
        });
    let publisher: Option<&str> =
        meta.and_then(|m: &AcademicMetadata| -> Option<&str> {
            non_empty(m.publisher.as_ref())
        });

    let pub_prefix: String = match (loc, publisher) {
        | (Some(l), Some(p)) => format!("{l}: {p}"),
        | (None, Some(p)) => p.to_string(),
        | (Some(l), None) => l.to_string(),
        | (None, None) => String::new(),
    };

    match (pub_prefix.is_empty(), year) {
        | (false, Some(y)) => format!("{pub_prefix}, {y}"),
        | (false, None) => pub_prefix,
        | (true, Some(y)) => y.to_string(),
        | (true, None) => String::new(),
    }
}

// ---------- BibTeX ----------

fn bibtex_key(book: &Book) -> String {
    let surname: String = parse_authors(book)
        .first()
        .map(|n: &ParsedName| -> String {
            n.family
                .chars()
                .filter(|c: &char| -> bool { c.is_ascii_alphanumeric() })
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|s: &String| -> bool { !s.is_empty() })
        .unwrap_or_else(|| -> String { "anon".to_string() });

    let year: String = book
        .year
        .map(|y: i32| -> String { y.to_string() })
        .unwrap_or_else(|| -> String { "nd".to_string() });

    format!(
        "{surname}{year}_{}",
        &book.id[..6.min(book.id.len())]
    )
}

fn to_bibtex(book: &Book, kind: PublicationKind, key: &str) -> String {
    let entry_type: &str = match kind {
        | PublicationKind::JournalArticle => "article",
        | PublicationKind::ConferencePaper => "inproceedings",
        | PublicationKind::BookChapter => "incollection",
        | PublicationKind::Thesis => "phdthesis",
        | PublicationKind::Report => "techreport",
        | PublicationKind::Preprint => "misc",
        | PublicationKind::Book => "book",
    };

    let editors: Vec<String> = book
        .contributors
        .iter()
        .filter(|c: &&Contributor| -> bool {
            c.role == ContributorRole::Editor
        })
        .map(|c: &Contributor| -> String { c.name.trim().to_string() })
        .filter(|s: &String| -> bool { !s.is_empty() })
        .collect();

    let mut fields: Vec<String> = vec![format!("  title = {{{}}}", book.title)];

    if !book.authors.is_empty() {
        fields.push(format!(
            "  author = {{{}}}",
            book.authors.join(" and ")
        ));
    }
    if !editors.is_empty() {
        fields.push(format!(
            "  editor = {{{}}}",
            editors.join(" and ")
        ));
    }
    if let Some(year) = book.year {
        fields.push(format!("  year = {{{year}}}"));
    }

    if let Some(meta) = &book.academic_meta {
        if let Some(mo) = non_empty(meta.month.as_ref()) {
            fields.push(format!("  month = {{{mo}}}"));
        }
        if let Some(j) = non_empty(meta.journal.as_ref()) {
            fields.push(format!("  journal = {{{j}}}"));
        }
        if let Some(bt) = non_empty(meta.conference.as_ref())
            .or_else(|| -> Option<&str> { non_empty(meta.book_title.as_ref()) })
        {
            fields.push(format!("  booktitle = {{{bt}}}"));
        }
        if let Some(v) = non_empty(meta.volume.as_ref()) {
            fields.push(format!("  volume = {{{v}}}"));
        }
        if let Some(i) = non_empty(meta.issue.as_ref()) {
            fields.push(format!("  number = {{{i}}}"));
        }
        if let Some(p) = non_empty(meta.pages_range.as_ref()) {
            fields.push(format!("  pages = {{{}}}", p.replace('–', "--")));
        }
        if let Some(ed) = non_empty(meta.edition.as_ref()) {
            fields.push(format!("  edition = {{{ed}}}"));
        }
        if let Some(pub_name) = non_empty(meta.publisher.as_ref()) {
            fields.push(format!("  publisher = {{{pub_name}}}"));
        }
        if let Some(loc) = non_empty(meta.location.as_ref()) {
            fields.push(format!("  address = {{{loc}}}"));
        }
        if let Some(inst) = non_empty(meta.institution.as_ref()) {
            let field_name: &str = if kind == PublicationKind::Thesis {
                "school"
            } else {
                "institution"
            };
            fields.push(format!("  {field_name} = {{{inst}}}"));
        }
        if let Some(deg) = non_empty(meta.degree.as_ref()) {
            fields.push(format!("  type = {{{deg}}}"));
        }
        if let Some(arxiv) = non_empty(meta.arxiv_id.as_ref()) {
            fields.push(format!("  eprint = {{{}}}", clean_arxiv(arxiv)));
            fields.push("  archivePrefix = {arXiv}".to_string());
        }
        if let Some(doi) = non_empty(meta.doi.as_ref()) {
            fields.push(format!("  doi = {{{doi}}}"));
        }
        if let Some(isbn) = non_empty(meta.isbn.as_ref()) {
            fields.push(format!("  isbn = {{{isbn}}}"));
        }
        if let Some(issn) = non_empty(meta.issn.as_ref()) {
            fields.push(format!("  issn = {{{issn}}}"));
        }
        if let Some(url) = non_empty(meta.url.as_ref()) {
            fields.push(format!("  url = {{{url}}}"));
        }
    }

    format!(
        "@{entry_type}{{{key},\n{}\n}}",
        fields.join(",\n")
    )
}
