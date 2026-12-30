//! Ports (traits) that infrastructure adapters implement.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{CacheRefreshError, CatalogError, ConfigError, InstallError, ParseError};
use crate::model::{
    CatalogStats, ContentHash, FaceMetadata, FileFingerprint, FontQuery, IndexedFace,
    InstallReceipt, InstallRecord, InstallTarget, ScanDiagnostic, ScanDir, ScannedFile,
};

/// Turns raw font file bytes into face metadata.
pub trait FontParser: Send + Sync {
    /// Parses every face contained in `bytes`, including WOFF/WOFF2 decoding.
    fn parse(&self, bytes: &[u8]) -> Result<Vec<FaceMetadata>, ParseError>;
}

/// Result of walking font directories.
#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    /// Files that changed since the previous scan and were parsed.
    pub files: Vec<ScannedFile>,
    /// Files skipped because their fingerprint matched the catalog.
    pub unchanged: usize,
    /// Files that could not be read or parsed.
    pub diagnostics: Vec<ScanDiagnostic>,
}

/// Walks directories, skips unchanged files and parses new or changed ones.
pub trait FontScanner: Send + Sync {
    fn scan(&self, dirs: &[ScanDir], known: &HashMap<PathBuf, FileFingerprint>) -> ScanReport;
}

/// Persistent storage for indexed metadata and the install ledger.
pub trait CatalogStore: Send {
    /// Inserts or replaces a file and its faces. Returns the file id.
    fn upsert_file(&mut self, file: &ScannedFile) -> Result<i64, CatalogError>;

    /// Removes a file and its faces by path. Returns whether anything was removed.
    fn remove_file(&mut self, path: &Path) -> Result<bool, CatalogError>;

    /// Returns fingerprints for every indexed file, used for incremental scans.
    fn fingerprints(&self) -> Result<Vec<FileFingerprint>, CatalogError>;

    /// Lists indexed faces matching `query`.
    fn list_faces(&self, query: &FontQuery) -> Result<Vec<IndexedFace>, CatalogError>;

    /// Records a successful install in the ledger.
    fn record_install(&mut self, record: &InstallRecord) -> Result<(), CatalogError>;

    /// Removes an install ledger entry by installed path.
    fn remove_install(
        &mut self,
        installed_path: &Path,
    ) -> Result<Option<InstallRecord>, CatalogError>;

    /// Lists every tracked install.
    fn list_installs(&self) -> Result<Vec<InstallRecord>, CatalogError>;

    /// Aggregate counts for the status bar.
    fn stats(&self) -> Result<CatalogStats, CatalogError>;
}

/// OS-specific directories used by RsFont.
pub trait PlatformPaths: Send + Sync {
    /// Directory for installs available to the current user.
    fn user_font_dir(&self) -> PathBuf;
    /// Directory for installs available to every user (usually requires elevation).
    fn system_font_dir(&self) -> PathBuf;
    /// Directories to inspect when scanning for fonts.
    fn scan_dirs(&self) -> Vec<ScanDir>;
    /// Directory where RsFont stores its SQLite catalog.
    fn data_dir(&self) -> PathBuf;
}

/// Persists the custom scan directories the user added manually.
///
/// These folders are user configuration rather than a projection of disk
/// contents, so they live outside the rebuildable catalog and survive a
/// cache reset.
pub trait CustomDirStore: Send {
    /// Lists the stored folders in insertion order; a missing file is an
    /// empty list, not an error.
    fn list(&self) -> Result<Vec<PathBuf>, ConfigError>;

    /// Stores a folder; returns `false` when it is already present.
    fn add(&mut self, path: &Path) -> Result<bool, ConfigError>;

    /// Drops a folder; returns `false` when it was not stored.
    fn remove(&mut self, path: &Path) -> Result<bool, ConfigError>;
}

/// Notifies the operating system that its font cache is stale.
pub trait CacheRefresher: Send + Sync {
    fn refresh(&self) -> Result<(), CacheRefreshError>;
}

/// Installs font files into the OS font directories and removes them again.
pub trait FontInstaller: Send + Sync {
    fn install(
        &self,
        source_path: &Path,
        expected_hash: &ContentHash,
        target: InstallTarget,
    ) -> Result<InstallReceipt, InstallError>;

    fn uninstall(
        &self,
        installed_path: &Path,
        expected_hash: &ContentHash,
        target: InstallTarget,
    ) -> Result<(), InstallError>;
}
