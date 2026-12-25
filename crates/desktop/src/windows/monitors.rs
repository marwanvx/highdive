//! The monitors, each a stream of scale 1 at its signed origin.
use super::Win32;
use crate::{
    capture::filter::Rect,
    coords::{self, CoordError, Stream},
};
use ::windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::BOOL,
};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The `HMONITOR`, for calls that want one.
    pub handle: isize,
    pub rect: Rect,
    pub primary: bool,
}

impl Monitor {
    pub fn stream(&self) -> Result<Stream, CoordError> {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.rect;
        Stream::new(
            coords::Rect::new(x.into(), y.into(), width.into(), height.into()),
            (width.max(0) as u32, height.max(0) as u32),
        )
    }
}

pub(super) fn rect(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

impl Win32 {
    /// The primary monitor first, then left to right.
    pub fn monitors(&self) -> io::Result<Vec<Monitor>> {
        unsafe extern "system" fn collect(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            list: LPARAM,
        ) -> BOOL {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: `info` says its own size, and `list` is the vector below, which outlives the enumeration.
            unsafe {
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    (*(list.0 as *mut Vec<Monitor>)).push(Monitor {
                        handle: monitor.0 as isize,
                        rect: rect(info.rcMonitor),
                        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                    });
                }
            }
            true.into()
        }
        let mut found: Vec<Monitor> = Vec::new();
        // SAFETY: the callback only uses the vector while this call runs.
        let done = unsafe {
            EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut found as isize))
        };
        if !done.as_bool() || found.is_empty() {
            return Err(io::Error::other("Windows reports no monitor"));
        }
        found.sort_by_key(|m| (!m.primary, m.rect.x, m.rect.y));
        Ok(found)
    }
}
