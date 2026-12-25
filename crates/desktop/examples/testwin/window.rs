use highdive_desktop::{Win32, capture::filter::Rect};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::EM_SETSEL,
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const FREEZE: u32 = WM_APP + 1;
const STATE: u32 = WM_APP + 2;
const HIDE: u32 = WM_APP + 3;
const MINIMIZE: u32 = WM_APP + 4;
const ENABLE: u32 = WM_APP + 5;
const PAINT: u32 = WM_APP + 6;
const FADE: u32 = WM_APP + 7;
const MENU: u32 = WM_APP + 8;
const DEAF: u32 = WM_APP + 9;

static PAINTED: AtomicBool = AtomicBool::new(false);
/// Set by `deaf`: the window still takes messages, and hangs when accessibility asks about it.
static DEAFENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The colours of the outermost pixels of the client area, as `0x00BBGGRR`: top red, bottom green, left blue,
/// right yellow.
const EDGES: [u32; 4] = [0x0000FF, 0x00FF00, 0xFF0000, 0x00FFFF];

struct Control {
    name: &'static str,
    hwnd: isize,
    /// The procedure of a system control, called after noting the message.
    proc: isize,
}

static CONTROLS: Mutex<Vec<Control>> = Mutex::new(Vec::new());
static THAW: OnceLock<Mutex<mpsc::Receiver<()>>> = OnceLock::new();

fn emit(mut event: Value) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    event["t"] = json!(now.as_micros() as u64);
    let mut out = std::io::stdout().lock();
    // The reader is gone: the input thread ends the process.
    let _ = writeln!(out, "{event}");
    let _ = out.flush();
}

fn name_of(window: HWND) -> (&'static str, isize) {
    CONTROLS
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.hwnd == window.0 as isize)
        .map_or(("main", 0), |c| (c.name, c.proc))
}

fn control(name: &str) -> HWND {
    let found = CONTROLS
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.name == name)
        .map_or(0, |c| c.hwnd);
    HWND(found as *mut _)
}

fn text_of(window: HWND) -> String {
    // SAFETY: the buffer has the length the window just gave, plus the closing zero.
    unsafe {
        let mut units = vec![0u16; GetWindowTextLengthW(window) as usize + 1];
        let len = GetWindowTextW(window, &mut units);
        String::from_utf16_lossy(&units[..len as usize])
    }
}

/// Writes down one message, input ones with their parts.
fn note(window: HWND, name: &str, message: u32, wparam: WPARAM, lparam: LPARAM) {
    let (w, l) = (wparam.0, lparam.0);
    // SAFETY: takes no pointer.
    let extra = unsafe { GetMessageExtraInfo() }.0 as u64;
    let signed = |v: usize| i32::from(v as u16 as i16);
    let mut event = match message {
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => json!({
            "kind": "key",
            "down": matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN),
            "sys": matches!(message, WM_SYSKEYDOWN | WM_SYSKEYUP),
            "vk": w,
            "scan": (l >> 16) & 0xff,
            "extended": (l >> 24) & 1 == 1,
        }),
        WM_CHAR | WM_SYSCHAR => json!({"kind": "char", "code": w}),
        WM_MOUSEMOVE..=WM_MBUTTONDBLCLK | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let (action, button) = match message {
                WM_MOUSEMOVE => ("move", ""),
                WM_LBUTTONDOWN => ("down", "left"),
                WM_LBUTTONUP => ("up", "left"),
                WM_LBUTTONDBLCLK => ("double", "left"),
                WM_RBUTTONDOWN => ("down", "right"),
                WM_RBUTTONUP => ("up", "right"),
                WM_RBUTTONDBLCLK => ("double", "right"),
                WM_MBUTTONDOWN => ("down", "middle"),
                WM_MBUTTONUP => ("up", "middle"),
                WM_MBUTTONDBLCLK => ("double", "middle"),
                WM_MOUSEWHEEL => ("wheel", ""),
                _ => ("hwheel", ""),
            };
            let wheel = matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
            let mut at = POINT {
                x: signed(l as usize),
                y: signed(l as usize >> 16),
            };
            // Wheel messages carry screen points already.
            if !wheel {
                // SAFETY: the pointer is to a local.
                let _ = unsafe { ClientToScreen(window, &mut at) };
            }
            json!({
                "kind": "mouse",
                "action": action,
                "button": button,
                "x": at.x,
                "y": at.y,
                "delta": if wheel { signed(w >> 16) } else { 0 },
            })
        }
        _ => json!({"kind": "message", "msg": message, "w": w, "l": l as i64}),
    };
    event["control"] = json!(name);
    event["extra"] = json!(extra);
    emit(event);
}

