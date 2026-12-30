//! Installs font files into OS font directories and removes them again.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rsfont_core::{
    CacheRefresher, ContentHash, FontInstaller, InstallError, InstallReceipt, InstallTarget,
    PlatformPaths,
};

use crate::hash::hash_bytes;

/// Filesystem installer for the current operating system.
pub struct OsFontInstaller {
    paths: Arc<dyn PlatformPaths>,
    refresher: Arc<dyn CacheRefresher>,
}

impl OsFontInstaller {
    #[must_use]
    pub fn new(paths: Arc<dyn PlatformPaths>, refresher: Arc<dyn CacheRefresher>) -> Self {
        Self { paths, refresher }
    }

    fn target_dir(&self, target: InstallTarget) -> PathBuf {
        match target {
            InstallTarget::User => self.paths.user_font_dir(),
            InstallTarget::System => self.paths.system_font_dir(),
        }
    }
}

impl FontInstaller for OsFontInstaller {
    fn install(
        &self,
        source_path: &Path,
        expected_hash: &ContentHash,
        target: InstallTarget,
    ) -> Result<InstallReceipt, InstallError> {
        if !source_path.is_file() {
            return Err(InstallError::SourceMissing(source_path.to_path_buf()));
        }
        let Some(file_name) = source_path.file_name() else {
            return Err(InstallError::SourceMissing(source_path.to_path_buf()));
        };

        // Read once and verify the source still matches what was scanned.
        // This keeps the install ledger's hash and the installed bytes in sync.
        let bytes = fs::read(source_path).map_err(|error| map_io(error, target, source_path))?;
        if hash_bytes(&bytes) != *expected_hash {
            return Err(InstallError::SourceChanged(source_path.to_path_buf()));
        }

        let target_dir = self.target_dir(target);
        fs::create_dir_all(&target_dir).map_err(|error| map_io(error, target, &target_dir))?;

        let destination = target_dir.join(file_name);
        if destination.exists() {
            return Err(InstallError::DestinationExists(destination));
        }

        let temp_path = unique_temp_path(&target_dir, file_name);
        if let Err(error) = write_temp(&bytes, &temp_path, target) {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }

        if let Err(error) = fs::rename(&temp_path, &destination) {
            let _ = fs::remove_file(&temp_path);
            if destination.exists() {
                return Err(InstallError::DestinationExists(destination));
            }
            return Err(map_io(error, target, &destination));
        }

        #[cfg(target_os = "windows")]
        if let Err(error) = register_font(target, &destination) {
            let _ = fs::remove_file(&destination);
            return Err(error);
        }

        if let Err(error) = self.refresher.refresh() {
            let _ = fs::remove_file(&destination);
            return Err(InstallError::CacheRefresh(error));
        }

        Ok(InstallReceipt {
            installed_path: destination,
            target,
        })
    }

    fn uninstall(
        &self,
        installed_path: &Path,
        expected_hash: &ContentHash,
        target: InstallTarget,
    ) -> Result<(), InstallError> {
        if !installed_path.exists() {
            // Already gone: removing the ledger entry is still safe and useful.
            return Ok(());
        }

        let bytes =
            fs::read(installed_path).map_err(|error| map_io(error, target, installed_path))?;
        if hash_bytes(&bytes) != *expected_hash {
            return Err(InstallError::HashMismatch(installed_path.to_path_buf()));
        }

        #[cfg(target_os = "windows")]
        unregister_font(target, installed_path);

        fs::remove_file(installed_path).map_err(|error| map_io(error, target, installed_path))?;

        self.refresher
            .refresh()
            .map_err(InstallError::CacheRefresh)?;
        Ok(())
    }
}

fn write_temp(bytes: &[u8], temp_path: &Path, target: InstallTarget) -> Result<(), InstallError> {
    let mut temp = File::create(temp_path).map_err(|error| map_io(error, target, temp_path))?;
    io::Write::write_all(&mut temp, bytes).map_err(|error| map_io(error, target, temp_path))?;
    temp.sync_all()
        .map_err(|error| map_io(error, target, temp_path))?;
    Ok(())
}

fn map_io(error: io::Error, target: InstallTarget, path: &Path) -> InstallError {
    if error.kind() == io::ErrorKind::PermissionDenied {
        InstallError::ElevationRequired {
            target,
            path: path.to_path_buf(),
        }
    } else {
        InstallError::Io {
            path: path.to_path_buf(),
            source: error,
        }
    }
}

fn unique_temp_path(directory: &Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let name = file_name.to_string_lossy();
    directory.join(format!(".rsfont-{}-{nanos}-{name}.tmp", std::process::id()))
}

#[cfg(target_os = "windows")]
fn registry_key(target: InstallTarget) -> &'static str {
    match target {
        InstallTarget::User => r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Fonts",
        InstallTarget::System => r"HKLM\Software\Microsoft\Windows NT\CurrentVersion\Fonts",
    }
}

#[cfg(target_os = "windows")]
fn registry_value_name(installed_path: &Path) -> String {
    let stem = installed_path
        .file_stem()
        .map_or_else(|| "RsFont".into(), |stem| stem.to_string_lossy())
        .to_string();
    format!("{stem} (TrueType)")
}

#[cfg(target_os = "windows")]
fn register_font(target: InstallTarget, installed_path: &Path) -> Result<(), InstallError> {
    use std::process::Command;

    let output = Command::new("reg")
        .args([
            "add",
            registry_key(target),
            "/v",
            &registry_value_name(installed_path),
            "/t",
            "REG_SZ",
            "/d",
            &installed_path.to_string_lossy(),
            "/f",
        ])
        .output()
        .map_err(|error| map_io(error, target, installed_path))?;
    if !output.status.success() {
        return Err(InstallError::Io {
            path: installed_path.to_path_buf(),
            source: io::Error::other(format!(
                "failed to register font in the Windows registry: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )),
        });
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn unregister_font(target: InstallTarget, installed_path: &Path) {
    use std::process::Command;

    let output = Command::new("reg")
        .args([
            "delete",
            registry_key(target),
            "/v",
            &registry_value_name(installed_path),
            "/f",
        ])
        .output();
    match output {
        Ok(result) if result.status.success() => {}
        Ok(result) => tracing::warn!(
            "could not remove Windows registry entry: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ),
        Err(error) => tracing::warn!("could not run reg.exe: {error}"),
    }
}
