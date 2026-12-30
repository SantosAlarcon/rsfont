use std::path::PathBuf;

use rsfont_core::{FontParser, FontStyle};
use rsfont_infra::SkrifaFontParser;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    std::fs::read(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()))
}

#[test]
fn parses_static_ttf_metadata() {
    let parser = SkrifaFontParser::new();
    let faces = parser.parse(&fixture("Lato-Regular.ttf")).unwrap();
    assert_eq!(faces.len(), 1);
    let face = &faces[0];
    assert_eq!(face.names.family, "Lato");
    assert_eq!(face.names.subfamily, "Regular");
    assert_eq!(face.names.full_name, "Lato Regular");
    assert_eq!(face.names.postscript_name.as_deref(), Some("Lato-Regular"));
    assert_eq!(face.weight, 400);
    assert_eq!(face.stretch, 100);
    assert_eq!(face.style, FontStyle::Normal);
    assert!(!face.is_variable);
    assert!(face.axes.is_empty());
    assert!(face.named_instances.is_empty());
}

#[test]
fn parses_otf_cff_font() {
    let parser = SkrifaFontParser::new();
    let faces = parser.parse(&fixture("SourceCodePro-Regular.otf")).unwrap();
    assert_eq!(faces.len(), 1);
    let face = &faces[0];
    assert_eq!(face.names.family, "Source Code Pro");
    assert_eq!(face.weight, 400);
    assert_eq!(
        face.names.postscript_name.as_deref(),
        Some("SourceCodePro-Regular")
    );
    assert!(!face.is_variable);
}

