//! Text preview rasterization for the font details panel.
//!
//! Renders a short sample string for a single face into an 8-bit alpha
//! bitmap using `swash` for shaping and outline rasterization. Decoded
//! SFNT bytes are cached by path + content hash so repeated renders
//! (slider drags) do not re-read or re-decode the file every time.

use std::path::PathBuf;

use rsfont_core::ContentHash;
use swash::FontRef;
use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::{Direction, ShapeContext};
use swash::text::Script;

use crate::hash::hash_bytes;
use crate::parser::decode_container;

/// Smallest accepted em size in pixels; smaller requests are clamped.
const MIN_SIZE_PX: f32 = 1.0;
/// Largest accepted em size in pixels; larger requests are clamped.
const MAX_SIZE_PX: f32 = 720.0;
/// Smallest accepted wrap width in pixels; smaller requests are clamped.
const MIN_WIDTH_PX: f32 = 8.0;
/// Largest accepted wrap width in pixels; larger requests are clamped.
const MAX_WIDTH_PX: f32 = 4000.0;
/// Hard cap on either canvas dimension, guards giant allocations.
const MAX_DIMENSION: usize = 4096;
/// Padding around the rendered text, in pixels (float form for layout).
const PADDING_F: f32 = 8.0;

/// Failures while rendering a font preview.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// The font file could not be read from disk.
    #[error("could not read the font file: {0}")]
    Io(#[from] std::io::Error),
    /// The file on disk no longer matches the hash recorded at scan time.
    #[error("the font file changed on disk")]
    SourceChanged,
    /// The file does not decode as a supported font container.
    #[error("the font file could not be decoded")]
    Decode,
    /// The requested face index does not exist in the file.
    #[error("the font file contains no such face")]
    MissingFace,
    /// The preview would exceed the maximum canvas size.
    #[error("the preview is too large")]
    TooLarge,
}

/// Everything needed to render a single preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewSpec {
    /// Path of the font file on disk.
    pub path: PathBuf,
    /// Content hash recorded when the file was scanned.
    pub content_hash: ContentHash,
    /// Face index inside the file (0 for single-face files).
    pub face_index: usize,
    /// Sample text to shape; may contain newlines.
    pub text: String,
    /// Requested em size in pixels.
    pub size_px: f32,
    /// Wrap width in pixels.
    pub max_width_px: f32,
    /// Variation axis coordinates as `(tag, value)` pairs.
    pub variations: Vec<(String, f32)>,
}

/// A rasterized preview: row-major 8-bit alpha coverage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewImage {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height` alpha samples, row-major, 0 = transparent.
    pub alpha: Vec<u8>,
}

impl PreviewImage {
    /// True when the image has no pixels (empty sample text).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// One laid-out line: its text plus measured advance width.
struct Line {
    text: String,
    width: f32,
}

/// Cached decoded SFNT bytes for one file.
#[derive(Debug)]
struct DecodedFont {
    path: PathBuf,
    hash: ContentHash,
    sfnt: Vec<u8>,
}

/// Rasterizes text previews, caching decoded font bytes between renders.
pub struct PreviewRenderer {
    scale: ScaleContext,
    shape: ShapeContext,
    cache: Option<DecodedFont>,
}

impl Default for PreviewRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewRenderer {
    /// Creates a renderer with empty caches.
    #[must_use]
    pub fn new() -> Self {
        Self {
            scale: ScaleContext::new(),
            shape: ShapeContext::new(),
            cache: None,
        }
    }

