//! Headless GUI tests driven through `egui_kittest`.
//!
//! Most tests talk to the UI through raw channels so every request and
//! response is deterministic. One end-to-end test wires the real worker,
//! SQLite catalog, scanner and installer.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use rsfont::app::RsFontApp;
use rsfont::theme::{self, ThemeMode};
use rsfont::worker::{Request, Response, Snapshot, WorkerHandle};
use rsfont_app::{AppError, RsFontService, ScanDirError};
use rsfont_core::{
    Axis, CacheRefreshError, CacheRefresher, CatalogStats, ContentHash, FaceMetadata, FaceNames,
    FontFormat, FontQuery, FontStyle, IndexedFace, InstallRecord, InstallTarget, NamedInstance,
    PlatformPaths, ScanDir, ScanSource,
};
use rsfont_infra::{
    FsFontScanner, JsonCustomDirs, OsFontInstaller, OsPlatformPaths, PreviewError, PreviewImage,
    SkrifaFontParser, SqliteCatalog,
};

type TestHarness = Harness<'static, RsFontApp>;

const WAIT_TIMEOUT: Duration = Duration::from_secs(15);

fn build_harness(app: RsFontApp) -> TestHarness {
    Harness::builder()
        .with_size((1280.0, 820.0))
        .build_eframe(move |cc| {
            theme::configure(&cc.egui_ctx, ThemeMode::System);
            app
        })
}

