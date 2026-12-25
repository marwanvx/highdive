//! What the bar needs from Windows beyond Qt: windows that stay out of the way and out of screen captures,
//! the keyboard going to the text box and back, the work area, the accessibility settings, and somewhere
//! for errors to go in a program without a console.
use ::windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1},
            Gdi::{
                CreateRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST,
                MONITORINFO, MonitorFromPoint, SetWindowRgn,
            },
        },
        Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType},
        System::{
            Console::{GetStdHandle, STD_ERROR_HANDLE, SetStdHandle},
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW, HWINEVENTHOOK, SetWinEventHook},
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR, w},
};
use highdive_core::appearance::Appearance;
use std::{
    fs,
    os::windows::io::IntoRawHandle,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
};

/// The window of another program that had the keyboard last.
static LAST: AtomicIsize = AtomicIsize::new(0);
static LOGGING: AtomicBool = AtomicBool::new(false);
type Changed = Box<dyn Fn() + Send>;
static CHANGED: OnceLock<Mutex<Changed>> = OnceLock::new();

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn ours(window: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: any value is a valid argument; a window that is gone gives 0.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

/// Sets an environment variable where Qt looks: `qEnvironmentVariableIntValue` reads the C runtime's
/// copy, which `std::env::set_var` leaves as it was.
pub fn set_env(name: &str, value: &str) {
    unsafe extern "C" {
        fn _wputenv_s(name: *const u16, value: *const u16) -> i32;
    }
    let (name, value) = (wide(name), wide(value));
    // SAFETY: both end in NUL. Called before Qt starts its threads.
    unsafe { _wputenv_s(name.as_ptr(), value.as_ptr()) };
}

/// The log, when standard error leads nowhere: this program has no console.
pub fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    Some(PathBuf::from(base).join("highdive").join("highdive-ui.log"))
}

/// True when errors go to the log file, so helpers must not inherit it.
pub fn logging_to_file() -> bool {
    LOGGING.load(Ordering::Relaxed)
}

/// Started from Explorer or the Start menu there is no standard error: send ours and Qt's to the log.
/// A pipe or file the starter gave is kept. Call before anything is written.
pub fn keep_errors() {
    unsafe extern "C" {
        fn __acrt_iob_func(index: u32) -> *mut core::ffi::c_void;
        fn _wfreopen(
            path: *const u16,
            mode: *const u16,
            stream: *mut core::ffi::c_void,
        ) -> *mut core::ffi::c_void;
        fn setvbuf(stream: *mut core::ffi::c_void, buffer: *mut u8, mode: i32, size: usize) -> i32;
    }
    // SAFETY: the handle is only asked for its kind.
    let kept = unsafe { GetStdHandle(STD_ERROR_HANDLE) }
        .is_ok_and(|h| matches!(unsafe { GetFileType(h) }, FILE_TYPE_DISK | FILE_TYPE_PIPE));
    let Some(path) = log_path().filter(|_| !kept) else {
        return;
    };
    let _ = path.parent().map(fs::create_dir_all);
    if fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = fs::remove_file(&path);
    }
    let Ok(file) = fs::File::options().create(true).append(true).open(&path) else {
        return;
    };
    let name = wide(&path.to_string_lossy());
    // SAFETY: both strings end in NUL and stream 2 is the C runtime's standard error, which Qt writes to.
    unsafe {
        let stream = __acrt_iob_func(2);
        _wfreopen(name.as_ptr(), w!("a").as_ptr(), stream);
        // _IONBF: a buffer would be lost when the process exits early.
        setvbuf(stream, core::ptr::null_mut(), 4, 0);
        // Rust's eprintln asks Windows for the handle each time.
        let _ = SetStdHandle(STD_ERROR_HANDLE, HANDLE(file.into_raw_handle()));
    }
    LOGGING.store(true, Ordering::Relaxed);
}

