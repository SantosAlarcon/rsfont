# RsFont

A cross-platform font manager written in Rust with an egui/eframe desktop UI.

RsFont scans font directories, indexes metadata for `.ttf`, `.otf`, `.ttc`,
`.woff` and `.woff2` files (including variable fonts), and installs or
uninstalls fonts into per-user or system font directories. The UI ships in
English and Spanish from day one.

## Features

- **Scan** user, system and custom font directories.
- **Formats**: TrueType (`.ttf`), OpenType CFF (`.otf`), TrueType Collections
  (`.ttc`), WOFF 1.0 and WOFF 2.0, plus variable font axes and named instances.
- **Install / uninstall** fonts per user or system-wide.
  - Installs copy the original file into the target font directory and
    refresh the OS font cache (`fc-cache` on Linux, CoreText/registry paths
    on macOS/Windows).
  - System installs attempt the write directly; when the OS denies
    permission, RsFont reports a clear "requires administrator" message
    instead of spawning an elevation prompt.
  - Installs verify the source hash, refuse to overwrite existing
    destinations and roll back on catalog errors.
- **Search and filter** by name, format and variable-font flag.
- **Manage scan folders**: add custom font directories from the left panel
  and remove them again. The list persists in the data directory
  (`custom_dirs.json`), survives catalog rebuilds, and folders that are
  missing or overlap an already-scanned tree are rejected with a clear
  message.
- **Inspect** each face: names, weight, style, width, source, file path,
  content hash, axes and named instances.
- **Localized UI** (English and Spanish) powered by Fluent.
- **Live preview** of the selected face with editable sample text, a size
  slider, per-axis variation sliders and a named-instance picker for
  variable fonts. Glyphs are rasterized with `swash` on the background
  worker, so the UI thread never blocks on rendering.

## Workspace layout

```
apps/rsfont          eframe desktop binary + testable app library
crates/rsfont-core   pure domain model, errors, ports (no I/O)
crates/rsfont-infra  adapters: parser, scanner, SQLite catalog, installer, paths
crates/rsfont-app    use cases: scanning, installing, uninstalling
```

See [docs/architecture.md](docs/architecture.md) for the full picture.

## Requirements

- Rust 1.88+ (edition 2024).
- Linux only: X11/Wayland and OpenGL development headers for the GUI, e.g. on
  Debian/Ubuntu:

  ```sh
  sudo apt-get install -y libgtk-3-dev libxkbcommon-dev libwayland-dev \
      libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
  ```

## Build and run

```sh
cargo run -p rsfont
```

The catalog lives in the platform data directory (`~/.local/share/rsfont/` on
Linux, `~/Library/Application Support/org.RsFont.RsFont/` on macOS,
`%APPDATA%\RsFont\RsFont\` on Windows) as `catalog.db`. The catalog is a
rebuildable cache: deleting it and rescanning reconstructs the same font
index. Font files on disk remain the source of truth.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The GUI tests under `apps/rsfont/tests/gui.rs` run headlessly with
`egui_kittest` and cover the filter controls, install/uninstall flows, error
relocalization and an end-to-end run with the real background worker.

## Test fixtures

The font files in `crates/rsfont-infra/tests/fixtures/` are used only by the
test suite and remain under their original licenses:

- **Lato** (`.ttf`, `.woff`, `.woff2`): SIL Open Font License 1.1 —
  `fixtures/licenses/OFL-Lato.txt`
- **Work Sans Variable** (`.ttf`): SIL Open Font License 1.1 —
  `fixtures/licenses/OFL-WorkSans.txt`
- **Source Code Pro** (`.otf`): SIL Open Font License 1.1 —
  `fixtures/licenses/LICENSE-SourceCodePro.txt`