fn step_until(harness: &mut TestHarness, mut condition: impl FnMut(&TestHarness) -> bool) {
    let deadline = Instant::now() + WAIT_TIMEOUT;
    loop {
        harness.step();
        if condition(harness) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the UI condition"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits until the preview image is visible and its rect stops changing.
///
/// Preview renders arrive asynchronously and shift the details layout;
/// clicking at coordinates captured before that shift would hit whatever
/// moved into the button's old position.
fn wait_for_preview_settled(harness: &mut TestHarness) {
    let mut last_rect = None;
    step_until(harness, |h| {
        let rect = h
            .query_by_label_contains("Font preview")
            .map(|node| node.rect());
        let settled = rect.is_some() && last_rect == rect;
        last_rect = rect;
        settled
    });
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("crates")
        .join("rsfont-infra")
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn lato_face() -> IndexedFace {
    IndexedFace {
        id: 1,
        file_id: 1,
        path: PathBuf::from("/fonts/Lato-Regular.ttf"),
        format: FontFormat::Ttf,
        face_index: 0,
        content_hash: ContentHash([7; 32]),
        source: ScanSource::Custom,
        metadata: FaceMetadata {
            names: FaceNames {
                family: "Lato".to_string(),
                subfamily: "Regular".to_string(),
                full_name: "Lato Regular".to_string(),
                postscript_name: Some("Lato-Regular".to_string()),
            },
            weight: 400,
            stretch: 100,
            style: FontStyle::Normal,
            is_variable: false,
            axes: Vec::new(),
            named_instances: Vec::new(),
        },
    }
}

fn work_sans_face() -> IndexedFace {
    IndexedFace {
        id: 2,
        file_id: 2,
        path: PathBuf::from("/fonts/WorkSans-Variable.ttf"),
        format: FontFormat::Ttf,
        face_index: 0,
        content_hash: ContentHash([9; 32]),
        source: ScanSource::Custom,
        metadata: FaceMetadata {
            names: FaceNames {
                family: "Work Sans".to_string(),
                subfamily: "Regular".to_string(),
                full_name: "Work Sans Regular".to_string(),
                postscript_name: Some("WorkSans-Regular".to_string()),
            },
            weight: 400,
            stretch: 100,
            style: FontStyle::Normal,
            is_variable: true,
            axes: vec![Axis {
                tag: "wght".to_string(),
                min_value: 100.0,
                default_value: 400.0,
                max_value: 900.0,
            }],
            named_instances: vec![
                NamedInstance {
                    name: "Light".to_string(),
                    coordinates: vec![("wght".to_string(), 300.0)],
                },
                NamedInstance {
                    name: "Bold".to_string(),
                    coordinates: vec![("wght".to_string(), 700.0)],
                },
            ],
        },
    }
}

fn sample_install() -> InstallRecord {
    InstallRecord {
        installed_path: PathBuf::from("/user-fonts/Lato-Regular.ttf"),
        content_hash: ContentHash([7; 32]),
        target: InstallTarget::User,
        source_path: PathBuf::from("/fonts/Lato-Regular.ttf"),
        family: "Lato".to_string(),
        full_name: "Lato Regular".to_string(),
        installed_at_unix: 1_700_000_000,
    }
}

/// UI wired to in-memory channels so tests control every response.
struct ChannelUi {
    harness: TestHarness,
    requests: Receiver<Request>,
    responses: Sender<Response>,
}

impl ChannelUi {
    fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel();
        let (response_tx, response_rx) = mpsc::channel();
        let app = RsFontApp::new(WorkerHandle::from_channels(request_tx, response_rx));
        Self {
            harness: build_harness(app),
            requests: request_rx,
            responses: response_tx,
        }
    }

    fn next_request(&self) -> Request {
        self.requests
            .recv_timeout(Duration::from_secs(2))
            .expect("expected a request from the UI")
    }

    fn send(&self, response: Response) {
        self.responses
            .send(response)
            .expect("UI response channel should be open");
    }

    fn send_snapshot(&mut self, faces: Vec<IndexedFace>, installs: Vec<InstallRecord>) {
        let stats = CatalogStats {
            files: faces.len() as u64,
            faces: faces.len() as u64,
            installs: installs.len() as u64,
        };
        self.send(Response::Refreshed(Ok(Snapshot {
            faces,
            installs,
            stats,
            scan_dirs: Vec::new(),
        })));
        self.harness.run_steps(3);
    }

    fn expect_initial_refresh(&mut self) {
        self.harness.run_steps(2);
        match self.next_request() {
            Request::Refresh(query) => assert_eq!(query, FontQuery::default()),
            other => panic!("expected initial Refresh, got {other:?}"),
        }
    }
}

#[test]
fn renders_snapshot_and_sends_filter_queries() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();

    ui.send_snapshot(vec![lato_face(), work_sans_face()], Vec::new());
    assert!(ui.harness.query_by_label("Lato").is_some());
    assert!(ui.harness.query_by_label("Work Sans").is_some());
    assert!(ui.harness.query_by_label("2 font faces").is_some());
    assert!(
        ui.harness
            .query_by_label("2 files · 2 faces · 0 installed")
            .is_some()
    );

    // Two single-line inputs exist now (search and "add folder"); the
    // placeholder distinguishes them regardless of layout order.
    let search = ui
        .harness
        .query_by(|node| node.placeholder() == Some("Search fonts…"))
        .expect("search field");
    search.focus();
    search.type_text("lato");
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::Refresh(query) => assert_eq!(query.text.as_deref(), Some("lato")),
        other => panic!("expected text filter Refresh, got {other:?}"),
    }

    ui.harness.get_by_label("Variable fonts only").click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::Refresh(query) => {
            assert_eq!(query.text.as_deref(), Some("lato"));
            assert!(query.variable_only);
        }
        other => panic!("expected variable filter Refresh, got {other:?}"),
    }

    ui.send_snapshot(Vec::new(), Vec::new());
    assert!(
        ui.harness
            .query_by_label(
                "No fonts match the current filters. Press “Scan fonts” to index your font folders."
            )
            .is_some()
    );
}

