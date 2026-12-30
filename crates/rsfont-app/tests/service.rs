use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsfont_app::{AppError, RsFontService, ScanDirError, ScanSummary};
use rsfont_core::{
    CacheRefreshError, CacheRefresher, CatalogStore, FontQuery, IndexedFace, InstallError,
    InstallRecord, InstallTarget, PlatformPaths, ScanDir, ScanSource,
};
use rsfont_infra::{
    FsFontScanner, JsonCustomDirs, OsFontInstaller, OsPlatformPaths, SkrifaFontParser,
    SqliteCatalog,
};

struct NoopRefresher;

impl CacheRefresher for NoopRefresher {
    fn refresh(&self) -> Result<(), CacheRefreshError> {
        Ok(())
    }
}

struct TestEnv {
    temp: tempfile::TempDir,
    scan_dir: PathBuf,
    user_fonts: PathBuf,
    system_fonts: PathBuf,
    service: RsFontService,
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("rsfont-infra")
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn copy_fixture(env: &TestEnv, name: &str, destination_name: &str) -> PathBuf {
    let destination = env.scan_dir.join(destination_name);
    fs::copy(fixture_path(name), &destination).expect("fixture copy should succeed");
    destination
}

fn setup() -> TestEnv {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let scan_dir = root.join("scan");
    let user_fonts = root.join("user-fonts");
    let system_fonts = root.join("system-fonts");
    let data_dir = root.join("data");
    fs::create_dir_all(&scan_dir).unwrap();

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

    TestEnv {
        temp,
        scan_dir,
        user_fonts,
        system_fonts,
        service,
    }
}

fn find_face(env: &TestEnv, family: &str) -> IndexedFace {
    let query = FontQuery {
        text: Some(family.to_string()),
        ..FontQuery::default()
    };
    env.service
        .list_faces(&query)
        .unwrap()
        .into_iter()
        .find(|face| face.metadata.names.family == family)
        .unwrap_or_else(|| panic!("face for family {family} not found"))
}

fn temp_files_in(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("tmp"))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn scan_indexes_every_format_and_skips_unchanged_files() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    copy_fixture(&env, "Lato-Regular.woff", "Lato-Regular.woff");
    copy_fixture(&env, "Lato-Regular.woff2", "Lato-Regular.woff2");
    copy_fixture(
        &env,
        "SourceCodePro-Regular.otf",
        "SourceCodePro-Regular.otf",
    );
    copy_fixture(&env, "WorkSans-Variable.ttf", "WorkSans-Variable.ttf");
    fs::write(env.scan_dir.join("broken.ttf"), b"not a font").unwrap();
    fs::write(env.scan_dir.join("notes.txt"), b"ignored").unwrap();

    let first = env.service.scan_all().unwrap();
    assert_eq!(
        first,
        ScanSummary {
            files_upserted: 5,
            files_skipped_unchanged: 0,
            files_removed: 0,
            faces_indexed: 5,
            diagnostics: first.diagnostics.clone(),
        }
    );
    assert_eq!(first.diagnostics.len(), 1);
    assert!(first.diagnostics[0].path.ends_with("broken.ttf"));

    let all_faces = env.service.list_faces(&FontQuery::default()).unwrap();
    assert_eq!(all_faces.len(), 5);
    assert_eq!(
        env.service
            .list_faces(&FontQuery {
                text: Some("lato".to_string()),
                ..FontQuery::default()
            })
            .unwrap()
            .len(),
        3
    );
    let variable = env
        .service
        .list_faces(&FontQuery {
            variable_only: true,
            ..FontQuery::default()
        })
        .unwrap();
    assert_eq!(variable.len(), 1);
    assert_eq!(variable[0].metadata.names.family, "Work Sans");
    assert_eq!(variable[0].metadata.axes.len(), 1);
    assert_eq!(variable[0].metadata.axes[0].tag, "wght");

    let stats = env.service.stats().unwrap();
    assert_eq!(stats.files, 5);
    assert_eq!(stats.faces, 5);

    let second = env.service.scan_all().unwrap();
    assert_eq!(second.files_upserted, 0);
    assert_eq!(second.faces_indexed, 0);
    assert_eq!(second.files_skipped_unchanged, 5);
    assert_eq!(second.files_removed, 0);
}

