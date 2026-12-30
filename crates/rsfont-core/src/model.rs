//! Core domain types for RsFont.
//!
//! Everything in this module is plain data with no I/O and no dependency on
//! the GUI or on any storage backend.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Font container format supported by RsFont.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontFormat {
    Ttf,
    Otf,
    Ttc,
    Woff,
    Woff2,
}

impl FontFormat {
    /// Maps a file extension (without the leading dot, any case) to a format.
    #[must_use]
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "ttf" => Some(Self::Ttf),
            "otf" => Some(Self::Otf),
            "ttc" | "otc" => Some(Self::Ttc),
            "woff" => Some(Self::Woff),
            "woff2" => Some(Self::Woff2),
            _ => None,
        }
    }

    /// Maps a filesystem path to a format based on its extension.
    #[must_use]
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::from_extension)
    }

    /// Canonical lowercase extension for this format.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Ttf => "ttf",
            Self::Otf => "otf",
            Self::Ttc => "ttc",
            Self::Woff => "woff",
            Self::Woff2 => "woff2",
        }
    }

    /// Stable identifier stored in the catalog.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ttf => "ttf",
            Self::Otf => "otf",
            Self::Ttc => "ttc",
            Self::Woff => "woff",
            Self::Woff2 => "woff2",
        }
    }

    /// Parses the stable identifier stored in the catalog.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ttf" => Some(Self::Ttf),
            "otf" => Some(Self::Otf),
            "ttc" => Some(Self::Ttc),
            "woff" => Some(Self::Woff),
            "woff2" => Some(Self::Woff2),
            _ => None,
        }
    }
}

impl fmt::Display for FontFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ttf => "TTF",
            Self::Otf => "OTF",
            Self::Ttc => "TTC",
            Self::Woff => "WOFF",
            Self::Woff2 => "WOFF2",
        })
    }
}

/// Slant style of a font face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}

impl FontStyle {
    /// Stable identifier stored in the catalog.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Italic => "italic",
            Self::Oblique => "oblique",
        }
    }

    /// Parses the stable identifier stored in the catalog.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "italic" => Some(Self::Italic),
            "oblique" => Some(Self::Oblique),
            _ => None,
        }
    }
}

impl fmt::Display for FontStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Normal => "Normal",
            Self::Italic => "Italic",
            Self::Oblique => "Oblique",
        })
    }
}

/// A variation axis of a variable font.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    /// Four-character axis tag, for example `wght`.
    pub tag: String,
    pub min_value: f32,
    pub default_value: f32,
    pub max_value: f32,
}

/// A named location in a variable font's design space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedInstance {
    pub name: String,
    /// Axis tag and user-space value pairs, in font axis order.
    pub coordinates: Vec<(String, f32)>,
}

/// Human-readable names of a font face.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceNames {
    /// Typographic family name when present, otherwise the legacy family name.
    pub family: String,
    /// Typographic subfamily when present, otherwise the legacy subfamily.
    pub subfamily: String,
    pub full_name: String,
    pub postscript_name: Option<String>,
}

/// Metadata extracted from a single font face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceMetadata {
    pub names: FaceNames,
    /// OS/2 weight class, 1..=1000.
    pub weight: u16,
    /// Width as a percentage of normal, for example 100 for normal width.
    pub stretch: u16,
    pub style: FontStyle,
    pub is_variable: bool,
    pub axes: Vec<Axis>,
    pub named_instances: Vec<NamedInstance>,
}

/// Where a font file was discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScanSource {
    User,
    System,
    Custom,
}

impl ScanSource {
    /// Stable identifier stored in the catalog.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::System => "system",
            Self::Custom => "custom",
        }
    }

    /// Parses the stable identifier stored in the catalog.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "system" => Some(Self::System),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Content-based identity of a font file, computed over the original on-disk bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ContentHash(pub [u8; 32]);

impl ContentHash {
    /// Lowercase hexadecimal representation.
    #[must_use]
    pub fn to_hex(&self) -> String {
        let mut output = String::with_capacity(64);
        for byte in self.0 {
            use std::fmt::Write as _;
            let _ = write!(output, "{byte:02x}");
        }
        output
    }

