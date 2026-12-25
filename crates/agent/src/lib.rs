//! The agent: fixed tools for a model to call, and the engines that call them.
// The daemon runs this code, and must survive an error output that nothing reads any more.
#![cfg_attr(not(test), deny(clippy::print_stderr))]
pub mod agent;
mod clipboard;
pub mod control;
pub mod desktop;
pub mod engine;
#[cfg(test)]
mod fake;
pub mod host;
pub mod image;
pub mod live;
// Its readers are the desktop adapters; Windows has none yet.
#[cfg_attr(windows, allow(dead_code))]
pub mod ocr;
pub mod open;
pub mod run;
pub mod serve;
pub mod spend;
pub mod stream;
/// The app suite drives X11 applications and a window manager of its own.
#[cfg(target_os = "linux")]
pub mod suite;
pub mod supervisor;
pub mod tools;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux as system;
#[cfg(target_os = "linux")]
pub use linux::{portal, x11};

#[cfg(windows)]
mod windows;
/// How Windows reads a path, as plain logic so that Linux tests it too.
#[cfg(any(windows, test))]
mod winpath;
#[cfg(windows)]
pub(crate) use windows as system;
#[cfg(windows)]
pub use windows::doctor;
