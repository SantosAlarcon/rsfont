//! egui front-end for RsFont.
//!
//! The app holds only UI state. Every filesystem or database operation is
//! delegated to a background worker through [`WorkerHandle`], and results
//! arrive as [`Response`] values that are drained at the start of each frame.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Layout, RichText};
use egui_extras::{Column, TableBuilder};
use rsfont_app::{AppError, RsFontService, ScanDirError, ScanSummary};
use rsfont_core::{
    CatalogError, CatalogStats, FontFormat, FontQuery, IndexedFace, InstallError, InstallRecord,
    InstallTarget, ScanDir, ScanSource,
};
use rsfont_infra::{PreviewError, PreviewImage, PreviewSpec};

use crate::i18n::{self, Language};
use crate::theme::{self, ThemeMode};
use crate::worker::{Request, Response, Snapshot, WorkerHandle};

const FORMATS: [FontFormat; 5] = [
    FontFormat::Ttf,
    FontFormat::Otf,
    FontFormat::Ttc,
    FontFormat::Woff,
    FontFormat::Woff2,
];

/// Stable identity of a face row across refreshes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FaceKey {
    path: PathBuf,
    face_index: u32,
}

/// Folder operation currently in flight, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirOp {
    Add,
    Remove,
}

/// Why the last operation failed, kept structured so it can be re-rendered
/// in whichever language is active.
#[derive(Debug, Clone, PartialEq, Eq)]
enum InstallIssue {
    Elevation,
    AlreadyInstalled,
    DestinationExists,
    SourceChanged,
    SourceMissing,
    HashMismatch,
    Cache(String),
    Io(String),
    Other(String),
}

impl InstallIssue {
    fn from_error(error: &AppError) -> Self {
        match error {
            AppError::Catalog(CatalogError(message)) => Self::Other(message.clone()),
            AppError::Install(error) => match error {
                InstallError::ElevationRequired { .. } => Self::Elevation,
                InstallError::AlreadyInstalled { .. } => Self::AlreadyInstalled,
                InstallError::DestinationExists(_) => Self::DestinationExists,
                InstallError::SourceChanged(_) => Self::SourceChanged,
                InstallError::SourceMissing(_) => Self::SourceMissing,
                InstallError::HashMismatch(_) => Self::HashMismatch,
                InstallError::CacheRefresh(error) => Self::Cache(error.0.clone()),
                InstallError::Io { source, .. } => Self::Io(source.to_string()),
            },
            // Folder and configuration failures cannot occur while
            // installing; fall back to the raw message.
            other => Self::Other(other.to_string()),
        }
    }

    fn message(&self, lang: Language) -> String {
        match self {
            Self::Elevation => i18n::text(lang, "error-install-elevation"),
            Self::AlreadyInstalled => i18n::text(lang, "error-install-already"),
            Self::DestinationExists => i18n::text(lang, "error-install-destination"),
            Self::SourceChanged => i18n::text(lang, "error-install-source-changed"),
            Self::SourceMissing => i18n::text(lang, "error-install-source-missing"),
            Self::HashMismatch => i18n::text(lang, "error-install-hash-mismatch"),
            Self::Cache(message) => i18n::text_args(
                lang,
                "error-install-cache",
                &[("message", message.as_str().into())],
            ),
            Self::Io(message) => i18n::text_args(
                lang,
                "error-install-io",
                &[("message", message.as_str().into())],
            ),
            Self::Other(message) => i18n::text_args(
                lang,
                "error-generic",
                &[("message", message.as_str().into())],
            ),
        }
    }
}

/// Why the last folder operation failed, kept structured so it can be
/// re-rendered in whichever language is active.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DirIssue {
    Missing,
    NotDirectory,
    Overlap,
    Other(String),
}

impl DirIssue {
    fn from_error(error: &AppError) -> Self {
        match error {
            AppError::ScanDir(ScanDirError::Missing(_)) => Self::Missing,
            AppError::ScanDir(ScanDirError::NotDirectory(_)) => Self::NotDirectory,
            AppError::ScanDir(ScanDirError::Overlap(_)) => Self::Overlap,
            other => Self::Other(other.to_string()),
        }
    }