    /// Renders `spec` into an alpha bitmap.
    ///
    /// Empty sample text yields an empty image without touching the disk.
    /// Size and wrap width outside the accepted ranges are clamped.
    ///
    /// # Errors
    ///
    /// Returns [`PreviewError::Io`] when the file cannot be read,
    /// [`PreviewError::SourceChanged`] when its content no longer matches
    /// `content_hash`, [`PreviewError::Decode`] / [`PreviewError::MissingFace`]
    /// for unusable files, and [`PreviewError::TooLarge`] when the laid-out
    /// text would exceed the maximum canvas size.
    pub fn render(&mut self, spec: &PreviewSpec) -> Result<PreviewImage, PreviewError> {
        let size_px = sane(spec.size_px, MIN_SIZE_PX, MAX_SIZE_PX)?;
        let max_width_px = sane(spec.max_width_px, MIN_WIDTH_PX, MAX_WIDTH_PX)?;
        if spec.text.is_empty() {
            return Ok(PreviewImage {
                width: 0,
                height: 0,
                alpha: Vec::new(),
            });
        }

        let Self {
            scale,
            shape,
            cache,
        } = self;
        let sfnt = load_sfnt(cache, spec)?;
        let font = FontRef::from_index(sfnt, spec.face_index).ok_or(PreviewError::MissingFace)?;
        let settings: Vec<(&str, f32)> = spec
            .variations
            .iter()
            .map(|(tag, value)| (tag.as_str(), *value))
            .collect();

        let lines = break_lines(shape, font, size_px, &settings, &spec.text, max_width_px);
        if lines.is_empty() {
            return Ok(PreviewImage {
                width: 0,
                height: 0,
                alpha: Vec::new(),
            });
        }

        let metrics = measure(shape, font, size_px, &settings);
        let ascent = metrics.ascent.max(0.0);
        let line_height =
            (ascent + metrics.descent.abs() + metrics.leading.max(0.0)).max(size_px * 1.1);

        let widest = lines.iter().map(|line| line.width).fold(0.0_f32, f32::max);
        let width = canvas_extent(widest + PADDING_F * 2.0)?;
        #[allow(clippy::cast_precision_loss)]
        let height_extent = lines.len() as f32 * line_height + PADDING_F * 2.0;
        let height = canvas_extent(height_extent)?;

        let mut alpha = vec![0_u8; width * height];
        let mut scaler = scale
            .builder(font)
            .size(size_px)
            .variations(settings.iter().copied())
            .build();
        let render = Render::new(&[Source::Outline]);

        let mut baseline = PADDING_F + ascent;
        for line in &lines {
            let mut pen = PADDING_F;
            let mut shaper = shape
                .builder(font)
                .script(Script::Latin)
                .direction(Direction::LeftToRight)
                .size(size_px)
                .variations(settings.iter().copied())
                .build();
            shaper.add_str(&line.text);
            shaper.shape_with(|cluster| {
                for glyph in cluster.glyphs {
                    if let Some(image) = render.render(&mut scaler, glyph.id) {
                        blit(
                            &mut alpha,
                            width,
                            height,
                            pen + glyph.x,
                            baseline - glyph.y,
                            &image,
                        );
                    }
                    pen += glyph.advance;
                }
            });
            baseline += line_height;
        }

        Ok(PreviewImage {
            width,
            height,
            alpha,
        })
    }
}

/// Clamps a finite request into `[min, max]`; non-finite input is rejected.
fn sane(value: f32, min: f32, max: f32) -> Result<f32, PreviewError> {
    if value.is_finite() {
        Ok(value.clamp(min, max))
    } else {
        Err(PreviewError::TooLarge)
    }
}

/// Converts a float pixel extent into a bounded canvas dimension.
fn canvas_extent(extent: f32) -> Result<usize, PreviewError> {
    if !extent.is_finite() || extent <= 0.0 {
        return Err(PreviewError::TooLarge);
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        let pixels = extent.ceil() as usize;
        if pixels > MAX_DIMENSION {
            return Err(PreviewError::TooLarge);
        }
        Ok(pixels)
    }
}

/// Returns the cached decoded SFNT bytes, re-reading the file on a miss.
fn load_sfnt<'a>(
    cache: &'a mut Option<DecodedFont>,
    spec: &PreviewSpec,
) -> Result<&'a [u8], PreviewError> {
    let stale = match cache {
        Some(font) => font.path != spec.path || font.hash != spec.content_hash,
        None => true,
    };
    if stale {
        let bytes = std::fs::read(&spec.path)?;
        if hash_bytes(&bytes) != spec.content_hash {
            return Err(PreviewError::SourceChanged);
        }
        let sfnt = decode_container(&bytes)
            .map_err(|_| PreviewError::Decode)?
            .into_owned();
        *cache = Some(DecodedFont {
            path: spec.path.clone(),
            hash: spec.content_hash,
            sfnt,
        });
    }
    match cache {
        Some(font) => Ok(&font.sfnt),
        None => Err(PreviewError::Decode),
    }
}

/// Builds a throwaway shaper to read the face metrics at `size_px`.
fn measure(
    shape: &mut ShapeContext,
    font: FontRef<'_>,
    size_px: f32,
    settings: &[(&str, f32)],
) -> swash::Metrics {
    shape
        .builder(font)
        .script(Script::Latin)
        .direction(Direction::LeftToRight)
        .size(size_px)
        .variations(settings.iter().copied())
        .build()
        .metrics()
}

