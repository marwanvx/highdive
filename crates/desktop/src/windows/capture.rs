//! Pictures through GDI.
use super::Win32;
use crate::capture::{Frame, filter::Rect};
use ::windows::Win32::{
    Graphics::Gdi::*,
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
};
use std::{io, time::Duration};

/// The performance counter, the clock Windows stamps its own captured frames with.
fn now() -> Duration {
    let (mut ticks, mut per_second) = (0, 0);
    // SAFETY: the pointers are to locals. Neither call fails on a supported Windows.
    unsafe {
        let _ = QueryPerformanceCounter(&mut ticks);
        let _ = QueryPerformanceFrequency(&mut per_second);
    }
    Duration::from_secs_f64(ticks as f64 / per_second.max(1) as f64)
}

impl Win32 {
    /// An area of the virtual screen as it is shown, without the pointer. Windows that exclude themselves from
    /// capture are left out, so what is behind them shows.
    pub fn bitblt(&self, area: Rect) -> io::Result<Frame> {
        let Rect {
            x,
            y,
            width,
            height,
        } = area;
        if width <= 0 || height <= 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or(io::ErrorKind::InvalidInput)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let failed = |error: ::windows::core::Error| {
            io::Error::other(format!(
                "Windows did not let Highdive take a picture of the screen: {}",
                error.message()
            ))
        };
        // SAFETY: every object made here is released once; the bits belong to the bitmap and are copied out while it
        // lives, after GdiFlush has finished the drawing.
        let pixels = unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let copied = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .and_then(|bitmap| {
                    let before = SelectObject(memory, bitmap.into());
                    // CAPTUREBLT: layered windows too, so the picture is what the user sees.
                    let drawn = BitBlt(
                        memory,
                        0,
                        0,
                        width,
                        height,
                        Some(screen),
                        x,
                        y,
                        SRCCOPY | CAPTUREBLT,
                    );
                    let _ = GdiFlush();
                    let copied =
                        drawn.map(|()| std::slice::from_raw_parts(bits.cast::<u8>(), len).into());
                    SelectObject(memory, before);
                    let _ = DeleteObject(bitmap.into());
                    copied
                });
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            copied.map_err(failed)?
        };
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            pixels,
            timestamp: now(),
        })
    }
}
