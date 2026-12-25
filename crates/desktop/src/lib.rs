//! Seeing and controlling the desktop. Each system has its own folder; its modules are used from the crate root, so
//! callers do not name the system. Windows has only the first pieces: no task runs there yet.
#![cfg(any(target_os = "linux", windows))]

pub mod adapters;
pub mod coords;
#[cfg(target_os = "linux")]
mod linux;
pub mod open_windows;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use self::windows::*;
#[cfg(target_os = "linux")]
pub use linux::*;
