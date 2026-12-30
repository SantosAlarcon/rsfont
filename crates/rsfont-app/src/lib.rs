//! Application use cases for RsFont.
//!
//! Depends only on the ports declared by `rsfont-core`; concrete adapters are
//! injected by the binary (or by tests).

pub mod error;
pub mod service;

pub use error::{AppError, ScanDirError};
pub use service::{RsFontService, ScanSummary};
