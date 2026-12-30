//! Infrastructure adapters for RsFont.
//!
//! - [`parser::SkrifaFontParser`] parses SFNT, TTC, WOFF and WOFF2 fonts.
//! - [`scanner::FsFontScanner`] walks font directories and skips unchanged files.
//! - [`catalog::SqliteCatalog`] stores the rebuildable metadata cache.
//! - [`paths::OsPlatformPaths`] resolves OS font and data directories.
//! - [`custom_dirs::JsonCustomDirs`] persists user-managed scan folders.
//! - [`installer::OsFontInstaller`] copies fonts into OS directories safely.
//! - [`refresh::OsCacheRefresher`] refreshes the OS font cache.
//! - [`preview::PreviewRenderer`] rasterizes sample text for the details panel.

pub mod catalog;
pub mod custom_dirs;
pub mod hash;
pub mod installer;
pub mod parser;
pub mod paths;
pub mod preview;
pub mod refresh;
pub mod scanner;
pub mod woff;

pub use catalog::SqliteCatalog;
pub use custom_dirs::JsonCustomDirs;
pub use hash::hash_bytes;
pub use installer::OsFontInstaller;
pub use parser::SkrifaFontParser;
pub use paths::OsPlatformPaths;
pub use preview::{PreviewError, PreviewImage, PreviewRenderer, PreviewSpec};
pub use refresh::OsCacheRefresher;
pub use scanner::FsFontScanner;
