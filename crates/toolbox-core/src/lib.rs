//! Pure-Rust logic for Toolbox.
//!
//! Nothing in this crate depends on Tauri, a windowing toolkit or the network
//! UI. Every tool lives in its own module and is covered by unit tests, so the
//! logic can also be reused from a CLI or another frontend.

pub mod archive;
pub mod audioclean;
pub mod bgremove;
pub mod config;
pub mod convert;
pub mod crypto;
pub mod effects;
pub mod ffmpeg;
pub mod gifmaker;
pub mod palette;
pub mod passwords;
pub mod pdf;
pub mod qr;
pub mod random;
pub mod rename;
pub mod screencap;
pub mod speedtest;
pub mod stream;
pub mod texttools;
pub mod units;
pub mod voice;
pub mod youtube;

/// Crate-wide result type. Errors are boxed so modules can return their own
/// error types (`String`, `io::Error`, …) with `?`.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Progress callback passed to long-running operations.
///
/// `fraction` is in `0.0..=1.0` (`0.0` when unknown) and `message` is a short
/// human-readable status line. Callers that do not need progress pass `None`.
pub type Progress<'a> = &'a mut dyn FnMut(f64, &str);
