//! The Windows half of the services: files, apps, clipboard, volume and media, and the checks
//! `highdive doctor` adds.
pub(crate) mod clipboard;
pub(crate) mod control;
pub(crate) mod desktop;
mod doctor;
pub(crate) mod files;
pub(crate) mod open;
mod trash;

pub use doctor::doctor;

use ::windows::{
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        SystemInformation::OSVERSIONINFOW,
    },
};
use std::{io, thread};

/// Run `work` on a thread of the kind the shell's interfaces want, which ends with it.
fn on_sta<T: Send>(work: impl FnOnce() -> T + Send) -> io::Result<T> {
    thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: this thread is new, so nothing else has chosen its apartment.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                    .ok()
                    .map_err(io::Error::other)?;
                let done = work();
                // SAFETY: `work` has dropped what it made.
                unsafe { CoUninitialize() };
                Ok(done)
            })
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("a call into Windows failed")))
    })
}

/// The text before the first zero.
fn text(units: &[u16]) -> String {
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Major, minor and build, as they are: not what an old program would be told.
fn version() -> (u32, u32, u32) {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure says its size. The call cannot fail for this one.
    let _ = unsafe { RtlGetVersion(&mut info) };
    (info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
}