#[test]
fn parses_variable_font_axes_and_instances() {
    let parser = SkrifaFontParser::new();
    let faces = parser.parse(&fixture("WorkSans-Variable.ttf")).unwrap();
    assert_eq!(faces.len(), 1);
    let face = &faces[0];
    assert_eq!(face.names.family, "Work Sans");
    assert!(face.is_variable);
    assert_eq!(face.axes.len(), 1);
    let wght = &face.axes[0];
    assert_eq!(wght.tag, "wght");
    assert_close(wght.min_value, 100.0);
    assert_close(wght.default_value, 400.0);
    assert_close(wght.max_value, 900.0);

    assert!(!face.named_instances.is_empty());
    let regular = face
        .named_instances
        .iter()
        .find(|instance| instance.name == "Regular")
        .expect("Work Sans should have a Regular named instance");
    assert_eq!(regular.coordinates, vec![("wght".to_string(), 400.0_f32)]);
    let black = face
        .named_instances
        .iter()
        .find(|instance| instance.name == "Black")
        .expect("Work Sans should have a Black named instance");
    assert_eq!(black.coordinates, vec![("wght".to_string(), 900.0_f32)]);
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn decodes_woff1_to_same_face_as_ttf() {
    let parser = SkrifaFontParser::new();
    let ttf = parser.parse(&fixture("Lato-Regular.ttf")).unwrap();
    let woff = parser.parse(&fixture("Lato-Regular.woff")).unwrap();
    assert_eq!(woff.len(), ttf.len());
    assert_eq!(woff[0].names, ttf[0].names);
    assert_eq!(woff[0].weight, ttf[0].weight);
}

#[test]
fn decodes_woff2_to_same_face_as_ttf() {
    let parser = SkrifaFontParser::new();
    let ttf = parser.parse(&fixture("Lato-Regular.ttf")).unwrap();
    let woff2 = parser.parse(&fixture("Lato-Regular.woff2")).unwrap();
    assert_eq!(woff2.len(), ttf.len());
    assert_eq!(woff2[0].names, ttf[0].names);
    assert_eq!(woff2[0].weight, ttf[0].weight);
}

#[test]
fn parses_all_faces_in_constructed_ttc() {
    let parser = SkrifaFontParser::new();
    let collection = build_ttc(&[
        &fixture("Lato-Regular.ttf"),
        &fixture("SourceCodePro-Regular.otf"),
    ]);
    let faces = parser.parse(&collection).unwrap();
    assert_eq!(faces.len(), 2);
    assert_eq!(faces[0].names.family, "Lato");
    assert_eq!(faces[1].names.family, "Source Code Pro");
}

#[test]
fn corrupt_inputs_return_errors_without_panicking() {
    let parser = SkrifaFontParser::new();
    assert!(parser.parse(b"").is_err());
    assert!(parser.parse(b"hello world").is_err());

    let mut truncated_woff = fixture("Lato-Regular.woff");
    truncated_woff.truncate(100);
    assert!(parser.parse(&truncated_woff).is_err());

    let mut truncated_woff2 = fixture("Lato-Regular.woff2");
    truncated_woff2.truncate(100);
    assert!(parser.parse(&truncated_woff2).is_err());

    let mut corrupted_ttf = fixture("Lato-Regular.ttf");
    corrupted_ttf.truncate(20);
    assert!(parser.parse(&corrupted_ttf).is_err());
}

/// Wraps several plain SFNT files into a TrueType collection, duplicating
/// table data for each font so the fixture is self-contained.
fn build_ttc(fonts: &[&[u8]]) -> Vec<u8> {
    fn table_records(font: &[u8]) -> (u32, Vec<(u32, u32, u32, u32)>) {
        let sfnt_version = u32::from_be_bytes(font[0..4].try_into().unwrap());
        let num_tables = u16::from_be_bytes(font[4..6].try_into().unwrap()) as usize;
        let mut records = Vec::with_capacity(num_tables);
        for index in 0..num_tables {
            let base = 12 + index * 16;
            let tag = u32::from_be_bytes(font[base..base + 4].try_into().unwrap());
            let checksum = u32::from_be_bytes(font[base + 4..base + 8].try_into().unwrap());
            let offset = u32::from_be_bytes(font[base + 8..base + 12].try_into().unwrap());
            let length = u32::from_be_bytes(font[base + 12..base + 16].try_into().unwrap());
            records.push((tag, checksum, offset, length));
        }
        (sfnt_version, records)
    }

    let parsed: Vec<_> = fonts.iter().map(|font| table_records(font)).collect();

    // TTC header: tag + version + numFonts + offsets.
    let mut output = Vec::new();
    output.extend_from_slice(b"ttcf");
    output.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    output.extend_from_slice(&u32::try_from(fonts.len()).unwrap().to_be_bytes());
    let header_len = 12 + 4 * fonts.len();
    // Compute sequential layout offsets.
    let mut cursor = header_len;
    let mut font_offsets = Vec::new();
    for (_, records) in &parsed {
        font_offsets.push(cursor);
        cursor += 12 + records.len() * 16;
        for (_, _, _, length) in records {
            cursor += (*length as usize + 3) & !3;
        }
    }
    for offset in &font_offsets {
        output.extend_from_slice(&u32::try_from(*offset).unwrap().to_be_bytes());
    }

    for (index, (sfnt_version, records)) in parsed.iter().enumerate() {
        let font_start = font_offsets[index];
        debug_assert_eq!(output.len(), font_start);
        let num_tables = u16::try_from(records.len()).unwrap();
        let (search_range, entry_selector) = search_parameters(num_tables as usize);
        let range_shift = num_tables as usize * 16 - search_range;
        output.extend_from_slice(&sfnt_version.to_be_bytes());
        output.extend_from_slice(&num_tables.to_be_bytes());
        output.extend_from_slice(&u16::try_from(search_range).unwrap().to_be_bytes());
        output.extend_from_slice(&u16::try_from(entry_selector).unwrap().to_be_bytes());
        output.extend_from_slice(&u16::try_from(range_shift).unwrap().to_be_bytes());

        let data_start = font_start + 12 + records.len() * 16;
        let mut data_cursor = data_start;
        let mut table_data = Vec::new();
        for (tag, checksum, old_offset, length) in records {
            output.extend_from_slice(&tag.to_be_bytes());
            output.extend_from_slice(&checksum.to_be_bytes());
            output.extend_from_slice(&u32::try_from(data_cursor).unwrap().to_be_bytes());
            output.extend_from_slice(&length.to_be_bytes());
            let source_start = *old_offset as usize;
            let table = &fonts[index][source_start..source_start + *length as usize];
            table_data.extend_from_slice(table);
            let padded = (*length as usize + 3) & !3;
            table_data.resize(table_data.len() + (padded - table.len()), 0);
            data_cursor += padded;
        }
        output.extend_from_slice(&table_data);
    }

    output
}

fn search_parameters(num_tables: usize) -> (usize, usize) {
    let mut power = 1;
    let mut selector = 0;
    while power * 2 <= num_tables {
        power *= 2;
        selector += 1;
    }
    (power * 16, selector)
}
