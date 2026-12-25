//! The clipboard's text. Programs mark secrets with formats of their own, which Windows documents
//! for clipboard history and monitors: marked content is never read, and what Highdive copies is
//! marked to stay out of the history and off other devices.
use crate::clipboard::{MAX_READ, shown};
use ::windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
        },
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
    },
    core::{HSTRING, w},
};
use highdive_core::action::{Authorized, Effect};
use std::{io, time::Duration};

/// Present at all, these say a monitor must leave the content alone.
const MARKED: [&str; 2] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
];
/// Set to zero, these keep content out of the history and the cloud clipboard.
const ALLOWED: [&str; 2] = ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];

fn format(name: &str) -> u32 {
    // SAFETY: a name that ends in zero.
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

fn available(format: u32) -> bool {
    // SAFETY: only asks.
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// The clipboard held open, which keeps other programs from changing it, until dropped.
struct Clipboard(HWND);

impl Clipboard {
    fn open() -> io::Result<Self> {
        // Emptying a clipboard opened for no window leaves it with no owner, and then nothing can be
        // put on it. SAFETY: a message-only window of a system class, destroyed on this thread.
        let window = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .map_err(io::Error::other)?;
        // Another program holds it for a moment whenever it copies or pastes.
        for _ in 0..50 {
            // SAFETY: the window is ours.
            if unsafe { OpenClipboard(Some(window)) }.is_ok() {
                return Ok(Self(window));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: made above on this thread.
        let _ = unsafe { DestroyWindow(window) };
        Err(io::Error::other(
            "another program is holding the clipboard; try again",
        ))
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened and made by `open`, on this thread.
        unsafe {
            let _ = CloseClipboard();
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Up to `most` bytes of one format of the open clipboard.
fn get(format: u32, most: usize) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open, and the memory is read no further than its size while locked.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let data = GlobalLock(memory);
        if data.is_null() {
            return None;
        }
        let length = GlobalSize(memory).min(most);
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), length).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

fn set(format: u32, bytes: &[u8]) -> io::Result<()> {
    // SAFETY: the memory is as long as what is copied into it. The clipboard owns it once
    // `SetClipboardData` succeeds, and it is freed here when it does not.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(io::Error::other)?;
        let data = GlobalLock(memory);
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                return Ok(());
            }
        }
        let _ = GlobalFree(Some(memory));
    }
    Err(io::Error::other(
        "Windows could not put it on the clipboard",
    ))
}

fn read() -> io::Result<String> {
    let _open = Clipboard::open()?;
    let zero = |name: &str| {
        let format = format(name);
        available(format) && get(format, 4).is_none_or(|v| v.iter().all(|b| *b == 0))
    };
    if MARKED.iter().any(|name| available(format(name)))
        || !available(format(OURS)) && ALLOWED.iter().any(|name| zero(name))
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "sensitive clipboard",
        ));
    }
    let text = u32::from(CF_UNICODETEXT.0);
    if !available(text) {
        return Err(io::Error::other("clipboard has no plain text"));
    }
    // Two bytes a unit; a few more than shown, so that a cut is noticed.
    let bytes =
        get(text, 2 * (MAX_READ + 2)).ok_or_else(|| io::Error::other("clipboard unavailable"))?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|u| *u != 0)
        .collect();
    Ok(shown(String::from_utf16_lossy(&units).into_bytes()))
}

/// Says that the marks are ours: what Highdive copied, it may read back.
const OURS: &str = "Highdive";

/// Put text on the clipboard, kept out of the history.
fn write(text: &str) -> io::Result<()> {
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let _open = Clipboard::open()?;
    // SAFETY: the clipboard is open for our window.
    unsafe { EmptyClipboard() }.map_err(io::Error::other)?;
    set(format(OURS), &[1])?;
    for name in ALLOWED {
        set(format(name), &0u32.to_le_bytes())?;
    }
    set(u32::from(CF_UNICODETEXT.0), &bytes)
}

pub async fn access(auth: Authorized) -> io::Result<String> {
    let effect = auth.into_action().effect;
    // Waiting for another program must not stall the worker.
    tokio::task::spawn_blocking(move || match effect {
        Effect::ClipboardRead => read(),
        Effect::ClipboardWrite(text) if !text.sensitive => {
            write(&text.text).map(|()| "copied".into())
        }
        _ => Err(io::ErrorKind::PermissionDenied.into()),
    })
    .await?
}

#[cfg(test)]
mod tests;
