//! The Windows desktop. Everything here is in physical pixels of the virtual screen, which needs the process to be
//! per-monitor-v2 DPI aware; [`Win32::connect`] sees to that, so every call hangs off the value it returns.
mod capture;
pub(crate) mod elements;
mod guard;
mod injector;
mod input;
mod keywatch;
mod layout;
mod list;
mod monitors;
mod rights;

pub use capture::{Method, Screen};
pub use guard::release_guard;
pub use injector::{Injector, ReadBack};
pub use keywatch::{KeyWatch, Notice};
pub use list::Top;
pub use monitors::Monitor;

use ::windows::Win32::{
    Foundation::HWND,
    UI::HiDpi::{
        AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        GetThreadDpiAwarenessContext, SetProcessDpiAwarenessContext,
    },
};
use std::io;

#[derive(Clone, Copy, Debug)]
pub struct Win32(());

impl Win32 {
    /// Declares the awareness before anything is measured. A process that was already declared otherwise (by its
    /// manifest or an earlier call) is refused: Windows would scale its pictures and points without saying so.
    pub fn connect() -> io::Result<Self> {
        // SAFETY: takes no pointer.
        let aware = unsafe {
            // Fails when already declared, which the check below judges.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            AreDpiAwarenessContextsEqual(
                GetThreadDpiAwarenessContext(),
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            )
        };
        if !aware.as_bool() {
            return Err(io::Error::other(
                "Windows is scaling this program's view of the screen (it is not per-monitor DPI aware), \
                 so positions would be wrong",
            ));
        }
        Ok(Self(()))
    }
}

/// Window ids are the handles, which Windows keeps small enough to share between 32 and 64-bit programs.
fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut _)
}

fn id(window: HWND) -> u64 {
    window.0 as usize as u64
}
