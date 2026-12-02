//! NotAnAutoclicker — foreground-desktop automation for Windows.
//!
//! The crate is split into a library (this file) and a thin `main.rs` binary so the portable
//! modules can be exercised by integration tests in `tests/` without a Windows desktop. A
//! module is `#[cfg(windows)]`-gated only if it makes actual OS calls; everything else —
//! data types, the SPSC ring, timing math, the `InputBackend` trait, config parsing, the
//! macro format, the recorder model, the sliding-click path generator, target-spec parsing,
//! and the engine — is portable and testable anywhere.
//!
//! Core library crate exposing portable scheduling, persistence, and Win32 adapters.

#![deny(missing_docs, unsafe_op_in_unsafe_fn)]
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod backend;
pub mod config;
pub mod engine;
pub mod hotkey_capture;
pub mod hotkeys;
pub mod macro_engine;
pub mod recorder;
pub mod replay;
pub mod ring_buffer;
pub mod settings;
pub mod sliding;
pub mod synthetic_pointer;
pub mod target;
pub mod target_picker;
pub mod timing;
pub mod types;
pub mod ui_state;

#[cfg(windows)]
pub mod panic_thread;
#[cfg(windows)]
/// Native Win32 window lifecycle, controls, rendering, and user-action routing.
pub mod ui;
