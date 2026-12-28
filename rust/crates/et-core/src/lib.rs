//! OS-agnostic domain core for Entity Tracker HUD v2 (Rust).
//!
//! Strictly free of OS windowing, `evdev`, `GTK`, and `Win32` bindings so every
//! state machine, layout builder, OCR matcher, and protocol helper runs identically
//! on Linux and Windows CI.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod bookmarks;
pub mod chase;
pub mod colors;
pub mod config;
pub mod demo;
pub mod history;
pub mod layout;
pub mod map_callout;
pub mod moonwalk;
pub mod obs_recorder;
pub mod position;
pub mod recorder;
pub mod state;
pub mod updater;
