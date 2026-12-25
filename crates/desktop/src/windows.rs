//! The Windows desktop: pictures through GDI, input through SendInput, and the open windows.
//! Windows drops input to a program with higher rights than Highdive without saying so.
use crate::{
    adapters::{Button, Capture, HeldButton, Input, InputEvent},
    open_windows::Window,
};
use ::windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::*,
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PWSTR},
};
use std::{
    io::{self, Error, ErrorKind},
    path::Path,
};

/// The whole desktop, all monitors.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Packed BGRx, top row first. Ignore the fourth byte.
    pub bgrx: Vec<u8>,
}

pub struct Win32(());

/// Left, top, width and height of the desktop; the left and top are negative with a monitor on that side.
fn desktop() -> [i32; 4] {
    [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    // SAFETY: takes no pointer.
    .map(|metric| unsafe { GetSystemMetrics(metric) })
}

impl Win32 {
    pub fn connect() -> io::Result<Self> {
        // Real pixels everywhere, or Windows scales the pictures and the points of an unaware process. It fails when
        // the program's manifest has already set it.
        // SAFETY: takes no pointer.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Ok(Self(()))
    }

    /// The windows a user can switch to, the front one first.
    pub fn windows(&self) -> io::Result<Vec<Window>> {
        unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the vector below, which outlives EnumWindows.
            unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
            true.into()
        }
        let mut found: Vec<HWND> = Vec::new();
        // SAFETY: the callback only uses the vector while this call runs.
        unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) }?;
        Ok(found.into_iter().filter_map(describe).collect())
    }
}

/// None for what is not a window to the user: hidden, untitled, or kept hidden by the system (cloaked).
fn describe(window: HWND) -> Option<Window> {
    let mut cloaked = 0u32;
    let mut title = [0u16; 512];
    // SAFETY: the pointers are to locals of the sizes given; a closed window only makes the calls fail.
    let (visible, len) = unsafe {
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        (
            IsWindowVisible(window).as_bool(),
            GetWindowTextW(window, &mut title),
        )
    };
    if !visible || cloaked != 0 || len <= 0 {
        return None;
    }
    Some(Window {
        id: window.0 as u64,
        app: program(window).unwrap_or_default(),
        title: String::from_utf16_lossy(&title[..len as usize]),
    })
}

/// The name of the program that owns the window, without folder and ".exe".
fn program(window: HWND) -> Option<String> {
    let (mut pid, mut path, mut len) = (0, [0u16; 1024], 1024);
    // SAFETY: the pointers are to locals of the sizes given, and the handle is closed once.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        named.ok()?;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Some(Path::new(&path).file_stem()?.to_str()?.to_owned())
}

impl Capture for Win32 {
    type Frame = Frame;
    async fn capture(&mut self) -> io::Result<Frame> {
        let [x, y, w, h] = desktop();
        let (width, height) = (w as u32, h as u32);
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative: the top row first.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: every object made here is released once; the bits belong to the bitmap and are copied out while it
        // lives, after GdiFlush has finished the drawing.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let copied = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .and_then(|bitmap| {
                    let before = SelectObject(memory, bitmap.into());
                    let drawn = BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
                    let _ = GdiFlush();
                    let copied = drawn.map(|()| {
                        let len = width as usize * height as usize * 4;
                        std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec()
                    });
                    SelectObject(memory, before);
                    let _ = DeleteObject(bitmap.into());
                    copied
                });
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            Ok(Frame {
                width,
                height,
                bgrx: copied?,
            })
        }
    }
}

