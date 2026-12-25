//! The open windows: which there are, what each one is, and bringing one to the front. Titles, classes and names
//! come from applications: untrusted data.
use super::{Win32, hwnd, id, input, monitors};
use crate::{
    capture::filter::Rect,
    open_windows::{self, Surface, Window},
};
use ::windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, RECT},
        Graphics::Dwm::{
            DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmFlush, DwmGetWindowAttribute,
        },
        Storage::Packaging::Appx::GetPackageFamilyName,
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
    },
    core::{BOOL, Owned, PWSTR},
};
use highdive_core::action;
use std::{
    io,
    time::{Duration, Instant},
};

/// One window on screen (or minimized). Menus, tooltips and bars are windows too.
#[derive(Clone, Debug)]
pub struct Top {
    pub id: u64,
    /// The process that owns the window; for a packaged app's frame that is Windows' frame host, not the app.
    pub pid: u32,
    pub class: String,
    pub title: String,
    /// What is drawn, without the invisible resize borders.
    pub rect: Rect,
    pub surface: Surface,
    /// Stays above ordinary windows whichever has the keyboard.
    pub topmost: bool,
    pub minimized: bool,
}

fn text(units: &[u16], len: i32) -> String {
    String::from_utf16_lossy(&units[..usize::try_from(len).unwrap_or(0).min(units.len())])
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 257];
    // SAFETY: writes at most the buffer's length.
    let len = unsafe { GetClassNameW(window, &mut name) };
    text(&name, len)
}

fn process(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: the pointer is to a local.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// None for what is not on screen: hidden, or kept hidden by the system (cloaked: another virtual desktop, a
/// suspended app).
pub(super) fn describe(window: HWND) -> Option<Top> {
    let mut cloaked = 0u32;
    let mut title = [0u16; 512];
    let mut bounds = RECT::default();
    // SAFETY: the pointers are to locals of the sizes given; a closed window only makes the calls fail. Reading
    // another process's title does not send it a message, so a frozen app cannot hold this up.
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return None;
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
        {
            GetWindowRect(window, &mut bounds).ok()?;
        }
        let len = GetWindowTextW(window, &mut title);
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        Some(Top {
            id: id(window),
            pid: process(window),
            class: class(window),
            title: text(&title, len),
            rect: monitors::rect(bounds),
            topmost: style.contains(WS_EX_TOPMOST),
            surface: Surface {
                titled: len > 0,
                tool: style.contains(WS_EX_TOOLWINDOW),
                listed: style.contains(WS_EX_APPWINDOW),
                desktop: window == GetShellWindow() || window == GetDesktopWindow(),
            },
            minimized: IsIconic(window).as_bool(),
        })
    }
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector the enumeration was given, which outlives it.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

/// The process of the app inside a packaged app's frame, which Windows' frame host draws for it.
fn hosted(frame: HWND) -> Option<u32> {
    if class(frame) != "ApplicationFrameWindow" {
        return None;
    }
    let mut children: Vec<HWND> = Vec::new();
    // SAFETY: the callback only uses the vector while this call runs.
    let _ = unsafe {
        EnumChildWindows(
            Some(frame),
            Some(collect),
            LPARAM(&raw mut children as isize),
        )
    };
    let host = process(frame);
    children
        .into_iter()
        .filter(|&child| class(child) == "Windows.UI.Core.CoreWindow")
        .map(process)
        .find(|&pid| pid != host)
}

/// The program's file name and, for a packaged app, its package family name; empty when Windows does not tell.
pub(super) fn program(pid: u32) -> (String, String) {
    // SAFETY: the handle is owned; each buffer is as long as the length passed with it.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return Default::default();
        };
        let process = Owned::new(process);
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let named = QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let path = match named {
            Ok(()) => String::from_utf16_lossy(&path[..len as usize]),
            Err(_) => String::new(),
        };
        let name = path.rsplit('\\').next().unwrap_or_default().to_owned();
        let mut family = [0u16; 256];
        let mut len = family.len() as u32;
        let package = if GetPackageFamilyName(*process, &mut len, Some(PWSTR(family.as_mut_ptr())))
            == ERROR_SUCCESS
        {
            // The length counts the closing zero.
            String::from_utf16_lossy(&family[..(len as usize).saturating_sub(1)])
        } else {
            String::new()
        };
        (name, package)
    }
}

