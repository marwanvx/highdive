//! Pictures of the screen: Windows Graphics Capture, and GDI where that cannot be used or is faster. A model only
//! gets the focused window of them, through the filter every system shares.
mod graphics;

use super::{Monitor, Top, Win32, hwnd};
use crate::{
    capture::{
        Frame,
        filter::{ModelFrame, Rect, Scene},
        stack::{self, Layer, Opacity, Reach, Traits, Unseen},
    },
    coords::Layout,
};
use ::windows::Win32::{
    Devices::Display::*,
    Foundation::{COLORREF, ERROR_SUCCESS, HWND, POINT, RECT},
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
        let pixels = bitmap(width, height, |memory, screen| {
            // CAPTUREBLT: layered windows too, so the picture is what the user sees.
            // SAFETY: both are live device contexts.
            unsafe {
                BitBlt(
                    memory,
                    0,
                    0,
                    width,
                    height,
                    Some(screen),
                    x,
                    y,
                    SRCCOPY | CAPTUREBLT,
                )
            }
        })
        .map_err(|error| {
            io::Error::other(format!(
                "Windows did not let Highdive take a picture of the screen: {error}"
            ))
        })?;
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            pixels: pixels.into(),
            timestamp: now(),
        })
    }
}

/// The pixels of a new bitmap, packed BGRA with the top row first, after `draw` has drawn on it. It starts all zero.
fn bitmap(
    width: i32,
    height: i32,
    draw: impl FnOnce(HDC, HDC) -> ::windows::core::Result<()>,
) -> io::Result<Vec<u8>> {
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
    // SAFETY: every object made here is released once; the bits belong to the bitmap and are copied out while it
    // lives, after GdiFlush has finished the drawing.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let copied = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .and_then(|bitmap| {
                let before = SelectObject(memory, bitmap.into());
                let drawn = draw(memory, screen);
                let _ = GdiFlush();
                let copied =
                    drawn.map(|()| std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec());
                SelectObject(memory, before);
                let _ = DeleteObject(bitmap.into());
                copied
            });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        copied.map_err(|error| io::Error::other(error.message()))
    }
}

/// What counts as white, in scRGB units, on a monitor in HDR or advanced colour; `None` on an ordinary one, and where
/// Windows does not tell.
fn hdr_white(monitor: &Monitor) -> Option<f32> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: every structure says its own size, and the arrays are as long as the counts given with them.
    unsafe {
        let monitor = HMONITOR(monitor.handle as *mut _);
        if !GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
            return None;
        }
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes)
            != ERROR_SUCCESS
        {
            return None;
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
            return None;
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
            let mut colour = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                    size: size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            // The second bit says it is switched on.
            let advanced = DisplayConfigGetDeviceInfo(&mut colour.header) == 0
                && colour.Anonymous.value & 2 != 0;
            let mut level = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            // 1000 is 80 nits, scRGB's 1.0.
            let white = if DisplayConfigGetDeviceInfo(&mut level.header) == 0 {
                (level.SDRWhiteLevel as f32 / 1000.0).max(1.0)
            } else {
                1.0
            };
            return (advanced || white > 1.0).then_some(white);
        }
    }
    None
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
        // Drawn with its own transparency per pixel, which only its own drawing tells.
        Opacity::PerPixel
    } else if how.contains(LWA_ALPHA) && alpha == 0 {
        Opacity::Invisible
    } else if how.contains(LWA_COLORKEY) || (how.contains(LWA_ALPHA) && alpha < 255) {
        Opacity::Translucent
    } else {
        Opacity::Solid
    };
    // What the system itself passes clicks through: both styles together, not either alone.
    let click_through = style.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED);
    let reach = stack::reach(Traits {
        click_through,
        opacity,
        layered,
        shaped: region,
        disabled: !enabled,
        topmost: style.contains(WS_EX_TOPMOST),
    });
    (click_through, opacity, reach)
}