unsafe extern "system" fn subclass(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let (name, proc) = name_of(window);
    note(window, name, message, wparam, lparam);
    // SAFETY: `proc` is the procedure this one replaced on this window.
    unsafe {
        // Ctrl+A selects everything, as in today's edit controls; the plain one of user32 does not.
        if message == WM_CHAR && wparam.0 == 1 {
            SendMessageW(window, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            return LRESULT(0);
        }
        let proc: WNDPROC = std::mem::transmute::<isize, WNDPROC>(proc);
        CallWindowProcW(proc, window, message, wparam, lparam)
    }
}

fn paint(window: HWND) {
    // SAFETY: the paint structure and rectangle are locals, and each brush is deleted after use.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);
        let fill = |r: RECT, colour: u32| {
            let brush = CreateSolidBrush(COLORREF(colour));
            FillRect(dc, &r, brush);
            let _ = DeleteObject(brush.into());
        };
        fill(
            area,
            if PAINTED.load(Ordering::Relaxed) {
                0xFF00FF
            } else {
                0xE0E0E0
            },
        );
        fill(RECT { bottom: 1, ..area }, EDGES[0]);
        fill(
            RECT {
                top: area.bottom - 1,
                ..area
            },
            EDGES[1],
        );
        let sides = RECT {
            top: 1,
            bottom: area.bottom - 1,
            ..area
        };
        fill(RECT { right: 1, ..sides }, EDGES[2]);
        fill(
            RECT {
                left: area.right - 1,
                ..sides
            },
            EDGES[3],
        );
        let _ = EndPaint(window, &paint);
    }
}

