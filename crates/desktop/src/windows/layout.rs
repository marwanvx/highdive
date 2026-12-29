//! Which key types a character in the keyboard layout of the window that receives it.
use super::{Win32, hwnd};
use crate::keys;
use ::windows::Win32::UI::{
    Input::KeyboardAndMouse::*, WindowsAndMessaging::GetWindowThreadProcessId,
};
use std::io;

/// The layout of the thread that owns the window. A console does not tell its own; ours is then the best
/// there is.
fn of(window: u64) -> HKL {
    // SAFETY: the calls accept a closed window and any thread number.
    unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(hwnd(window), None));
        if layout.0.is_null() {
            GetKeyboardLayout(0)
        } else {
            layout
        }
    }
}

/// The virtual key that a shortcut written with this character means: the key that types it unshifted, or for
/// a letter or digit the key named after it, as applications take them in layouts of other scripts. Not when
/// it is `alone`: without a modifier that key types another character.
fn virtual_key(c: char, layout: HKL, alone: bool) -> Option<u16> {
    let lower = c.to_lowercase().next().unwrap_or(c);
    if let Ok(unit) = u16::try_from(u32::from(lower)) {
        // SAFETY: takes no pointer.
        let found = unsafe { VkKeyScanExW(unit, layout) };
        // The high byte says which modifiers it needs.
        if found != -1 && found >> 8 == 0 {
            let key = (found & 0xff) as u16;
            // A dead key (top bit) types nothing by itself.
            // SAFETY: takes no pointer.
            let typed = unsafe { MapVirtualKeyExW(key.into(), MAPVK_VK_TO_CHAR, Some(layout)) };
            if typed & 0x8000_0000 == 0 {
                return Some(key);
            }
        }
    }
    (!alone && lower.is_ascii_alphanumeric()).then(|| u16::from(lower.to_ascii_uppercase() as u8))
}

/// The virtual key of a character in the layout in use here, for global shortcuts.
pub(super) fn own_virtual_key(c: char) -> Option<u16> {
    // SAFETY: takes no pointer.
    virtual_key(c, unsafe { GetKeyboardLayout(0) }, false)
}

impl Win32 {
    /// The evdev code of the key that types `c` in the layout of `window`. An error for a character that
    /// needs Shift, AltGr or a dead key there: it is typed as text instead.
    pub fn key_code(&self, c: char, window: u64, alone: bool) -> io::Result<u32> {
        let layout = of(window);
        virtual_key(c, layout, alone)
            .and_then(|key| {
                // SAFETY: takes no pointer.
                let scan =
                    unsafe { MapVirtualKeyExW(key.into(), MAPVK_VK_TO_VSC_EX, Some(layout)) };
                keys::evdev((scan & 0xff) as u16, scan >> 8 == 0xe0)
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "no key types that character by itself in this window's keyboard layout",
                )
            })
    }
}
