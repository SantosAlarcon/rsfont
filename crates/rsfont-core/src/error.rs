//! Error types shared by the domain ports.

use std::path::PathBuf;

use thiserror::Error;

use crate::model::InstallTarget;

/// Failure while decoding or parsing a font file.
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("unrecognized font format")]
    UnrecognizedFormat,
    #[error("malformed font data: {0}")]
    Malformed(String),
    #[error("unsupported font feature: {0}")]
    Unsupported(String),
}

/// Failure reported by a catalog backend.
#[derive(Debug, Error)]
#[error("catalog backend error: {0}")]
pub struct CatalogError(pub String);

/// Failure while reading or writing user configuration such as the list of
/// custom scan directories.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("I/O error at {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("malformed configuration at {}: {message}", path.display())]
    Malformed { path: PathBuf, message: String },
}

/// Failure refreshing the operating system's font cache.
#[derive(Debug, Error)]
#[error("font cache refresh failed: {0}")]
pub struct CacheRefreshError(pub String);

/// Failure while installing or uninstalling a font file.
#[derive(Debug, Error)]
pub enum InstallError {
    /// The operation failed because the process lacks the privileges required
    /// for the requested target (for example writing to a system directory).
    #[error("administrator privileges are required for {target:?} installs at {}", path.display())]
    ElevationRequired {
        target: InstallTarget,
        path: PathBuf,
    },
    #[error("source font file not found: {}", .0.display())]
    SourceMissing(PathBuf),
    #[error("a file already exists at {}", .0.display())]
    DestinationExists(PathBuf),
    #[error("font is already installed for {target:?} at {}", path.display())]
    AlreadyInstalled {
        target: InstallTarget,
        path: PathBuf,
    },
    #[error("installed file no longer matches the recorded hash: {}", .0.display())]
    HashMismatch(PathBuf),
    #[error("source file changed since it was scanned: {}", .0.display())]
    SourceChanged(PathBuf),
    #[error(transparent)]
    CacheRefresh(#[from] CacheRefreshError),
    #[error("I/O error at {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