#[test]
fn selecting_a_face_shows_details_and_drives_install_uninstall() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    ui.harness.get_by_label("Lato").click();
    ui.harness.run_steps(3);
    assert!(ui.harness.query_by_label("Font details").is_some());
    assert!(ui.harness.query_by_label("Lato Regular").is_some());
    assert!(ui.harness.query_by_label("Lato-Regular").is_some());
    match ui.next_request() {
        Request::RenderPreview { id, spec } => {
            assert_eq!(id, 1);
            assert_eq!(spec.path, PathBuf::from("/fonts/Lato-Regular.ttf"));
            assert!(
                (spec.size_px - 52.0).abs() < 0.001,
                "preview size should default to 52 px, got {}",
                spec.size_px
            );
        }
        other => panic!("expected RenderPreview after selection, got {other:?}"),
    }

    ui.harness
        .get_by_role_and_label(Role::Button, "Install")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::Install { face, target } => {
            assert_eq!(face.metadata.names.family, "Lato");
            assert_eq!(target, InstallTarget::User);
        }
        other => panic!("expected Install request, got {other:?}"),
    }

    let record = sample_install();
    ui.send(Response::Installed {
        family: "Lato".to_string(),
        result: Ok(record.clone()),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("Installed Lato into the User folder.")
            .is_some()
    );
    match ui.next_request() {
        Request::Refresh(query) => assert_eq!(query, FontQuery::default()),
        other => panic!("expected Refresh after install, got {other:?}"),
    }

    ui.send_snapshot(vec![lato_face()], vec![record.clone()]);
    let install_button = ui.harness.get_by_role_and_label(Role::Button, "Install");
    assert!(install_button.accesskit_node().is_disabled());
    assert_eq!(
        ui.harness
            .query_all_by_role_and_label(Role::Button, "Uninstall")
            .count(),
        2,
        "details panel and installed list each offer an Uninstall button"
    );

    ui.harness
        .get_all_by_role_and_label(Role::Button, "Uninstall")
        .next()
        .expect("at least one Uninstall button")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::Uninstall(requested) => assert_eq!(requested, record),
        other => panic!("expected Uninstall request, got {other:?}"),
    }

    ui.send(Response::Uninstalled {
        family: "Lato".to_string(),
        result: Ok(()),
    });
    ui.harness.run_steps(3);
    assert!(ui.harness.query_by_label("Uninstalled Lato.").is_some());
    match ui.next_request() {
        Request::Refresh(query) => assert_eq!(query, FontQuery::default()),
        other => panic!("expected Refresh after uninstall, got {other:?}"),
    }
    ui.send_snapshot(vec![lato_face()], Vec::new());
    assert!(
        ui.harness
            .query_by_label("Nothing installed yet.")
            .is_some()
    );
    let install_button = ui.harness.get_by_role_and_label(Role::Button, "Install");
    assert!(!install_button.accesskit_node().is_disabled());
}

#[test]
fn install_errors_are_shown_and_relocalized() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    ui.harness.get_by_label("Lato").click();
    ui.harness.run_steps(3);
    ui.harness
        .get_by_role_and_label(Role::Button, "Install")
        .click();
    ui.harness.run_steps(3);
    let _ = ui.next_request();

    ui.send(Response::Installed {
        family: "Lato".to_string(),
        result: Err(rsfont_app::AppError::Install(
            rsfont_core::InstallError::ElevationRequired {
                target: InstallTarget::System,
                path: PathBuf::from("/system-fonts/Lato-Regular.ttf"),
            },
        )),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("Administrator rights are required")
            .is_some(),
        "elevation error should be visible in English"
    );

    ui.harness.get_by_label("Español").click();
    ui.harness.run_steps(3);
    assert!(ui.harness.query_by_label("Gestor de fuentes").is_some());
    assert!(
        ui.harness
            .query_by_label_contains("Se necesitan permisos de administrador")
            .is_some(),
        "the same error should be re-rendered in Spanish"
    );
    assert!(ui.harness.query_by_label("Analizar fuentes").is_some());
    assert!(ui.harness.query_by_label("Fuentes instaladas").is_some());
    assert!(ui.harness.query_by_label("Detalles de la fuente").is_some());
    assert!(
        !ui.harness
            .get_by_role_and_label(Role::Button, "Instalar")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn editing_the_sample_text_requests_a_new_preview() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    ui.harness.get_by_label("Lato").click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { id, .. } => assert_eq!(id, 1),
        other => panic!("expected RenderPreview after selection, got {other:?}"),
    }

    // The sample field is the only multiline input; search is single-line.
    let sample = ui
        .harness
        .query_by_role(Role::MultilineTextInput)
        .expect("sample text field");
    sample.focus();
    sample.type_text("Hola");
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { id, spec } => {
            assert_eq!(id, 2, "editing the sample must send a fresh request");
            assert!(
                spec.text.contains("Hola"),
                "typed text should reach the spec, got {:?}",
                spec.text
            );
        }
        other => panic!("expected RenderPreview after editing, got {other:?}"),
    }
}

#[test]
fn selecting_a_named_instance_sends_its_axis_coordinates() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![work_sans_face()], Vec::new());

    ui.harness.get_by_label("Work Sans").click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.variations, vec![("wght".to_string(), 400.0)]);
        }
        other => panic!("expected RenderPreview after selection, got {other:?}"),
    }

    // The picker shows "Custom" until a named instance is chosen.
    ui.harness
        .query_by_value("Custom")
        .expect("instance picker")
        .click();
    ui.harness.run_steps(3);
    ui.harness
        .get_by_role_and_label(Role::Button, "Bold")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.variations, vec![("wght".to_string(), 700.0)]);
        }
        other => panic!("expected RenderPreview after picking an instance, got {other:?}"),
    }
    assert!(
        ui.harness.query_by_value("Bold").is_some(),
        "the picker should display the chosen instance"
    );
}