    fn message(&self, lang: Language) -> String {
        match self {
            Self::Missing => i18n::text(lang, "error-dir-missing"),
            Self::NotDirectory => i18n::text(lang, "error-dir-not-directory"),
            Self::Overlap => i18n::text(lang, "error-dir-overlap"),
            Self::Other(message) => i18n::text_args(
                lang,
                "error-generic",
                &[("message", message.as_str().into())],
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UiError {
    WorkerStopped,
    Scan(String),
    Query(String),
    Install(InstallIssue),
    Dir(DirIssue),
}

impl UiError {
    fn message(&self, lang: Language) -> String {
        match self {
            Self::WorkerStopped => i18n::text(lang, "error-worker-unavailable"),
            Self::Scan(message) => {
                i18n::text_args(lang, "error-scan", &[("message", message.as_str().into())])
            }
            Self::Query(message) => {
                i18n::text_args(lang, "error-query", &[("message", message.as_str().into())])
            }
            Self::Install(issue) => issue.message(lang),
            Self::Dir(issue) => issue.message(lang),
        }
    }
}

/// Why the last preview render failed, kept structured so it can be
/// re-rendered in whichever language is active.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PreviewIssue {
    Io(String),
    Decode,
    MissingFace,
    SourceChanged,
    TooLarge,
}

impl PreviewIssue {
    fn from_error(error: &PreviewError) -> Self {
        match error {
            PreviewError::Io(source) => Self::Io(source.to_string()),
            PreviewError::Decode => Self::Decode,
            PreviewError::MissingFace => Self::MissingFace,
            PreviewError::SourceChanged => Self::SourceChanged,
            PreviewError::TooLarge => Self::TooLarge,
        }
    }

    fn message(&self, lang: Language) -> String {
        match self {
            Self::Io(message) => i18n::text_args(
                lang,
                "preview-error-io",
                &[("message", message.as_str().into())],
            ),
            Self::Decode => i18n::text(lang, "preview-error-decode"),
            Self::MissingFace => i18n::text(lang, "preview-error-missing-face"),
            Self::SourceChanged => i18n::text(lang, "preview-error-source-changed"),
            Self::TooLarge => i18n::text(lang, "preview-error-too-large"),
        }
    }
}

/// Source of the specimen text; only the localized default follows a
/// language switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SamplePreset {
    #[default]
    Sentence,
    Alphabet,
    Numbers,
    Custom,
}

impl SamplePreset {
    /// Localized button label.
    fn label(self, lang: Language) -> String {
        i18n::text(
            lang,
            match self {
                Self::Sentence => "preview-preset-sentence",
                Self::Alphabet => "preview-preset-alphabet",
                Self::Numbers => "preview-preset-numbers",
                Self::Custom => "preview-presets",
            },
        )
    }

    /// Text rendered for this preset in `lang`.
    fn text(self, lang: Language) -> String {
        match self {
            Self::Sentence => i18n::text(lang, "preview-sample-default"),
            Self::Alphabet => i18n::text(lang, "preview-sample-alphabet"),
            Self::Numbers => i18n::text(lang, "preview-sample-numbers"),
            Self::Custom => String::new(),
        }
    }
}

/// State of the font preview section. The rendered pixels live in a worker
/// owned texture; only ids and structured errors stay on this side.
#[derive(Default)]
struct PreviewState {
    /// Face the preview controls are currently synced to.
    face_key: Option<FaceKey>,
    /// Sample text; seeded from the locale default on first selection.
    text: Option<String>,
    /// Active sample preset, used to relocalize the default on language switch.
    preset: SamplePreset,
    /// Requested em size in pixels.
    size: f32,
    /// Variation coordinates sent with every render request.
    variations: Vec<(String, f32)>,
    /// Index of the selected named instance, `None` means custom values.
    instance: Option<usize>,
    /// Quantized wrap width; requests are only sent when it changes.
    width_bucket: Option<f32>,
    /// Id of the newest render request / applied response.
    next_id: u64,
    pending_id: Option<u64>,
    applied_id: u64,
    /// Pixels of the latest applied response.
    image: Option<PreviewImage>,
    /// GPU texture built from `image`, tagged with the id it was built for.
    texture: Option<egui::TextureHandle>,
    texture_id: u64,
    /// Structured failure of the latest applied response.
    issue: Option<PreviewIssue>,
}

impl PreviewState {
    /// Large enough to judge letterforms at a glance (specimen-first preview).
    const DEFAULT_SIZE: f32 = 52.0;
}

/// Status bar content. Stored structurally so switching language re-renders
/// the latest message in the new language.
#[derive(Debug, Clone)]
enum Status {
    Initial,
    Scanning,
    ScanComplete(ScanSummary),
    Installed {
        family: String,
        target: InstallTarget,
    },
    Uninstalled {
        family: String,
    },
    /// A user-managed folder was dropped from the scan list.
    DirRemoved,
    Error(UiError),
}

impl Status {
    fn text(&self, lang: Language) -> String {
        match self {
            Self::Initial => i18n::text(lang, "status-initial"),
            Self::Scanning => i18n::text(lang, "status-scanning"),
            Self::ScanComplete(summary) => i18n::text_args(
                lang,
                "status-scan-complete",
                &[
                    ("indexed", summary.faces_indexed.into()),
                    ("files", summary.files_upserted.into()),
                    ("removed", summary.files_removed.into()),
                    ("unchanged", summary.files_skipped_unchanged.into()),
                    ("problems", summary.diagnostics.len().into()),
                ],
            ),
            Self::Installed { family, target } => i18n::text_args(
                lang,
                "status-installed",
                &[
                    ("family", family.as_str().into()),
                    ("target", target_label(lang, *target).into()),
                ],
            ),
            Self::Uninstalled { family } => i18n::text_args(
                lang,
                "status-uninstalled",
                &[("family", family.as_str().into())],
            ),
            Self::DirRemoved => i18n::text(lang, "status-dir-removed"),
            Self::Error(error) => error.message(lang),
        }
    }

    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    /// Extra detail shown when hovering the status message (for example, the
    /// diagnostics collected during a scan).
    fn hover_text(&self, lang: Language) -> Option<String> {
        let Self::ScanComplete(summary) = self else {
            return None;
        };
        if summary.diagnostics.is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        lines.push(i18n::text(lang, "detail-diagnostics"));
        for diagnostic in summary.diagnostics.iter().take(12) {
            lines.push(format!(
                "{}: {}",
                diagnostic.path.display(),
                diagnostic.message
            ));
        }
        if summary.diagnostics.len() > 12 {
            lines.push(format!("… (+{})", summary.diagnostics.len() - 12));
        }
        Some(lines.join("\n"))
    }
}

/// The RsFont application.
pub struct RsFontApp {
    worker: WorkerHandle,
    lang: Language,
    theme_mode: ThemeMode,
    search: String,
    format_filter: Option<FontFormat>,
    variable_only: bool,
    faces: Vec<IndexedFace>,
    installs: Vec<InstallRecord>,
    stats: CatalogStats,
    selected: Option<FaceKey>,
    install_target: InstallTarget,
    pending_scan: bool,
    pending_install: bool,
    pending_uninstall: Option<PathBuf>,
    pending_dir_op: Option<DirOp>,
    /// Every directory the next scan will walk, from the last snapshot.
    scan_dirs: Vec<ScanDir>,
    /// Text of the "add folder" input.
    new_dir: String,
    preview: PreviewState,
    status: Status,
}

impl RsFontApp {
    /// Creates the app around a running worker and requests the first snapshot.
    #[must_use]
    pub fn new(worker: WorkerHandle) -> Self {
        let mut app = Self {
            worker,
            lang: Language::default(),
            theme_mode: ThemeMode::System,
            search: String::new(),
            format_filter: None,
            variable_only: false,
            faces: Vec::new(),
            installs: Vec::new(),
            stats: CatalogStats::default(),
            selected: None,
            install_target: InstallTarget::User,
            pending_scan: false,
            pending_install: false,
            pending_uninstall: None,
            pending_dir_op: None,
            scan_dirs: Vec::new(),
            new_dir: String::new(),
            preview: PreviewState {
                size: PreviewState::DEFAULT_SIZE,
                ..PreviewState::default()
            },
            status: Status::Initial,
        };
        app.request_refresh();
        app
    }

    /// Spawns the worker thread for `service` and builds the app around it.
    pub fn spawn(service: RsFontService, ctx: egui::Context) -> std::io::Result<Self> {
        let worker = WorkerHandle::spawn(service, move || ctx.request_repaint())?;
        Ok(Self::new(worker))
    }

    fn build_query(&self) -> FontQuery {
        let text = self.search.trim();
        FontQuery {
            text: if text.is_empty() {
                None
            } else {
                Some(text.to_string())
            },
            format: self.format_filter,
            variable_only: self.variable_only,
        }
    }

    fn request_refresh(&mut self) {
        if !self.worker.send(Request::Refresh(self.build_query())) {
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    /// Sends the current preview inputs to the worker. No-ops until a face
    /// is selected and the details panel has measured its wrap width.
    fn request_preview(&mut self) {
        let Some(face) = self.selected_face().cloned() else {
            return;
        };
        let Some(width) = self.preview.width_bucket else {
            return;
        };
        let spec = PreviewSpec {
            path: face.path.clone(),
            content_hash: face.content_hash,
            face_index: usize::try_from(face.face_index).unwrap_or(0),
            text: self.preview.text.clone().unwrap_or_default(),
            size_px: self.preview.size,
            max_width_px: width,
            variations: self.preview.variations.clone(),
        };
        self.preview.next_id += 1;
        let id = self.preview.next_id;
        if self.worker.send(Request::RenderPreview { id, spec }) {
            self.preview.pending_id = Some(id);
        } else {
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    fn start_scan(&mut self) {
        if self.pending_scan {
            return;
        }
        self.pending_scan = true;
        self.status = Status::Scanning;
        if !self.worker.send(Request::Scan) {
            self.pending_scan = false;
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    fn start_install(&mut self, face: IndexedFace) {
        if self.pending_install || self.pending_scan {
            return;
        }
        self.pending_install = true;
        if !self.worker.send(Request::Install {
            face,
            target: self.install_target,
        }) {
            self.pending_install = false;
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    fn start_uninstall(&mut self, record: InstallRecord) {
        if self.pending_install || self.pending_scan || self.pending_uninstall.is_some() {
            return;
        }
        self.pending_uninstall = Some(record.installed_path.clone());
        if !self.worker.send(Request::Uninstall(record)) {
            self.pending_uninstall = None;
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    /// Queues the "add folder" input for validation and persistence.
    ///
    /// Adding is disabled while a scan runs so the folder this request
    /// stores is guaranteed to be picked up by the scan it triggers.
    fn start_dir_add(&mut self) {
        let path = self.new_dir.trim();
        if path.is_empty() || self.pending_dir_op.is_some() || self.pending_scan {
            return;
        }
        self.pending_dir_op = Some(DirOp::Add);
        if !self.worker.send(Request::AddCustomDir(PathBuf::from(path))) {
            self.pending_dir_op = None;
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    /// Queues the removal of a user-managed folder.
    fn start_dir_remove(&mut self, path: PathBuf) {
        if self.pending_dir_op.is_some() || self.pending_scan {
            return;
        }
        self.pending_dir_op = Some(DirOp::Remove);
        if !self.worker.send(Request::RemoveCustomDir(path)) {
            self.pending_dir_op = None;
            self.status = Status::Error(UiError::WorkerStopped);
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.faces = snapshot.faces;
        self.installs = snapshot.installs;
        self.stats = snapshot.stats;
        self.scan_dirs = snapshot.scan_dirs;
        if let Some(selected) = &self.selected {
            let still_present = self
                .faces
                .iter()
                .any(|face| face.path == selected.path && face.face_index == selected.face_index);
            if !still_present {
                self.selected = None;
            }
        }
    }

    fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Some(response) = self.worker.try_recv() {
            match response {
                Response::ScanFinished(result) => {
                    self.pending_scan = false;
                    match result {
                        Ok(summary) => {
                            self.status = Status::ScanComplete(summary);
                            self.request_refresh();
                        }
                        Err(error) => {
                            self.status = Status::Error(UiError::Scan(error.to_string()));
                        }
                    }
                }
                Response::Refreshed(result) => match result {
                    Ok(snapshot) => self.apply_snapshot(snapshot),
                    Err(error) => {
                        self.status = Status::Error(UiError::Query(error.to_string()));
                    }
                },
                Response::Installed { family, result } => {
                    self.pending_install = false;
                    match result {
                        Ok(record) => {
                            self.status = Status::Installed {
                                family,
                                target: record.target,
                            };
                            self.request_refresh();
                        }
                        Err(error) => {
                            self.status =
                                Status::Error(UiError::Install(InstallIssue::from_error(&error)));
                        }
                    }
                }
                Response::Uninstalled { family, result } => {
                    self.pending_uninstall = None;
                    match result {
                        Ok(()) => {
                            self.status = Status::Uninstalled { family };
                            self.request_refresh();
                        }
                        Err(error) => {
                            self.status =
                                Status::Error(UiError::Install(InstallIssue::from_error(&error)));
                        }
                    }
                }
                Response::Preview { id, result } => {
                    // Responses arrive in order on a single worker thread;
                    // the id guard only defends against stale replays.
                    if id >= self.preview.applied_id {
                        self.preview.applied_id = id;
                        match result {
                            Ok(image) => {
                                self.preview.image = Some(image);
                                self.preview.issue = None;
                            }
                            Err(error) => {
                                self.preview.image = None;
                                self.preview.issue = Some(PreviewIssue::from_error(&error));
                            }
                        }
                    }
                    if self.preview.pending_id == Some(id) {
                        self.preview.pending_id = None;
                    }
                }
                Response::CustomDirAdded { result } => {
                    self.pending_dir_op = None;
                    match result {
                        Ok(dirs) => {
                            self.scan_dirs = dirs;
                            self.new_dir.clear();
                            // Index the new folder right away so the list
                            // and the table agree without a manual scan.
                            self.start_scan();
                        }
                        Err(error) => {
                            self.status = Status::Error(UiError::Dir(DirIssue::from_error(&error)));
                        }
                    }
                }
                Response::CustomDirRemoved { result } => {
                    self.pending_dir_op = None;
                    match result {
                        Ok(dirs) => {
                            self.scan_dirs = dirs;
                            self.status = Status::DirRemoved;
                            // The worker dropped the folder's files from the
                            // catalog; reload so the table reflects it.
                            self.request_refresh();
                        }
                        Err(error) => {
                            self.status = Status::Error(UiError::Dir(DirIssue::from_error(&error)));
                        }
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    fn selected_face(&self) -> Option<&IndexedFace> {
        let selected = self.selected.as_ref()?;
        self.faces
            .iter()
            .find(|face| face.path == selected.path && face.face_index == selected.face_index)
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let scanning = self.pending_scan;
        let mut start_scan = false;
        let mut chosen_language = None;
        let mut chosen_theme = None;

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading(i18n::text(lang, "app-title"));
            ui.label(RichText::new(i18n::text(lang, "app-tagline")).weak());
            ui.separator();

            let scan_label = if scanning {
                i18n::text(lang, "action-scanning")
            } else {
                i18n::text(lang, "action-scan")
            };
            let ctx = ui.ctx().clone();
            let scan_button = theme::primary_button(&ctx, scan_label);
            if ui.add_enabled(!scanning, scan_button).clicked() {
                start_scan = true;
            }
            if scanning {
                ui.spinner();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for language in Language::ALL.into_iter().rev() {
                    if ui
                        .selectable_label(lang == language, language.native_name())
                        .clicked()
                    {
                        chosen_language = Some(language);
                    }
                }
                ui.label(RichText::new(i18n::text(lang, "language-label")).weak());
                ui.separator();
                for mode in ThemeMode::ALL.into_iter().rev() {
                    if ui
                        .selectable_label(self.theme_mode == mode, mode.label(lang))
                        .clicked()
                    {
                        chosen_theme = Some(mode);
                    }
                }
                ui.label(RichText::new(i18n::text(lang, "theme-label")).weak());
            });
        });
        ui.add_space(6.0);

        if let Some(mode) = chosen_theme {
            self.theme_mode = mode;
            mode.apply(ui.ctx());
        }
        if let Some(language) = chosen_language {
            self.lang = language;
            // Keep an untouched default sample in sync with the language.
            if self.preview.preset == SamplePreset::Sentence {
                if let Some(text) = &mut self.preview.text {
                    *text = SamplePreset::Sentence.text(language);
                }
                self.request_preview();
            }
        }
        if start_scan {
            self.start_scan();
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let status_text = self.status.text(lang);
        let is_error = self.status.is_error();
        let hover = self.status.hover_text(lang);
        let files = self.stats.files;
        let faces = self.stats.faces;
        let installs = self.stats.installs;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let color = if is_error {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().text_color()
            };
            let response =
                ui.add(egui::Label::new(RichText::new(status_text).color(color)).truncate());
            if let Some(hover) = hover {
                response.on_hover_text(hover);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let summary_text = i18n::text_args(
                    lang,
                    "status-stats",
                    &[
                        ("files", files.into()),
                        ("faces", faces.into()),
                        ("installs", installs.into()),
                    ],
                );
                ui.label(RichText::new(summary_text).weak().small());
            });
        });
        ui.add_space(4.0);
    }

    /// Lists every folder the next scan walks and lets the user add or
    /// remove the custom ones.
    fn folders_section(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.separator();
        ui.label(RichText::new(i18n::text(lang, "dirs-title")).strong());

        let busy = self.pending_scan || self.pending_dir_op.is_some();
        let mut remove_path: Option<PathBuf> = None;
        for dir in &self.scan_dirs {
            ui.horizontal(|ui| {
                let caption = format!(
                    "{} · {}",
                    dir.path.display(),
                    source_label(lang, dir.source)
                );
                ui.label(RichText::new(caption).weak().small());
                if dir.source == ScanSource::Custom {
                    let remove = ui.add_enabled(
                        !busy,
                        egui::Button::new(i18n::text(lang, "dirs-remove")).small(),
                    );
                    if remove.clicked() {
                        remove_path = Some(dir.path.clone());
                    }
                }
            });
        }

        let mut text = self.new_dir.clone();
        let input = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(i18n::text(lang, "dirs-add-hint"))
                .desired_width(f32::INFINITY),
        );
        if input.changed() {
            self.new_dir = text;
        }

        let can_add = !busy && !self.new_dir.trim().is_empty();
        let enter_submitted =
            input.lost_focus() && ui.input(|state| state.key_pressed(egui::Key::Enter));
        let add_clicked = ui
            .add_enabled(can_add, egui::Button::new(i18n::text(lang, "dirs-add")))
            .clicked();
        if add_clicked || (enter_submitted && can_add) {
            self.start_dir_add();
        }
        if let Some(path) = remove_path {
            self.start_dir_remove(path);
        }
    }

    fn filters_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut search = self.search.clone();
        let mut format_filter = self.format_filter;
        let mut variable_only = self.variable_only;
        let mut filters_changed = false;

        let results_count =
            i18n::text_args(lang, "results-count", &[("count", self.faces.len().into())]);
        let installs = self.installs.clone();
        let pending_uninstall = self.pending_uninstall.clone();
        let busy = self.pending_scan || self.pending_install;

        ui.add_space(8.0);
        let search_response = ui.add(
            egui::TextEdit::singleline(&mut search)
                .hint_text(i18n::text(lang, "search-placeholder"))
                .desired_width(f32::INFINITY),
        );
        if search_response.changed() {
            filters_changed = true;
        }

        ui.add_space(8.0);
        let all_formats_label = i18n::text(lang, "filter-format-all");
        let selected_format_label =
            format_filter.map_or(all_formats_label.clone(), |format| format.to_string());
        let combo_width = (ui.available_width() - 74.0).max(96.0);
        egui::ComboBox::new("format_filter", i18n::text(lang, "filter-format"))
            .selected_text(selected_format_label)
            .width(combo_width)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_value(&mut format_filter, None, all_formats_label)
                    .clicked()
                {
                    filters_changed = true;
                }
                for format in FORMATS {
                    if ui
                        .selectable_value(&mut format_filter, Some(format), format.to_string())
                        .clicked()
                    {
                        filters_changed = true;
                    }
                }
            });

        ui.add_space(4.0);
        if ui
            .checkbox(&mut variable_only, i18n::text(lang, "filter-variable"))
            .changed()
        {
            filters_changed = true;
        }

        ui.add_space(4.0);
        ui.label(RichText::new(results_count).weak().small());

        self.folders_section(ui);

        ui.separator();
        ui.label(RichText::new(i18n::text(lang, "installed-title")).strong());
        let to_uninstall = installed_list(ui, lang, &installs, pending_uninstall.as_deref(), busy);

        self.search = search;
        self.format_filter = format_filter;
        self.variable_only = variable_only;
        if filters_changed {
            self.request_refresh();
        }
        if let Some(record) = to_uninstall {
            self.start_uninstall(record);
        }
    }

    fn details_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let Some(face) = self.selected_face().cloned() else {
            ui.add_space(8.0);
            ui.heading(i18n::text(lang, "detail-title"));
            ui.add_space(6.0);
            ui.label(RichText::new(i18n::text(lang, "detail-empty")).weak());
            return;
        };

        let installs = self.installs.clone();
        let mut install_target = self.install_target;

        egui::ScrollArea::vertical()
            .id_salt("details_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                face_header(ui, &face, lang);
                ui.add_space(4.0);
                self.preview_section(ui, &face);
                ui.add_space(6.0);
                ui.separator();
                face_metadata(ui, &face, lang);
                ui.add_space(6.0);
                ui.separator();
                self.install_section(ui, &face, &installs, &mut install_target);
            });

        self.install_target = install_target;
    }

    /// Renders the preview controls and pixels for `face`, sending a new
    /// render request whenever the visible inputs change.
    fn preview_section(&mut self, ui: &mut egui::Ui, face: &IndexedFace) {
        let lang = self.lang;
        let mut dirty = self.sync_preview_face(face);

        // Quantize the wrap width so window resizes do not spam requests.
        let raw_width = (ui.available_width() - 24.0).clamp(160.0, 720.0);
        let bucket = (raw_width / 8.0).floor() * 8.0;
        if self.preview.width_bucket != Some(bucket) {
            self.preview.width_bucket = Some(bucket);
            dirty = true;
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new(i18n::text(lang, "preview-title")).strong());
            if self.preview.pending_id.is_some() {
                ui.spinner();
            }
        });
        ui.add_space(4.0);

        theme::specimen_frame(ui.ctx()).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("preview_specimen")
                .max_height(96.0)
                .auto_shrink([false, true])
                .show(ui, |ui| self.preview_image(ui, lang));
        });
        if let Some(issue) = &self.preview.issue {
            ui.label(
                RichText::new(issue.message(lang))
                    .color(ui.visuals().error_fg_color)
                    .small(),
            );
        }
        ui.add_space(6.0);

        dirty |= self.preview_text_controls(ui, lang);
        dirty |= self.preview_axis_controls(ui, face, lang);
        dirty |= self.preview_instance_controls(ui, face, lang);

        if dirty {
            self.request_preview();
        }
    }

    /// Resets the preview inputs when the selected face changes. The
    /// sample text survives; axes, instances and pixels do not.
    fn sync_preview_face(&mut self, face: &IndexedFace) -> bool {
        let key = FaceKey {
            path: face.path.clone(),
            face_index: face.face_index,
        };
        if self.preview.face_key.as_ref() == Some(&key) {
            return false;
        }
        self.preview.face_key = Some(key);
        self.preview.variations = face
            .metadata
            .axes
            .iter()
            .map(|axis| (axis.tag.clone(), axis.default_value))
            .collect();
        self.preview.instance = None;
        self.preview.image = None;
        self.preview.texture = None;
        self.preview.texture_id = 0;
        if self.preview.text.is_none() {
            self.preview.text = Some(SamplePreset::Sentence.text(self.lang));
            self.preview.preset = SamplePreset::Sentence;
        }
        true
    }

    /// Preset picker, sample text field and size slider; returns true when
    /// any of them changed.
    fn preview_text_controls(&mut self, ui: &mut egui::Ui, lang: Language) -> bool {
        let mut changed = false;

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(i18n::text(lang, "preview-presets"))
                    .weak()
                    .small(),
            );
            for preset in [
                SamplePreset::Sentence,
                SamplePreset::Alphabet,
                SamplePreset::Numbers,
            ] {
                if ui.small_button(preset.label(lang)).clicked() {
                    self.preview.preset = preset;
                    self.preview.text = Some(preset.text(lang));
                    changed = true;
                }
            }
        });
        let mut text = self.preview.text.clone().unwrap_or_default();
        let text_response = ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text(i18n::text(lang, "preview-sample-placeholder")),
        );
        if text_response.changed() {
            self.preview.text = Some(text);
            self.preview.preset = SamplePreset::Custom;
            changed = true;
        }

        ui.add_space(4.0);
        let mut size = self.preview.size;
        let size_response = ui.add(
            egui::Slider::new(&mut size, 8.0..=144.0)
                .text(i18n::text(lang, "preview-size"))
                .step_by(1.0)
                .fixed_decimals(0)
                .suffix(format!(" {}", i18n::text(lang, "preview-size-suffix"))),
        );
        if size_response.changed() {
            self.preview.size = size;
            changed = true;
        }

        changed
    }

