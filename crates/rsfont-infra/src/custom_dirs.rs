//! Persistent storage for the custom scan directories added by the user.

use std::fs;
use std::path::{Path, PathBuf};

use rsfont_core::{ConfigError, CustomDirStore};

/// Stores custom scan directories as a JSON array in the data directory.
///
/// The file lives next to (not inside) the SQLite catalog on purpose: the
/// catalog is a rebuildable cache, while the folder list is user
/// configuration that must survive a cache reset.
pub struct JsonCustomDirs {
    file: PathBuf,
}

impl JsonCustomDirs {
    /// Targets `data_dir/custom_dirs.json`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            file: data_dir.join("custom_dirs.json"),
        }
    }

    fn read(&self) -> Result<Vec<PathBuf>, ConfigError> {
        let bytes = match fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: self.file.clone(),
                    source,
                });
            }
        };
        serde_json::from_slice(&bytes).map_err(|error| ConfigError::Malformed {
            path: self.file.clone(),
            message: error.to_string(),
        })
    }

    fn write(&self, dirs: &[PathBuf]) -> Result<(), ConfigError> {
        if let Some(parent) = self.file.parent()
            && let Err(source) = fs::create_dir_all(parent)
        {
            return Err(ConfigError::Io {
                path: parent.to_path_buf(),
                source,
            });
        }
        let bytes = serde_json::to_vec_pretty(dirs).map_err(|error| ConfigError::Malformed {
            path: self.file.clone(),
            message: error.to_string(),
        })?;
        fs::write(&self.file, bytes).map_err(|source| ConfigError::Io {
            path: self.file.clone(),
            source,
        })
    }
}

impl CustomDirStore for JsonCustomDirs {
    fn list(&self) -> Result<Vec<PathBuf>, ConfigError> {
        self.read()
    }

    fn add(&mut self, path: &Path) -> Result<bool, ConfigError> {
        let mut dirs = self.read()?;
        if dirs.iter().any(|dir| dir == path) {
            return Ok(false);
        }
        dirs.push(path.to_path_buf());
        self.write(&dirs)?;
        Ok(true)
    }

    fn remove(&mut self, path: &Path) -> Result<bool, ConfigError> {
        let mut dirs = self.read()?;
        let before = dirs.len();
        dirs.retain(|dir| dir != path);
        if dirs.len() == before {
            return Ok(false);
        }
        self.write(&dirs)?;
        Ok(true)
    }
}