/// A message the user sees even though there is no console.
pub fn alert(text: &str) {
    let text = wide(text);
    // SAFETY: both strings end in NUL and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("Highdive"),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

/// Whether a real graphics card is there. Without one Direct3D runs on the processor.
pub fn has_gpu() -> bool {
    // SAFETY: plain COM calls; every failure means "no".
    let factory: Result<IDXGIFactory1, _> = unsafe { CreateDXGIFactory1() };
    let Ok(factory) = factory else {
        return false;
    };
    (0..)
        .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok())
        .filter_map(|adapter| unsafe { adapter.GetDesc1() }.ok())
        // 0x1414 is Microsoft's own basic display driver.
        .any(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 && d.VendorId != 0x1414)
}

/// Every window of ours, as it appears, stays out of screen captures; and Windows' dark title bar follows
/// the user's choice. Also remembers which other window had the keyboard. Call on the GUI thread, whose
/// message loop delivers these.
pub fn watch_windows() {
    // SAFETY: the callbacks live as long as the program; the hooks end with it.
    unsafe {
        SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(shown),
            GetCurrentProcessId(),
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(focused),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let now = GetForegroundWindow();
        if !ours(now) {
            LAST.store(now.0 as isize, Ordering::Relaxed);
        }
    }
}

unsafe extern "system" fn shown(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: the window is one the event named; a stale one makes the calls fail.
    if object == OBJID_WINDOW.0 && child == 0 && unsafe { GetAncestor(window, GA_ROOT) } == window {
        never_activate(window);
        hide_from_capture(window);
        dark_title(window);
    }
}

unsafe extern "system" fn focused(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    LAST.store(window.0 as isize, Ordering::Relaxed);
}

/// Qt's tool windows still take focus when clicked. All of ours but the text box must not.
fn never_activate(window: HWND) {
    // SAFETY: our own window.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        if style & WS_EX_TOOLWINDOW.0 as isize != 0 && title(window) != "Highdive input" {
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        }
    }
}

/// The model must never see the bar. Where Windows refuses (before version 2004), it is said, and the
/// desktop still masks our windows like any window on top.
fn hide_from_capture(window: HWND) {
    #[cfg(feature = "test-driver")]
    if std::env::var_os("HIGHDIVE_UI_CAPTURABLE").is_some() {
        return;
    }
    let mut now = 0;
    // SAFETY: our own window.
    let result = unsafe {
        SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)
            .and_then(|()| GetWindowDisplayAffinity(window, &mut now))
    };
    if result.is_err() || now != WDA_EXCLUDEFROMCAPTURE.0 {
        eprintln!(
            "highdive-ui: Windows would not hide a window from screen captures ({}); it is masked instead",
            result
                .err()
                .map_or_else(|| format!("affinity {now}"), |e| e.to_string())
        );
    }
}

fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY: the buffer is the 4 bytes its size says.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

