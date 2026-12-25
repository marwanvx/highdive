//! Seeing and controlling the desktop. Each system has its own folder; its modules are used from the crate root, so
//! callers do not name the system. Only Linux exists so far.
#![cfg(target_os = "linux")]

pub mod adapters;
pub mod coords;
mod linux;
pub mod open_windows;

pub use linux::*;