pub(super) fn app_pid(top: &Top) -> u32 {
    hosted(hwnd(top.id)).unwrap_or(top.pid)
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

impl Win32 {
    /// Whether no other ordinary window still covers this one. Windows names a window as the foreground one before
    /// that window's own thread has raised it, and until then a click lands on what was in front.
    fn raised(&self, window: HWND) -> io::Result<bool> {
        let tops = self.tops()?;
        let Some(own) = tops.iter().position(|top| top.id == id(window)) else {
            return Ok(false);
        };
        Ok(tops[..own].iter().all(|top| {
            // SAFETY: a handle, which may be of a closed window. Its own dialogs belong above it.
            let owned = unsafe { GetAncestor(hwnd(top.id), GA_ROOTOWNER) } == window;
            owned || top.topmost || !overlap(top.rect, tops[own].rect)
        }))
    }

    /// Where a window on screen is drawn.
    pub(super) fn rect(&self, id: u64) -> Option<Rect> {
        describe(hwnd(id)).map(|top| top.rect)
    }

    /// Every window on screen, the front one first.
    pub fn tops(&self) -> io::Result<Vec<Top>> {
        let mut found: Vec<HWND> = Vec::new();
        // SAFETY: the callback only uses the vector while this call runs.
        unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) }?;
        Ok(found.into_iter().filter_map(describe).collect())
    }

    /// The windows a user can switch to, the front one first.
    pub fn windows(&self) -> io::Result<Vec<Window>> {
        Ok(self
            .tops()?
            .into_iter()
            .filter(|top| open_windows::switchable(top.surface))
            .map(|top| {
                let (app, package) = program(app_pid(&top));
                Window {
                    id: top.id,
                    app,
                    title: top.title,
                    package,
                }
            })
            .collect())
    }

    /// What the approval policy needs to know about a window. The dialog's message is for the accessibility part
    /// to add.
    pub fn identity(&self, id: u64) -> Option<action::Window> {
        let top = describe(hwnd(id))?;
        let (app, package) = program(app_pid(&top));
        Some(action::Window {
            id,
            app,
            package,
            class: top.class,
            title: top.title,
            run_keys: ['r', 'x']
                .into_iter()
                .filter_map(|c| self.key_code(c, id).ok())
                .collect(),
            ..Default::default()
        })
    }

    /// The process that owns a window on screen.
    pub fn owner(&self, id: u64) -> Option<u32> {
        describe(hwnd(id)).map(|top| top.pid)
    }

    /// Where the pointer is.
    pub fn cursor(&self) -> io::Result<(i32, i32)> {
        let mut at = Default::default();
        // SAFETY: the pointer is to a local.
        unsafe { GetCursorPos(&mut at) }?;
        Ok((at.x, at.y))
    }

    /// The window that has the keyboard.
    pub fn focused(&self) -> Option<u64> {
        // SAFETY: takes no pointer.
        let window = unsafe { GetForegroundWindow() };
        (!window.is_invalid()).then(|| id(window))
    }

    /// Brings a window to the front, restoring it if minimized, and waits until it is there: Windows may refuse.
    pub async fn focus(&self, id: u64) -> io::Result<()> {
        // A handle is a pointer, which may not be held across a wait: only numbers are.
        // SAFETY: plain calls on a handle, which fail harmlessly once the window is gone. None waits for the app.
        let target = unsafe {
            let window = hwnd(id);
            if !IsWindow(Some(window)).as_bool() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "that window is no longer open",
                ));
            }
            if IsHungAppWindow(window).as_bool() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "that app is not responding, so its window cannot be brought forward",
                ));
            }
            if IsIconic(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_RESTORE);
            }
            // A window behind its own modal dialog is disabled: the dialog is what takes the keyboard.
            if IsWindowEnabled(window).as_bool() {
                id
            } else {
                super::id(GetLastActivePopup(window))
            }
        };
        // SAFETY: as above.
        if !unsafe { SetForegroundWindow(hwnd(target)) }.as_bool() {
            // Windows lets the process that sent the last input take the foreground. A move by nothing is one.
            input::nudge()?;
            // SAFETY: as above.
            let _ = unsafe { SetForegroundWindow(hwnd(target)) };
        }
        let end = Instant::now() + Duration::from_secs(1);
        loop {
            // SAFETY: takes no pointer, and then a handle that may be null, which the call accepts.
            let ours = unsafe {
                let front = GetForegroundWindow();
                front == hwnd(target) || GetAncestor(front, GA_ROOTOWNER) == hwnd(id)
            };
            if ours && self.raised(hwnd(id))? {
                // The wheel is routed by what is composed on screen, which follows a frame later.
                // SAFETY: takes no pointer. It only fails without composition, where there is nothing to wait for.
                let _ = unsafe { DwmFlush() };
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(io::Error::other(
                    "Windows did not let Highdive bring that window to the front; close the Start menu or another open menu (Escape), or click the window",
                ));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}
