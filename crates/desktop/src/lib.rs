//! Seeing and controlling the desktop. Each system has its own folder; its modules are used from the crate root, so
//! callers do not name the system. What is not in a system's folder builds and is tested on every system.

// The daemon runs this code, and must survive an error output that nothing reads any more.
#![cfg_attr(not(test), deny(clippy::print_stderr))]

pub mod adapters;
pub mod blocked;
pub mod capture;
pub mod control_types;
pub mod coords;
pub mod elements;
pub mod keys;
#[cfg(target_os = "linux")]
mod linux;
pub mod open_windows;
pub mod typing;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use self::windows::*;
#[cfg(target_os = "linux")]
pub use linux::*;