#[test]
fn preview_responses_show_pixels_and_errors() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    ui.harness.get_by_label("Lato").click();
    ui.harness.run_steps(3);
    let id = match ui.next_request() {
        Request::RenderPreview { id, .. } => id,
        other => panic!("expected RenderPreview after selection, got {other:?}"),
    };

    // Zero-size renders (empty sample text) must not create an image node.
    ui.send(Response::Preview {
        id,
        result: Ok(PreviewImage {
            width: 0,
            height: 0,
            alpha: Vec::new(),
        }),
    });
    ui.harness.run_steps(3);
    assert!(ui.harness.query_by_label_contains("Font preview").is_none());

    // Real pixels show up with the alt text tests query for.
    ui.send(Response::Preview {
        id,
        result: Ok(PreviewImage {
            width: 4,
            height: 2,
            alpha: vec![0, 64, 128, 192, 255, 32, 16, 8],
        }),
    });
    ui.harness.run_steps(3);
    assert!(ui.harness.query_by_label_contains("Font preview").is_some());

    // A failed render swaps the pixels for a localized message.
    let sample = ui
        .harness
        .query_by_role(Role::MultilineTextInput)
        .expect("sample text field");
    sample.focus();
    sample.type_text("!");
    ui.harness.run_steps(3);
    let failed_id = match ui.next_request() {
        Request::RenderPreview { id, .. } => id,
        other => panic!("expected RenderPreview after editing, got {other:?}"),
    };
    ui.send(Response::Preview {
        id: failed_id,
        result: Err(PreviewError::Decode),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("The font file could not be decoded")
            .is_some(),
        "the render failure should be visible"
    );
    assert!(ui.harness.query_by_label_contains("Font preview").is_none());
}

#[test]
fn folders_can_be_added_and_rejections_are_localized() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    let input = ui
        .harness
        .query_by(|node| node.placeholder() == Some("Path to a folder"))
        .expect("folder input");
    input.focus();
    input.type_text("/tmp/new-fonts");
    ui.harness.run_steps(3);
    ui.harness
        .get_by_role_and_label(Role::Button, "Add")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::AddCustomDir(path) => assert_eq!(path, PathBuf::from("/tmp/new-fonts")),
        other => panic!("expected AddCustomDir, got {other:?}"),
    }

    // A rejected folder keeps the typed text and shows a localized error.
    ui.send(Response::CustomDirAdded {
        result: Err(AppError::ScanDir(ScanDirError::Overlap(PathBuf::from(
            "/tmp/new-fonts",
        )))),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness.query_by_label_contains("overlaps").is_some(),
        "the rejection should be visible in the status bar"
    );

    // Retrying succeeds: the list gains the folder and a scan starts.
    ui.harness
        .get_by_role_and_label(Role::Button, "Add")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::AddCustomDir(path) => assert_eq!(path, PathBuf::from("/tmp/new-fonts")),
        other => panic!("expected AddCustomDir retry, got {other:?}"),
    }
    ui.send(Response::CustomDirAdded {
        result: Ok(vec![
            ScanDir::new(PathBuf::from("/usr/share/fonts"), ScanSource::System),
            ScanDir::new(PathBuf::from("/tmp/new-fonts"), ScanSource::Custom),
        ]),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("/tmp/new-fonts")
            .is_some(),
        "the new folder should be listed"
    );
    assert!(
        ui.harness
            .query_by_label_contains("/usr/share/fonts")
            .is_some(),
        "platform folders stay listed"
    );
    assert!(ui.harness.query_by_label_contains("overlaps").is_none());
    match ui.next_request() {
        Request::Scan => {}
        other => panic!("expected the new folder to be scanned, got {other:?}"),
    }
}