/// Splits `text` on newlines and wraps each segment to `max_width`.
fn break_lines(
    shape: &mut ShapeContext,
    font: FontRef<'_>,
    size_px: f32,
    settings: &[(&str, f32)],
    text: &str,
    max_width: f32,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = text;
    loop {
        let (segment, tail) = match rest.find('\n') {
            Some(index) => (&rest[..index], Some(&rest[index + 1..])),
            None => (rest, None),
        };
        let mut segment = segment;
        while !segment.is_empty() {
            let (line, remainder) = fit_line(shape, font, size_px, settings, segment, max_width);
            lines.push(line);
            segment = remainder;
        }
        match tail {
            Some(next) => rest = next,
            None => break,
        }
    }
    lines
}

/// Shapes `text` and cuts it at the last word boundary before the wrap
/// width (or a hard cut when no boundary fits). Always makes progress:
/// the returned remainder is strictly shorter whenever it is non-empty.
fn fit_line<'a>(
    shape: &mut ShapeContext,
    font: FontRef<'_>,
    size_px: f32,
    settings: &[(&str, f32)],
    text: &'a str,
    max_width: f32,
) -> (Line, &'a str) {
    let mut shaper = shape
        .builder(font)
        .script(Script::Latin)
        .direction(Direction::LeftToRight)
        .size(size_px)
        .variations(settings.iter().copied())
        .build();

    let mut pen = 0.0_f32;
    let mut before = 0.0_f32;
    let mut break_at: Option<(usize, f32)> = None;
    let mut overflow_at: Option<(usize, f32)> = None;

    shaper.add_str(text);
    shaper.shape_with(|cluster| {
        let range = cluster.source.to_range();
        let (start, end) = (range.start, range.end);
        before = pen;
        for glyph in cluster.glyphs {
            pen += glyph.advance;
        }
        if overflow_at.is_none() && pen > max_width {
            // Cut before the overflowing cluster, but never at offset 0 so
            // the caller always makes progress; fall back to the whole
            // segment when the cluster carries no source range.
            let cut = if start > 0 {
                start
            } else if end > 0 {
                end
            } else {
                text.len()
            };
            overflow_at = Some((cut, before));
        }
        let source = &text[range];
        if source.ends_with(' ') || source.ends_with('-') {
            break_at = Some((end, pen));
        }
    });

    let Some((overflow_cut, overflow_width)) = overflow_at else {
        return (
            Line {
                text: text.to_string(),
                width: pen,
            },
            "",
        );
    };
    let (cut, width) = match break_at {
        Some((boundary, boundary_width)) if boundary > 0 && boundary < overflow_cut => {
            (boundary, boundary_width)
        }
        _ => (overflow_cut, overflow_width),
    };
    let (line, remainder) = text.split_at(cut);
    (
        Line {
            text: line.to_string(),
            width,
        },
        remainder.trim_start(),
    )
}

/// Composites one glyph mask onto the canvas at the given pen position.
///
/// `origin_x` / `origin_y` are the glyph origin in canvas coordinates
/// (y grows downward); the image placement is relative to that origin.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]
fn blit(
    canvas: &mut [u8],
    canvas_width: usize,
    canvas_height: usize,
    origin_x: f32,
    origin_y: f32,
    image: &Image,
) {
    // MVP: outline masks only; color/subpixel sources are skipped.
    if !matches!(image.content, Content::Mask) {
        return;
    }
    let image_width = image.placement.width as usize;
    let image_height = image.placement.height as usize;
    if image_width == 0 || image_height == 0 || image.data.len() < image_width * image_height {
        return;
    }
    let left = (origin_x + image.placement.left as f32).round() as i64;
    let top = (origin_y - image.placement.top as f32).round() as i64;

    for row in 0..image_height {
        let destination_y = top + row as i64;
        if destination_y < 0 || destination_y as usize >= canvas_height {
            continue;
        }
        for column in 0..image_width {
            let destination_x = left + column as i64;
            if destination_x < 0 || destination_x as usize >= canvas_width {
                continue;
            }
            let value = image.data[row * image_width + column];
            let index = destination_y as usize * canvas_width + destination_x as usize;
            // Max-composite so overlapping marks never darken twice.
            if value > canvas[index] {
                canvas[index] = value;
            }
        }
    }
}
