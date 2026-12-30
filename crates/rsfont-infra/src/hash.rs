//! Content hashing for font files.

use rsfont_core::ContentHash;

/// Computes the content hash of the original on-disk bytes of a font file.
#[must_use]
pub fn hash_bytes(bytes: &[u8]) -> ContentHash {
    ContentHash::from_bytes(*blake3::hash(bytes).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_content_sensitive() {
        let first = hash_bytes(b"hello font");
        let second = hash_bytes(b"hello font");
        let different = hash_bytes(b"hello fonts");
        assert_eq!(first, second);
        assert_ne!(first, different);
    }
}