fn state(window: HWND) -> Value {
    let list = control("list");
    // SAFETY: plain messages to our own controls.
    let (top, selected, foreground) = unsafe {
        (
            SendMessageW(list, LB_GETTOPINDEX, None, None).0,
            SendMessageW(list, LB_GETCURSEL, None, None).0,
            GetForegroundWindow() == window,
        )
    };
    json!({
        "kind": "state",
        "edit": text_of(control("edit")),
        "password": text_of(control("password")),
        "top": top as i64,
        "selected": selected as i64,
        "foreground": foreground,
    })
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let (name, _) = name_of(window);
    note(window, name, message, wparam, lparam);
    // SAFETY: the calls take the window and message just received.
    unsafe {
        match message {
            DEAF => {
                DEAFENED.store(true, std::sync::atomic::Ordering::SeqCst);
                emit(json!({"kind": "done", "command": "deaf", "ok": true}));
                return LRESULT(0);
            }
            WM_GETOBJECT if DEAFENED.swap(false, std::sync::atomic::Ordering::SeqCst) => {
                let _ = THAW.get().map(|thaw| thaw.lock().unwrap().recv());
                emit(json!({"kind": "done", "command": "thaw", "ok": true}));
            }
            WM_PAINT if name == "main" => {
                paint(window);
                return LRESULT(0);
            }
            WM_COMMAND => {
                let from = HWND(lparam.0 as *mut _);
                let from = if from.0.is_null() {
                    "menu"
                } else {
                    name_of(from).0
                };
                emit(json!({
                    "kind": "command",
                    "control": from,
                    "id": wparam.0 & 0xffff,
                    "code": (wparam.0 >> 16) & 0xffff,
                }));
            }
            WM_LBUTTONDOWN if name == "canvas" => {
                let _ = SetFocus(Some(window));
            }
            FREEZE => {
                emit(json!({"kind": "done", "command": "freeze", "ok": true}));
                // No message is taken until the thaw, as in a hung program.
                let _ = THAW.get().map(|thaw| thaw.lock().unwrap().recv());
                emit(json!({"kind": "done", "command": "thaw", "ok": true}));
                return LRESULT(0);
            }
            STATE => {
                emit(state(window));
                emit(json!({"kind": "done", "command": "state", "ok": true}));
                return LRESULT(0);
            }
            HIDE => {
                let hide = wparam.0 != 0;
                let affinity = if hide {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                };
                let ok = SetWindowDisplayAffinity(window, affinity).is_ok();
                let command = if hide { "hide" } else { "show" };
                emit(json!({"kind": "done", "command": command, "ok": ok}));
                return LRESULT(0);
            }
            MINIMIZE => {
                let _ = ShowWindow(window, SW_MINIMIZE);
                emit(json!({"kind": "done", "command": "minimize", "ok": true}));
                return LRESULT(0);
            }
            ENABLE => {
                let enable = wparam.0 != 0;
                let _ = EnableWindow(window, enable);
                let command = if enable { "enable" } else { "disable" };
                emit(json!({"kind": "done", "command": command, "ok": true}));
                return LRESULT(0);
            }
            PAINT => {
                PAINTED.fetch_xor(true, Ordering::Relaxed);
                let _ = InvalidateRect(Some(window), None, false);
                let _ = UpdateWindow(window);
                emit(json!({"kind": "done", "command": "paint", "ok": true}));
                return LRESULT(0);
            }
            FADE => {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
                let alpha = if wparam.0 != 0 { 128 } else { 255 };
                let ok = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA).is_ok();
                let command = if wparam.0 != 0 { "fade" } else { "solid" };
                emit(json!({"kind": "done", "command": command, "ok": ok}));
                return LRESULT(0);
            }
            MENU => {
                // Opens the Test menu as Alt+T does. Its loop runs until the menu is closed.
                emit(json!({"kind": "done", "command": "menu", "ok": true}));
                SendMessageW(
                    window,
                    WM_SYSCOMMAND,
                    Some(WPARAM(SC_KEYMENU as usize)),
                    Some(LPARAM(isize::from(b't'))),
                );
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

#[derive(Default)]
struct Options {
    title: String,
    at: (i32, i32),
    size: (i32, i32),
    monitor: usize,
    borderless: bool,
    topmost: bool,
    tool: bool,
    overlay: Overlay,
}

/// The ways overlays are made. Any of them leaves out the controls and the menu.
#[derive(Default)]
struct Overlay {
    bare: bool,
    no_activate: bool,
    click_through: bool,
    disabled: bool,
    composition: bool,
    alpha: Option<u8>,
    color_key: bool,
    /// Layered with its own transparency per pixel: opaque magenta in the top-left of this size, nothing elsewhere.
    per_pixel: Option<(i32, i32)>,
    region: Option<(i32, i32)>,
}

fn options() -> Options {
    let mut options = Options {
        title: "Highdive test window".into(),
        at: (40, 40),
        size: (640, 480),
        ..Default::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut next = || args.next().expect("an option without its value");
        let number = |text: String| text.parse::<i32>().expect("not a number");
        match arg.as_str() {
            "--title" => options.title = next(),
            "--at" => options.at = (number(next()), number(next())),
            "--size" => options.size = (number(next()), number(next())),
            "--monitor" => options.monitor = number(next()) as usize,
            "--borderless" => options.borderless = true,
            "--topmost" => options.topmost = true,
            "--tool" => options.tool = true,
            "--bare" => options.overlay.bare = true,
            "--no-activate" => options.overlay.no_activate = true,
            "--click-through" => options.overlay.click_through = true,
            "--disabled" => options.overlay.disabled = true,
            "--composition" => options.overlay.composition = true,
            "--alpha" => options.overlay.alpha = Some(number(next()) as u8),
            "--color-key" => options.overlay.color_key = true,
            "--per-pixel" => options.overlay.per_pixel = Some((number(next()), number(next()))),
            "--region" => options.overlay.region = Some((number(next()), number(next()))),
            other => panic!("unknown option {other}"),
        }
    }
    options
}

/// `x, y, width, height` on the screen.
fn on_screen(window: HWND) -> Value {
    let mut area = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: the pointers are to locals.
    unsafe {
        let _ = GetClientRect(window, &mut area);
        let _ = ClientToScreen(window, &mut origin);
    }
    json!([origin.x, origin.y, area.right, area.bottom])
}

fn create(options: &Options, monitor: Rect) -> windows::core::Result<HWND> {
    // SAFETY: the class and window names live as long as the calls; the procedure has the signature Windows wants.
    unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?.into();
        for (class, background) in [
            (w!("HighdiveTestWindow"), COLOR_BTNFACE),
            (w!("HighdiveTestCanvas"), COLOR_WINDOW),
        ] {
            RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH((background.0 + 1) as usize as *mut _),
                lpszClassName: class,
                ..Default::default()
            });
        }
        let overlay = &options.overlay;
        let mut style = if options.borderless {
            WS_POPUP
        } else {
            WS_OVERLAPPEDWINDOW
        };
        if overlay.disabled {
            style |= WS_DISABLED;
        }
        let mut extended = WINDOW_EX_STYLE(0);
        if options.topmost {
            extended |= WS_EX_TOPMOST;
        }
        if options.tool {
            extended |= WS_EX_TOOLWINDOW;
        }
        if overlay.no_activate {
            extended |= WS_EX_NOACTIVATE;
        }
        if overlay.click_through {
            extended |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        }
        if overlay.alpha.is_some() || overlay.color_key || overlay.per_pixel.is_some() {
            extended |= WS_EX_LAYERED;
        }
        if overlay.composition {
            extended |= WS_EX_NOREDIRECTIONBITMAP;
        }
        let menu = if options.borderless || overlay.bare {
            None
        } else {
            let bar = CreateMenu()?;
            let test = CreatePopupMenu()?;
            AppendMenuW(test, MF_STRING, 100, w!("&Ping"))?;
            AppendMenuW(bar, MF_POPUP, test.0 as usize, w!("&Test"))?;
            Some(bar)
        };
        let (width, height) = options.size;
        let mut outer = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        AdjustWindowRectEx(&mut outer, style, menu.is_some(), extended)?;
        // `--at` places the client area, so that its pixels are where the test expects them.
        let main = CreateWindowExW(
            extended,
            w!("HighdiveTestWindow"),
            &HSTRING::from(options.title.as_str()),
            style,
            monitor.x + options.at.0 + outer.left,
            monitor.y + options.at.1 + outer.top,
            outer.right - outer.left,
            outer.bottom - outer.top,
            None,
            menu,
            Some(instance),
            None,
        )?;
        let edit = ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN;
        let list = LBS_NOTIFY;
        let children = [
            (
                "edit",
                w!("EDIT"),
                w!(""),
                edit as u32,
                [8, 8, width - 16, 120],
            ),
            (
                "password",
                w!("EDIT"),
                w!(""),
                ES_PASSWORD as u32,
                [8, 136, 200, 28],
            ),
            ("send", w!("BUTTON"), w!("Send"), 0, [220, 136, 100, 28]),
            (
                "list",
                w!("LISTBOX"),
                w!(""),
                list as u32 | WS_VSCROLL.0,
                [8, 172, 200, height - 180],
            ),
            (
                "canvas",
                w!("HighdiveTestCanvas"),
                w!(""),
                0,
                [216, 172, width - 224, height - 180],
            ),
        ];
        for (name, class, label, bits, [x, y, w, h]) in
            children.into_iter().filter(|_| !overlay.bare)
        {
            let child = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                label,
                WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(bits),
                x,
                y,
                w,
                h,
                Some(main),
                None,
                Some(instance),
                None,
            )?;
            // The canvas already has our procedure.
            let proc = if name == "canvas" {
                0
            } else {
                GetWindowLongPtrW(child, GWLP_WNDPROC)
            };
            CONTROLS.lock().unwrap().push(Control {
                name,
                hwnd: child.0 as isize,
                proc,
            });
            if proc != 0 {
                SetWindowLongPtrW(child, GWLP_WNDPROC, subclass as *const () as isize);
            }
        }
        for n in (0..100).filter(|_| !overlay.bare) {
            let item = HSTRING::from(format!("Item {n}"));
            SendMessageW(
                control("list"),
                LB_ADDSTRING,
                None,
                Some(LPARAM(item.as_ptr() as isize)),
            );
        }
        if let Some((w, h)) = overlay.region {
            SetWindowRgn(main, Some(CreateRectRgn(0, 0, w, h)), false);
        }
        // Layered windows are not shown until one of these two says how they look.
        if let Some(block) = overlay.per_pixel {
            per_pixel(main, (width, height), block)?;
        } else if overlay.color_key {
            SetLayeredWindowAttributes(main, COLORREF(0xE0E0E0), 0, LWA_COLORKEY)?;
        } else if let Some(alpha) = overlay.alpha.or(overlay.click_through.then_some(255)) {
            SetLayeredWindowAttributes(main, COLORREF(0), alpha, LWA_ALPHA)?;
        }
        if overlay.no_activate || overlay.disabled {
            let _ = ShowWindow(main, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(main);
        } else {
            let _ = ShowWindow(main, SW_SHOW);
            let _ = UpdateWindow(main);
            let _ = SetForegroundWindow(main);
            let _ = SetFocus(Some(control("edit")));
        }
        Ok(main)
    }
}

