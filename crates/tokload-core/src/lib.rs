//! TikLoad core: native TikTok bulk downloader, archive and 4K Tokkit importer.
//!
//! The crate is UI-agnostic: the desktop app, CLI tools and tests all talk to
//! the same async [`engine::Engine`] and repository layer.

pub mod account;
pub mod browser;
pub mod db;
pub mod downloader;
pub mod engine;
pub mod extract;
pub mod import;
pub mod models;
pub mod paths;
pub mod store;
pub mod target;
pub mod watermark;

pub use account::{AccountSession, TikTokAccount};
pub use engine::Engine;
pub use models::*;
pub use paths::AppPaths;