    /// One slider per variation axis; returns true when any moved.
    fn preview_axis_controls(
        &mut self,
        ui: &mut egui::Ui,
        face: &IndexedFace,
        lang: Language,
    ) -> bool {
        if face.metadata.axes.is_empty() {
            return false;
        }
        let mut changed = false;

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(i18n::text(lang, "preview-axes")).strong());
            let at_defaults = self.preview.instance.is_none()
                && face.metadata.axes.iter().all(|axis| {
                    self.preview
                        .variations
                        .iter()
                        .find(|(tag, _)| tag == &axis.tag)
                        .is_some_and(|(_, value)| (value - axis.default_value).abs() < 0.0001)
                });
            let reset = egui::Button::new(i18n::text(lang, "preview-reset-axes")).small();
            if ui.add_enabled(!at_defaults, reset).clicked() {
                self.preview.variations = face
                    .metadata
                    .axes
                    .iter()
                    .map(|axis| (axis.tag.clone(), axis.default_value))
                    .collect();
                self.preview.instance = None;
                changed = true;
            }
        });
        for axis in &face.metadata.axes {
            let Some(index) = self
                .preview
                .variations
                .iter()
                .position(|(tag, _)| tag == &axis.tag)
            else {
                continue;
            };
            ui.horizontal(|ui| {
                ui.label(axis_label(lang, &axis.tag));
                let value = &mut self.preview.variations[index].1;
                let span = axis.max_value - axis.min_value;
                let step = if span <= 20.0 { 0.1 } else { 1.0 };
                let decimals = usize::from(step < 1.0);
                let response = ui.add(
                    egui::Slider::new(value, axis.min_value..=axis.max_value)
                        .step_by(step)
                        .fixed_decimals(decimals),
                );
                if response.changed() {
                    changed = true;
                }
            });
        }

        changed
    }

    /// Named-instance picker; selecting one copies its coordinates into
    /// the axis values. Returns true when the selection changed.
    fn preview_instance_controls(
        &mut self,
        ui: &mut egui::Ui,
        face: &IndexedFace,
        lang: Language,
    ) -> bool {
        if face.metadata.named_instances.is_empty() {
            return false;
        }
        let mut changed = false;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(i18n::text(lang, "preview-instance"));
            let custom = i18n::text(lang, "preview-instance-custom");
            let selected = self
                .preview
                .instance
                .and_then(|index| face.metadata.named_instances.get(index))
                .map_or_else(|| custom.clone(), |instance| instance.name.clone());
            egui::ComboBox::from_id_salt("preview_instance")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut self.preview.instance, None, &custom)
                        .clicked()
                    {
                        changed = true;
                    }
                    for (index, instance) in face.metadata.named_instances.iter().enumerate() {
                        if ui
                            .selectable_value(
                                &mut self.preview.instance,
                                Some(index),
                                &instance.name,
                            )
                            .clicked()
                        {
                            changed = true;
                        }
                    }
                });
        });

        if changed {
            self.apply_named_instance(face);
        }
        changed
    }

    /// Shows the rendered pixels, the empty placeholder, or a hint while
    /// the first render is still on its way.
    fn preview_image(&mut self, ui: &mut egui::Ui, lang: Language) {
        let has_pixels = matches!(&self.preview.image, Some(image) if !image.is_empty());
        if has_pixels && self.preview.texture_id != self.preview.applied_id {
            let image = self.preview.image.as_ref().expect("checked above");
            let color = egui::ColorImage::from_gray([image.width, image.height], &image.alpha);
            self.preview.texture = Some(ui.ctx().load_texture(
                "font_preview",
                color,
                egui::TextureOptions::LINEAR,
            ));
            self.preview.texture_id = self.preview.applied_id;
        }
        if let Some(image) = self
            .preview
            .image
            .as_ref()
            .filter(|image| !image.is_empty())
        {
            if let Some(texture) = self.preview.texture.as_ref() {
                #[allow(clippy::cast_precision_loss)]
                let size = egui::vec2(image.width as f32, image.height as f32);
                ui.add(
                    egui::Image::new((texture.id(), size))
                        .alt_text(i18n::text(lang, "preview-alt")),
                );
            }
        } else if self.preview.issue.is_none() {
            if self.preview.text.as_deref().is_some_and(str::is_empty) {
                ui.label(
                    RichText::new(i18n::text(lang, "preview-empty"))
                        .weak()
                        .small(),
                );
            } else if self.preview.pending_id.is_some() {
                ui.label(
                    RichText::new(i18n::text(lang, "preview-rendering"))
                        .weak()
                        .small(),
                );
            }
        }
    }

    /// Copies the selected named instance's coordinates into the axis
    /// values, falling back to each axis default for missing tags.
    fn apply_named_instance(&mut self, face: &IndexedFace) {
        let Some(instance_index) = self.preview.instance else {
            return;
        };
        let Some(instance) = face.metadata.named_instances.get(instance_index) else {
            return;
        };
        for axis in &face.metadata.axes {
            let value = instance
                .coordinates
                .iter()
                .find(|(tag, _)| tag == &axis.tag)
                .map_or(axis.default_value, |(_, value)| *value);
            if let Some(entry) = self
                .preview
                .variations
                .iter_mut()
                .find(|(tag, _)| tag == &axis.tag)
            {
                entry.1 = value;
            }
        }
    }

    fn install_section(
        &mut self,
        ui: &mut egui::Ui,
        face: &IndexedFace,
        installs: &[InstallRecord],
        install_target: &mut InstallTarget,
    ) {
        let lang = self.lang;
        let pending_install = self.pending_install;
        let pending_scan = self.pending_scan;
        let pending_uninstall = self.pending_uninstall.clone();
        let mut install_requested = false;
        let mut uninstall_requested: Option<InstallRecord> = None;

        ui.label(RichText::new(i18n::text(lang, "install-section")).strong());
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.radio_value(
                install_target,
                InstallTarget::User,
                i18n::text(lang, "install-target-user"),
            );
            ui.radio_value(
                install_target,
                InstallTarget::System,
                i18n::text(lang, "install-target-system"),
            );
        });
        ui.add_space(6.0);

        let installed_record = installs.iter().find(|record| {
            record.content_hash == face.content_hash && record.target == *install_target
        });
        if let Some(record) = installed_record {
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    i18n::text(lang, "column-installed"),
                    record.installed_path.display()
                ))
                .weak()
                .small(),
            );
        }

        ui.horizontal(|ui| {
            let install_label = if pending_install {
                i18n::text(lang, "installing")
            } else {
                i18n::text(lang, "install-button")
            };
            let can_install = installed_record.is_none() && !pending_install && !pending_scan;
            if ui
                .add_enabled(can_install, egui::Button::new(install_label))
                .clicked()
            {
                install_requested = true;
            }
            if let Some(record) = installed_record {
                let pending = pending_uninstall.as_deref() == Some(record.installed_path.as_path());
                let uninstall_label = if pending {
                    i18n::text(lang, "uninstalling")
                } else {
                    i18n::text(lang, "uninstall-button")
                };
                if ui
                    .add_enabled(
                        !pending && !pending_install && !pending_scan,
                        egui::Button::new(uninstall_label),
                    )
                    .clicked()
                {
                    uninstall_requested = Some(record.clone());
                }
            }
            if pending_install {
                ui.spinner();
            }
        });
        if installed_record.is_some() {
            ui.label(
                RichText::new(i18n::text(lang, "error-install-already"))
                    .weak()
                    .small(),
            );
        }

        if let Some(record) = uninstall_requested {
            self.start_uninstall(record);
        }
        if install_requested {
            self.start_install(face.clone());
        }
    }

    fn table_panel(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        if self.faces.is_empty() {
            ui.add_space(32.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(i18n::text(lang, "table-empty")).weak());
            });
            return;
        }

        let faces = &self.faces;
        let installs = &self.installs;
        let selected = self.selected.clone();
        let mut clicked: Option<FaceKey> = None;

        let text_height = egui::TextStyle::Body.resolve(ui.style()).size.max(16.0);
        let row_height = text_height + 10.0;

        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(140.0))
            .column(Column::initial(140.0).at_least(80.0))
            .column(Column::initial(64.0).at_least(48.0))
            .column(Column::initial(70.0).at_least(56.0))
            .column(Column::initial(80.0).at_least(64.0))
            .column(Column::initial(120.0).at_least(80.0))
            .header(row_height, |mut header| {
                for key in [
                    "column-family",
                    "column-style",
                    "column-weight",
                    "column-format",
                    "column-variable",
                    "column-installed",
                ] {
                    header.col(|ui| {
                        ui.strong(i18n::text(lang, key));
                    });
                }
            })
            .body(|body| {
                body.rows(row_height, faces.len(), |mut row| {
                    let face = &faces[row.index()];
                    let key = FaceKey {
                        path: face.path.clone(),
                        face_index: face.face_index,
                    };
                    let is_selected = selected.as_ref() == Some(&key);
                    row.set_selected(is_selected);

                    // Selectable labels would capture the click themselves;
                    // the whole row is the click target instead.
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&face.metadata.names.family).strong())
                                .selectable(false),
                        );
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(&face.metadata.names.subfamily).selectable(false));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(face.metadata.weight.to_string()).selectable(false),
                        );
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(face.format.to_string()).selectable(false));
                    });
                    row.col(|ui| {
                        let label = if face.metadata.is_variable {
                            i18n::text(lang, "value-yes")
                        } else {
                            i18n::text(lang, "value-no")
                        };
                        ui.add(egui::Label::new(label).selectable(false));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(installed_targets(face, installs, lang))
                                .selectable(false),
                        );
                    });

                    if row.response().clicked() {
                        clicked = Some(key);
                    }
                });
            });

        if let Some(key) = clicked {
            self.selected = Some(key);
        }
    }
}