/// Hands the window a picture with its own transparency: premultiplied, so what is not drawn is all zero.
fn per_pixel(
    window: HWND,
    (width, height): (i32, i32),
    block: (i32, i32),
) -> windows::core::Result<()> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the bits are as large as the bitmap just described; every object made here is released once.
    unsafe {
        let memory = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels =
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (i as i32 % width, i as i32 / width);
            *pixel = if x < block.0 && y < block.1 {
                0xFFFF00FF
            } else {
                0
            };
        }
        let before = SelectObject(memory, bitmap.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let shown = UpdateLayeredWindow(
            window,
            None,
            None,
            Some(&SIZE {
                cx: width,
                cy: height,
            }),
            Some(memory),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(memory, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        shown
    }
}

fn commands(main: isize, thaw: mpsc::Sender<()>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let (message, wparam) = match line.trim() {
            "freeze" => (FREEZE, 0),
            "deaf" => (DEAF, 0),
            "thaw" => {
                let _ = thaw.send(());
                continue;
            }
            "state" => (STATE, 0),
            "hide" => (HIDE, 1),
            "show" => (HIDE, 0),
            "minimize" => (MINIMIZE, 0),
            "disable" => (ENABLE, 0),
            "enable" => (ENABLE, 1),
            "paint" => (PAINT, 0),
            "fade" => (FADE, 1),
            "solid" => (FADE, 0),
            "menu" => (MENU, 0),
            // Closes an open menu.
            "cancel" => (WM_CANCELMODE, 0),
            "close" => (WM_CLOSE, 0),
            other => {
                emit(json!({"kind": "done", "command": other, "ok": false}));
                continue;
            }
        };
        // SAFETY: a message with no pointer.
        let _ = unsafe {
            PostMessageW(
                Some(HWND(main as *mut _)),
                message,
                WPARAM(wparam),
                LPARAM(0),
            )
        };
    }
    std::process::exit(0);
}

pub fn run() {
    // Also declares the DPI awareness, so every number here is in physical pixels.
    let desktop = Win32::connect().expect("desktop");
    let options = options();
    let monitors = desktop.monitors().expect("monitors");
    let monitor = monitors.get(options.monitor).expect("no such monitor").rect;
    let main = create(&options, monitor).expect("window");
    let (thaw, frozen) = mpsc::channel();
    THAW.set(Mutex::new(frozen)).expect("one window");
    let handle = main.0 as isize;
    std::thread::spawn(move || commands(handle, thaw));

    let mut rects = serde_json::Map::new();
    rects.insert("client".into(), on_screen(main));
    for name in ["edit", "password", "send", "list", "canvas"] {
        rects.insert(name.into(), on_screen(control(name)));
    }
    emit(json!({"kind": "ready", "hwnd": handle as u64, "rects": rects}));

    let mut message = MSG::default();
    // SAFETY: the pointer is to a local that each call fills.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