#[test]
fn only_custom_folders_can_be_removed() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send(Response::Refreshed(Ok(Snapshot {
        faces: vec![lato_face()],
        installs: Vec::new(),
        stats: CatalogStats {
            files: 1,
            faces: 1,
            installs: 0,
        },
        scan_dirs: vec![
            ScanDir::new(PathBuf::from("/usr/share/fonts"), ScanSource::System),
            ScanDir::new(PathBuf::from("/tmp/custom-fonts"), ScanSource::Custom),
        ],
    })));
    ui.harness.run_steps(3);

    // The system folder has no remove button, so this is the custom one.
    ui.harness
        .get_by_role_and_label(Role::Button, "Remove")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RemoveCustomDir(path) => assert_eq!(path, PathBuf::from("/tmp/custom-fonts")),
        other => panic!("expected RemoveCustomDir, got {other:?}"),
    }

    ui.send(Response::CustomDirRemoved {
        result: Ok(vec![ScanDir::new(
            PathBuf::from("/usr/share/fonts"),
            ScanSource::System,
        )]),
    });
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("/tmp/custom-fonts")
            .is_none(),
        "the removed folder should disappear"
    );
    assert!(
        ui.harness
            .query_by_label_contains("/usr/share/fonts")
            .is_some(),
        "platform folders stay listed"
    );
    assert!(
        ui.harness
            .query_by_label_contains("Folder removed from the scan list.")
            .is_some(),
        "the removal should be confirmed"
    );
    match ui.next_request() {
        Request::Refresh(_) => {}
        other => panic!("expected Refresh after removal, got {other:?}"),
    }
}

#[test]
fn scan_finishes_and_worker_stopped_is_reported() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();

    ui.harness
        .get_by_role_and_label(Role::Button, "Scan fonts")
        .click();
    ui.harness.run_steps(3);
    assert!(matches!(ui.next_request(), Request::Scan));
    assert!(ui.harness.query_by_label("Scanning fonts…").is_some());

    ui.send(Response::ScanFinished(Ok(rsfont_app::ScanSummary {
        files_upserted: 2,
        files_skipped_unchanged: 1,
        files_removed: 0,
        faces_indexed: 2,
        diagnostics: Vec::new(),
    })));
    ui.harness.run_steps(3);
    assert!(
        ui.harness
            .query_by_label_contains("Scan finished: 2 new faces")
            .is_some()
    );
    match ui.next_request() {
        Request::Refresh(query) => assert_eq!(query, FontQuery::default()),
        other => panic!("expected Refresh after scan, got {other:?}"),
    }
}

struct NoopRefresher;

impl CacheRefresher for NoopRefresher {
    fn refresh(&self) -> Result<(), CacheRefreshError> {
        Ok(())
    }
}

#[test]
fn end_to_end_scan_install_and_uninstall_with_real_worker() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let scan_dir = root.join("scan");
    let user_fonts = root.join("user-fonts");
    let system_fonts = root.join("system-fonts");
    let data_dir = root.join("data");
    fs::create_dir_all(&scan_dir).unwrap();
    fs::create_dir_all(&user_fonts).unwrap();
    fs::copy(
        fixture_path("Lato-Regular.ttf"),
        scan_dir.join("Lato-Regular.ttf"),
    )
    .expect("fixture should copy");

    let paths: Arc<dyn PlatformPaths> = Arc::new(OsPlatformPaths::custom(
        user_fonts.clone(),
        system_fonts.clone(),
        vec![ScanDir::new(scan_dir.clone(), ScanSource::Custom)],
        data_dir.clone(),
    ));
    let catalog = SqliteCatalog::open(&data_dir.join("catalog.db")).unwrap();
    let scanner = Arc::new(FsFontScanner::new(Arc::new(SkrifaFontParser::new())));
    let installer = Arc::new(OsFontInstaller::new(paths.clone(), Arc::new(NoopRefresher)));
    let custom_dirs = JsonCustomDirs::new(&data_dir);
    let service = RsFontService::new(
        Box::new(catalog),
        scanner,
        installer,
        paths,
        Box::new(custom_dirs),
    );

    let mut harness: TestHarness =
        Harness::builder()
            .with_size((1280.0, 820.0))
            .build_eframe(move |cc| {
                RsFontApp::spawn(service, cc.egui_ctx.clone()).expect("worker should spawn")
            });

    step_until(&mut harness, |h| {
        h.query_by_label("0 files · 0 faces · 0 installed")
            .is_some()
    });

    harness
        .get_by_role_and_label(Role::Button, "Scan fonts")
        .click();
    step_until(&mut harness, |h| h.query_by_label("Lato").is_some());

    harness.get_by_label("Lato").click();
    step_until(&mut harness, |h| h.query_by_label("Font details").is_some());

    // The preview render arrives asynchronously and shifts the details
    // layout (image + possible scrollbar). Wait for it to settle so the
    // coordinates captured for the Install click cannot go stale.
    wait_for_preview_settled(&mut harness);

    harness
        .get_by_role_and_label(Role::Button, "Install")
        .click();
    let installed_file = user_fonts.join("Lato-Regular.ttf");
    step_until(&mut harness, |h| {
        installed_file.is_file()
            && h.query_all_by_role_and_label(Role::Button, "Uninstall")
                .next()
                .is_some()
    });
    assert!(installed_file.is_file());
    assert!(
        harness
            .query_by_label("1 file · 1 face · 1 installed")
            .is_some()
    );

    harness
        .get_all_by_role_and_label(Role::Button, "Uninstall")
        .next()
        .expect("an Uninstall button")
        .click();
    step_until(&mut harness, |h| {
        !installed_file.exists() && h.query_by_label("Nothing installed yet.").is_some()
    });
    assert!(!installed_file.exists());
    assert!(scan_dir.join("Lato-Regular.ttf").is_file());
    assert!(
        harness
            .query_by_label("1 file · 1 face · 0 installed")
            .is_some()
    );
}

