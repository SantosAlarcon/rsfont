//! Application use cases: scanning, listing, installing and uninstalling.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rsfont_core::{
    CatalogStats, CatalogStore, CustomDirStore, FontInstaller, FontQuery, FontScanner, IndexedFace,
    InstallError, InstallRecord, InstallTarget, PlatformPaths, ScanDiagnostic, ScanDir, ScanSource,
};

use crate::error::{AppError, ScanDirError};

/// Outcome of a scan, reported to the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanSummary {
    pub files_upserted: usize,
    pub files_skipped_unchanged: usize,
    pub files_removed: usize,
    pub faces_indexed: usize,
    pub diagnostics: Vec<ScanDiagnostic>,
}

/// Orchestrates the domain ports for the UI and tests.
pub struct RsFontService {
    catalog: Box<dyn CatalogStore>,
    scanner: Arc<dyn FontScanner>,
    installer: Arc<dyn FontInstaller>,
    paths: Arc<dyn PlatformPaths>,
    custom_dirs: Box<dyn CustomDirStore>,
}

impl RsFontService {
    #[must_use]
    pub fn new(
        catalog: Box<dyn CatalogStore>,
        scanner: Arc<dyn FontScanner>,
        installer: Arc<dyn FontInstaller>,
        paths: Arc<dyn PlatformPaths>,
        custom_dirs: Box<dyn CustomDirStore>,
    ) -> Self {
        Self {
            catalog,
            scanner,
            installer,
            paths,
            custom_dirs,
        }
    }

    /// Platform default directories plus the user-managed custom folders,
    /// deduplicated by path.
    pub fn configured_dirs(&self) -> Result<Vec<ScanDir>, AppError> {
        let mut dirs = self.paths.scan_dirs();
        for path in self.custom_dirs.list()? {
            if !dirs.iter().any(|dir| dir.path == path) {
                dirs.push(ScanDir::new(path, ScanSource::Custom));
            }
        }
        Ok(dirs)
    }

    /// Scans every configured font directory.
    pub fn scan_all(&mut self) -> Result<ScanSummary, AppError> {
        let dirs = self.configured_dirs()?;
        self.scan_dirs(&dirs)
    }

    /// Adds a user-managed folder to the scan list and returns the updated
    /// configured directories.
    ///
    /// The path is canonicalized so the stored entry is stable regardless of
    /// how the user typed it. Folders that are missing, not directories or
    /// that overlap an already-scanned tree are rejected: the scanner walks
    /// each tree once, so an overlapping folder would double-count files.
    pub fn add_custom_dir(&mut self, path: &Path) -> Result<Vec<ScanDir>, AppError> {
        let candidate =
            fs::canonicalize(path).map_err(|_| ScanDirError::Missing(path.to_path_buf()))?;
        if !candidate.is_dir() {
            return Err(ScanDirError::NotDirectory(candidate).into());
        }
        for dir in self.configured_dirs()? {
            if overlaps(&candidate, &dir.path) {
                return Err(ScanDirError::Overlap(candidate).into());
            }
        }
        self.custom_dirs.add(&candidate)?;
        self.configured_dirs()
    }

    /// Removes a user-managed folder and drops the files it contributed to
    /// the catalog, then returns the updated configured directories.
    ///
    /// Platform default folders cannot be removed through this path: they
    /// are not stored, so nothing is dropped for them.
    pub fn remove_custom_dir(&mut self, path: &Path) -> Result<Vec<ScanDir>, AppError> {
        if self.custom_dirs.remove(path)? {
            for fingerprint in self.catalog.fingerprints()? {
                if fingerprint.path.starts_with(path) {
                    self.catalog.remove_file(&fingerprint.path)?;
                }
            }
        }
        self.configured_dirs()
    }

