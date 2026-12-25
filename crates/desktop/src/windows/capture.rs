//! Pictures of the screen: Windows Graphics Capture, and GDI where that cannot be used or is faster. A model only
//! gets the focused window of them, through the filter every system shares.
mod graphics;

use super::{Monitor, Top, Win32, hwnd};
use crate::{
    capture::{
        Frame,
        filter::{ModelFrame, Rect, Scene},
        stack::{self, Layer, Opacity, Reach, Unseen},
    },
    coords::Layout,
};
use ::windows::Win32::{
    Devices::Display::*,
    Foundation::{COLORREF, ERROR_SUCCESS, POINT, RECT},
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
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

/// What white is on this monitor, in scRGB units: above 1 on an HDR screen whose brightness for ordinary programs
/// is raised. 1 when Windows does not tell, which is every ordinary screen.
fn sdr_white(monitor: &Monitor) -> f32 {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: every structure says its own size, and the arrays are as long as the counts given with them.
    unsafe {
        let monitor = HMONITOR(monitor.handle as *mut _);
        if !GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
            return 1.0;
        }
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes)
            != ERROR_SUCCESS
        {
            return 1.0;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return 1.0;
        }
        for path in &path[..paths as usize] {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                || name.viewGdiDeviceName != info.szDevice
            {
                continue;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut white.header) == 0 {
                // 1000 is 80 nits, scRGB's 1.0.
                return (white.SDRWhiteLevel as f32 / 1000.0).max(1.0);
            }
        }
    }
    1.0
}

/// The windows above the desktop's ordinary bands (notifications, the Start menu), which the list of windows
/// leaves out. All of them are of this one system class.
fn immersive() -> Vec<Top> {
    let mut found = Vec::new();
    let mut after = None;
    // Bounded, in case the windows are restacked under the walk.
    for _ in 0..64 {
        // SAFETY: a class name that lives for the program; a closed window only ends the walk.
        let next = unsafe {
            FindWindowExW(
                None,
                after,
                ::windows::core::w!("Windows.UI.Core.CoreWindow"),
                None,
            )
        };
        let Ok(window) = next else { break };
        after = Some(window);
        found.extend(super::list::describe(window));
    }
    found
}

/// Whether the system would hand the pointer at this point to the window or to something inside it.
fn takes(window: u64, x: i32, y: i32) -> bool {
    // SAFETY: a point and handles, which may be of closed windows.
    let hit = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    hit == hwnd(window)
}

/// What a window's own settings say of how it is drawn and hit: whether the pointer goes through it, how much
/// shows through it, and where it is in the way.
fn nature(window: u64) -> (bool, Opacity, Reach) {
    let window = hwnd(window);
    let mut alpha = 255u8;
    let (mut key, mut how) = (COLORREF::default(), LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    // SAFETY: the pointers are to locals; a closed window only makes the calls fail. None waits for the app.
    let (style, read, region, enabled) = unsafe {
        (
            WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32),
            GetLayeredWindowAttributes(window, Some(&mut key), Some(&mut alpha), Some(&mut how))
                .is_ok(),
            GetWindowRgnBox(window, &mut RECT::default()) != RGN_ERROR,
            IsWindowEnabled(window).as_bool(),
        )
    };
    let layered = style.contains(WS_EX_LAYERED);
    let opacity = if !layered {
        Opacity::Solid
    } else if !read {
        // Drawn with its own transparency per pixel, which nothing tells.
        Opacity::Translucent
    } else if how.contains(LWA_ALPHA) && alpha == 0 {
        Opacity::Invisible
    } else if how.contains(LWA_COLORKEY) || (how.contains(LWA_ALPHA) && alpha < 255) {
        Opacity::Translucent
    } else {
        Opacity::Solid
    };
    // What the system itself passes clicks through: both styles together, not either alone.
    let click_through = style.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED);
    let reach = stack::reach(click_through, opacity, layered || region, !enabled);
    (click_through, opacity, reach)
}

