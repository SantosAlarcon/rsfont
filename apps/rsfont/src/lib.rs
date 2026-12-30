//! RsFont desktop application.
//!
//! The crate is split so the GUI can be tested without a windowing system:
//! - [`i18n`]: Fluent-based localization (English and Spanish).
//! - [`worker`]: background thread and message types for all I/O.
//! - [`app`]: egui application state and rendering.
//! - [`theme`]: system-adaptive visual identity and spacing tokens.

pub mod app;
pub mod i18n;
pub mod theme;
pub mod worker;

pub use app::RsFontApp;
