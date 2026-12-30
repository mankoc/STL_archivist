//! StlArchivist core library.
//!
//! Everything the application does without a user interface: storage, archive
//! reading, hashing, the crawler and the services. It has no UI or HTTP
//! dependency; `stl-server` puts both on top.

pub mod ahead;
pub mod archive;
pub mod ask;
pub mod avif;
pub mod ai_tagging;
pub mod backup;
pub mod clip;
pub mod control;
pub mod crawler;
pub mod dhash;
pub mod embedding;
pub mod fingerprint;
pub mod fsmove;
pub mod fuzzy;
pub mod hamming;
pub mod image_pairs;
pub mod lock;
pub mod metadata;
pub mod monitor;
pub mod path_pattern;
pub mod pyunicode;
mod reads;
pub mod relpath;
pub mod render;
pub mod pairs;
pub mod pillars;
pub mod previews;
pub mod rescan;
pub mod rules;
pub mod sort_files;
pub mod storage;
pub mod strings;
pub mod thumbstore;
pub mod thumbnail;
pub mod view;
pub mod webpage;
pub mod winpath;

/// Version of the core library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What the build is, beside the version: "nightly 9940de4" for a development build
/// (`STL_BUILD` when it was compiled), none for a release.
const BUILD: Option<&str> = option_env!("STL_BUILD");

/// [`BUILD`], or none when it was set empty.
pub fn build() -> Option<&'static str> {
    BUILD.map(str::trim).filter(|b| !b.is_empty())
}