#[test]
fn rescan_reindexes_changed_files_and_removes_deleted_ones() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "first.ttf");
    copy_fixture(&env, "WorkSans-Variable.ttf", "second.ttf");
    env.service.scan_all().unwrap();

    // Replace the variable font with a static OTF: size changes, so the
    // incremental scan must notice even within the same second.
    fs::copy(
        fixture_path("SourceCodePro-Regular.otf"),
        env.scan_dir.join("second.ttf"),
    )
    .unwrap();

    let changed = env.service.scan_all().unwrap();
    assert_eq!(changed.files_upserted, 1);
    assert_eq!(changed.faces_indexed, 1);
    assert_eq!(changed.files_skipped_unchanged, 1);
    assert_eq!(
        env.service
            .list_faces(&FontQuery {
                variable_only: true,
                ..FontQuery::default()
            })
            .unwrap()
            .len(),
        0
    );

    fs::remove_file(env.scan_dir.join("first.ttf")).unwrap();
    let removed = env.service.scan_all().unwrap();
    assert_eq!(removed.files_removed, 1);
    assert_eq!(removed.files_upserted, 0);
    assert_eq!(
        env.service.list_faces(&FontQuery::default()).unwrap().len(),
        1
    );
    assert_eq!(env.service.stats().unwrap().files, 1);
}

#[test]
fn install_and_uninstall_round_trip_updates_disk_and_ledger() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");

    let record = env
        .service
        .install(&face, InstallTarget::User, 1_000)
        .unwrap();
    assert_eq!(
        record.installed_path,
        env.user_fonts.join("Lato-Regular.ttf")
    );
    assert_eq!(record.content_hash, face.content_hash);
    assert_eq!(record.family, "Lato");
    assert_eq!(record.full_name, "Lato Regular");
    assert_eq!(record.installed_at_unix, 1_000);
    assert!(record.installed_path.is_file());
    assert!(temp_files_in(&env.user_fonts).is_empty());

    let installs = env.service.list_installs().unwrap();
    assert_eq!(installs, vec![record.clone()]);

    let duplicate = env
        .service
        .install(&face, InstallTarget::User, 2_000)
        .unwrap_err();
    assert!(matches!(
        duplicate,
        AppError::Install(InstallError::AlreadyInstalled {
            target: InstallTarget::User,
            ..
        })
    ));

    env.service.uninstall(&record).unwrap();
    assert!(!record.installed_path.exists());
    assert!(env.service.list_installs().unwrap().is_empty());

    let system = env
        .service
        .install(&face, InstallTarget::System, 3_000)
        .unwrap();
    assert_eq!(
        system.installed_path,
        env.system_fonts.join("Lato-Regular.ttf")
    );
    assert!(system.installed_path.is_file());
    env.service.uninstall(&system).unwrap();
    assert!(!system.installed_path.exists());
    assert!(env.service.list_installs().unwrap().is_empty());
}

#[test]
fn uninstall_refuses_when_installed_file_hash_no_longer_matches() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");
    let record = env.service.install(&face, InstallTarget::User, 1).unwrap();

    fs::copy(
        fixture_path("SourceCodePro-Regular.otf"),
        &record.installed_path,
    )
    .unwrap();

    let error = env.service.uninstall(&record).unwrap_err();
    assert!(matches!(
        error,
        AppError::Install(InstallError::HashMismatch(path)) if path == record.installed_path
    ));
    assert!(record.installed_path.is_file());
    assert_eq!(env.service.list_installs().unwrap().len(), 1);
}

#[test]
fn install_refuses_source_changed_since_scan() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");

    fs::copy(
        fixture_path("SourceCodePro-Regular.otf"),
        env.scan_dir.join("Lato-Regular.ttf"),
    )
    .unwrap();

    let error = env
        .service
        .install(&face, InstallTarget::User, 1)
        .unwrap_err();
    assert!(matches!(
        error,
        AppError::Install(InstallError::SourceChanged(path))
            if path == env.scan_dir.join("Lato-Regular.ttf")
    ));
    assert!(!env.user_fonts.join("Lato-Regular.ttf").exists());
    assert!(env.service.list_installs().unwrap().is_empty());
    assert!(temp_files_in(&env.user_fonts).is_empty());
}