/// All or nothing as far as Windows says: it reports how many events it took.
fn send(events: &[INPUT]) -> io::Result<()> {
    // SAFETY: a slice of initialized events and the size of one.
    let taken = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    if taken as usize == events.len() {
        Ok(())
    } else {
        Err(Error::other("Windows refused the input"))
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Where a pixel is on the 0 to 65535 scale of SendInput. Rounded up, so that Windows' own division gives it back.
fn absolute(value: f64, start: i32, size: i32) -> io::Result<i32> {
    let pixel = value.round() - f64::from(start);
    if !(pixel >= 0. && pixel < f64::from(size)) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let size = i64::from(size);
    Ok(((pixel as i64 * 65536 + size - 1) / size) as i32)
}

fn point(x: f64, y: f64) -> io::Result<(i32, i32)> {
    let [left, top, width, height] = desktop();
    Ok((absolute(x, left, width)?, absolute(y, top, height)?))
}

/// The press and the release of a button.
fn edges(button: Button) -> [INPUT; 2] {
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    };
    [mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]
}

/// The keys of [`InputEvent::Chord`] are evdev codes. Up to 88 they are the PC scan codes; the keys added to the
/// keyboard later have an extended one.
fn scan(code: u32) -> Option<(u16, KEYBD_EVENT_FLAGS)> {
    let extended = match code {
        1..=88 => return Some((code as u16, KEYEVENTF_SCANCODE)),
        96 => 0x1c,  // keypad Enter
        97 => 0x1d,  // right Ctrl
        98 => 0x35,  // keypad /
        99 => 0x37,  // Print Screen
        100 => 0x38, // right Alt
        102 => 0x47, // Home
        103 => 0x48, // Up
        104 => 0x49, // Page Up
        105 => 0x4b, // Left
        106 => 0x4d, // Right
        107 => 0x4f, // End
        108 => 0x50, // Down
        109 => 0x51, // Page Down
        110 => 0x52, // Insert
        111 => 0x53, // Delete
        125 => 0x5b, // left Windows key
        126 => 0x5c, // right Windows key
        127 => 0x5d, // Menu
        _ => return None,
    };
    Some((extended, KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY))
}

/// Presses in order and releases in reverse.
fn chord(keys: &[u32]) -> io::Result<(Vec<INPUT>, Vec<INPUT>)> {
    let mut down = Vec::new();
    let mut up = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let (scan, flags) = scan(*key)
            .filter(|_| !keys[..i].contains(key))
            .ok_or(ErrorKind::InvalidInput)?;
        down.push(keyboard(VIRTUAL_KEY(0), scan, flags));
        up.insert(0, keyboard(VIRTUAL_KEY(0), scan, flags | KEYEVENTF_KEYUP));
    }
    Ok((down, up))
}

/// Text goes in as characters, so the keyboard layout does not matter.
fn typed(text: &str) -> io::Result<Vec<INPUT>> {
    let mut events = Vec::new();
    let mut tap = |key, unit, flags| {
        events.push(keyboard(key, unit, flags));
        events.push(keyboard(key, unit, flags | KEYEVENTF_KEYUP));
    };
    for c in text.chars() {
        match c {
            '\n' => tap(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)),
            '\t' => tap(VK_TAB, 0, KEYBD_EVENT_FLAGS(0)),
            c if c.is_control() => return Err(ErrorKind::InvalidInput.into()),
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    tap(VIRTUAL_KEY(0), *unit, KEYEVENTF_UNICODE);
                }
            }
        }
    }
    Ok(events)
}

impl Input for Win32 {
    async fn dispatch(
        &mut self,
        authorized: highdive_core::action::Authorized,
    ) -> io::Result<Option<HeldButton>> {
        let highdive_core::action::Effect::Input(event) = authorized.into_action().effect else {
            return Err(ErrorKind::InvalidInput.into());
        };
        match event {
            InputEvent::Move { x, y } => {
                let (x, y) = point(x, y)?;
                let to = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
                send(&[mouse(to, x, y, 0)])?;
            }
            InputEvent::Click(button) => send(&edges(button))?,
            InputEvent::DoubleClick(button) => send(&[edges(button), edges(button)].concat())?,
            InputEvent::Drag { x, y, button } => {
                point(x, y)?;
                let [down, up] = edges(button);
                send(&[down])?;
                return Ok(Some(HeldButton::new(move || send(&[up]))));
            }
            InputEvent::Scroll { dx, dy } => {
                if dx.unsigned_abs().max(dy.unsigned_abs()) > 120 {
                    return Err(ErrorKind::InvalidInput.into());
                }
                // One notch is 120. Windows counts up as positive, Highdive down.
                for (notches, wheel) in [(-dy, MOUSEEVENTF_WHEEL), (dx, MOUSEEVENTF_HWHEEL)] {
                    for _ in 0..notches.unsigned_abs() {
                        send(&[mouse(wheel, 0, 0, 120 * notches.signum())])?;
                    }
                }
            }
            InputEvent::Text(text) => send(&typed(&text.text)?)?,
            // Accessibility's job, never injected input.
            InputEvent::Element(_) => return Err(ErrorKind::Unsupported.into()),
            InputEvent::Chord(keys) => {
                let (mut down, up) = chord(&keys)?;
                down.extend(up);
                send(&down)?;
            }
            InputEvent::Hold(keys) => {
                let (down, up) = chord(&keys)?;
                let held = HeldButton::new(move || send(&up));
                send(&down)?;
                return Ok(Some(held));
            }
        }
        Ok(None)
    }
}

#[test]
fn every_pixel_survives_the_scale_of_sendinput() {
    for size in [1, 768, 1024, 1366, 1920, 2560, 3840, 7680] {
        for pixel in 0..size {
            let sent = absolute(f64::from(pixel - 100), -100, size).unwrap();
            assert_eq!(i64::from(sent) * i64::from(size) / 65536, i64::from(pixel));
        }
    }
    for outside in [-101., 924., f64::NAN, f64::INFINITY] {
        assert!(absolute(outside, -100, 1024).is_err());
    }
}
