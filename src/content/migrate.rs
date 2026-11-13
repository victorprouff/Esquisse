//! `esquisse migrate-photos`: fills the `photos` field of existing entries
//! from the images of their folder (theme « galerie » migration).
//!
//! Order = file name order (what the theme showed before). Titles and
//! captions are taken from `resources` (Hugo page resources metadata),
//! which is left untouched: nothing is ever lost.

use std::path::{Path, PathBuf};

use serde_yaml_ng::Value;

use super::ContentError;
use super::document::Document;
use super::index::{ENTRY_FILE, list_entries};
use super::photos::{self, Photo, folder_images};
use super::write::write_atomic;
use crate::contract::Contract;

/// What the migration did, entry by entry.
#[derive(Debug, Default)]
pub struct Report {
    pub lines: Vec<String>,
    /// Files written (or that would be, with `dry_run`).
    pub changed: Vec<PathBuf>,
}

/// Simple glob: `*` (any run of characters, `/` excluded) and `?`.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && n[0] != '/' && go(p, &n[1..])),
            (Some('?'), Some(c)) if *c != '/' => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    go(&p, &n)
}

/// Title and caption of `name` according to `resources` (first matching
/// entry that defines each of them, as Hugo does).
fn from_resources(doc: &Document, name: &str) -> (String, String) {
    let mut title = String::new();
    let mut caption = String::new();
    let Some(Value::Sequence(items)) = doc.get(&["resources"]) else {
        return (title, caption);
    };
    for item in items {
        let Some(src) = item.get("src").and_then(Value::as_str) else {
            continue;
        };
        if !glob_match(src, name) {
            continue;
        }
        if title.is_empty() {
            if let Some(t) = item.get("title").and_then(Value::as_str) {
                title = t.to_string();
            }
        }
        if caption.is_empty() {
            if let Some(c) = item
                .get("params")
                .and_then(|p| p.get("caption"))
                .and_then(Value::as_str)
            {
                caption = c.to_string();
            }
        }
    }
    (title, caption)
}

/// Migrates every entry of every type with `photos = true`.
pub fn migrate_photos(
    site: &Path,
    contract: &Contract,
    dry_run: bool,
) -> Result<Report, ContentError> {
    let mut report = Report::default();
    for ct in contract.types.iter().filter(|t| t.photos) {
        for entry in list_entries(site, ct)? {
            let dir = site.join(&ct.folder).join(&entry.slug);
            let rel = Path::new(&ct.folder).join(&entry.slug).join(ENTRY_FILE);
            let shown = rel.display();
            let images = folder_images(&dir);
            if images.is_empty() {
                continue;
            }
            if let Some(problem) = &entry.problem {
                report
                    .lines
                    .push(format!("{shown} : ignorée — {problem} À migrer à la main."));
                continue;
            }
            let path = site.join(&rel);
            let raw = std::fs::read_to_string(&path).map_err(|source| ContentError::Read {
                path: path.clone(),
                source,
            })?;
            let mut doc = Document::parse(raw.clone())?;
            if doc.get(&["photos"]).is_some() {
                report.lines.push(format!("{shown} : déjà migrée."));
                continue;
            }
            let (mut titles, mut captions) = (0, 0);
            let list: Vec<Photo> = images
                .iter()
                .map(|name| {
                    let (title, caption) = from_resources(&doc, name);
                    titles += usize::from(!title.is_empty());
                    captions += usize::from(!caption.is_empty());
                    Photo {
                        title,
                        caption,
                        ..Photo::new(name.clone())
                    }
                })
                .collect();
            let cover = photos::read_cover(&doc);
            photos::write(&mut doc, &list, cover.as_deref())?;
            if doc.as_str() == raw {
                continue;
            }
            let mut line = format!("{shown} : {} photo(s)", list.len());
            if titles + captions > 0 {
                line.push_str(&format!(
                    ", {titles} titre(s) et {captions} légende(s) repris de « resources » (laissée en place)"
                ));
            }
            report.lines.push(line + ".");
            if !dry_run {
                write_atomic(&path, doc.as_str())?;
            }
            report.changed.push(rel);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("photo-*.jpg", "photo-01.jpg"));
        assert!(glob_match("*", "a.jpg"));
        assert!(glob_match("photo-0?.JPG", "photo-01.jpg"));
        assert!(!glob_match("photo-*.jpg", "dossier/photo-01.jpg"));
        assert!(!glob_match("a.jpg", "b.jpg"));
    }
}