impl eframe::App for RsFontApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_responses(ui.ctx());

        egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("filters_panel")
            .default_size(260.0)
            .min_size(220.0)
            .show(ui, |ui| self.filters_panel(ui));
        if self.selected_face().is_some() {
            egui::Panel::right("details_panel")
                .default_size(420.0)
                .min_size(320.0)
                .show(ui, |ui| self.details_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.table_panel(ui));
    }
}

fn kv(ui: &mut egui::Ui, label: String, value: &str) {
    ui.label(RichText::new(label).weak());
    ui.add(egui::Label::new(value).wrap());
    ui.end_row();
}

fn face_header(ui: &mut egui::Ui, face: &IndexedFace, lang: Language) {
    ui.heading(i18n::text(lang, "detail-title"));
    ui.add_space(4.0);
    ui.label(
        RichText::new(&face.metadata.names.family)
            .size(20.0)
            .strong(),
    );
    ui.label(
        RichText::new(format!(
            "{} · {}",
            face.metadata.names.subfamily, face.format
        ))
        .weak(),
    );
}

fn face_metadata(ui: &mut egui::Ui, face: &IndexedFace, lang: Language) {
    detail_grid(ui, face, lang);

    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::text(lang, "detail-file"))
            .weak()
            .small(),
    );
    ui.add(
        egui::Label::new(
            RichText::new(face.path.display().to_string())
                .monospace()
                .small(),
        )
        .wrap(),
    );

    let full_hash = face.content_hash.to_hex();
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::text(lang, "detail-hash"))
            .weak()
            .small(),
    );
    ui.add(
        egui::Label::new(
            RichText::new(format!("{}…", &full_hash[..16]))
                .monospace()
                .small(),
        )
        .wrap(),
    )
    .on_hover_text(RichText::new(&full_hash).monospace());
}

