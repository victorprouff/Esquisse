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

/// Image files of an entry folder (JPEG, PNG, WebP), sorted by name.
pub fn folder_images(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_image_name(n) && is_safe_src(n))
        .collect();
    names.sort();
    names
}

/// Whether a file name has an image extension Esquisse handles.
pub fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// The photos an entry publishes.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub list: Vec<Photo>,
    /// `false` when the entry has no `photos` key yet: the list is then the
    /// one the theme shows in that case (every image of the folder by file
    /// name, titles and captions from `resources`).
    pub explicit: bool,
}

/// What an entry really publishes: its `photos` list, or, if it has none
/// (entry not migrated yet), every image of its folder as the theme does.
pub fn effective(doc: &Document, folder: &std::path::Path) -> Result<Effective, String> {
    if doc.get(&["photos"]).is_some() {
        return read(doc).map(|list| Effective {
            list,
            explicit: true,
        });
    }
    let list = folder_images(folder)
        .into_iter()
        .map(|name| {
            let (title, caption) = super::migrate::from_resources(doc, &name);
            Photo {
                title,
                caption,
                ..Photo::new(name)
            }
        })
        .collect();
    Ok(Effective {
        list,
        explicit: false,
    })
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

/// A photo as carried by the edit form: published or pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormPhoto {
    pub src: String,
    pub title: String,
    pub caption: String,
    /// Uploaded, not yet in the entry folder.
    pub pending: bool,
}

/// State of the photo manager, carried by hidden fields of the form so that
/// every action works without JavaScript (`ph.src`, `ph.pending`,
/// `ph.title`, `ph.caption` repeated in order; `ph.cover`; `ph.state`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhotoForm {
    pub items: Vec<FormPhoto>,
    pub cover: Option<String>,
}

/// An action of the photo manager (`action=ph-up:<src>`…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhotoAction {
    Up(String),
    Down(String),
    Cover(String),
    Remove(String),
    /// Remove even though the photo is also placed in the text (confirmed).
    RemoveAnyway(String),
    /// Keep a photo whose removal was asked, then declined: no change.
    Keep(String),
    /// Add a file of the folder that is not in the list.
    Add(String),
}

impl PhotoAction {
    pub fn parse(action: &str) -> Option<PhotoAction> {
        let (verb, src) = action.strip_prefix("ph-")?.split_once(':')?;
        if !is_safe_src(src) {
            return None;
        }
        let src = src.to_string();
        Some(match verb {
            "up" => PhotoAction::Up(src),
            "down" => PhotoAction::Down(src),
            "cover" => PhotoAction::Cover(src),
            "remove" => PhotoAction::Remove(src),
            "remove-anyway" => PhotoAction::RemoveAnyway(src),
            "keep" => PhotoAction::Keep(src),
            "add" => PhotoAction::Add(src),
            _ => return None,
        })
    }
}

impl PhotoForm {
    /// State from the document and the pending photos (appended).
    pub fn from_doc(list: &[Photo], cover: Option<String>, pending: &[String]) -> PhotoForm {
        let mut items: Vec<FormPhoto> = list
            .iter()
            .map(|p| FormPhoto {
                src: p.src.clone(),
                title: p.title.clone(),
                caption: p.caption.clone(),
                pending: false,
            })
            .collect();
        items.extend(pending.iter().map(|n| FormPhoto {
            src: n.clone(),
            title: String::new(),
            caption: String::new(),
            pending: true,
        }));
        PhotoForm { items, cover }
    }

    /// State from a submitted form; `None` if the form carried no photo
    /// state (or an inconsistent one).
    pub fn from_pairs(pairs: &[(String, String)]) -> Option<PhotoForm> {
        if !pairs.iter().any(|(k, _)| k == "ph.state") {
            return None;
        }
        let all = |name: &str| -> Vec<&str> {
            pairs
                .iter()
                .filter(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .collect()
        };
        let (srcs, pendings, titles, captions) = (
            all("ph.src"),
            all("ph.pending"),
            all("ph.title"),
            all("ph.caption"),
        );
        let n = srcs.len();
        if pendings.len() != n || titles.len() != n || captions.len() != n {
            return None;
        }
        let mut items = Vec::new();
        for i in 0..n {
            if !is_safe_src(srcs[i]) || items.iter().any(|p: &FormPhoto| p.src == srcs[i]) {
                return None;
            }
            items.push(FormPhoto {
                src: srcs[i].to_string(),
                title: titles[i].replace(['\r', '\n'], " ").trim().to_string(),
                caption: captions[i].replace(['\r', '\n'], " ").trim().to_string(),
                pending: pendings[i] == "1",
            });
        }
        // A cover outside the list is kept as is (older entries name a
        // file of the folder that `photos` does not list yet).
        let cover = all("ph.cover")
            .first()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty() && is_safe_src(c));
        Some(PhotoForm { items, cover })
    }

    /// Appends pending photos that the state does not mention yet (just
    /// uploaded through a plain form, or from another tab).
    pub fn with_pending(mut self, pending: &[String]) -> PhotoForm {
        for name in pending {
            if !self.items.iter().any(|p| p.pending && &p.src == name) {
                self.items.push(FormPhoto {
                    src: name.clone(),
                    title: String::new(),
                    caption: String::new(),
                    pending: true,
                });
            }
        }
        self
    }

    fn index(&self, src: &str) -> Option<usize> {
        self.items.iter().position(|p| p.src == src)
    }

