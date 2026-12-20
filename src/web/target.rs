//! What an edit page works on: an entry of a type, or a single page.

use std::path::{Path, PathBuf};

use crate::content::index::{ENTRY_FILE, entry_dir};
use crate::contract::{ContentType, Contract, Field, Single};

use super::fr;

#[derive(Debug, Clone)]
pub enum Target {
    Entry { ct: ContentType, slug: String },
    Single { single: Single },
}

impl Target {
    /// Resolves an existing entry (`None` if the type or folder is unknown
    /// or invalid).
    pub fn entry(contract: &Contract, site: &Path, type_id: &str, slug: &str) -> Option<Target> {
        let ct = contract.content_type(type_id)?;
        entry_dir(site, ct, slug)?;
        Some(Target::Entry {
            ct: ct.clone(),
            slug: slug.to_string(),
        })
    }

    pub fn single(contract: &Contract, id: &str) -> Option<Target> {
        contract
            .single(id)
            .map(|s| Target::Single { single: s.clone() })
    }

    /// File path relative to the site root.
    pub fn rel_path(&self) -> PathBuf {
        match self {
            Target::Entry { ct, slug } => Path::new(&ct.folder).join(slug).join(ENTRY_FILE),
            Target::Single { single } => PathBuf::from(&single.file),
        }
    }

    pub fn fields(&self) -> &[Field] {
        match self {
            Target::Entry { ct, .. } => &ct.fields,
            Target::Single { single } => &single.fields,
        }
    }

    pub fn has_body(&self) -> bool {
        match self {
            Target::Entry { ct, .. } => ct.body,
            Target::Single { single } => single.body,
        }
    }

    /// Route of the edit page (without the base path).
    pub fn path(&self) -> String {
        match self {
            Target::Entry { ct, slug } => format!("/edit/{}/{slug}", ct.id),
            Target::Single { single } => format!("/single/{}", single.id),
        }
    }

    /// Route building the preview of the form (without the base path).
    pub fn preview_path(&self) -> String {
        match self {
            Target::Entry { ct, slug } => format!("/preview/entry/{}/{slug}", ct.id),
            Target::Single { single } => format!("/preview/single/{}", single.id),
        }
    }

    /// Key of the edit lock.
    pub fn lock_key(&self) -> String {
        match self {
            Target::Entry { ct, slug } => format!("{}/{slug}", ct.id),
            Target::Single { single } => format!("single/{}", single.id),
        }
    }

    /// « la série « … » », « la page « Accueil » ».
    pub fn describe(&self, title: &str) -> String {
        match self {
            Target::Entry { ct, .. } => {
                format!("{} « {title} »", fr::definite(&ct.label, fr::feminine(ct)))
            }
            Target::Single { single } => format!("la page « {} »", single.label),
        }
    }

    /// « de la série « … » », « de la page « Accueil » », for commit messages.
    pub fn describe_of(&self, title: &str) -> String {
        match self {
            Target::Entry { ct, .. } => format!(
                "{} « {title} »",
                fr::of_definite(&ct.label, fr::feminine(ct))
            ),
            Target::Single { single } => format!("de la page « {} »", single.label),
        }
    }
}
