//! RsFont desktop entry point.

use std::process::ExitCode;
use std::sync::Arc;

use eframe::egui;
use rsfont::app::RsFontApp;
use rsfont::theme::{self, ThemeMode};
use rsfont_app::RsFontService;
use rsfont_core::PlatformPaths;
use rsfont_infra::{
    FsFontScanner, JsonCustomDirs, OsCacheRefresher, OsFontInstaller, OsPlatformPaths,
    SkrifaFontParser, SqliteCatalog,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("RsFont failed to start: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths: Arc<dyn PlatformPaths> = Arc::new(OsPlatformPaths::detect());
    let catalog_path = paths.data_dir().join("catalog.db");
    let catalog = SqliteCatalog::open(&catalog_path)?;

    let scanner = Arc::new(FsFontScanner::new(Arc::new(SkrifaFontParser::new())));
    let refresher = Arc::new(OsCacheRefresher::new());
    let installer = Arc::new(OsFontInstaller::new(paths.clone(), refresher));
    let custom_dirs = JsonCustomDirs::new(&paths.data_dir());
    let service = RsFontService::new(
        Box::new(catalog),
        scanner,
        installer,
        paths,
        Box::new(custom_dirs),
    );

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RsFont")
            .with_app_id("org.rsfont.RsFont")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([860.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "RsFont",
        options,
        Box::new(move |cc| {
            theme::configure(&cc.egui_ctx, ThemeMode::System);
            let app = RsFontApp::spawn(service, cc.egui_ctx.clone())
                .map_err(|error| format!("could not start background worker: {error}"))?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| error.to_string().into())
}
