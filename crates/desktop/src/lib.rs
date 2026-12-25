//! Seeing and controlling the desktop. Each system has its own folder; its modules are used from the crate root, so
//! callers do not name the system. Only Linux exists so far; what is not in a system's folder builds anywhere.

pub mod adapters;
pub mod capture;
pub mod coords;
pub mod elements;
pub mod keys;
#[cfg(target_os = "linux")]
mod linux;
pub mod open_windows;

#[cfg(target_os = "linux")]
pub use linux::*;
