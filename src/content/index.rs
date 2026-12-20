//! Listing of entries and single pages, read from disk on every call.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::contract::{ContentType, Single, Sort};

use super::ContentError;
use super::document::{Document, FrontMatterFormat};
use super::text::fold;

/// File holding an entry inside its folder.
pub const ENTRY_FILE: &str = "index.md";

/// An entry of a content type, as shown in lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryInfo {
    /// Folder name.
    pub slug: String,
    /// Title, or the slug when there is none.
    pub title: String,
    /// Date as written (`AAAA-MM-JJ…`), if any.
    pub date: Option<String>,
    pub draft: bool,
    pub weight: Option<i64>,
    /// Why the entry cannot be edited here, if it cannot.
    pub problem: Option<String>,
}

impl EntryInfo {
    pub fn editable(&self) -> bool {
        self.problem.is_none()
    }
}

/// A single page, as shown in lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleInfo {
    pub id: String,
    pub label: String,
    pub exists: bool,
    pub title: Option<String>,
    pub problem: Option<String>,
}

/// Why a document cannot be edited, if it cannot.
pub fn edit_problem(format: FrontMatterFormat) -> Option<String> {
    match format {
        FrontMatterFormat::Yaml | FrontMatterFormat::None => None,
        FrontMatterFormat::Toml => Some(
            "Non modifiable ici : l'en-tête de ce fichier est écrit en TOML, un format qu'Esquisse ne modifie pas (seul le YAML est pris en charge)."
                .to_string(),
        ),
        FrontMatterFormat::Json => Some(
            "Non modifiable ici : l'en-tête de ce fichier est écrit en JSON, un format qu'Esquisse ne modifie pas (seul le YAML est pris en charge)."
                .to_string(),
        ),
    }
}

/// Path of the folder of `slug` in a type, if `slug` is a valid existing
/// entry name: a direct sub-folder of the type folder, not excluded, not
/// starting with `_` or `.`, containing `index.md`.
pub fn entry_dir(site: &Path, ct: &ContentType, slug: &str) -> Option<PathBuf> {
    if !is_entry_name(ct, slug) {
        return None;
    }
    let dir = site.join(&ct.folder).join(slug);
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    if meta.is_dir() && dir.join(ENTRY_FILE).is_file() {
        Some(dir)
    } else {
        None
    }
}

/// Whether `name` may be an entry folder of `ct` (syntax only).
pub fn is_entry_name(ct: &ContentType, name: &str) -> bool {
    crate::contract::is_plain_name(name)
        && !name.starts_with(['_', '.'])
        && !ct.exclude.iter().any(|e| e == name)
}

/// One entry, if its folder exists (title, date…).
pub fn entry_info(site: &Path, ct: &ContentType, slug: &str) -> Option<EntryInfo> {
    let dir = entry_dir(site, ct, slug)?;
    Some(read_entry(&dir.join(ENTRY_FILE), slug.to_string()))
}

/// Lists the entries of a type, sorted as the contract asks.
pub fn list_entries(site: &Path, ct: &ContentType) -> Result<Vec<EntryInfo>, ContentError> {
    let folder = site.join(&ct.folder);
    let read = std::fs::read_dir(&folder).map_err(|source| ContentError::Read {
        path: folder.clone(),
        source,
    })?;
    let mut entries = Vec::new();
    for item in read {
        let item = item.map_err(|source| ContentError::Read {
            path: folder.clone(),
            source,
        })?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        // Symbolic links are skipped: they could lead outside the site.
        let Ok(ty) = item.file_type() else { continue };
        if !ty.is_dir() || !is_entry_name(ct, &name) {
            continue;
        }
        let file = item.path().join(ENTRY_FILE);
        if !file.is_file() {
            continue;
        }
        entries.push(read_entry(&file, name));
    }
    sort_entries(&mut entries, ct.sort);
    Ok(entries)
}

fn read_entry(file: &Path, slug: String) -> EntryInfo {
    let raw = match std::fs::read_to_string(file) {
        Ok(raw) => raw,
        Err(e) => {
            return EntryInfo {
                title: slug.clone(),
                slug,
                date: None,
                draft: false,
                weight: None,
                problem: Some(format!("Fichier illisible : {e}")),
            };
        }
    };
    match Document::parse(raw) {
        Ok(doc) => {
            let s = doc.summary();
            EntryInfo {
                title: s
                    .title
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| slug.clone()),
                slug,
                date: s.date,
                draft: s.draft,
                weight: s.weight,
                problem: edit_problem(doc.format()),
            }
        }
        Err(e) => EntryInfo {
            title: slug.clone(),
            slug,
            date: None,
            draft: false,
            weight: None,
            problem: Some(format!("Non modifiable ici : {e}.")),
        },
    }
}

/// `AAAA-MM-JJ` prefix of a date, used for sorting and display.
pub fn date_key(date: &Option<String>) -> Option<&str> {
    date.as_deref()
        .filter(|d| d.len() >= 10 && d.is_char_boundary(10))
        .map(|d| &d[..10])
        .filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
}

fn by_title(a: &EntryInfo, b: &EntryInfo) -> Ordering {
    fold(&a.title)
        .cmp(&fold(&b.title))
        .then_with(|| a.slug.cmp(&b.slug))
}

fn sort_entries(entries: &mut [EntryInfo], sort: Sort) {
    match sort {
        Sort::Title => entries.sort_by(by_title),
        Sort::Weight => entries.sort_by(|a, b| match (a.weight, b.weight) {
            (Some(x), Some(y)) => x.cmp(&y).then_with(|| by_title(a, b)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => by_title(a, b),
        }),
        Sort::DateDesc | Sort::DateAsc => entries.sort_by(|a, b| {
            match (date_key(&a.date), date_key(&b.date)) {
                (Some(x), Some(y)) => {
                    let o = if sort == Sort::DateDesc {
                        y.cmp(x)
                    } else {
                        x.cmp(y)
                    };
                    o.then_with(|| by_title(a, b))
                }
                // Undated entries last.
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => by_title(a, b),
            }
        }),
    }
}

/// Reads the state of a single page.
pub fn single_info(site: &Path, single: &Single) -> SingleInfo {
    let path = site.join(&single.file);
    let mut info = SingleInfo {
        id: single.id.clone(),
        label: single.label.clone(),
        exists: path.is_file(),
        title: None,
        problem: None,
    };
    if !info.exists {
        // Not a problem: the page can be created from the interface.
        return info;
    }
    match std::fs::read_to_string(&path).map_err(|e| e.to_string()) {
        Ok(raw) => match Document::parse(raw) {
            Ok(doc) => {
                info.title = doc.summary().title;
                info.problem = edit_problem(doc.format());
            }
            Err(e) => info.problem = Some(format!("Non modifiable ici : {e}.")),
        },
        Err(e) => info.problem = Some(format!("Fichier illisible : {e}")),
    }
    info
}
