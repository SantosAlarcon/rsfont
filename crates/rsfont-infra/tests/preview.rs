//! Preview rasterization tests: every supported container renders ink,
//! layout responds to size/width/axis inputs, and errors stay structured.

use std::path::{Path, PathBuf};

use rsfont_infra::{PreviewError, PreviewRenderer, PreviewSpec, hash_bytes};

const SAMPLE: &str = "The quick brown fox jumps over the lazy dog";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn spec_for(path: &Path, text: &str) -> PreviewSpec {
    let bytes = std::fs::read(path).expect("fixture readable");
    PreviewSpec {
        path: path.to_path_buf(),
        content_hash: hash_bytes(&bytes),
        face_index: 0,
        text: text.to_string(),
        size_px: 36.0,
        max_width_px: 400.0,
        variations: Vec::new(),
    }
}

fn has_ink(image: &rsfont_infra::PreviewImage) -> bool {
    image.alpha.iter().any(|&value| value > 0)
}

#[test]
fn renders_ink_for_every_supported_container() {
    for name in [
        "Lato-Regular.ttf",
        "SourceCodePro-Regular.otf",
        "Lato-Regular.woff",
        "Lato-Regular.woff2",
    ] {
        let path = fixture(name);
        let mut renderer = PreviewRenderer::new();
        let image = renderer
            .render(&spec_for(&path, SAMPLE))
            .unwrap_or_else(|error| panic!("{name} should render: {error}"));
        assert!(image.width > 0, "{name}: width should be positive");
        assert!(image.height > 0, "{name}: height should be positive");
        assert!(has_ink(&image), "{name}: expected visible ink");
    }
}

#[test]
fn larger_size_produces_a_taller_image() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();

    let mut small = spec_for(&path, "Hxg");
    small.size_px = 18.0;
    let mut large = small.clone();
    large.size_px = 72.0;

    let small_image = renderer.render(&small).expect("small renders");
    let large_image = renderer.render(&large).expect("large renders");
    assert!(large_image.height > small_image.height);
    assert!(large_image.width > small_image.width);
}

#[test]
fn narrow_width_wraps_to_multiple_lines() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();

    let mut wide = spec_for(&path, SAMPLE);
    wide.max_width_px = 2000.0;
    let mut narrow = wide.clone();
    narrow.max_width_px = 90.0;

    let wide_image = renderer.render(&wide).expect("wide renders");
    let narrow_image = renderer.render(&narrow).expect("narrow renders");
    assert!(
        narrow_image.height > wide_image.height,
        "wrapping should add lines"
    );
}

#[test]
fn explicit_newlines_add_lines() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();

    let flat = spec_for(&path, "one two three");
    let broken = spec_for(&path, "one\ntwo\nthree");

    let flat_image = renderer.render(&flat).expect("flat renders");
    let broken_image = renderer.render(&broken).expect("broken renders");
    assert!(broken_image.height > flat_image.height);
}

#[test]
fn variable_weight_changes_the_pixels() {
    let path = fixture("WorkSans-Variable.ttf");
    let mut renderer = PreviewRenderer::new();

    let mut regular = spec_for(&path, SAMPLE);
    regular.variations = vec![("wght".to_string(), 400.0)];
    let mut bold = regular.clone();
    bold.variations = vec![("wght".to_string(), 900.0)];

    let regular_image = renderer.render(&regular).expect("regular renders");
    let bold_image = renderer.render(&bold).expect("bold renders");
    assert_ne!(
        regular_image.alpha, bold_image.alpha,
        "weight axis should change rasterized pixels"
    );
    assert!(has_ink(&regular_image));
    assert!(has_ink(&bold_image));
}

#[test]
fn empty_text_yields_an_empty_image() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let image = renderer.render(&spec_for(&path, "")).expect("no error");
    assert!(image.is_empty());
}

#[test]
fn whitespace_only_text_yields_an_empty_image() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let image = renderer.render(&spec_for(&path, "\n\n")).expect("no error");
    assert!(image.is_empty());
}

#[test]
fn missing_face_is_reported() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let mut spec = spec_for(&path, SAMPLE);
    spec.face_index = 99;
    assert!(matches!(
        renderer.render(&spec),
        Err(PreviewError::MissingFace)
    ));
}

#[test]
fn changed_file_is_reported_as_source_changed() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let mut spec = spec_for(&path, SAMPLE);
    spec.content_hash = hash_bytes(b"not the same bytes");
    assert!(matches!(
        renderer.render(&spec),
        Err(PreviewError::SourceChanged)
    ));
}

#[test]
fn too_many_lines_are_rejected() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let mut spec = spec_for(&path, &"line\n".repeat(2_000));
    spec.size_px = 720.0;
    assert!(matches!(
        renderer.render(&spec),
        Err(PreviewError::TooLarge)
    ));
}

#[test]
fn repeated_renders_use_the_cache_and_stay_consistent() {
    let path = fixture("Lato-Regular.ttf");
    let mut renderer = PreviewRenderer::new();
    let spec = spec_for(&path, SAMPLE);
    let first = renderer.render(&spec).expect("first renders");
    let second = renderer.render(&spec).expect("second renders");
    assert_eq!(first, second);
}