    /// Raw bytes, as stored in SQLite.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Rebuilds a hash from raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// A directory that the scanner should inspect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanDir {
    pub path: PathBuf,
    pub source: ScanSource,
}

/// File metadata used to skip unchanged files during incremental scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFingerprint {
    pub path: PathBuf,
    pub size: u64,
    pub modified_unix: i64,
}

/// A face discovered in a font file.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedFace {
    pub face_index: u32,
    pub metadata: FaceMetadata,
}

/// A parsed, not-yet-indexed font file.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub format: FontFormat,
    pub size: u64,
    pub modified_unix: i64,
    pub content_hash: ContentHash,
    pub source: ScanSource,
    pub faces: Vec<ScannedFace>,
}

/// A file that could not be read or parsed during a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanDiagnostic {
    pub path: PathBuf,
    pub message: String,
}

/// A font face as stored in the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedFace {
    pub id: i64,
    pub file_id: i64,
    pub path: PathBuf,
    pub format: FontFormat,
    pub face_index: u32,
    pub content_hash: ContentHash,
    pub source: ScanSource,
    pub metadata: FaceMetadata,
}

/// Filter applied when listing fonts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontQuery {
    /// Free-text match against family, subfamily, full and PostScript names.
    pub text: Option<String>,
    pub format: Option<FontFormat>,
    pub variable_only: bool,
}

/// Aggregate counts reported by the catalog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CatalogStats {
    pub files: u64,
    pub faces: u64,
    pub installs: u64,
}

/// Target location for an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstallTarget {
    User,
    System,
}

impl InstallTarget {
    /// Stable identifier stored in the catalog.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::System => "system",
        }
    }

    /// Parses the stable identifier stored in the catalog.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// Directory the scanner should inspect, with its origin.
impl ScanDir {
    /// Creates a scan directory descriptor.
    #[must_use]
    pub fn new(path: PathBuf, source: ScanSource) -> Self {
        Self { path, source }
    }
}

/// The result of a successful install operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReceipt {
    pub installed_path: PathBuf,
    pub target: InstallTarget,
}

/// An install tracked by the catalog. Uninstalling is only allowed for entries
/// present in this ledger and whose file still matches the recorded hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRecord {
    pub installed_path: PathBuf,
    pub content_hash: ContentHash,
    pub target: InstallTarget,
    pub source_path: PathBuf,
    pub family: String,
    pub full_name: String,
    pub installed_at_unix: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_round_trips_through_extension() {
        for format in [
            FontFormat::Ttf,
            FontFormat::Otf,
            FontFormat::Ttc,
            FontFormat::Woff,
            FontFormat::Woff2,
        ] {
            assert_eq!(FontFormat::from_extension(format.extension()), Some(format));
            assert_eq!(FontFormat::parse(format.as_str()), Some(format));
        }
        assert_eq!(FontFormat::from_extension("TTF"), Some(FontFormat::Ttf));
        assert_eq!(FontFormat::from_extension("otc"), Some(FontFormat::Ttc));
        assert_eq!(FontFormat::from_extension("txt"), None);
    }

    #[test]
    fn formats_resolve_from_paths() {
        assert_eq!(
            FontFormat::from_path(std::path::Path::new("fonts/Inter.woff2")),
            Some(FontFormat::Woff2)
        );
        assert_eq!(FontFormat::from_path(std::path::Path::new("README")), None);
    }

    #[test]
    fn style_and_target_round_trip() {
        for style in [FontStyle::Normal, FontStyle::Italic, FontStyle::Oblique] {
            assert_eq!(FontStyle::parse(style.as_str()), Some(style));
        }
        for target in [InstallTarget::User, InstallTarget::System] {
            assert_eq!(InstallTarget::parse(target.as_str()), Some(target));
        }
    }

    #[test]
    fn hash_hex_is_64_lowercase_chars() {
        let hash = ContentHash([0xab; 32]);
        let hex = hash.to_hex();
        assert_eq!(hex.len(), 64);
        assert!(
            hex.chars()
                .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
        );
        assert_eq!(hash.to_string(), hex);
    }
}
