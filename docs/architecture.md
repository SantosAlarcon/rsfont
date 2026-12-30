# Architecture

RsFont follows a hexagonal (ports and adapters) layout and splits work into a
workspace of four crates.

```
┌──────────────────────────────┐
│ apps/rsfont (egui UI)        │  rendering, localization, worker thread
└──────────────┬───────────────┘
               │ calls use cases
┌──────────────▼───────────────┐
│ crates/rsfont-app            │  RsFontService: scan / install / uninstall
└──────────────┬───────────────┘
               │ depends on ports only
┌──────────────▼───────────────┐
│ crates/rsfont-core           │  domain model, errors, port traits
└──────────────▲───────────────┘
               │ implements ports
┌──────────────┴───────────────┐
│ crates/rsfont-infra          │  parser, scanner, SQLite, installer, paths
└──────────────────────────────┘
```

## `rsfont-core`

Pure domain: no filesystem, database or GUI access.

- `model.rs`: `IndexedFace`, `FaceMetadata`, `FontFormat`, `InstallRecord`,
  `ContentHash` (BLAKE3), `FontQuery`, etc.
- `error.rs`: `ParseError`, `InstallError` (including `ElevationRequired`),
  `CatalogError`, `ConfigError` (user configuration such as the folder
  list), `CacheRefreshError`.
- `ports.rs`: traits the app layer depends on:
  - `FontParser` — bytes to `Vec<FaceMetadata>`
  - `FontScanner` — walks directories and yields `ScanReport`
  - `CatalogStore` — faces, fingerprints and the install ledger
  - `FontInstaller` — copies a font into user/system locations
  - `CacheRefresher` — rebuilds the OS font cache
  - `PlatformPaths` — user/system font dirs, scan dirs, data dir
  - `CustomDirStore` — persists the user-managed scan folders outside the
    rebuildable catalog

## `rsfont-infra`

Concrete adapters:

- `parser.rs` + `woff.rs`: validates SFNT/TTC containers, decodes WOFF 1.0
  in-house (zlib per table via `flate2`) and WOFF 2.0 via `woff2-patched`,
  then reads names, weights, axes and named instances through `skrifa` /
  `read-fonts`. WOFF decoding errors map to `ParseError::Malformed` or
  `ParseError::Unsupported`. The content hash is always computed over the
  original on-disk bytes.
- `scanner.rs`: walks each `ScanDir` with `walkdir`, skips unchanged files by
  size + mtime fingerprint, and records unreadable directories as
  diagnostics.
- `catalog.rs`: SQLite schema (files, faces, axes, named_instances,
  instance_coordinates, installs) behind a single connection. `list_faces`
  supports case-insensitive text search (with escaped `LIKE`), format and
  variable filters. Deleting `catalog.db` and rescanning rebuilds identical
  data.
- `installer.rs`: writes to a unique temp file in the destination directory,
  verifies the expected BLAKE3 hash (detects source changed since scan),
  refuses existing destinations, renames atomically, refreshes the OS cache
  and updates the install ledger. Permission failures become
  `InstallError::ElevationRequired { target, path }`. On Windows it also
  registers fonts in the user font registry via `reg.exe`; macOS installs
  into `~/Library/Fonts` or `/Library/Fonts`.
- `refresh.rs`: runs `fc-cache -f` on Linux/BSD; best-effort on other
  platforms.
- `preview.rs`: rasterizes sample text with `swash` (shape + rasterize
  outline glyphs), greedy word-wrapping at a pixel width. Size, width and
  canvas dimensions are clamped (canvas ≤ 4096 px) and the file's content
  hash is re-verified before every render, so a preview never uses stale
  bytes. The decoded SFNT of the last rendered file is cached between
  renders.
- `paths.rs`: platform directory detection via `directories`, overridable
  with `OsPlatformPaths::custom` for tests.
- `custom_dirs.rs`: stores the user-managed scan folders as a JSON array
  in `data_dir/custom_dirs.json`. The file sits next to (not inside) the
  SQLite catalog because the catalog is a rebuildable cache while the
  folder list is user configuration; a missing file reads as an empty
  list and a corrupt file surfaces as `ConfigError::Malformed`.

## `rsfont-app`

`RsFontService` composes the ports:

- `scan_all` / `refresh`: incremental scan; unchanged files are skipped;
  catalog entries under scanned directories whose files vanished from disk
  are removed; files are upserted in a transaction. The walked set is
  `configured_dirs()`: platform defaults plus the persisted custom folders.
- `add_custom_dir`: canonicalizes the path, rejects folders that are
  missing, not directories, or that overlap (equal, inside or around) an
  already-scanned tree — walking an overlapping tree twice would
  double-count files — then persists the folder.
- `remove_custom_dir`: drops the folder from the store and purges the
  catalog entries underneath it, so nothing lingers after the folder stops
  being managed. Platform default folders are not stored, so this is a
  no-op for them.
- `install(face, target, expected_hash)`: checks duplicate
  `content_hash + target`, delegates to the installer, records the ledger
  entry, and restores/removes the installed file if ledger recording fails.
- `uninstall(record)`: verifies the installed file still matches the
  recorded hash before removing it and clearing the ledger entry.

## `apps/rsfont`

- `lib.rs` exposes `app`, `i18n` and `worker` so tests can drive the UI
  without a window.
- `worker.rs`: a background thread owns `RsFontService` and the
  `PreviewRenderer`. The UI sends `Request` values over an `mpsc` channel
  and receives `Response` values; a repaint callback wakes egui when a
  response arrives. `Snapshot` carries the filtered faces, installs, stats
  and the configured scan directories (`scan_dirs`, which feeds the folder
  panel); preview renders come back as `Response::Preview { id, result }`
  and are matched against the newest request id so stale pixels are
  ignored. Folder management travels as `Request::AddCustomDir` /
  `Request::RemoveCustomDir` with `Response::CustomDirAdded` /
  `Response::CustomDirRemoved`, each returning the updated directory list
  or a structured error.
- `app.rs`: `RsFontApp` holds purely presentational state (filters, selection,
  pending operations, status and structured errors). Because errors are kept
  structured and re-rendered from Fluent keys, switching language updates
  messages already on screen. Long operations disable conflicting controls
  and show pending labels/spinners. The folders section lists every
  configured directory with its source, offers Remove only for custom
  folders, and disables add/remove while a scan or another folder
  operation runs; a successful add clears the input and starts a scan so
  the new folder is indexed immediately. The preview section keeps only inputs
  (sample text, size, variation coordinates, chosen instance), the texture
  handle and a structured render error; the wrap width is quantized to 8 px
  buckets so window resizes do not spam render requests, and switching faces
  resets the axes while the sample text survives.
- `i18n.rs` + `locales/{en,es}/main.ftl`: `fluent-templates` static loader
  with English fallback and plurals for file/face/install counts.
- `main.rs`: wires `OsPlatformPaths`, `SqliteCatalog`, `FsFontScanner`,
  `OsCacheRefresher`, `OsFontInstaller`, `JsonCustomDirs` and
  `RsFontService` into `RsFontApp::spawn` and starts `eframe`.

## Design decisions

- **SQLite is a cache, not the source of truth.** Installed font files and
  the OS filesystem remain authoritative; the ledger only tracks what RsFont
  installed so uninstall can be offered.
- **All formats upfront.** WOFF/WOFF2 are decoded only for metadata parsing;
  the original file bytes are what gets hashed and installed.
- **No elevation prompts.** System installs fail gracefully with an explicit
  administrator message; RsFont never spawns privilege-escalation dialogs.
- **Headless-testable GUI.** Logic lives behind the worker channel and
  rendered state is driven by `Response` messages, so `egui_kittest` can
  verify full flows deterministically.
- **Preview on the worker thread.** Glyph rasterization is CPU-bound and
  runs in the same worker as scan/install requests; the UI only ever holds
  a texture id and a structured error, so the frame loop never blocks on
  rendering.
- **Custom folders are configuration, not cache.** The folder list lives
  in a small JSON file next to the SQLite catalog instead of inside it:
  wiping the catalog (a pure cache) must not forget which directories the
  user asked RsFont to watch. Paths are stored canonicalized so the same
  folder typed two different ways never appears twice.
- **Strict linting.** `unsafe_code = "forbid"`, clippy `all` + `pedantic`
  at deny-in-CI level.
