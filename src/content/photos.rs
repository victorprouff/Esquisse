//! The `photos` and `cover` keys of an entry (types with `photos = true`).
//!
//! `photos` is the single source of truth of what the theme publishes: an
//! ordered list of tables with `src`, and optional `title` and `caption`.
//! Keys Esquisse does not manage inside a photo (e.g. `alt`) are kept.

use serde_yaml_ng::Value;

use super::ContentError;
use super::document::{Document, YamlValue};

/// One photo of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Photo {
    /// File name, relative to the entry folder.
    pub src: String,
    pub title: String,
    pub caption: String,
    /// Other keys of the table, kept as they are (in order).
    pub extra: Vec<(String, Value)>,
}

impl Photo {
    pub fn new(src: impl Into<String>) -> Photo {
        Photo {
            src: src.into(),
            title: String::new(),
            caption: String::new(),
            extra: Vec::new(),
        }
    }
}

/// Reads `photos`. A missing or null key is an empty list; anything that is
/// not a list of tables with a string `src` is reported (the photo manager
/// is then read-only for this entry).
pub fn read(doc: &Document) -> Result<Vec<Photo>, String> {
    let Some(value) = doc.get(&["photos"]) else {
        return Ok(Vec::new());
    };
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Sequence(items) => items,
        _ => return Err("« photos » n'est pas une liste".to_string()),
    };
    let mut photos = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let Value::Mapping(map) = item else {
            return Err(format!(
                "la photo n° {} n'est pas une table « src: … »",
                i + 1
            ));
        };
        let mut photo = Photo::new(String::new());
        let mut has_src = false;
        for (k, v) in map {
            let Some(key) = k.as_str() else {
                return Err(format!(
                    "la photo n° {} a une clé qui n'est pas un texte",
                    i + 1
                ));
            };
            let text = || match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                Value::Bool(b) => Some(b.to_string()),
                Value::Null => Some(String::new()),
                _ => None,
            };
            match key {
                "src" => match v {
                    Value::String(s) if is_safe_src(s) => {
                        photo.src = s.clone();
                        has_src = true;
                    }
                    _ => return Err(format!("la photo n° {} a un « src » invalide", i + 1)),
                },
                "title" => match text() {
                    Some(t) => photo.title = t,
                    None => photo.extra.push((key.to_string(), v.clone())),
                },
                "caption" => match text() {
                    Some(t) => photo.caption = t,
                    None => photo.extra.push((key.to_string(), v.clone())),
                },
                _ => photo.extra.push((key.to_string(), v.clone())),
            }
        }
        if !has_src {
            return Err(format!("la photo n° {} n'a pas de « src »", i + 1));
        }
        photos.push(photo);
    }
    Ok(photos)
}

/// A photo file name: a single path component, no hidden file.
pub fn is_safe_src(src: &str) -> bool {
    crate::contract::is_plain_name(src) && !src.starts_with('.')
}