/// The part of one of our windows that is drawn: the bar is cut to it (`SetWindowRgn`), and the rest of its
/// rectangle shows what is behind. None without such a cut, or when Windows does not tell: the whole window then.
fn used(window: HWND) -> Option<Rect> {
    let (mut at, mut part) = (RECT::default(), RECT::default());
    // SAFETY: the pointers are to locals; a closed window only makes the calls fail.
    let kind = unsafe {
        GetWindowRect(window, &mut at).ok()?;
        GetWindowRgnBox(window, &mut part)
    };
    (kind != RGN_ERROR).then(|| Rect {
        x: at.left + part.left,
        y: at.top + part.top,
        width: part.right - part.left,
        height: part.bottom - part.top,
    })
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
    let ours = ours(top.pid);
    Layer {
        id: top.id,
        rect: ours.then(|| used(window)).flatten().unwrap_or(top.rect),
        pid: top.pid,
        ours,
        owned,
        switchable: crate::open_windows::switchable(top.surface),
        hidden: affinity != WDA_NONE.0,
        shell: shell(&top.class),
        click_through,
        opacity,
        reach,
    }
}

/// The window classes of the desktop and of the taskbars.
fn shell(class: &str) -> bool {
    matches!(
        class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

impl Win32 {
    /// Whether this is the desktop or a taskbar, from which the whole screen is seen and aimed at.
    pub(super) fn is_shell(&self, window: u64) -> bool {
        super::list::describe(hwnd(window)).is_some_and(|top| shell(&top.class))
    }

    /// The front window that is in the way at a point, by the rule of [`over`](Self::over).
    pub fn window_at(&self, x: i32, y: i32) -> Option<u64> {
        immersive()
            .into_iter()
            .chain(self.tops().ok()?)
            .find(|top| self.over(top.id, x, y))
            .map(|top| top.id)
    }

    /// Whether this window is in the way at a point of the screen, as pictures judge it: a window that lets the
    /// pointer through, or a hole of an overlay, is not there.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Graphics,
    Gdi,
}

/// Takes the pictures. Keep one for a task: a graphics device, where needed, is made once. Every call blocks while
/// the picture is taken (milliseconds), so keep it off a thread that has to stay responsive.
pub struct Screen {
    desktop: Win32,
    /// Made when first needed.
    graphics: Option<graphics::Graphics>,
    layout: Layout,
}

impl Screen {
    pub fn new(desktop: Win32) -> Self {
        Self {
            desktop,
            graphics: None,
            layout: Layout::default(),
        }
    }

    /// One monitor as it is shown now, without the pointer: everything drawn before the call is in it. BitBlt takes
    /// it, and Windows Graphics Capture on a monitor in HDR or advanced colour; each stands in where the other fails.
    pub fn grab(&mut self, monitor: &Monitor) -> io::Result<Frame> {
        let (first, then) = match hdr_white(monitor) {
            Some(_) => (Method::Graphics, Method::Gdi),
            None => (Method::Gdi, Method::Graphics),
        };
        self.grab_unmarked(first, monitor)
            .or_else(|error| self.grab_unmarked(then, monitor).map_err(|_| error))
    }

    /// Windows Graphics Capture only where it draws no border.
    fn grab_unmarked(&mut self, method: Method, monitor: &Monitor) -> io::Result<Frame> {
        if method == Method::Graphics {
            graphics::borderless()?;
        }
        self.grab_with(method, monitor)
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
                let white = hdr_white(monitor);
                self.graphics(|graphics| graphics.grab(monitor, white))
            }
        }
    }

    /// Windows Graphics Capture through linear half floats, as on an HDR screen, with `white` in scRGB units
    /// shown as white. An ordinary screen's white is 1.
    pub fn grab_hdr(&mut self, monitor: &Monitor, white: f32) -> io::Result<Frame> {
        self.graphics(|graphics| graphics.grab(monitor, Some(white)))
    }

    fn graphics(
        &mut self,
        take: impl FnOnce(&graphics::Graphics) -> io::Result<Frame>,
    ) -> io::Result<Frame> {
        let graphics = match self.graphics.take() {
            Some(graphics) => graphics,
            None => graphics::Graphics::new()?,
        };
        let frame = take(&graphics)?;
        // Dropped on failure: a lost device (driver update, remote session) is made anew next time.
        self.graphics = Some(graphics);
        Ok(frame)
    }

    /// Takes out of `frame`, a picture of `monitor`, whatever shows through a window that draws its own transparency:
    /// Windows Graphics Capture gives its drawing without anything behind it, and asks nothing of its program.
    /// (`PrintWindow` does ask: it waits for a hung one and can leave such a window blank.) `popups` are on the
    /// virtual screen.
    fn unveil(
        &mut self,
        frame: &mut Frame,
        monitor: &Monitor,
        window: u64,
        popups: &[Rect],
    ) -> io::Result<()> {
        let mut at = RECT::default();
        // SAFETY: the pointer is to a local.
        unsafe { GetWindowRect(hwnd(window), &mut at) }.map_err(|_| Unseen::NoWindow)?;
        // Where Windows cannot do this without its border, the window stays unseen.
        graphics::borderless().map_err(|_| Unseen::SeeThrough)?;
        let drawing =
            self.graphics(|graphics| graphics.window(hwnd(window), hdr_white(monitor)))?;
        let monitor = monitor.rect;
        let own = Rect {
            x: at.left - monitor.x,
            y: at.top - monitor.y,
            width: at.right - at.left,
            height: at.bottom - at.top,
        };
        if (drawing.width as i32, drawing.height as i32) != (own.width, own.height) {
            return Err(Unseen::SeeThrough.into());
        }
        let popups: Vec<Rect> = popups
            .iter()
            .map(|p| Rect {
                x: p.x - monitor.x,
                y: p.y - monitor.y,
                ..*p
            })
            .collect();
        let mut pixels = frame.pixels.to_vec();
        let (width, height) = (frame.width as i32, frame.height as i32);
        stack::unveil(&mut pixels, width, height, &drawing.pixels, own, &popups);
        frame.pixels = pixels.into();
        Ok(())
    }

    /// The focused window and what of it may be shown, and the monitor to take. `ours` says which processes are
    /// Highdive's. Password fields and marks are for the caller to add.
    pub fn scene(&mut self, ours: impl Fn(u32) -> bool) -> io::Result<(Scene, Monitor)> {
        self.stacked(ours)
            .map(|(scene, monitor, _)| (scene, monitor))
    }

    /// [`scene`](Self::scene), and where the window's pop-ups are.
    fn stacked(&mut self, ours: impl Fn(u32) -> bool) -> io::Result<(Scene, Monitor, Vec<Rect>)> {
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
        // The whole screen is shown from the shell, so ours are masked wherever they are stacked.
        let whole = shell(&top.class);
        let in_front = if whole {
            tops.len()
        } else {
            listed.unwrap_or(0)
        };
        let above: Vec<Layer> =
            tops[..in_front]
                .iter()
                .chain(higher.iter().filter(|w| {
                    (whole || listed.is_some()) && tops.iter().all(|top| top.id != w.id)
                }))
                .filter(|w| w.id != id && !w.minimized)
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
        let popups = above
            .iter()
            .filter(|_| !whole)
            .filter(|layer| !layer.ours && !layer.hidden && layer.reach != Reach::Nowhere)
            .filter(|layer| stack::popup(layer, &apps))
            .map(|layer| layer.rect)
            .collect();
        Ok((scene, monitor, popups))
    }

    /// A picture of the focused window for a model, with what may not be shown blacked out, and the scene it was
    /// cut by. `add` completes each of the two scenes taken around the picture (false before, true after). They
    /// must agree, except that what covered the window in either, ours included, is blacked out: an overlay that
    /// animates would otherwise never let a picture through.
    pub fn capture_for_model(
        &mut self,
        ours: impl Fn(u32) -> bool,
        mut add: impl FnMut(&mut Scene, bool) -> io::Result<()>,
    ) -> io::Result<(ModelFrame, Scene)> {
        for attempt in 1.. {
            let (mut before, monitor, popups) = self.stacked(&ours)?;
            add(&mut before, false)?;
            let mut frame = self.grab(&monitor)?;
            // The shell's own drawing is not the whole screen: only a window's picture is unveiled.
            if !self.desktop.is_shell(before.window) && nature(before.window).1 == Opacity::PerPixel
            {
                self.unveil(&mut frame, &monitor, before.window, &popups)?;
            }
            let (mut after, _) = self.scene(&ours)?;
            add(&mut after, true)?;
            // The bar changes size while a task runs, so ours are joined the same way.
            for (masks, late) in [
                (&mut before.overlays, &mut after.overlays),
                (&mut before.occluders, &mut after.occluders),
            ] {
                for mask in late.iter() {
                    if !masks.contains(mask) {
                        masks.push(*mask);
                    }
                }
                late.clone_from(masks);
            }
            // Password fields may be found while the picture is taken: those of either look are masked.
            for field in &after.passwords {
                if !before.passwords.contains(field) {
                    before.passwords.push(*field);
                }
            }
            after.passwords.clone_from(&before.passwords);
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
