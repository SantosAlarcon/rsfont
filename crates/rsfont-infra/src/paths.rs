//! Operating system directory layout for fonts and application data.

use std::path::{Path, PathBuf};

use rsfont_core::{PlatformPaths, ScanDir, ScanSource};

/// Platform paths resolved for the current operating system.
#[derive(Debug, Clone)]
pub struct OsPlatformPaths {
    user_font_dir: PathBuf,
    system_font_dir: PathBuf,
    scan_dirs: Vec<ScanDir>,
    data_dir: PathBuf,
}

impl OsPlatformPaths {
    /// Detects the font directories and data directory for the current user.
    #[must_use]
    pub fn detect() -> Self {
        let user_font_dir = default_user_font_dir();
        let system_font_dir = default_system_font_dir();
        let scan_dirs = default_scan_dirs(&user_font_dir, &system_font_dir);
        Self {
            user_font_dir,
            system_font_dir,
            scan_dirs,
            data_dir: default_data_dir(),
        }
    }

    /// Builds an explicit layout, mainly useful for integration tests.
    #[must_use]
    pub fn custom(
        user_font_dir: PathBuf,
        system_font_dir: PathBuf,
        mut scan_dirs: Vec<ScanDir>,
        data_dir: PathBuf,
    ) -> Self {
        if scan_dirs.is_empty() {
            scan_dirs = vec![
                ScanDir::new(user_font_dir.clone(), ScanSource::User),
                ScanDir::new(system_font_dir.clone(), ScanSource::System),
            ];
        }
        Self {
            user_font_dir,
            system_font_dir,
            scan_dirs,
            data_dir,
        }
    }
}

impl PlatformPaths for OsPlatformPaths {
    fn user_font_dir(&self) -> PathBuf {
        self.user_font_dir.clone()
    }

    fn system_font_dir(&self) -> PathBuf {
        self.system_font_dir.clone()
    }

    fn scan_dirs(&self) -> Vec<ScanDir> {
        self.scan_dirs.clone()
    }

    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
}

fn home_dir() -> PathBuf {
    directories::BaseDirs::new()
        .map_or_else(|| PathBuf::from("."), |dirs| dirs.home_dir().to_path_buf())
}

#[cfg(target_os = "macos")]
fn default_user_font_dir() -> PathBuf {
    home_dir().join("Library").join("Fonts")
}

#[cfg(target_os = "macos")]
fn default_system_font_dir() -> PathBuf {
    PathBuf::from("/Library/Fonts")
}

#[cfg(target_os = "macos")]
fn default_scan_dirs(user: &Path, system: &Path) -> Vec<ScanDir> {
    vec![
        ScanDir::new(user.to_path_buf(), ScanSource::User),
        ScanDir::new(system.to_path_buf(), ScanSource::System),
        ScanDir::new(PathBuf::from("/System/Library/Fonts"), ScanSource::System),
        ScanDir::new(PathBuf::from("/Network/Library/Fonts"), ScanSource::System),
    ]
}

#[cfg(target_os = "windows")]
fn default_user_font_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("AppData").join("Local"));
    base.join("Microsoft").join("Windows").join("Fonts")
}

#[cfg(target_os = "windows")]
fn default_system_font_dir() -> PathBuf {
    let windir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    windir.join("Fonts")
}

#[cfg(target_os = "windows")]
fn default_scan_dirs(user: &Path, system: &Path) -> Vec<ScanDir> {
    vec![
        ScanDir::new(user.to_path_buf(), ScanSource::User),
        ScanDir::new(system.to_path_buf(), ScanSource::System),
    ]
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn default_user_font_dir() -> PathBuf {
    home_dir().join(".local").join("share").join("fonts")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn default_system_font_dir() -> PathBuf {
    PathBuf::from("/usr/local/share/fonts")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn default_scan_dirs(user: &Path, system: &Path) -> Vec<ScanDir> {
    vec![
        ScanDir::new(user.to_path_buf(), ScanSource::User),
        ScanDir::new(home_dir().join(".fonts"), ScanSource::User),
        ScanDir::new(system.to_path_buf(), ScanSource::System),
        ScanDir::new(PathBuf::from("/usr/share/fonts"), ScanSource::System),
    ]
}

fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("org", "RsFont", "RsFont").map_or_else(
        || home_dir().join(".rsfont"),
        |dirs| dirs.data_dir().to_path_buf(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_layout_round_trips() {
        let paths = OsPlatformPaths::custom(
            PathBuf::from("/tmp/user-fonts"),
            PathBuf::from("/tmp/system-fonts"),
            Vec::new(),
            PathBuf::from("/tmp/data"),
        );
        assert_eq!(paths.user_font_dir(), PathBuf::from("/tmp/user-fonts"));
        assert_eq!(paths.system_font_dir(), PathBuf::from("/tmp/system-fonts"));
        assert_eq!(paths.scan_dirs().len(), 2);
        assert_eq!(paths.data_dir(), PathBuf::from("/tmp/data"));
    }

    #[test]
    fn detected_paths_are_absolute() {
        let paths = OsPlatformPaths::detect();
        assert!(paths.user_font_dir().is_absolute());
        assert!(paths.system_font_dir().is_absolute());
        assert!(paths.data_dir().is_absolute());
        assert!(!paths.scan_dirs().is_empty());
    }
}