#[test]
fn theme_mode_switches_and_relocalizes() {
    let mut ui = ChannelUi::new();

    assert!(ui.harness.query_by_label("Theme").is_some());
    assert!(ui.harness.query_by_label("System").is_some());

    ui.harness.get_by_label("Dark").click();
    ui.harness.run_steps(2);
    assert_eq!(ui.harness.ctx.theme(), eframe::egui::Theme::Dark);

    ui.harness.get_by_label("Light").click();
    ui.harness.run_steps(2);
    assert_eq!(ui.harness.ctx.theme(), eframe::egui::Theme::Light);

    ui.harness.get_by_label("Español").click();
    ui.harness.run_steps(2);
    assert!(ui.harness.query_by_label("Tema").is_some());
    assert!(ui.harness.query_by_label("Oscuro").is_some());
    assert!(ui.harness.query_by_label("Sistema").is_some());

    ui.harness.get_by_label("Oscuro").click();
    ui.harness.run_steps(2);
    assert_eq!(ui.harness.ctx.theme(), eframe::egui::Theme::Dark);
}

#[test]
fn preview_presets_replace_the_sample_text() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![lato_face()], Vec::new());

    ui.harness.get_by_label("Lato").click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.text, "The quick brown fox jumps over the lazy dog");
        }
        other => panic!("expected RenderPreview, got {other:?}"),
    }

    ui.harness
        .get_by_role_and_label(Role::Button, "Alphabet")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert!(
                spec.text.contains("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
                "alphabet preset should reach the renderer, got {:?}",
                spec.text
            );
        }
        other => panic!("expected RenderPreview after preset, got {other:?}"),
    }

    ui.harness
        .get_by_role_and_label(Role::Button, "Numbers")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert!(spec.text.starts_with("0123456789"));
        }
        other => panic!("expected RenderPreview after Numbers, got {other:?}"),
    }
}

#[test]
fn resetting_axes_restores_axis_defaults() {
    let mut ui = ChannelUi::new();
    ui.expect_initial_refresh();
    ui.send_snapshot(vec![work_sans_face()], Vec::new());

    ui.harness.get_by_label("Work Sans").click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.variations, vec![("wght".to_string(), 400.0)]);
        }
        other => panic!("expected RenderPreview, got {other:?}"),
    }

    ui.harness
        .query_by_value("Custom")
        .expect("instance picker")
        .click();
    ui.harness.run_steps(3);
    ui.harness
        .get_by_role_and_label(Role::Button, "Bold")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.variations, vec![("wght".to_string(), 700.0)]);
        }
        other => panic!("expected RenderPreview after Bold, got {other:?}"),
    }

    ui.harness
        .get_by_role_and_label(Role::Button, "Reset axes")
        .click();
    ui.harness.run_steps(3);
    match ui.next_request() {
        Request::RenderPreview { spec, .. } => {
            assert_eq!(spec.variations, vec![("wght".to_string(), 400.0)]);
        }
        other => panic!("expected RenderPreview after reset, got {other:?}"),
    }
    assert!(ui.harness.query_by_value("Custom").is_some());
}