    /// Scans the given directories incrementally.
    ///
    /// Files whose size and modification time match the catalog are not
    /// re-parsed. Files that disappeared from a scanned directory are removed
    /// from the catalog. Unreadable or malformed files become diagnostics and
    /// never abort the scan.
    pub fn scan_dirs(&mut self, dirs: &[ScanDir]) -> Result<ScanSummary, AppError> {
        let fingerprints = self.catalog.fingerprints()?;
        let known: HashMap<_, _> = fingerprints
            .iter()
            .map(|fingerprint| (fingerprint.path.clone(), fingerprint.clone()))
            .collect();

        let report = self.scanner.scan(dirs, &known);

        let mut files_upserted = 0;
        let mut faces_indexed = 0;
        for file in &report.files {
            self.catalog.upsert_file(file)?;
            files_upserted += 1;
            faces_indexed += file.faces.len();
        }

        let mut files_removed = 0;
        for fingerprint in &fingerprints {
            if is_under_any(&fingerprint.path, dirs)
                && !fingerprint.path.is_file()
                && self.catalog.remove_file(&fingerprint.path)?
            {
                files_removed += 1;
            }
        }

        Ok(ScanSummary {
            files_upserted,
            files_skipped_unchanged: report.unchanged,
            files_removed,
            faces_indexed,
            diagnostics: report.diagnostics,
        })
    }

    /// Lists indexed faces matching `query`.
    pub fn list_faces(&self, query: &FontQuery) -> Result<Vec<IndexedFace>, AppError> {
        Ok(self.catalog.list_faces(query)?)
    }

    /// Lists every tracked install.
    pub fn list_installs(&self) -> Result<Vec<InstallRecord>, AppError> {
        Ok(self.catalog.list_installs()?)
    }

    /// Aggregate catalog counts.
    pub fn stats(&self) -> Result<CatalogStats, AppError> {
        Ok(self.catalog.stats()?)
    }

    /// Installs the file backing `face` into the chosen target directory and
    /// records the install in the ledger.
    pub fn install(
        &mut self,
        face: &IndexedFace,
        target: InstallTarget,
        now_unix: i64,
    ) -> Result<InstallRecord, AppError> {
        if let Some(existing) = self
            .catalog
            .list_installs()?
            .into_iter()
            .find(|record| record.content_hash == face.content_hash && record.target == target)
        {
            return Err(AppError::Install(InstallError::AlreadyInstalled {
                target,
                path: existing.installed_path,
            }));
        }

        let receipt = self
            .installer
            .install(&face.path, &face.content_hash, target)?;
        let record = InstallRecord {
            installed_path: receipt.installed_path,
            content_hash: face.content_hash,
            target,
            source_path: face.path.clone(),
            family: face.metadata.names.family.clone(),
            full_name: face.metadata.names.full_name.clone(),
            installed_at_unix: now_unix,
        };

        if let Err(error) = self.catalog.record_install(&record) {
            // Keep disk state and ledger in sync: if the install cannot be
            // recorded, roll the copied file back.
            let _ = self
                .installer
                .uninstall(&record.installed_path, &record.content_hash, target);
            return Err(AppError::Catalog(error));
        }

        Ok(record)
    }

    /// Uninstalls a tracked install after verifying the file hash, then
    /// removes its ledger entry.
    pub fn uninstall(&mut self, record: &InstallRecord) -> Result<(), AppError> {
        self.installer
            .uninstall(&record.installed_path, &record.content_hash, record.target)?;
        self.catalog.remove_install(&record.installed_path)?;
        Ok(())
    }
}

fn is_under_any(path: &Path, dirs: &[ScanDir]) -> bool {
    dirs.iter().any(|dir| path.starts_with(&dir.path))
}

/// Whether `candidate` is equal to, inside or around `configured`.
///
/// Both sides are canonicalized when possible so a symlinked or
/// differently-spelled path still counts as the same tree. Walking an
/// overlapping tree twice would index the same files twice per scan.
fn overlaps(candidate: &Path, configured: &Path) -> bool {
    let configured = fs::canonicalize(configured).unwrap_or_else(|_| configured.to_path_buf());
    candidate == configured
        || candidate.starts_with(&configured)
        || configured.starts_with(candidate)
}
