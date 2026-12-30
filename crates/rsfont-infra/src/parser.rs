//! Font parsing adapter backed by `read-fonts` / `skrifa`.
//!
//! Container handling:
//! - Plain SFNT (`.ttf`, `.otf`, `.ttc`/`.otc`) is handed to the parser as-is.
//! - WOFF 1.0 is inflated table-by-table by our own decoder.
//! - WOFF 2.0 is decoded to SFNT by the `woff2-patched` crate.
//!
//! In every case the parser sees plain SFNT bytes, and file identity hashing
//! happens before decoding so hashes always describe the original file.

use std::borrow::Cow;
use std::io::Cursor;
use std::sync::Arc;

use read_fonts::model::attribute::Style as ModelStyle;
use read_fonts::model::{Blob, Font};
use read_fonts::types::NameId;

use rsfont_core::{
    Axis, FaceMetadata, FaceNames, FontParser, FontStyle, NamedInstance, ParseError,
};

use crate::woff::decode_woff1;

const MAX_FACES_PER_FILE: u32 = 4096;

/// Parser for every font format supported by RsFont.
#[derive(Debug, Clone, Copy, Default)]
pub struct SkrifaFontParser;

impl SkrifaFontParser {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl FontParser for SkrifaFontParser {
    fn parse(&self, bytes: &[u8]) -> Result<Vec<FaceMetadata>, ParseError> {
        let sfnt = decode_container(bytes)?;
        parse_sfnt_faces(sfnt.as_ref())
    }
}

fn malformed(message: impl Into<String>) -> ParseError {
    ParseError::Malformed(message.into())
}

pub(crate) fn decode_container(bytes: &[u8]) -> Result<Cow<'_, [u8]>, ParseError> {
    let Some(magic) = bytes.get(0..4) else {
        return Err(ParseError::UnrecognizedFormat);
    };

    if magic == b"wOFF" {
        return decode_woff1(bytes).map(Cow::Owned);
    }
    if magic == b"wOF2" {
        let decoded = woff2_patched::decode::convert_woff2_to_ttf(&mut Cursor::new(bytes))
            .map_err(|error| match error {
                woff2_patched::decode::DecodeError::Unsupported(feature) => {
                    ParseError::Unsupported(feature.to_string())
                }
                other @ woff2_patched::decode::DecodeError::Invalid(_) => {
                    ParseError::Malformed(other.to_string())
                }
            })?;
        return Ok(Cow::Owned(decoded));
    }

    let is_sfnt = matches!(
        magic,
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1" | b"ttcf"
    );
    if is_sfnt {
        Ok(Cow::Borrowed(bytes))
    } else {
        Err(ParseError::UnrecognizedFormat)
    }
}

fn parse_sfnt_faces(sfnt: &[u8]) -> Result<Vec<FaceMetadata>, ParseError> {
    validate_structure(sfnt)?;

    // Validate the top-level structure (table directory bounds, collection
    // offsets) before handing data to the higher-level model, which loads
    // tables lazily and would otherwise tolerate truncated files.
    let file = read_fonts::FileRef::new(sfnt).map_err(|error| malformed(error.to_string()))?;
    for font in file.fonts() {
        font.map_err(|error| malformed(error.to_string()))?;
    }

    let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(sfnt.to_vec());
    let blob = Blob::from(source);

    let mut faces = Vec::new();
    for index in 0..MAX_FACES_PER_FILE {
        let Some(font) = Font::new(blob.clone(), index) else {
            break;
        };
        faces.push(extract_face(&font));
    }

    if faces.is_empty() {
        return Err(malformed("no readable font faces found"));
    }
    Ok(faces)
}

