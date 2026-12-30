//! Background worker that owns the service and keeps I/O off the UI thread.
//!
//! The UI sends [`Request`] values over a channel. The worker runs the
//! corresponding use case, sends back a [`Response`], and asks egui to
//! repaint so the result shows up even when the user is not interacting.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use rsfont_app::{AppError, RsFontService, ScanSummary};
use rsfont_core::{CatalogStats, FontQuery, IndexedFace, InstallRecord, InstallTarget, ScanDir};
use rsfont_infra::{PreviewError, PreviewImage, PreviewRenderer, PreviewSpec};

/// A request sent from the UI to the worker.
#[derive(Debug, Clone)]
pub enum Request {
    /// Scan every configured font directory incrementally.
    Scan,
    /// Reload the visible faces, install ledger and aggregate stats.
    Refresh(FontQuery),
    /// Install a scanned face into the chosen target directory.
    Install {
        face: IndexedFace,
        target: InstallTarget,
    },
    /// Uninstall a ledger entry after verifying its content hash.
    Uninstall(InstallRecord),
    /// Rasterize a font preview off the UI thread.
    RenderPreview { id: u64, spec: PreviewSpec },
    /// Persist a new user-managed scan directory.
    AddCustomDir(PathBuf),
    /// Drop a user-managed scan directory and its indexed files.
    RemoveCustomDir(PathBuf),
}

/// A consistent view of the catalog returned for a [`Request::Refresh`].
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub faces: Vec<IndexedFace>,
    pub installs: Vec<InstallRecord>,
    pub stats: CatalogStats,
    /// Every directory the next scan will walk, including custom folders.
    pub scan_dirs: Vec<ScanDir>,
}

/// A response sent from the worker back to the UI.
#[derive(Debug)]
pub enum Response {
    ScanFinished(Result<ScanSummary, AppError>),
    Refreshed(Result<Snapshot, AppError>),
    Installed {
        family: String,
        result: Result<InstallRecord, AppError>,
    },
    Uninstalled {
        family: String,
        result: Result<(), AppError>,
    },
    /// A rendered preview for the request with the same `id`.
    Preview {
        id: u64,
        result: Result<PreviewImage, PreviewError>,
    },
    /// The updated directory list after a folder was added.
    CustomDirAdded {
        result: Result<Vec<ScanDir>, AppError>,
    },
    /// The updated directory list after a folder was removed.
    CustomDirRemoved {
        result: Result<Vec<ScanDir>, AppError>,
    },
}

/// UI-side handle used to talk to the worker thread.
pub struct WorkerHandle {
    requests: Sender<Request>,
    responses: Receiver<Response>,
}

impl WorkerHandle {
    /// Spawns the worker thread that owns `service`.
    ///
    /// `on_response` is invoked after every response is queued; in the GUI it
    /// calls `egui::Context::request_repaint`.
    pub fn spawn(
        service: RsFontService,
        on_response: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (request_tx, request_rx) = mpsc::channel();
        let (response_tx, response_rx) = mpsc::channel();
        thread::Builder::new()
            .name("rsfont-worker".to_string())
            .spawn(move || run(service, &request_rx, &response_tx, &on_response))?;
        Ok(Self {
            requests: request_tx,
            responses: response_rx,
        })
    }

    /// Builds a handle from raw channel endpoints.
    ///
    /// This is useful for tests that want to drive the UI without a worker
    /// thread, and for embedding the app with a custom worker.
    #[must_use]
    pub fn from_channels(requests: Sender<Request>, responses: Receiver<Response>) -> Self {
        Self {
            requests,
            responses,
        }
    }

    /// Queues a request. Returns `false` when the worker is gone.
    pub fn send(&self, request: Request) -> bool {
        self.requests.send(request).is_ok()
    }

    /// Returns the next pending response without blocking.
    #[must_use]
    pub fn try_recv(&self) -> Option<Response> {
        self.responses.try_recv().ok()
    }
}

fn run(
    mut service: RsFontService,
    requests: &Receiver<Request>,
    responses: &Sender<Response>,
    on_response: &dyn Fn(),
) {
    let mut preview = PreviewRenderer::new();
    while let Ok(request) = requests.recv() {
        let response = handle_request(&mut service, &mut preview, request);
        if responses.send(response).is_err() {
            break;
        }
        on_response();
    }
}

fn handle_request(
    service: &mut RsFontService,
    preview: &mut PreviewRenderer,
    request: Request,
) -> Response {
    match request {
        Request::Scan => Response::ScanFinished(service.scan_all()),
        Request::Refresh(query) => Response::Refreshed(refresh(service, &query)),
        Request::Install { face, target } => {
            let family = face.metadata.names.family.clone();
            let result = service.install(&face, target, unix_now());
            Response::Installed { family, result }
        }
        Request::Uninstall(record) => {
            let family = record.family.clone();
            let result = service.uninstall(&record);
            Response::Uninstalled { family, result }
        }
        Request::RenderPreview { id, spec } => Response::Preview {
            id,
            result: preview.render(&spec),
        },
        Request::AddCustomDir(path) => Response::CustomDirAdded {
            result: service.add_custom_dir(&path),
        },
        Request::RemoveCustomDir(path) => Response::CustomDirRemoved {
            result: service.remove_custom_dir(&path),
        },
    }
}

fn refresh(service: &RsFontService, query: &FontQuery) -> Result<Snapshot, AppError> {
    Ok(Snapshot {
        faces: service.list_faces(query)?,
        installs: service.list_installs()?,
        stats: service.stats()?,
        scan_dirs: service.configured_dirs()?,
    })
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}
