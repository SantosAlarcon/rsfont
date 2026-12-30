//! Filesystem scanner that discovers, fingerprints and parses font files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

use rsfont_core::{
    FileFingerprint, FontFormat, FontParser, FontScanner, ScanDiagnostic, ScanDir, ScanReport,
    ScannedFace, ScannedFile,
};

use crate::hash::hash_bytes;

/// Walks directories on the local filesystem and parses font files.
pub struct FsFontScanner {
    parser: Arc<dyn FontParser>,
}

impl FsFontScanner {
    #[must_use]
    pub fn new(parser: Arc<dyn FontParser>) -> Self {
        Self { parser }
    }

    fn scan_file(
        &self,
        path: &Path,
        format: FontFormat,
        source: rsfont_core::ScanSource,
    ) -> Result<ScannedFile, ScanDiagnostic> {
        let metadata = fs::metadata(path).map_err(|error| ScanDiagnostic {
            path: path.to_path_buf(),
            message: format!("could not read file metadata: {error}"),
        })?;
        let modified_unix = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|duration| i64::try_from(duration.as_secs()).ok())
            .unwrap_or(0);
        let bytes = fs::read(path).map_err(|error| ScanDiagnostic {
            path: path.to_path_buf(),
            message: format!("could not read file: {error}"),
        })?;
        let content_hash = hash_bytes(&bytes);
        let faces = self
            .parser
            .parse(&bytes)
            .map_err(|error| ScanDiagnostic {
                path: path.to_path_buf(),
                message: error.to_string(),
            })?
            .into_iter()
            .enumerate()
            .map(|(index, metadata)| ScannedFace {
                face_index: u32::try_from(index).unwrap_or(u32::MAX),
                metadata,
            })
            .collect();

        Ok(ScannedFile {
            path: path.to_path_buf(),
            format,
            size: metadata.len(),
            modified_unix,
            content_hash,
            source,
            faces,
        })
    }
}

impl FontScanner for FsFontScanner {
    fn scan(&self, dirs: &[ScanDir], known: &HashMap<PathBuf, FileFingerprint>) -> ScanReport {
        let mut report = ScanReport::default();
        let mut seen_paths: HashSet<PathBuf> = HashSet::new();

        for dir in dirs {
            if !dir.path.exists() {
                continue;
            }
            for entry in WalkDir::new(&dir.path).follow_links(false) {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        let path = error
                            .path()
                            .map_or_else(|| dir.path.clone(), Path::to_path_buf);
                        report.diagnostics.push(ScanDiagnostic {
                            path,
                            message: format!("could not walk directory: {error}"),
                        });
                        continue;
                    }
                };
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path().to_path_buf();
                let Some(format) = FontFormat::from_path(&path) else {
                    continue;
                };
                if !seen_paths.insert(path.clone()) {
                    continue;
                }

                let metadata = match entry.metadata() {
                    Ok(metadata) => metadata,
                    Err(error) => {
                        report.diagnostics.push(ScanDiagnostic {
                            path,
                            message: format!("could not read file metadata: {error}"),
                        });
                        continue;
                    }
                };
                let modified_unix = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .and_then(|duration| i64::try_from(duration.as_secs()).ok())
                    .unwrap_or(0);

                if let Some(previous) = known.get(&path)
                    && previous.size == metadata.len()
                    && previous.modified_unix == modified_unix
                {
                    report.unchanged += 1;
                    continue;
                }

                match self.scan_file(&path, format, dir.source) {
                    Ok(file) => report.files.push(file),
                    Err(diagnostic) => report.diagnostics.push(diagnostic),
                }
            }
        }

        report
            .files
            .sort_by(|left, right| left.path.cmp(&right.path));
        report
            .diagnostics
            .sort_by(|left, right| left.path.cmp(&right.path));
        report
    }
}
