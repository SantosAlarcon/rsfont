//! WOFF 1.0 decompression into plain SFNT bytes.
//!
//! WOFF 1.0 is a thin wrapper around SFNT tables: each table is compressed
//! individually with zlib, while the table directory keeps everything else.
//! Reconstructing the original SFNT is therefore a small, well-specified job.

use std::io::Read as _;

use flate2::read::ZlibDecoder;

use rsfont_core::ParseError;

const WOFF_HEADER_LEN: usize = 44;
const WOFF_ENTRY_LEN: usize = 20;
const SFNT_OFFSET_TABLE_LEN: usize = 12;
const SFNT_RECORD_LEN: usize = 16;
const WOFF_SIGNATURE: &[u8; 4] = b"wOFF";

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn malformed(message: impl Into<String>) -> ParseError {
    ParseError::Malformed(message.into())
}

struct WoffEntry {
    tag: u32,
    offset: usize,
    compressed_length: usize,
    original_length: usize,
    original_checksum: u32,
}

fn parse_directory(bytes: &[u8], num_tables: usize) -> Result<Vec<WoffEntry>, ParseError> {
    let mut entries = Vec::with_capacity(num_tables);
    for index in 0..num_tables {
        let base = WOFF_HEADER_LEN + index * WOFF_ENTRY_LEN;
        let entry = WoffEntry {
            tag: read_u32(bytes, base),
            offset: read_u32(bytes, base + 4) as usize,
            compressed_length: read_u32(bytes, base + 8) as usize,
            original_length: read_u32(bytes, base + 12) as usize,
            original_checksum: read_u32(bytes, base + 16),
        };
        if entry.compressed_length > entry.original_length {
            return Err(malformed(format!(
                "WOFF table {} compressed length exceeds original length",
                entry.tag
            )));
        }
        let end = entry
            .offset
            .checked_add(entry.compressed_length)
            .ok_or_else(|| malformed("WOFF table offset overflow"))?;
        if end > bytes.len() {
            return Err(malformed(format!(
                "WOFF table {} extends past end of file",
                entry.tag
            )));
        }
        entries.push(entry);
    }

    // The OpenType specification requires the table directory to be sorted
    // by tag in ascending order.
    entries.sort_by_key(|entry| entry.tag);
    Ok(entries)
}

fn to_u16(value: usize, what: &str) -> Result<u16, ParseError> {
    u16::try_from(value).map_err(|_| malformed(format!("{what} out of range")))
}

fn to_u32(value: usize, what: &str) -> Result<u32, ParseError> {
    u32::try_from(value).map_err(|_| malformed(format!("{what} out of range")))
}

