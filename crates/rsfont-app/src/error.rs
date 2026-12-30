//! Errors surfaced by application use cases.

use std::path::PathBuf;

use rsfont_core::{CatalogError, ConfigError, InstallError};
use thiserror::Error;

/// Error returned by an RsFont use case.
#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Install(#[from] InstallError),
    #[error(transparent)]
    ScanDir(#[from] ScanDirError),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// Failure while adding or removing a user-managed scan directory.
#[derive(Debug, Error)]
pub enum ScanDirError {
    #[error("folder not found: {}", .0.display())]
    Missing(PathBuf),
    #[error("not a folder: {}", .0.display())]
    NotDirectory(PathBuf),
    #[error("folder overlaps a directory that is already scanned: {}", .0.display())]
    Overlap(PathBuf),
}

impl AppError {
    /// Whether this failure is caused by missing OS privileges.
    #[must_use]
    pub fn is_elevation_required(&self) -> bool {
        matches!(self, Self::Install(InstallError::ElevationRequired { .. }))
    }
}