fn layer(top: &Top, ours: &impl Fn(u32) -> bool, focused: u64) -> Layer {
    let window = hwnd(top.id);
    let mut affinity = 0u32;
    // SAFETY: the pointer is to a local; a closed window only makes the calls fail.
    let owned = unsafe {
        let _ = GetWindowDisplayAffinity(window, &mut affinity);
        let mut owner = window;
        std::iter::from_fn(|| {
            owner = GetWindow(owner, GW_OWNER).ok()?;
            Some(owner)
        })
        .take(16)
        .any(|owner| owner == hwnd(focused))
    };
    let (click_through, opacity, reach) = nature(top.id);
    Layer {
        id: top.id,
        rect: top.rect,
        pid: top.pid,
        ours: ours(top.pid),
        owned,
        switchable: crate::open_windows::switchable(top.surface),
        hidden: affinity != WDA_NONE.0,
        click_through,
        opacity,
        reach,
    }
}

impl Win32 {
    /// Whether this window is in the way at a point of the screen, the one rule for pictures and input: a window
    /// that lets the pointer through, or a hole of an overlay, is not there.
    pub fn over(&self, window: u64, x: i32, y: i32) -> bool {
        let Some(top) = super::list::describe(hwnd(window)) else {
            return false;
        };
        let point = Rect {
            x,
            y,
            width: 1,
            height: 1,
        };
        stack::shared(top.rect, point).is_some()
            && match nature(window).2 {
                Reach::Nowhere => false,
                Reach::Whole => true,
                Reach::Parts => takes(window, x, y),
            }
    }
}

/// How pictures are taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Graphics,
    Gdi,
}

/// Takes the pictures. Keep one for a task: the graphics device is made once. Every call blocks for as long as the
/// picture takes (milliseconds), so keep it off a thread that has to stay responsive.
pub struct Screen {
    desktop: Win32,
    graphics: Option<graphics::Graphics>,
    /// Why Windows Graphics Capture is not in use, and how often it has failed in a row.
    trouble: Option<String>,
    failures: u8,
    layout: Layout,
}

/// Failures in a row after which Windows Graphics Capture is not tried again.
const GIVE_UP: u8 = 3;

impl Screen {
    pub fn new(desktop: Win32) -> Self {
        let mut screen = Self {
            desktop,
            graphics: None,
            trouble: None,
            failures: 0,
            layout: Layout::default(),
        };
        screen.connect();
        screen
    }

    fn connect(&mut self) {
        let chosen = graphics::Graphics::new().and_then(|graphics| {
            let software = graphics.software;
            self.graphics = Some(graphics);
            // Asked even where GDI is chosen: without it, a picture taken to compare the two draws the border.
            let borderless = graphics::borderless();
            if software {
                // Measured: there GDI takes a third of the time and shows the same pixels.
                return Err(io::Error::other(
                    "there is no graphics card, and Windows' older way is faster without one",
                ));
            }
            borderless
        });
        if let Err(error) = chosen {
            self.trouble = Some(error.to_string());
            self.failures = GIVE_UP;
        }
    }

    /// How the next picture will be taken, and why not through Windows Graphics Capture.
    pub fn method(&self) -> (Method, Option<&str>) {
        let method = if self.failures < GIVE_UP {
            Method::Graphics
        } else {
            Method::Gdi
        };
        (method, self.trouble.as_deref())
    }

    /// One monitor as it is shown now, without the pointer: everything drawn before the call is in it.
    pub fn grab(&mut self, monitor: &Monitor) -> io::Result<Frame> {
        // Said here too, or a locked screen would count against Windows Graphics Capture.
        if let Some(block) = self.desktop.blocked(None) {
            return Err(block.into());
        }
        if self.failures < GIVE_UP {
            match self.grab_with(Method::Graphics, monitor) {
                Ok(frame) => {
                    self.failures = 0;
                    self.trouble = None;
                    return Ok(frame);
                }
                Err(error) => {
                    // A lost device (driver update, remote session) is made anew next time.
                    self.graphics = None;
                    self.trouble = Some(error.to_string());
                    self.failures += 1;
                }
            }
        }
        self.grab_with(Method::Gdi, monitor)
    }