/// `cover`, if it is a string.
pub fn read_cover(doc: &Document) -> Option<String> {
    doc.get(&["cover"])
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The YAML value of a list (`None` for an empty list: the key is removed).
pub fn to_yaml(photos: &[Photo]) -> Option<YamlValue> {
    if photos.is_empty() {
        return None;
    }
    let records = photos
        .iter()
        .map(|p| {
            let mut r = vec![("src".to_string(), Value::String(p.src.clone()))];
            if !p.title.trim().is_empty() {
                r.push((
                    "title".to_string(),
                    Value::String(p.title.trim().to_string()),
                ));
            }
            if !p.caption.trim().is_empty() {
                r.push((
                    "caption".to_string(),
                    Value::String(p.caption.trim().to_string()),
                ));
            }
            r.extend(p.extra.iter().cloned());
            r
        })
        .collect();
    Some(YamlValue::Records(records))
}

/// Writes `photos` and `cover`. `cover = None` removes the key ("no explicit
/// cover": the theme then uses the first photo). Nothing is rewritten when
/// the values are unchanged.
pub fn write(
    doc: &mut Document,
    photos: &[Photo],
    cover: Option<&str>,
) -> Result<(), ContentError> {
    match to_yaml(photos) {
        Some(v) => doc.set(&["photos"], &v)?,
        None => doc.remove(&["photos"])?,
    }
    match cover {
        Some(c) => doc.set(&["cover"], &YamlValue::Str(c.to_string()))?,
        None => doc.remove(&["cover"])?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "---\ntitle: \"T\"\ncover: b.jpg\nphotos:\n  - src: a.jpg\n    title: Face à face\n    alt: \"texte alternatif\"\n  - src: \"b.jpg\"\n    caption: \"Le lapin n'a jamais vu le renard.\"\ntags: [\"x\"]\n---\nCorps\n";

    #[test]
    fn reads_photos_and_cover() {
        let doc = Document::parse(DOC).unwrap();
        let photos = read(&doc).unwrap();
        assert_eq!(photos.len(), 2);
        assert_eq!(photos[0].src, "a.jpg");
        assert_eq!(photos[0].title, "Face à face");
        assert_eq!(
            photos[0].extra,
            vec![("alt".to_string(), Value::String("texte alternatif".into()))]
        );
        assert_eq!(photos[1].caption, "Le lapin n'a jamais vu le renard.");
        assert_eq!(read_cover(&doc).as_deref(), Some("b.jpg"));
    }

    #[test]
    fn unchanged_write_keeps_every_byte() {
        let mut doc = Document::parse(DOC).unwrap();
        let photos = read(&doc).unwrap();
        write(&mut doc, &photos, Some("b.jpg")).unwrap();
        assert_eq!(doc.as_str(), DOC);
    }

    #[test]
    fn reorder_changes_only_the_photos_block() {
        let mut doc = Document::parse(DOC).unwrap();
        let mut photos = read(&doc).unwrap();
        photos.swap(0, 1);
        write(&mut doc, &photos, Some("b.jpg")).unwrap();
        assert_eq!(
            doc.as_str(),
            "---\ntitle: \"T\"\ncover: b.jpg\nphotos:\n  - src: b.jpg\n    caption: \"Le lapin n'a jamais vu le renard.\"\n  - src: a.jpg\n    title: Face à face\n    alt: texte alternatif\ntags: [\"x\"]\n---\nCorps\n"
        );
        assert_eq!(
            read(&Document::parse(doc.as_str()).unwrap()).unwrap(),
            photos
        );
    }

    #[test]
    fn empty_list_and_no_cover_remove_the_keys() {
        let mut doc = Document::parse(DOC).unwrap();
        write(&mut doc, &[], None).unwrap();
        assert_eq!(
            doc.as_str(),
            "---\ntitle: \"T\"\ntags: [\"x\"]\n---\nCorps\n"
        );
    }

    #[test]
    fn malformed_lists_are_reported() {
        for fm in [
            "photos: a.jpg",
            "photos: [a.jpg]",
            "photos:\n  - title: x",
            "photos:\n  - src: ../x.jpg",
            "photos:\n  - src: [a]",
        ] {
            let doc = Document::parse(format!("---\n{fm}\n---\n")).unwrap();
            assert!(read(&doc).is_err(), "{fm}");
        }
        assert!(
            read(&Document::parse("---\nphotos:\n---\n").unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn complex_extra_values_survive() {
        let raw = "---\nphotos:\n  - src: a.jpg\n    meta: {w: 3, tags: [\"x\", \"y\"]}\n  - src: b.jpg\n---\n";
        let mut doc = Document::parse(raw).unwrap();
        let mut photos = read(&doc).unwrap();
        photos.swap(0, 1);
        write(&mut doc, &photos, None).unwrap();
        let again = read(&Document::parse(doc.as_str()).unwrap()).unwrap();
        assert_eq!(again, photos);
    }
}