#[test]
fn install_reports_destination_conflict_without_overwriting() {
    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");

    fs::create_dir_all(&env.user_fonts).unwrap();
    let existing = env.user_fonts.join("Lato-Regular.ttf");
    fs::write(&existing, b"manually placed file").unwrap();

    let error = env
        .service
        .install(&face, InstallTarget::User, 1)
        .unwrap_err();
    assert!(matches!(
        error,
        AppError::Install(InstallError::DestinationExists(path)) if path == existing
    ));
    assert_eq!(fs::read(&existing).unwrap(), b"manually placed file");
    assert!(env.service.list_installs().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn install_returns_elevation_required_for_unwritable_target() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let mut env = setup();
    copy_fixture(&env, "Lato-Regular.ttf", "Lato-Regular.ttf");
    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");

    // Root ignores directory permissions; skip the test in that case.
    let uid = fs::metadata("/proc/self").map_or(0, |meta| meta.uid());
    if uid == 0 {
        return;
    }

    fs::create_dir_all(&env.system_fonts).unwrap();
    fs::set_permissions(&env.system_fonts, fs::Permissions::from_mode(0o555)).unwrap();

    let result = env.service.install(&face, InstallTarget::System, 1);
    fs::set_permissions(&env.system_fonts, fs::Permissions::from_mode(0o755)).unwrap();

    let error = result.unwrap_err();
    assert!(
        matches!(
            error,
            AppError::Install(InstallError::ElevationRequired {
                target: InstallTarget::System,
                ..
            })
        ),
        "unexpected error: {error:?}"
    );
    assert!(error.is_elevation_required());
    assert!(env.service.list_installs().unwrap().is_empty());
    assert!(!env.system_fonts.join("Lato-Regular.ttf").exists());
}

#[test]
fn install_rolls_back_file_when_catalog_cannot_record_it() {
    struct FailingLedgerCatalog {
        inner: SqliteCatalog,
    }

    impl CatalogStore for FailingLedgerCatalog {
        fn upsert_file(
            &mut self,
            file: &rsfont_core::ScannedFile,
        ) -> Result<i64, rsfont_core::CatalogError> {
            self.inner.upsert_file(file)
        }
        fn remove_file(&mut self, path: &Path) -> Result<bool, rsfont_core::CatalogError> {
            self.inner.remove_file(path)
        }
        fn fingerprints(
            &self,
        ) -> Result<Vec<rsfont_core::FileFingerprint>, rsfont_core::CatalogError> {
            self.inner.fingerprints()
        }
        fn list_faces(
            &self,
            query: &FontQuery,
        ) -> Result<Vec<IndexedFace>, rsfont_core::CatalogError> {
            self.inner.list_faces(query)
        }
        fn record_install(
            &mut self,
            _record: &InstallRecord,
        ) -> Result<(), rsfont_core::CatalogError> {
            Err(rsfont_core::CatalogError("ledger is read-only".to_string()))
        }
        fn remove_install(
            &mut self,
            installed_path: &Path,
        ) -> Result<Option<InstallRecord>, rsfont_core::CatalogError> {
            self.inner.remove_install(installed_path)
        }
        fn list_installs(&self) -> Result<Vec<InstallRecord>, rsfont_core::CatalogError> {
            self.inner.list_installs()
        }
        fn stats(&self) -> Result<rsfont_core::CatalogStats, rsfont_core::CatalogError> {
            self.inner.stats()
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let scan_dir = root.join("scan");
    let user_fonts = root.join("user-fonts");
    let system_fonts = root.join("system-fonts");
    let data_dir = root.join("data");
    fs::create_dir_all(&scan_dir).unwrap();
    fs::copy(
        fixture_path("Lato-Regular.ttf"),
        scan_dir.join("Lato-Regular.ttf"),
    )
    .unwrap();

    let paths: Arc<dyn PlatformPaths> = Arc::new(OsPlatformPaths::custom(
        user_fonts.clone(),
        system_fonts,
        vec![ScanDir::new(scan_dir, ScanSource::Custom)],
        data_dir.clone(),
    ));
    let catalog = FailingLedgerCatalog {
        inner: SqliteCatalog::open(&data_dir.join("catalog.db")).unwrap(),
    };
    let scanner = Arc::new(FsFontScanner::new(Arc::new(SkrifaFontParser::new())));
    let installer = Arc::new(OsFontInstaller::new(paths.clone(), Arc::new(NoopRefresher)));
    let custom_dirs = JsonCustomDirs::new(&data_dir);
    let mut service = RsFontService::new(
        Box::new(catalog),
        scanner,
        installer,
        paths,
        Box::new(custom_dirs),
    );

    service.scan_all().unwrap();
    let face = service.list_faces(&FontQuery::default()).unwrap().remove(0);
    let error = service.install(&face, InstallTarget::User, 1).unwrap_err();
    assert!(matches!(error, AppError::Catalog(_)));
    assert!(!user_fonts.join("Lato-Regular.ttf").exists());
    assert!(temp_files_in(&user_fonts).is_empty());
}

#[test]
fn custom_dirs_extend_the_scan_list_and_are_indexed() {
    let mut env = setup();
    let extra = env.temp.path().join("extra-fonts");
    fs::create_dir_all(&extra).unwrap();
    fs::copy(
        fixture_path("Lato-Regular.ttf"),
        extra.join("Lato-Regular.ttf"),
    )
    .unwrap();

    let dirs = env.service.add_custom_dir(&extra).unwrap();
    let canonical = fs::canonicalize(&extra).unwrap();
    assert!(
        dirs.iter()
            .any(|dir| dir.path == canonical && dir.source == ScanSource::Custom),
        "the new folder should be listed as custom, got {dirs:?}"
    );

    env.service.scan_all().unwrap();
    let face = find_face(&env, "Lato");
    assert_eq!(face.source, ScanSource::Custom);
}

#[test]
fn invalid_and_overlapping_dirs_are_rejected() {
    let mut env = setup();

    // A plain file is not a folder.
    fs::write(env.scan_dir.join("notes.txt"), b"content").unwrap();
    let file = env.scan_dir.join("notes.txt");
    assert!(matches!(
        env.service.add_custom_dir(&file),
        Err(AppError::ScanDir(ScanDirError::NotDirectory(_)))
    ));

    // A folder that does not exist.
    let missing = env.scan_dir.join("does-not-exist");
    assert!(matches!(
        env.service.add_custom_dir(&missing),
        Err(AppError::ScanDir(ScanDirError::Missing(_)))
    ));

    // Equal to an already-scanned folder.
    assert!(matches!(
        env.service.add_custom_dir(&env.scan_dir),
        Err(AppError::ScanDir(ScanDirError::Overlap(_)))
    ));

    // Inside an already-scanned folder.
    let nested = env.scan_dir.join("nested");
    fs::create_dir_all(&nested).unwrap();
    assert!(matches!(
        env.service.add_custom_dir(&nested),
        Err(AppError::ScanDir(ScanDirError::Overlap(_)))
    ));

    // Around an already-scanned folder (would double-walk its files).
    assert!(matches!(
        env.service.add_custom_dir(env.temp.path()),
        Err(AppError::ScanDir(ScanDirError::Overlap(_)))
    ));

    // Nothing was stored by the failed attempts.
    assert_eq!(
        env.service.configured_dirs().unwrap().len(),
        1,
        "rejected folders must not be stored"
    );
}

#[test]
fn removing_a_custom_dir_drops_its_indexed_files() {
    let mut env = setup();
    let extra = env.temp.path().join("extra-fonts");
    fs::create_dir_all(&extra).unwrap();
    fs::copy(
        fixture_path("Lato-Regular.ttf"),
        extra.join("Lato-Regular.ttf"),
    )
    .unwrap();
    env.service.add_custom_dir(&extra).unwrap();
    env.service.scan_all().unwrap();
    find_face(&env, "Lato");

    let canonical = fs::canonicalize(&extra).unwrap();
    let dirs = env.service.remove_custom_dir(&canonical).unwrap();
    assert!(
        !dirs.iter().any(|dir| dir.path == canonical),
        "the removed folder should be gone, got {dirs:?}"
    );
    assert!(
        env.service
            .list_faces(&FontQuery::default())
            .unwrap()
            .is_empty(),
        "files under the removed folder must leave the catalog"
    );
}