fn validate_structure(sfnt: &[u8]) -> Result<(), ParseError> {
    fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
        let slice = bytes.get(offset..offset + 2)?;
        Some(u16::from_be_bytes([slice[0], slice[1]]))
    }

    fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
        let slice = bytes.get(offset..offset + 4)?;
        Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn directory_fits(bytes: &[u8], directory_offset: usize) -> bool {
        let Some(num_tables) = read_u16(bytes, directory_offset + 4) else {
            return false;
        };
        let Some(end) = directory_offset
            .checked_add(12)
            .and_then(|start| start.checked_add(usize::from(num_tables) * 16))
        else {
            return false;
        };
        end <= bytes.len()
    }

    let Some(magic) = sfnt.get(0..4) else {
        return Err(malformed("sfnt data is too short"));
    };
    if magic == b"ttcf" {
        let count = read_u32(sfnt, 8).ok_or_else(|| malformed("truncated TTC header"))?;
        let count = count as usize;
        let offsets_end = 12_usize
            .checked_add(count.saturating_mul(4))
            .ok_or_else(|| malformed("TTC header overflow"))?;
        if count == 0 || offsets_end > sfnt.len() {
            return Err(malformed("truncated TTC offset table"));
        }
        for index in 0..count {
            let offset = read_u32(sfnt, 12 + index * 4)
                .ok_or_else(|| malformed("truncated TTC offset table"))?
                as usize;
            if !directory_fits(sfnt, offset) {
                return Err(malformed("TTC face table directory is out of bounds"));
            }
        }
        return Ok(());
    }

    if !directory_fits(sfnt, 0) {
        return Err(malformed("SFNT table directory is out of bounds"));
    }
    Ok(())
}

fn extract_face(font: &Font) -> FaceMetadata {
    let names = font.names();

    let localized = |id: NameId| -> Option<String> {
        names
            .get(id)
            .and_then(|name| name.english_or_first())
            .map(|localized| localized.name().to_string())
            .filter(|value| !value.trim().is_empty())
    };

    let family = localized(NameId::TYPOGRAPHIC_FAMILY_NAME)
        .or_else(|| localized(NameId::FAMILY_NAME))
        .unwrap_or_else(|| "Unknown".to_string());
    let subfamily = localized(NameId::TYPOGRAPHIC_SUBFAMILY_NAME)
        .or_else(|| localized(NameId::SUBFAMILY_NAME))
        .unwrap_or_else(|| "Regular".to_string());
    let full_name = localized(NameId::FULL_NAME).unwrap_or_else(|| format!("{family} {subfamily}"));
    let postscript_name = localized(NameId::POSTSCRIPT_NAME);

    let attributes = font.default_attributes();
    let weight = rounded_attribute(attributes.weight.value(), 400);
    let stretch = rounded_attribute(attributes.width.percentage(), 100);
    let style = match attributes.style {
        ModelStyle::Normal => FontStyle::Normal,
        ModelStyle::Italic => FontStyle::Italic,
        ModelStyle::Oblique(_) => FontStyle::Oblique,
    };

    let axes: Vec<Axis> = font
        .axes()
        .iter()
        .map(|axis| Axis {
            tag: axis.tag().to_string(),
            min_value: axis.min_value(),
            default_value: axis.default_value(),
            max_value: axis.max_value(),
        })
        .collect();

    let named_instances: Vec<NamedInstance> = font
        .named_instances()
        .iter()
        .map(|instance| {
            let name = localized(instance.subfamily_name())
                .unwrap_or_else(|| format!("Instance {}", instance.index() + 1));
            let coordinates = instance
                .variations()
                .map(|variation| (variation.tag.to_string(), variation.value))
                .collect();
            NamedInstance { name, coordinates }
        })
        .collect();

    FaceMetadata {
        names: FaceNames {
            family,
            subfamily,
            full_name,
            postscript_name,
        },
        weight,
        stretch,
        style,
        is_variable: !axes.is_empty(),
        axes,
        named_instances,
    }
}

fn rounded_attribute(value: f32, fallback: u16) -> u16 {
    if !value.is_finite() {
        return fallback;
    }
    let rounded = value.round().clamp(1.0, 1000.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        rounded as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_rejected() {
        let parser = SkrifaFontParser::new();
        assert!(matches!(
            parser.parse(b"definitely not a font"),
            Err(ParseError::UnrecognizedFormat)
        ));
        assert!(matches!(
            parser.parse(b"OTTOnotreally"),
            Err(ParseError::Malformed(_))
        ));
    }
}