/// Decodes a WOFF 1.0 file into its original SFNT representation.
pub(crate) fn decode_woff1(bytes: &[u8]) -> Result<Vec<u8>, ParseError> {
    if bytes.len() < WOFF_HEADER_LEN || &bytes[0..4] != WOFF_SIGNATURE {
        return Err(malformed("truncated or invalid WOFF header"));
    }

    let flavor = read_u32(bytes, 4);
    let declared_length = read_u32(bytes, 8) as usize;
    let num_tables = read_u16(bytes, 12) as usize;
    let total_sfnt_size = read_u32(bytes, 16) as usize;

    if declared_length > bytes.len() {
        return Err(malformed(format!(
            "WOFF declares length {declared_length} but file is {} bytes",
            bytes.len()
        )));
    }
    let directory_end = WOFF_HEADER_LEN
        .checked_add(
            num_tables
                .checked_mul(WOFF_ENTRY_LEN)
                .ok_or_else(|| malformed("table count overflow"))?,
        )
        .ok_or_else(|| malformed("table directory overflow"))?;
    if directory_end > bytes.len() {
        return Err(malformed("WOFF table directory extends past end of file"));
    }

    let entries = parse_directory(bytes, num_tables)?;

    let directory_size = SFNT_OFFSET_TABLE_LEN + num_tables * SFNT_RECORD_LEN;
    let mut output = vec![0_u8; directory_size.max(total_sfnt_size)];
    output[0..4].copy_from_slice(&flavor.to_be_bytes());

    let (search_range, entry_selector) = search_parameters(num_tables);
    let range_shift = num_tables * SFNT_RECORD_LEN - search_range;
    let num_tables_field = to_u16(num_tables, "table count")?;
    let search_range_field = to_u16(search_range, "search range")?;
    let entry_selector_field = to_u16(entry_selector, "entry selector")?;
    let range_shift_field = to_u16(range_shift, "range shift")?;
    output[4..6].copy_from_slice(&num_tables_field.to_be_bytes());
    output[6..8].copy_from_slice(&search_range_field.to_be_bytes());
    output[8..10].copy_from_slice(&entry_selector_field.to_be_bytes());
    output[10..12].copy_from_slice(&range_shift_field.to_be_bytes());

    let mut data_cursor = directory_size;
    for (index, entry) in entries.iter().enumerate() {
        let compressed = &bytes[entry.offset..entry.offset + entry.compressed_length];
        let table_data = if entry.compressed_length < entry.original_length {
            decompress_zlib(compressed, entry.original_length, entry.tag)?
        } else {
            compressed.to_vec()
        };
        if table_data.len() != entry.original_length {
            return Err(malformed(format!(
                "WOFF table {} decoded to {} bytes, expected {}",
                entry.tag,
                table_data.len(),
                entry.original_length
            )));
        }

        let record = SFNT_OFFSET_TABLE_LEN + index * SFNT_RECORD_LEN;
        output[record..record + 4].copy_from_slice(&entry.tag.to_be_bytes());
        output[record + 4..record + 8].copy_from_slice(&entry.original_checksum.to_be_bytes());
        let data_offset = to_u32(data_cursor, "table offset")?;
        let original_length = to_u32(entry.original_length, "table length")?;
        output[record + 8..record + 12].copy_from_slice(&data_offset.to_be_bytes());
        output[record + 12..record + 16].copy_from_slice(&original_length.to_be_bytes());

        let table_end = data_cursor + entry.original_length;
        if table_end > output.len() {
            output.resize(table_end, 0);
        }
        output[data_cursor..table_end].copy_from_slice(&table_data);
        data_cursor = table_end + ((4 - (entry.original_length % 4)) % 4);
        if data_cursor > output.len() {
            output.resize(data_cursor, 0);
        }
    }

    Ok(output)
}

fn decompress_zlib(
    compressed: &[u8],
    expected_length: usize,
    tag: u32,
) -> Result<Vec<u8>, ParseError> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut table_data = Vec::with_capacity(expected_length);
    // Cap the read so a corrupt stream cannot allocate unbounded memory.
    decoder
        .by_ref()
        .take(expected_length as u64 + 1)
        .read_to_end(&mut table_data)
        .map_err(|error| malformed(format!("failed to inflate WOFF table {tag}: {error}")))?;
    Ok(table_data)
}

const fn search_parameters(num_tables: usize) -> (usize, usize) {
    if num_tables == 0 {
        return (0, 0);
    }
    let mut power = 1_usize;
    let mut selector = 0_usize;
    while power * 2 <= num_tables {
        power *= 2;
        selector += 1;
    }
    (power * 16, selector)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_parameters_follow_sfnt_rules() {
        assert_eq!(search_parameters(0), (0, 0));
        assert_eq!(search_parameters(1), (16, 0));
        assert_eq!(search_parameters(2), (32, 1));
        assert_eq!(search_parameters(3), (32, 1));
        assert_eq!(search_parameters(12), (128, 3));
    }

    #[test]
    fn rejects_non_woff_data() {
        assert!(matches!(
            decode_woff1(b"not a woff"),
            Err(ParseError::Malformed(_))
        ));
    }
}