fn dark_title(window: HWND) {
    let light = dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    );
    let dark = BOOL::from(light == Some(0));
    // SAFETY: a BOOL of the size given. Older Windows refuses, and keeps its own title bar.
    unsafe {
        let set = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        eprintln!("DEBUG dark {light:?} '{}' {set:?}", title(window));
        if set.is_ok() {
            // The title bar of a window already shown is only redrawn when its frame changes.
            let _ = SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Text size, high contrast and animations as Windows has them now.
pub fn appearance() -> Appearance {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut animations = BOOL(1);
    // SAFETY: each pointer is to the structure its action fills.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animations).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let text_percent = dword(
        w!("Software\\Microsoft\\Accessibility"),
        w!("TextScaleFactor"),
    );
    highdive_core::appearance::windows(
        text_percent,
        contrast.dwFlags.contains(HCF_HIGHCONTRASTON),
        animations.as_bool(),
    )
}

/// Calls `changed` when Windows says a setting or the screens changed (the taskbar moving included).
pub fn on_settings_change(changed: impl Fn() + Send + 'static) {
    if CHANGED.set(Mutex::new(Box::new(changed))).is_err() {
        return;
    }
    std::thread::spawn(|| {
        // SAFETY: a window of our own, never shown, and its message loop on this thread.
        // Broadcasts reach top-level windows only, so it cannot be a message-only window.
        unsafe {
            let class = w!("HighdiveSettingsWatch");
            let instance = GetModuleHandleW(None).unwrap_or_default().into();
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(settings_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            if let Err(err) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            ) {
                eprintln!("highdive-ui: setting changes are not followed: {err}");
                return;
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}

unsafe extern "system" fn settings_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        message,
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE
    ) {
        if let Some(changed) = CHANGED.get() {
            changed.lock().unwrap_or_else(|e| e.into_inner())();
        }
        // The title bars of our open windows follow the new theme.
        each_window(dark_title);
    }
    // SAFETY: the arguments are the ones Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Our visible top-level windows.
fn each_window(mut with: impl FnMut(HWND)) {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, borrowed for the length of the enumeration.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        if ours(window) && unsafe { IsWindowVisible(window) }.as_bool() {
            list.push(window);
        }
        true.into()
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only uses the vector during this call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list.into_iter().for_each(&mut with);
}

fn title(window: HWND) -> String {
    let mut text = [0u16; 64];
    // SAFETY: the buffer's length goes with it.
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

fn titled(wanted: &str) -> Option<HWND> {
    let mut found = None;
    each_window(|window| {
        if title(window) == wanted {
            found = Some(window);
        }
    });
    found
}

/// Only this part of the window, in its own pixels, is drawn and takes clicks: the rest is click-through,
/// as the X11 input shape makes it. A width of 0 means the whole window.
pub fn settle(title: &str, x: i32, y: i32, width: i32, height: i32) {
    let Some(window) = titled(title) else {
        return;
    };
    // SAFETY: our window. On success Windows owns the region.
    unsafe {
        let region = (width > 0).then(|| CreateRectRgn(x, y, x + width, y + height));
        if SetWindowRgn(window, region, true) == 0
            && let Some(region) = region
        {
            let _ = DeleteObject(region.into());
        }
    }
}

/// Puts the keyboard in our window with this title, also when the request came from a shortcut another
/// process heard: Windows then lets us only while we share the input of the window in front.
pub fn take_keyboard(title: &str) {
    let Some(window) = titled(title) else {
        eprintln!("highdive-ui: there is no window '{title}' to type in");
        return;
    };
    // SAFETY: plain window calls; the input queues are detached again at once.
    unsafe {
        let front = GetForegroundWindow();
        if front == window {
            return;
        }
        if !ours(front) && !front.is_invalid() {
            LAST.store(front.0 as isize, Ordering::Relaxed);
        }
        let (other, me) = (GetWindowThreadProcessId(front, None), GetCurrentThreadId());
        let attached = other != 0 && other != me && AttachThreadInput(me, other, true).as_bool();
        let taken = SetForegroundWindow(window).as_bool();
        if attached {
            let _ = AttachThreadInput(me, other, false);
        }
        if !taken {
            eprintln!(
                "highdive-ui: Windows kept the keyboard elsewhere; click the text box to type"
            );
        }
    }
}

/// The keyboard goes back to where it was, unless the user has already gone somewhere else.
pub fn give_back() {
    // SAFETY: plain window calls; a window that has closed is checked for.
    unsafe {
        let front = GetForegroundWindow();
        if !front.is_invalid() && !ours(front) {
            return;
        }
        let last = HWND(LAST.load(Ordering::Relaxed) as *mut _);
        if IsWindow(Some(last)).as_bool() && !SetForegroundWindow(last).as_bool() {
            eprintln!("highdive-ui: Windows would not give the keyboard back");
        }
    }
}

/// The work area (the screen without the taskbar) of the monitor at this Qt screen origin, in Qt's
/// units: Qt keeps a screen's origin in pixels and divides sizes by its scale.
pub fn work_area(x: i32, y: i32, scale: f64) -> Option<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure says its own size.
    let monitor = unsafe {
        let monitor = MonitorFromPoint(POINT { x: x + 1, y: y + 1 }, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        monitor
    };
    let scale = if scale > 0.0 {
        scale
    } else {
        let (mut dpi, mut other) = (96, 96);
        // SAFETY: two values to fill.
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other) };
        f64::from(dpi) / 96.0
    };
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    let units = |v: i32| (f64::from(v) / scale).round() as i32;
    Some((
        x + units(left - info.rcMonitor.left),
        y + units(top - info.rcMonitor.top),
        units(right - left),
        units(bottom - top),
    ))
}
