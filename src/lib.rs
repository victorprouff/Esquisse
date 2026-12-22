//! Esquisse: a lightweight web editor that writes content into the Git
//! repository of a Hugo site.
//!
//! The library holds all the logic; `main.rs` only parses the command line
//! and delegates to [`cli`].

pub mod auth;
pub mod cli;
pub mod clock;
pub mod config;
pub mod content;
pub mod contract;
pub mod health;
pub mod history;
pub mod images;
pub mod locks;
pub mod preview;
pub mod repo;
pub mod web;