fn detail_grid(ui: &mut egui::Ui, face: &IndexedFace, lang: Language) {
    let postscript_name = face
        .metadata
        .names
        .postscript_name
        .clone()
        .unwrap_or_else(|| i18n::text(lang, "detail-unknown"));
    egui::Grid::new("detail_grid")
        .num_columns(2)
        .spacing([14.0, 6.0])
        .show(ui, |ui| {
            kv(
                ui,
                i18n::text(lang, "detail-full-name"),
                &face.metadata.names.full_name,
            );
            kv(ui, i18n::text(lang, "detail-postscript"), &postscript_name);
            kv(
                ui,
                i18n::text(lang, "detail-style"),
                &style_label(lang, face.metadata.style),
            );
            kv(
                ui,
                i18n::text(lang, "detail-weight"),
                &face.metadata.weight.to_string(),
            );
            kv(
                ui,
                i18n::text(lang, "detail-width"),
                &format!("{} %", face.metadata.stretch),
            );
            kv(
                ui,
                i18n::text(lang, "detail-format"),
                &face.format.to_string(),
            );
            let yes_no = if face.metadata.is_variable {
                i18n::text(lang, "value-yes")
            } else {
                i18n::text(lang, "value-no")
            };
            kv(ui, i18n::text(lang, "detail-variable"), &yes_no);
            kv(
                ui,
                i18n::text(lang, "detail-source"),
                &source_label(lang, face.source),
            );
            kv(
                ui,
                i18n::text(lang, "detail-face-index"),
                &face.face_index.to_string(),
            );
        });
}

