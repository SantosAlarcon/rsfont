//! Domain model and ports for RsFont.
//!
//! This crate is pure: no filesystem access, no SQLite, no GUI. Infrastructure
//! adapters implement the traits in [`ports`].

pub mod error;
pub mod model;
pub mod ports;

pub use error::{CacheRefreshError, CatalogError, ConfigError, InstallError, ParseError};
pub use model::{
    Axis, CatalogStats, ContentHash, FaceMetadata, FaceNames, FileFingerprint, FontFormat,
    FontQuery, FontStyle, IndexedFace, InstallReceipt, InstallRecord, InstallTarget, NamedInstance,
    ScanDiagnostic, ScanDir, ScanSource, ScannedFace, ScannedFile,
};
pub use ports::{
    CacheRefresher, CatalogStore, CustomDirStore, FontInstaller, FontParser, FontScanner,
    PlatformPaths, ScanReport,
};