    /// As [`grab`](Self::grab), one way only; [`Method::Graphics`] even where it draws its border, to measure it.
    pub fn grab_with(&mut self, method: Method, monitor: &Monitor) -> io::Result<Frame> {
        if let Some(block) = self.desktop.blocked(None) {
            return Err(block.into());
        }
        // What was drawn just before is on screen once the compositor has had its turn.
        // SAFETY: takes no pointer. It only fails without composition, where there is nothing to wait for.
        let _ = unsafe { DwmFlush() };
        match method {
            Method::Gdi => self.desktop.bitblt(monitor.rect),
            Method::Graphics => {
                let white = sdr_white(monitor);
                self.graphics(monitor, (white > 1.0).then_some(white))
            }
        }
    }

    /// Windows Graphics Capture through linear half floats, as on an HDR screen, with `white` in scRGB units
    /// shown as white. An ordinary screen's white is 1.
    pub fn grab_hdr(&mut self, monitor: &Monitor, white: f32) -> io::Result<Frame> {
        self.graphics(monitor, Some(white))
    }

    fn graphics(&mut self, monitor: &Monitor, white: Option<f32>) -> io::Result<Frame> {
        if self.graphics.is_none() {
            self.graphics = Some(graphics::Graphics::new()?);
        }
        self.graphics
            .as_ref()
            .expect("made above")
            .grab(monitor, white)
    }

    /// The focused window and what of it may be shown, and the monitor to take. `ours` says which processes are
    /// Highdive's. Password fields and marks are for the caller to add.
    pub fn scene(&mut self, ours: impl Fn(u32) -> bool) -> io::Result<(Scene, Monitor)> {
        if let Some(block) = self.desktop.blocked(None) {
            return Err(block.into());
        }
        let id = self.desktop.focused().ok_or(Unseen::NoWindow)?;
        let tops = self.desktop.tops()?;
        let listed = tops.iter().position(|top| top.id == id);
        // A window of the upper bands is in front of every listed one.
        let top = match listed {
            Some(at) => tops[at].clone(),
            None => super::list::describe(hwnd(id)).ok_or(Unseen::NoWindow)?,
        };
        if top.minimized {
            return Err(Unseen::Minimized.into());
        }
        let monitors = self.desktop.monitors()?;
        let streams = monitors.iter().map(Monitor::stream);
        self.layout.replace(streams.collect::<Result<_, _>>()?);
        let rects: Vec<Rect> = monitors.iter().map(|m| m.rect).collect();
        let monitor = monitors[stack::monitor(top.rect, &rects).ok_or(Unseen::OffScreen)?];
        let higher = immersive();
        let above: Vec<Layer> = tops[..listed.unwrap_or(0)]
            .iter()
            .chain(higher.iter().filter(|w| {
                w.id != id && listed.is_some() && tops.iter().all(|top| top.id != w.id)
            }))
            .filter(|w| !w.minimized)
            .map(|w| layer(w, &ours, id))
            .collect();
        // A packaged app is drawn by its own process inside the frame host's window: both make it up.
        let apps = [top.pid, super::list::app_pid(&top)];
        let scene = stack::scene(
            self.layout.generation(),
            monitor.rect,
            layer(&top, &ours, id),
            &apps,
            &above,
            takes,
            |pid| {
                let drawn = tops.iter().find(|top| top.pid == pid);
                super::list::program(drawn.map_or(pid, super::list::app_pid)).0
            },
        )?;
        Ok((scene, monitor))
    }

    /// A picture of the focused window for a model, with what may not be shown blacked out, and the scene it was
    /// cut by. `add` completes each of the two scenes taken around the picture (false before, true after). They
    /// must agree, except that what covered the window in either is blacked out: an overlay that animates would
    /// otherwise never let a picture through.
    pub fn capture_for_model(
        &mut self,
        ours: impl Fn(u32) -> bool,
        mut add: impl FnMut(&mut Scene, bool) -> io::Result<()>,
    ) -> io::Result<(ModelFrame, Scene)> {
        for attempt in 1.. {
            let (mut before, monitor) = self.scene(&ours)?;
            add(&mut before, false)?;
            let frame = self.grab(&monitor)?;
            let (mut after, _) = self.scene(&ours)?;
            add(&mut after, true)?;
            for mask in &after.occluders {
                if !before.occluders.contains(mask) {
                    before.occluders.push(*mask);
                }
            }
            after.occluders.clone_from(&before.occluders);
            if before.validate(&after).is_ok() {
                return Ok((before.filter_fitting(&frame)?, before));
            }
            if attempt == 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Err(Unseen::Restless.into())
    }
}