    /// Applies an action. `in_folder` says whether a file exists in the
    /// entry folder (for `Add`). Returns the pending photo to delete, if the
    /// action removed one.
    pub fn apply(
        &mut self,
        action: &PhotoAction,
        in_folder: impl Fn(&str) -> bool,
    ) -> Option<String> {
        match action {
            PhotoAction::Up(src) => {
                if let Some(i) = self.index(src).filter(|i| *i > 0) {
                    self.items.swap(i, i - 1);
                }
            }
            PhotoAction::Down(src) => {
                if let Some(i) = self.index(src).filter(|i| i + 1 < self.items.len()) {
                    self.items.swap(i, i + 1);
                }
            }
            PhotoAction::Cover(src) => {
                if self.index(src).is_some() {
                    self.cover = Some(src.clone());
                }
            }
            PhotoAction::Remove(src) | PhotoAction::RemoveAnyway(src) => {
                if let Some(i) = self.index(src) {
                    let removed = self.items.remove(i);
                    if self.cover.as_deref() == Some(src.as_str()) {
                        self.cover = None;
                    }
                    if removed.pending {
                        return Some(removed.src);
                    }
                }
            }
            PhotoAction::Keep(_) => {}
            PhotoAction::Add(src) => {
                if self.index(src).is_none() && in_folder(src) {
                    self.items.push(FormPhoto {
                        src: src.clone(),
                        title: String::new(),
                        caption: String::new(),
                        pending: false,
                    });
                }
            }
        }
        None
    }

    /// The list to write, given the photos currently in the document (whose
    /// unmanaged keys are kept) and the final names of pending photos.
    pub fn to_photos(&self, current: &[Photo], renamed: &dyn Fn(&str) -> String) -> Vec<Photo> {
        self.items
            .iter()
            .map(|item| {
                let src = if item.pending {
                    renamed(&item.src)
                } else {
                    item.src.clone()
                };
                let extra = current
                    .iter()
                    .find(|p| !item.pending && p.src == item.src)
                    .map(|p| p.extra.clone())
                    .unwrap_or_default();
                Photo {
                    src,
                    title: item.title.clone(),
                    caption: item.caption.clone(),
                    extra,
                }
            })
            .collect()
    }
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

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn form_state_round_trip_and_actions() {
        let p = pairs(&[
            ("ph.state", "1"),
            ("ph.src", "a.jpg"),
            ("ph.pending", ""),
            ("ph.title", " Titre "),
            ("ph.caption", ""),
            ("ph.src", "b.jpg"),
            ("ph.pending", "1"),
            ("ph.title", ""),
            ("ph.caption", "Légende"),
            ("ph.src", "c.jpg"),
            ("ph.pending", ""),
            ("ph.title", ""),
            ("ph.caption", ""),
            ("ph.cover", "c.jpg"),
        ]);
        let mut form = PhotoForm::from_pairs(&p).unwrap();
        assert_eq!(form.items[0].title, "Titre");
        assert!(form.items[1].pending);
        assert_eq!(form.cover.as_deref(), Some("c.jpg"));

        form.apply(&PhotoAction::parse("ph-up:c.jpg").unwrap(), |_| false);
        let order: Vec<&str> = form.items.iter().map(|p| p.src.as_str()).collect();
        assert_eq!(order, ["a.jpg", "c.jpg", "b.jpg"]);
        form.apply(&PhotoAction::Down("a.jpg".into()), |_| false);
        form.apply(&PhotoAction::Up("a.jpg".into()), |_| false);
        form.apply(&PhotoAction::Up("a.jpg".into()), |_| false); // already first
        assert_eq!(form.items[0].src, "a.jpg");
        assert_eq!(
            form.apply(&PhotoAction::Remove("b.jpg".into()), |_| false)
                .as_deref(),
            Some("b.jpg")
        );
        assert_eq!(
            form.apply(&PhotoAction::Remove("c.jpg".into()), |_| false),
            None
        );
        assert_eq!(form.cover, None, "la couverture retirée disparaît");
        form.apply(&PhotoAction::Add("d.jpg".into()), |n| n == "d.jpg");
        form.apply(&PhotoAction::Add("e.jpg".into()), |_| false);
        form.apply(&PhotoAction::Cover("d.jpg".into()), |_| false);
        assert_eq!(form.items.len(), 2);
        assert_eq!(form.cover.as_deref(), Some("d.jpg"));
    }

    #[test]
    fn inconsistent_states_are_ignored() {
        assert!(PhotoForm::from_pairs(&pairs(&[("ph.src", "a.jpg")])).is_none());
        assert!(PhotoForm::from_pairs(&pairs(&[("ph.state", "1"), ("ph.src", "a.jpg")])).is_none());
        let bad = pairs(&[
            ("ph.state", "1"),
            ("ph.src", "../a.jpg"),
            ("ph.pending", ""),
            ("ph.title", ""),
            ("ph.caption", ""),
        ]);
        assert!(PhotoForm::from_pairs(&bad).is_none());
        assert_eq!(
            PhotoForm::from_pairs(&pairs(&[("ph.state", "1")])).unwrap(),
            PhotoForm::default()
        );
        assert!(PhotoAction::parse("ph-up:../x").is_none());
        assert!(PhotoAction::parse("save").is_none());
    }

    #[test]
    fn to_photos_keeps_extra_keys_and_renames_pending() {
        let doc = Document::parse(DOC).unwrap();
        let current = read(&doc).unwrap();
        let mut form = PhotoForm::from_doc(&current, read_cover(&doc), &["neuve.jpg".to_string()]);
        form.items.swap(0, 2);
        let list = form.to_photos(&current, &|n| format!("final-{n}"));
        assert_eq!(list[0].src, "final-neuve.jpg");
        assert_eq!(list[2].src, "a.jpg");
        assert_eq!(list[2].extra.len(), 1, "alt conservé");
    }
}