fn axis_label(lang: Language, tag: &str) -> String {
    match tag {
        "wght" => i18n::text(lang, "axis-wght"),
        "wdth" => i18n::text(lang, "axis-wdth"),
        "opsz" => i18n::text(lang, "axis-opsz"),
        "slnt" => i18n::text(lang, "axis-slnt"),
        "ital" => i18n::text(lang, "axis-ital"),
        other => other.to_string(),
    }
}

fn installed_list(
    ui: &mut egui::Ui,
    lang: Language,
    installs: &[InstallRecord],
    pending_uninstall: Option<&Path>,
    busy: bool,
) -> Option<InstallRecord> {
    if installs.is_empty() {
        ui.label(
            RichText::new(i18n::text(lang, "installed-empty"))
                .weak()
                .small(),
        );
        return None;
    }

    let mut to_uninstall = None;
    egui::ScrollArea::vertical()
        .id_salt("installs_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for record in installs {
                let pending = pending_uninstall == Some(record.installed_path.as_path());
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&record.family).strong());
                            ui.label(
                                RichText::new(target_label(lang, record.target))
                                    .weak()
                                    .small(),
                            );
                        });
                        ui.add(
                            egui::Label::new(
                                RichText::new(record.installed_path.display().to_string())
                                    .small()
                                    .weak(),
                            )
                            .truncate(),
                        );
                        let uninstall_label = if pending {
                            i18n::text(lang, "uninstalling")
                        } else {
                            i18n::text(lang, "uninstall-button")
                        };
                        if ui
                            .add_enabled(!pending && !busy, egui::Button::new(uninstall_label))
                            .clicked()
                        {
                            to_uninstall = Some(record.clone());
                        }
                    });
                });
            }
        });
    to_uninstall
}

