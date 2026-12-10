//! Bookshelf core: database, models, the book sources (Open Library,
//! Inventaire and the backups) and cover storage.
//! No UI code lives here. The GTK front end calls into this crate.
//!
//! Threading: `rusqlite::Connection` is not `Sync`. Each thread (UI thread,
//! each worker thread) should call `db::open` for its own connection. WAL
//! mode makes that safe.

pub mod backup;
pub mod bnf;
pub mod covers;
pub mod crossref;
pub mod db;
pub mod dnb;
pub mod edits;
pub mod error;
pub mod export;
mod fetch;
pub mod hathitrust;
pub mod inventaire;
pub mod loc;
pub mod logging;
pub mod manual;
mod marc;
pub mod mdedit;
pub mod models;
pub mod openlibrary;
pub mod paths;
pub mod present;
pub mod render;
pub mod service;
pub mod shortcuts;
pub mod sources;
pub mod text;
pub mod theme;
mod thumbnails;
pub mod writer;

#[cfg(windows)]
mod winacl;

// The one-off import from the old Rails app. Only built with
// `--features rails-import`, so it never ships in the app.
#[cfg(feature = "rails-import")]
pub mod html_to_markdown;
#[cfg(feature = "rails-import")]
pub mod import;

pub use error::{Error, Result};
pub use rusqlite;
