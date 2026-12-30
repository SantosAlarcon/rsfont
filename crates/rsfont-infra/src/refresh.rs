//! Operating system font cache refresh.

use rsfont_core::{CacheRefreshError, CacheRefresher};

/// Refreshes the OS font cache after install or uninstall.
///
/// - Linux (fontconfig): runs `fc-cache -f`. If `fc-cache` is not installed,
///   the refresh is a no-op because fontconfig also discovers directories
///   on demand.
/// - macOS: no-op; CoreText observes the standard font directories directly.
/// - Windows: no-op; registration happens through the registry when fonts are
///   installed (see the installer adapter).
#[derive(Debug, Clone, Copy, Default)]
pub struct OsCacheRefresher;

impl OsCacheRefresher {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl CacheRefresher for OsCacheRefresher {
    fn refresh(&self) -> Result<(), CacheRefreshError> {
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            use std::process::Command;
            let output = match Command::new("fc-cache").arg("-f").output() {
                Ok(output) => output,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    tracing::warn!("fc-cache not found; skipping font cache refresh");
                    return Ok(());
                }
                Err(error) => {
                    return Err(CacheRefreshError(format!(
                        "failed to run fc-cache: {error}"
                    )));
                }
            };
            if !output.status.success() {
                return Err(CacheRefreshError(format!(
                    "fc-cache exited with {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
        }
        Ok(())
    }
}