fn target_label(lang: Language, target: InstallTarget) -> String {
    i18n::text(
        lang,
        match target {
            InstallTarget::User => "target-user",
            InstallTarget::System => "target-system",
        },
    )
}

fn source_label(lang: Language, source: ScanSource) -> String {
    i18n::text(
        lang,
        match source {
            ScanSource::User => "source-user",
            ScanSource::System => "source-system",
            ScanSource::Custom => "source-custom",
        },
    )
}

fn style_label(lang: Language, style: rsfont_core::FontStyle) -> String {
    i18n::text(
        lang,
        match style {
            rsfont_core::FontStyle::Normal => "style-normal",
            rsfont_core::FontStyle::Italic => "style-italic",
            rsfont_core::FontStyle::Oblique => "style-oblique",
        },
    )
}

fn installed_targets(face: &IndexedFace, installs: &[InstallRecord], lang: Language) -> String {
    let mut labels = Vec::new();
    for target in [InstallTarget::User, InstallTarget::System] {
        if installs
            .iter()
            .any(|record| record.content_hash == face.content_hash && record.target == target)
        {
            labels.push(target_label(lang, target));
        }
    }
    if labels.is_empty() {
        i18n::text(lang, "detail-unknown")
    } else {
        labels.join(" + ")
    }
}
