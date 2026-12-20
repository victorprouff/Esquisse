//! Site content: reading and writing entries and their front matter.

pub mod document;
pub mod form;
pub mod index;
pub mod migrate;
pub mod photos;
pub mod shortcodes;
pub mod text;
pub mod write;
pub mod yaml;

pub use document::{Document, FrontMatterFormat};
pub use index::{EntryInfo, SingleInfo, list_entries, single_info};

use std::path::PathBuf;

/// Errors raised while reading or writing content.
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("lecture de {path} impossible : {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("écriture de {path} impossible : {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Invalid(String),
}
