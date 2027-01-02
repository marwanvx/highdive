//! The real bar and overlay (the `highdive-ui` binary, built first with `cargo build -p highdive-ui`) on a
//! real X server, with a scripted daemon on the control socket. Lives here because the ui crate's own
//! test targets cannot link its Qt bridge. Run only inside a dedicated xvfb-run, never on a live desktop:
//! they open windows and click.
#![cfg(target_os = "linux")]
use highdive_core::{Page, VoiceEvent, overlay::Shape};
use highdive_desktop::{capture::filter::blank, x11::X11};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{shape, xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// One screen for all the tests: each one needs it to itself.
static SCREEN: Mutex<()> = Mutex::new(());

thread_local! {
    /// This test took the screen for all of its bars (see `lock_screen`).
    static OWNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The screen for one bar, or nothing when the test already holds it. A test that draws a backdrop
/// takes it first, so no other test looks at the screen while the backdrop is up.
fn lock_screen() -> Option<MutexGuard<'static, ()>> {
    (!OWNED.get()).then(|| SCREEN.lock().unwrap_or_else(|e| e.into_inner()))
}

struct Ui {
    _screen: Option<MutexGuard<'static, ()>>,
    /// A private X server forgets the panel when its last client leaves.
    _panel: RustConnection,
    child: Child,
    _runtime: tempfile::TempDir,
    config: tempfile::TempDir,
    daemon: UnixListener,
    /// The bar's subscription; none once the daemon is gone.
    subscriber: Option<UnixStream>,
}

impl Drop for Ui {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ui_binary() -> PathBuf {
    // Cargo may keep test executables in a build directory apart from the binaries: look upwards.
    std::env::var_os("HIGHDIVE_UI")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let exe = std::env::current_exe().unwrap();
            exe.ancestors()
                .skip(1)
                .map(|dir| dir.join("highdive-ui"))
                .find(|bin| bin.is_file())
                .expect("build the bar first: cargo build -p highdive-ui")
        })
}

/// The next connection to the daemon socket; a bar that died instead is a failure, not a hang.
fn accept(
    daemon: &UnixListener,
    child: &mut Child,
) -> (UnixStream, std::os::unix::net::SocketAddr) {
    daemon.set_nonblocking(true).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match daemon.accept() {
            Ok((stream, addr)) => {
                stream.set_nonblocking(false).unwrap();
                return (stream, addr);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "the bar exited before it connected"
                );
                assert!(Instant::now() < end, "the bar never connected");
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("{e}"),
        }
    }
}

impl Ui {
    fn start(config: &str) -> Self {
        Self::start_with(config, &[])
    }

    /// The same with more environment for the bar, and a desktop panel 32 px high at the top.
    fn start_with(config: &str, env: &[(&str, &str)]) -> Self {
        Self::start_binary(config, env, ui_binary())
    }

    fn start_binary(config: &str, env: &[(&str, &str)], binary: PathBuf) -> Self {
        Self::launch(Some(config), env, binary, None)
    }

    /// No config.toml at all, as on a computer Highdive has never run on.
    fn new_install() -> Self {
        Self::launch(None, &[], ui_binary(), None)
    }

    fn with_appearance(scale: &str, contrast: &str) -> Self {
        Self::launch(
            Some(""),
            &[("GSETTINGS_BACKEND", "keyfile")],
            ui_binary(),
            Some(&format!(
                "[org/gnome/desktop/interface]\ntext-scaling-factor={scale}\n\n[org/gnome/desktop/a11y/interface]\nhigh-contrast={contrast}\n"
            )),
        )
    }

    fn launch(
        config: Option<&str>,
        env: &[(&str, &str)],
        binary: PathBuf,
        appearance: Option<&str>,
    ) -> Self {
        let screen = lock_screen();
        assert_eq!(
            std::env::var("HIGHDIVE_TEST_XVFB").as_deref(),
            Ok("1"),
            "run inside xvfb-run"
        );
        let runtime = tempfile::tempdir().unwrap();
        let dir = runtime.path().join("highdive");
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let daemon = UnixListener::bind(dir.join("control.sock")).unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join("highdive")).unwrap();
        if let Some(config) = config {
            std::fs::write(home.path().join("highdive/config.toml"), config).unwrap();
        }
        // The bar reads GSettings during startup, before we get its subscriptions.
        if let Some(settings) = appearance {
            let dir = home.path().join("glib-2.0/settings");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("keyfile"), settings).unwrap();
        }
        let panel = set_work_area(PANEL);
        let mut child = Command::new(binary)
            .envs(env.iter().copied())
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("XDG_CONFIG_HOME", home.path())
            // Settings can delete saved chats: never the user's.
            .env("XDG_STATE_HOME", home.path())
            .env("QT_QUICK_BACKEND", "software")
            .env_remove("WAYLAND_DISPLAY")
            // The page talks to the keyring on the session bus: never to the user's.
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            // Last, so the tray test can hand the bar the private session bus.
            .envs(env.iter().copied())
            .spawn()
            .unwrap();
        let (mut stream, _) = accept(&daemon, &mut child);
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), r#"{"command":"subscribe"}"#);
        stream.write_all(b"{\"status\":\"running\"}\n").unwrap();
        Self {
            _screen: screen,
            _panel: panel,
            child,
            _runtime: runtime,
            config: home,
            daemon,
            subscriber: Some(stream),
        }
    }

    fn config_text(&self) -> String {
        std::fs::read_to_string(self.config.path().join("highdive/config.toml")).unwrap()
    }

    /// A new config.toml, as the agent's `set_subtitle_style` writes it.
    fn set_config(&self, text: &str) {
        std::fs::write(self.config.path().join("highdive/config.toml"), text).unwrap();
    }

    fn send(&mut self, event: &VoiceEvent) {
        let mut line = serde_json::to_vec(event).unwrap();
        line.push(b'\n');
        let stream = self.subscriber.as_mut().expect("a running daemon");
        stream.write_all(&line).unwrap();
    }
}

/// Height of the desktop panel the tests pretend to have: the bar must sit below it.
const PANEL: u32 = 32;

/// A connection to the X server. Xvfb now and then resets one that arrives while it is busy with a
/// bar that was just killed (seen on CI and here), so a reset is tried again.
fn x_connect() -> (RustConnection, usize) {
    for _ in 0..9 {
        if let Ok(connected) = x11rb::connect(None) {
            return connected;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    x11rb::connect(None).unwrap()
}

/// What a desktop's panel does: say where windows may go (_NET_WORKAREA), as Qt reads it for the bar.
fn set_work_area(top: u32) -> RustConnection {
    let (c, screen) = x_connect();
    let s = &c.setup().roots[screen];
    let (root, w, h) = (
        s.root,
        u32::from(s.width_in_pixels),
        u32::from(s.height_in_pixels),
    );
    let atom = |name: &[u8]| c.intern_atom(false, name).unwrap().reply().unwrap().atom;
    c.change_property32(
        PropMode::REPLACE,
        root,
        atom(b"_NET_WORKAREA"),
        AtomEnum::CARDINAL,
        &[0, top, w, h - top],
    )
    .unwrap();
    c.change_property32(
        PropMode::REPLACE,
        root,
        atom(b"_NET_CURRENT_DESKTOP"),
        AtomEnum::CARDINAL,
        &[0],
    )
    .unwrap();
    c.flush().unwrap();
    // The bar reads it when it starts: be sure the server has it.
    c.get_input_focus().unwrap().reply().unwrap();
    c
}

fn connect() -> (RustConnection, Window, u16, u16) {
    let (c, screen) = x_connect();
    let s = &c.setup().roots[screen];
    let (root, w, h) = (s.root, s.width_in_pixels, s.height_in_pixels);
    (c, root, w, h)
}

/// The screen as BGR, the way a model frame is made.
fn screen(c: &RustConnection, root: Window, w: u16, h: u16) -> Vec<u8> {
    let image = c
        .get_image(ImageFormat::Z_PIXMAP, root, 0, 0, w, h, !0)
        .unwrap()
        .reply()
        .unwrap();
    image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

fn pixel(bgr: &[u8], w: u16, x: usize, y: usize) -> [u8; 3] {
    let at = (y * usize::from(w) + x) * 3;
    [bgr[at + 2], bgr[at + 1], bgr[at]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The mapped top-level window with this title, once drawn: until its first frame the bar is one pixel.
fn window(c: &RustConnection, root: Window, title: &str) -> Option<Window> {
    let name = c
        .intern_atom(false, b"_NET_WM_NAME")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let utf8 = c
        .intern_atom(false, b"UTF8_STRING")
        .ok()?
        .reply()
        .ok()?
        .atom;
    c.query_tree(root)
        .ok()?
        .reply()
        .ok()?
        .children
        .into_iter()
        .find(|&w| {
            let mapped = c
                .get_window_attributes(w)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|a| a.map_state == MapState::VIEWABLE);
            let named = c
                .get_property(false, w, name, utf8, 0, 64)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|p| p.value == title.as_bytes());
            let drawn = c
                .get_geometry(w)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|g| g.width > 1);
            mapped && named && drawn
        })
}

const STROKE: [u8; 3] = [0xff, 0x7a, 0x3d];

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn annotations_are_drawn_click_through_and_masked_out_of_model_frames() {
    let mut ui = Ui::start("");
    let (c, root, w, h) = connect();
    let circle = Shape::Circle {
        x: 200,
        y: 150,
        w: 100,
        h: 60,
    };
    let label = Shape::Text {
        x: 200,
        y: 300,
        text: "Click here".into(),
    };
    ui.send(&VoiceEvent::Annotate {
        shapes: vec![circle, label],
        seconds: 60,
    });

    // A hand-drawn loop round the rectangle: somewhere right of it, at its middle, the stroke passes.
    let at = until("the circle", || {
        let shot = screen(&c, root, w, h);
        (302..325).find(|&x| near(pixel(&shot, w, x, 180), STROKE))
    });
    pause(600);
    let whites = {
        let shot = screen(&c, root, w, h);
        (200..340)
            .flat_map(|x| (300..342).map(move |y| (x, y)))
            .filter(|&(x, y)| near(pixel(&shot, w, x, y), [255, 255, 255]))
            .count()
    };
    assert!(
        whites > 40,
        "the label's text is white on a dark box: {whites}"
    );

    // Click-through: the window is override-redirect and its input region is empty.
    let win = window(&c, root, "Highdive overlay").expect("the overlay window");
    assert!(
        c.get_window_attributes(win)
            .unwrap()
            .reply()
            .unwrap()
            .override_redirect
    );
    let input = shape::get_rectangles(&c, win, shape::SK::INPUT)
        .unwrap()
        .reply()
        .unwrap();
    assert!(
        input.rectangles.is_empty(),
        "input region {:?}",
        input.rectangles
    );

    // Masking: the same rectangles the model frames use take the drawing out.
    let own = X11::connect().unwrap().own_windows().unwrap();
    assert!(
        own.iter()
            .any(|r| (r.x..r.x + r.width).contains(&(at as i32))
                && (r.y..r.y + r.height).contains(&180)),
        "{own:?}"
    );
    let mut frame = screen(&c, root, w, h);
    assert!(near(pixel(&frame, w, at, 180), STROKE));
    blank(&mut frame, usize::from(w), &own);
    assert_eq!(
        pixel(&frame, w, at, 180),
        [0, 0, 0],
        "the circle is gone from the model's copy"
    );
    assert_eq!(
        frame.iter().filter(|&&b| b > 0xf0).count(),
        0,
        "so is the label: nothing bright is left on screen"
    );

    // Of the bar only the part in use is hidden from the model, not its whole window.
    let bar = window(&c, root, "Highdive").expect("the bar");
    let (used, all) = (geometry(&c, bar), whole(&c, bar));
    assert!(used.2 < all.2 && used.3 < all.3, "{used:?} of {all:?}");
    assert!(
        own.iter().any(|r| (r.x, r.y, r.width, r.height)
            == (used.0.into(), used.1.into(), used.2.into(), used.3.into())),
        "{used:?} in {own:?}"
    );

    ui.send(&VoiceEvent::Annotate {
        shapes: vec![],
        seconds: 0,
    });
    until("the overlay to go", || {
        window(&c, root, "Highdive overlay").is_none().then_some(())
    });
    let _ = &ui.daemon;
}

/// The daemon speaks in the screen's own pixels: a drawing lands there on a scaled screen too.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_drawing_lands_on_its_pixels_on_a_scaled_screen() {
    let mut ui = Ui::start_with("", &[("QT_SCALE_FACTOR", "2")]);
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Annotate {
        shapes: vec![Shape::Highlight {
            x: 100,
            y: 100,
            w: 50,
            h: 20,
        }],
        seconds: 60,
    });
    let drawing = until("a drawing", || window(&c, root, "Highdive overlay"));
    // Around 100..150, with a little margin.
    let g = whole(&c, drawing);
    assert!(
        (60..=100).contains(&g.0) && (150..=190).contains(&(g.0 + g.2 as i16)),
        "{g:?}"
    );
}

/// The desktop says where its panel ends in the screen's own pixels, on a scaled screen too.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_bar_is_right_below_the_panel_on_a_scaled_screen() {
    let _ui = Ui::start_with("", &[("QT_SCALE_FACTOR", "2")]);
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    until("it to be right below the panel", || {
        (whole(&c, bar).1 == PANEL as i16).then_some(())
    });
}

/// Highdive's own pointer: its tip where it was sent, orange, click-through, masked like any drawing,
/// hidden for a picture, and apart from the model's drawings. Scaled screens keep the tip in place.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn our_pointer_is_drawn_click_through_and_apart_from_the_drawings() {
    use highdive_core::overlay::Cue;
    for factor in [1, 2] {
        let mut ui = Ui::start_with("", &[("QT_SCALE_FACTOR", &factor.to_string())]);
        let (c, root, w, h) = connect();
        let cue = |ui: &mut Ui, cue| ui.send(&VoiceEvent::Pointer { cue });
        let point = Cue::Point {
            x: 400,
            y: 300,
            ms: 180,
            click: false,
        };
        cue(&mut ui, point);
        // Just inside the tip, in the body of the arrow, in the screen's own pixels.
        let (bx, by) = (400 + 9 * factor, 300 + 7 * factor);
        until("our pointer", || {
            let shot = screen(&c, root, w, h);
            near(pixel(&shot, w, bx, by), STROKE).then_some(())
        });
        let win = window(&c, root, "Highdive pointer").expect("its own window");
        let at = whole(&c, win);
        assert_eq!(
            (usize::from(at.0 as u16), usize::from(at.1 as u16)),
            (400 - 24 * factor, 300 - 24 * factor),
            "the tip is 24 from the corner, scaled"
        );
        assert!(
            c.get_window_attributes(win)
                .unwrap()
                .reply()
                .unwrap()
                .override_redirect
        );
        let input = shape::get_rectangles(&c, win, shape::SK::INPUT)
            .unwrap()
            .reply()
            .unwrap();
        assert!(input.rectangles.is_empty(), "{:?}", input.rectangles);
        let own = X11::connect().unwrap().own_windows().unwrap();
        assert!(
            own.iter().any(|r| (r.x, r.y) == (at.0.into(), at.1.into())),
            "masked like our other windows: {own:?}"
        );

        // A picture for the model is taken without it.
        cue(&mut ui, Cue::Hide { on: true });
        until("it to hide", || {
            window(&c, root, "Highdive pointer").is_none().then_some(())
        });
        cue(&mut ui, Cue::Hide { on: false });
        until("it to come back", || window(&c, root, "Highdive pointer"));

        // The model's drawing comes and goes beside it.
        ui.send(&VoiceEvent::Annotate {
            shapes: vec![Shape::Highlight {
                x: 100,
                y: 100,
                w: 50,
                h: 20,
            }],
            seconds: 60,
        });
        until("a drawing", || window(&c, root, "Highdive overlay"));
        ui.send(&VoiceEvent::Annotate {
            shapes: vec![],
            seconds: 0,
        });
        until("the drawing to go", || {
            window(&c, root, "Highdive overlay").is_none().then_some(())
        });
        assert!(window(&c, root, "Highdive pointer").is_some());
        cue(&mut ui, Cue::Gone);
        until("our pointer to go", || {
            window(&c, root, "Highdive pointer").is_none().then_some(())
        });
    }
}

/// The box around the parts of the window in use (its input shape), or all of it. This is what masks take.
fn geometry(c: &RustConnection, w: Window) -> (i16, i16, u16, u16) {
    let whole = whole(c, w);
    let input = shape::get_rectangles(c, w, shape::SK::INPUT)
        .unwrap()
        .reply()
        .unwrap()
        .rectangles;
    let Some(first) = input.first() else {
        return whole;
    };
    let end = |r: &Rectangle| (r.x + r.width as i16, r.y + r.height as i16);
    let (mut x0, mut y0, (mut x1, mut y1)) = (first.x, first.y, end(first));
    for r in &input[1..] {
        (x0, y0) = (x0.min(r.x), y0.min(r.y));
        (x1, y1) = (x1.max(end(r).0), y1.max(end(r).1));
    }
    (
        whole.0 + x0,
        whole.1 + y0,
        ((x1 - x0) as u16).min(whole.2),
        ((y1 - y0) as u16).min(whole.3),
    )
}

/// From the bar window's top: the drop's middle, the row of words and the row of tools, at 100 %.
const DROP_Y: i16 = 46;
const ROW_Y: i16 = 97;
const TOOLS_Y: i16 = 123;

/// A point of the bar window at this height, `off` from its middle.
fn at_bar(c: &RustConnection, bar: Window, off: i16, y: i16) -> (i16, i16) {
    let g = whole(c, bar);
    (g.0 + g.2 as i16 / 2 + off, g.1 + y)
}

fn point_at(c: &RustConnection, root: Window, (x, y): (i16, i16)) {
    c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, x, y, 0)
        .unwrap();
    c.flush().unwrap();
}

fn whole(c: &RustConnection, w: Window) -> (i16, i16, u16, u16) {
    let g = c.get_geometry(w).unwrap().reply().unwrap();
    (g.x, g.y, g.width, g.height)
}

fn count(bgr: &[u8], w: u16, area: (i16, i16, u16, u16), color: [u8; 3]) -> usize {
    count_if(bgr, w, area, |p| near(p, color))
}

/// Pixels of an error message. With some fonts thin letters hardly have a pixel of the full colour.
fn reddish(bgr: &[u8], w: u16, area: (i16, i16, u16, u16)) -> usize {
    count_if(bgr, w, area, |[r, g, b]| {
        r > g.saturating_add(50) && r > b.saturating_add(50)
    })
}

fn count_if(
    bgr: &[u8],
    w: u16,
    area: (i16, i16, u16, u16),
    wanted: impl Fn([u8; 3]) -> bool,
) -> usize {
    let (x, y, aw, ah) = area;
    (x..x + aw as i16)
        .flat_map(|px| (y..y + ah as i16).map(move |py| (px as usize, py as usize)))
        .filter(|&(px, py)| wanted(pixel(bgr, w, px, py)))
        .count()
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn subtitles_use_the_configured_style_and_a_change_shows_on_the_next_reply() {
    // Yellow on navy at 30 px, as "bigger yellow text on blue" would leave it.
    let mut ui = Ui::start(
        "subtitle_color = '#ffe14d'\nsubtitle_background = '#0b1f4d'\nsubtitle_size = 30\n",
    );
    let (c, root, w, h) = connect();
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Dark mode is on".into(),
    });
    // X11 can map or resize the window before Qt paints the corresponding frame.
    let height = until("yellow text on navy", || {
        let area = geometry(&c, window(&c, root, "Highdive reply")?);
        let shot = screen(&c, root, w, h);
        (count(&shot, w, area, [0xff, 0xe1, 0x4d]) > 60
            && count(&shot, w, area, [0x0b, 0x1f, 0x4d]) > 1000
            && count(&shot, w, area, [0xf5, 0xf8, 0xff]) == 0)
            .then_some(area.3)
    });

    // The agent changes the style: the next status line brings the new look, no restart.
    ui.set_config(
        "subtitle_color = '#ffffff'\nsubtitle_background = '#000000'\nsubtitle_size = 44\n",
    );
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Bigger now".into(),
    });
    until("bigger white text with no yellow left", || {
        let area = geometry(&c, window(&c, root, "Highdive reply")?);
        if area.3 <= height {
            return None;
        }
        let shot = screen(&c, root, w, h);
        (count(&shot, w, area, [0xff; 3]) > 100 && count(&shot, w, area, [0xff, 0xe1, 0x4d]) == 0)
            .then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_reply_stays_where_the_user_drags_it_and_the_wheel_sizes_it() {
    let mut ui = Ui::start("# mine\nsubtitle_size = 24\n");
    let (c, root, w, _) = connect();
    let say = |ui: &mut Ui, text: &str| {
        ui.send(&VoiceEvent::Status {
            state: "done".into(),
            text: text.into(),
        });
        let reply = until("the reply", || window(&c, root, "Highdive reply"));
        pause(300);
        reply
    };
    let middle = |win: Window| {
        let g = geometry(&c, win);
        (g.0 + g.2 as i16 / 2, g.1 + g.3 as i16 / 2)
    };
    let reply = say(&mut ui, "Moved");
    let from = middle(reply);
    assert!(
        (from.0 - w as i16 / 2).abs() <= 2,
        "it starts under the bar"
    );
    let bar = geometry(&c, window(&c, root, "Highdive").unwrap());
    assert!(
        from.1 > bar.1 + 58,
        "it starts below the bar, not on it: {from:?}"
    );
    // From the bar's lower edge to the reply's upper one.
    let gap = || {
        let bar = geometry(&c, window(&c, root, "Highdive").unwrap());
        geometry(&c, reply).1 - bar.1 - bar.3 as i16
    };
    assert!((0..12).contains(&gap()), "close to the bar: {}", gap());
    shoot(
        &c,
        root,
        (w as i16 / 2 - 250, 0, 500, 260),
        "reply-under-bar",
    );
    c.xtest_fake_input(
        MOTION_NOTIFY_EVENT,
        0,
        0,
        root,
        from.0,
        bar.1 + bar.3 as i16 - 20,
        0,
    )
    .unwrap();
    c.flush().unwrap();
    until("the tools, with the reply under them", || {
        let now = geometry(&c, window(&c, root, "Highdive").unwrap());
        (now.3 > bar.3 && (0..12).contains(&gap())).then_some(())
    });
    shoot(
        &c,
        root,
        (w as i16 / 2 - 250, 0, 500, 260),
        "reply-under-tools",
    );
    let from = middle(reply);

    let to = (300, 500);
    drag(&c, root, from, to);
    until("the place in config.toml", || {
        ui.config_text().contains("reply_place = \"").then_some(())
    });
    let near_to = |at: (i16, i16)| (at.0 - to.0).abs() < 8 && (at.1 - to.1).abs() < 8;
    assert!(near_to(middle(reply)), "{:?}", middle(reply));

    // One notch up: 24 becomes 26, once the wheel rests.
    press(&c, root, to.0, to.1, 4);
    until("the size in config.toml", || {
        ui.config_text()
            .contains("subtitle_size = 26")
            .then_some(())
    });
    assert!(ui.config_text().starts_with("# mine\n"));

    let next = say(&mut ui, "Again");
    let at = middle(next);
    assert!(near_to(at), "{at:?}");
    click(&c, root, at.0, at.1);
    until("the reply to go", || {
        window(&c, root, "Highdive reply").is_none().then_some(())
    });
}

fn drag(c: &RustConnection, root: Window, from: (i16, i16), to: (i16, i16)) {
    let pointer = |kind, detail, x, y| {
        c.xtest_fake_input(kind, detail, 0, root, x, y, 0).unwrap();
        c.flush().unwrap();
        pause(30);
    };
    pointer(MOTION_NOTIFY_EVENT, 0, from.0, from.1);
    pointer(BUTTON_PRESS_EVENT, 1, 0, 0);
    for i in 1..=10 {
        let part = |a: i16, b: i16| (i32::from(a) + i32::from(b - a) * i / 10) as i16;
        pointer(
            MOTION_NOTIFY_EVENT,
            0,
            part(from.0, to.0),
            part(from.1, to.1),
        );
    }
    pointer(BUTTON_RELEASE_EVENT, 1, 0, 0);
}

/// A drag that is over before the bar has caught up, as on a slow PC. A stopped bar sees it all at once, the
/// moves squeezed into one; a running one gets a burst of moves faster than its window follows.
fn drag_late(
    c: &RustConnection,
    root: Window,
    stopped: Option<u32>,
    from: (i16, i16),
    to: (i16, i16),
) {
    let pointer = |kind, detail, x, y| {
        c.xtest_fake_input(kind, detail, 0, root, x, y, 0).unwrap();
        c.flush().unwrap();
    };
    let signal = |how: &str| {
        if let Some(bar) = stopped {
            let status = Command::new("kill").args([how, &bar.to_string()]).status();
            assert!(status.unwrap().success());
        }
    };
    // The pointer comes to rest on the window first: entering it is no part of the drag.
    pointer(MOTION_NOTIFY_EVENT, 0, from.0, from.1);
    pause(300);
    signal("-STOP");
    pointer(BUTTON_PRESS_EVENT, 1, 0, 0);
    // A press the bar has not seen yet when the moves come is one more thing it is late for, not the test.
    pause(50);
    for i in 1..=50 {
        let part = |a: i16, b: i16| (i32::from(a) + i32::from(b - a) * i / 50) as i16;
        pointer(
            MOTION_NOTIFY_EVENT,
            0,
            part(from.0, to.0),
            part(from.1, to.1),
        );
    }
    pointer(BUTTON_RELEASE_EVENT, 1, 0, 0);
    signal("-CONT");
    pause(900);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_reply_dragged_while_it_is_busy_ends_at_the_pointer() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Moved".into(),
    });
    let reply = until("the reply", || window(&c, root, "Highdive reply"));
    pause(300);
    let middle = || {
        let g = geometry(&c, reply);
        (g.0 + g.2 as i16 / 2, g.1 + g.3 as i16 / 2)
    };
    for (stopped, to) in [(Some(ui.child.id()), (300, 500)), (None, (600, 300))] {
        drag_late(&c, root, stopped, middle(), to);
        let at = middle();
        assert!(
            (at.0 - to.0).abs() < 8 && (at.1 - to.1).abs() < 8,
            "stopped {}: {at:?}, not {to:?}",
            stopped.is_some()
        );
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_bar_dragged_while_it_is_busy_ends_at_the_pointer() {
    let ui = Ui::start("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    // By the middle: with the pointer on it the bar is wider.
    let place = || {
        let g = geometry(&c, bar);
        (g.0 + g.2 as i16 / 2, g.1)
    };
    for (stopped, by) in [(Some(ui.child.id()), (-150, 250)), (None, (250, 100))] {
        let start = place();
        let grab = at_bar(&c, bar, 0, DROP_Y);
        drag_late(&c, root, stopped, grab, (grab.0 + by.0, grab.1 + by.1));
        let end = place();
        let off = (end.0 - start.0 - by.0, end.1 - start.1 - by.1);
        assert!(
            off.0.abs() < 8 && off.1.abs() < 8,
            "stopped {}: off by {off:?}",
            stopped.is_some()
        );
    }
}

fn click(c: &RustConnection, root: Window, x: i16, y: i16) {
    press(c, root, x, y, 1);
}

fn press(c: &RustConnection, root: Window, x: i16, y: i16, button: u8) {
    c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, x, y, 0)
        .unwrap();
    c.xtest_fake_input(BUTTON_PRESS_EVENT, button, 0, root, 0, 0, 0)
        .unwrap();
    c.xtest_fake_input(BUTTON_RELEASE_EVENT, button, 0, root, 0, 0, 0)
        .unwrap();
    c.flush().unwrap();
}

fn type_keys(c: &RustConnection, keysyms: &[u32]) {
    let setup = c.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = c
        .get_keyboard_mapping(min, max - min + 1)
        .unwrap()
        .reply()
        .unwrap();
    let per = usize::from(map.keysyms_per_keycode);
    for &sym in keysyms {
        let index = map
            .keysyms
            .chunks(per)
            .position(|k| k[0] == sym)
            .expect("a key for it");
        let code = min + index as u8;
        c.xtest_fake_input(KEY_PRESS_EVENT, code, 0, 0, 0, 0, 0)
            .unwrap();
        c.xtest_fake_input(KEY_RELEASE_EVENT, code, 0, 0, 0, 0, 0)
            .unwrap();
        // Events with one timestamp may be reordered by the toolkit, as a person never types.
        c.flush().unwrap();
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn text_keys(text: &str) -> Vec<u32> {
    // Latin-1 keysyms are the characters themselves.
    text.chars().map(u32::from).collect()
}

const RETURN: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;

fn shift_code(c: &RustConnection) -> u8 {
    let setup = c.setup();
    let map = c
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)
        .unwrap()
        .reply()
        .unwrap();
    let shift = map
        .keysyms
        .chunks(usize::from(map.keysyms_per_keycode))
        .position(|k| k[0] == 0xffe1)
        .expect("a Shift key");
    setup.min_keycode + u8::try_from(shift).unwrap()
}

fn shift_tab(c: &RustConnection) {
    let shift = shift_code(c);
    c.xtest_fake_input(KEY_PRESS_EVENT, shift, 0, 0, 0, 0, 0)
        .unwrap();
    type_keys(c, &[TAB]);
    c.xtest_fake_input(KEY_RELEASE_EVENT, shift, 0, 0, 0, 0, 0)
        .unwrap();
    c.flush().unwrap();
    pause(100);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_bar_stays_where_the_user_drags_it_and_opens_upward_at_the_bottom() {
    let mut ui = Ui::start("# mine\nsubtitle_size = 24\n");
    let (c, root, w, h) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    let home = whole(&c, bar);
    // On the word that opens the text box when clicked.
    let grab = || at_bar(&c, bar, 0, DROP_Y);
    let inside = |g: (i16, i16, u16, u16)| {
        g.0 >= 0 && g.1 >= 0 && g.0 + g.2 as i16 <= w as i16 + 1 && g.1 + g.3 as i16 <= h as i16
    };
    let aim = (300, h as i16 - 50);
    drag(&c, root, grab(), aim);
    until("the place in config.toml", || {
        ui.config_text().contains("bar_place = \"").then_some(())
    });
    pause(700);
    assert!(ui.config_text().starts_with("# mine\n"));
    assert!(
        window(&c, root, "Highdive input").is_none(),
        "a drag is no click"
    );
    let low = geometry(&c, bar);
    assert!(low.1 > h as i16 - 190 && inside(low), "{low:?}");
    assert!(
        aim.0 > low.0 && aim.0 < low.0 + low.2 as i16,
        "still under the pointer: {low:?}"
    );

    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Up here".into(),
    });
    let reply = until("the reply", || window(&c, root, "Highdive reply"));
    pause(400);
    let r = geometry(&c, reply);
    assert!(
        r.1 + r.3 as i16 / 2 < low.1,
        "the reply is above the bar: {r:?} {low:?}"
    );

    let at = grab();
    click(&c, root, at.0, at.1);
    let input = until("the text box", || window(&c, root, "Highdive input"));
    pause(300);
    let (i, b) = (geometry(&c, input), geometry(&c, bar));
    assert!(i.1 + i.3 as i16 <= b.1 && inside(i), "{i:?} {b:?}");
    // The reply's window is larger than its words by its glow.
    let clear =
        |r: (i16, i16, u16, u16), of: (i16, i16, u16, u16)| r.1 + r.3 as i16 - 28 <= of.1 + 8;
    let r = geometry(&c, reply);
    assert!(clear(r, i), "{r:?} {i:?}");
    shoot(&c, root, (0, h as i16 - 300, w, 300), "bar-low");
    // A click within half a second of the first is the second half of a double-click, which keeps it open.
    pause(500);
    let at = grab();
    click(&c, root, at.0, at.1);
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });

    ui.send(&VoiceEvent::Approval {
        id: 7,
        text: "Delete the file?".into(),
    });
    pause(900);
    let g = geometry(&c, bar);
    assert!(g.3 > 150 && inside(g), "the whole question shows: {g:?}");
    if let Some(reply) = window(&c, root, "Highdive reply") {
        let r = geometry(&c, reply);
        assert!(clear(r, g), "it does not cover the question: {r:?} {g:?}");
    }
    shoot(&c, root, (0, h as i16 - 300, w, 300), "bar-low-question");
    ui.send(&VoiceEvent::Approval {
        id: 0,
        text: String::new(),
    });
    pause(900);

    // It grows for its buttons once the pointer is there.
    enter(&c, root, bar);
    let (at, g) = (grab(), geometry(&c, bar));
    let beside = at.0 - g.0 - g.2 as i16 / 2;
    drag(&c, root, at, (w as i16 / 2 + beside, home.1 + 40));
    until("home again", || {
        ui.config_text().contains("bar_place = \"\"").then_some(())
    });
    pause(700);
    assert_eq!(whole(&c, bar), home);
}

/// The line the daemon is sent by the text box, answered as the daemon answers a reflex. The
/// notices that the box opened or closed are answered and passed over.
fn said(ui: &mut Ui) -> String {
    loop {
        let (stream, _) = accept(&ui.daemon, &mut ui.child);
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        (&stream).write_all(b"{\"acting\":false}\n").unwrap();
        if !line.contains("\"composing\"") {
            return line.trim().to_string();
        }
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_typed_yes_that_answered_nothing_is_said() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    let (x, y) = at_bar(
        &c,
        until("the bar", || window(&c, root, "Highdive")),
        0,
        DROP_Y,
    );
    click(&c, root, x, y);
    let input = until("the text box", || window(&c, root, "Highdive input"));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("yes"));
    type_keys(&c, &[RETURN]);
    loop {
        let (stream, _) = accept(&ui.daemon, &mut ui.child);
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        (&stream).write_all(b"{\"answered\":false}\n").unwrap();
        if line.contains("\"say\"") {
            break;
        }
    }
    until("the reply", || window(&c, root, "Highdive reply"));
}

/// GNOME never draws an XWayland window again that shrank as it was hidden (mutter issue 5080), so every
/// later text box was invisible. No private X screen shows that, but it shows the order of the two.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_text_box_is_not_resized_as_it_closes() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    for end in [ESCAPE, RETURN] {
        let (x, y) = at_bar(
            &c,
            until("the bar", || window(&c, root, "Highdive")),
            0,
            DROP_Y,
        );
        click(&c, root, x, y);
        let input = until("the text box", || window(&c, root, "Highdive input"));
        let g = geometry(&c, input);
        click(&c, root, g.0 + 100, g.1 + 20);
        type_keys(&c, &text_keys(&"two lines ".repeat(8)));
        until("a second line", || (whole(&c, input).3 > g.3).then_some(()));
        pause(300);
        let tall = whole(&c, input).3;
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
        c.change_window_attributes(input, &watch)
            .unwrap()
            .check()
            .unwrap();
        // What the box did when it closed the last time is still queued.
        while c.poll_for_event().unwrap().is_some() {}
        type_keys(&c, &[end]);
        until("the box to close", || {
            while let Some(event) = c.poll_for_event().unwrap() {
                match event {
                    x11rb::protocol::Event::ConfigureNotify(e) if e.window == input => {
                        assert_eq!(e.height, tall, "resized while still shown, key {end:#x}");
                    }
                    x11rb::protocol::Event::UnmapNotify(e) if e.window == input => return Some(()),
                    _ => {}
                }
            }
            None
        });
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_text_box_takes_typed_requests_and_escape_closes_it_without_sending() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let open = |bar: Window| {
        // A click on the drop opens the box.
        let (x, y) = at_bar(&c, bar, 0, DROP_Y);
        click(&c, root, x, y);
        until("the text box", || window(&c, root, "Highdive input"))
    };

    let input = open(bar);
    let g = geometry(&c, input);
    // Without a window manager the pointer decides which window gets keys.
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("open the settings"));
    type_keys(&c, &[RETURN]);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","context":{"prompt":null,"stops":null,"typed":true},"text":"open the settings"}"#
    );
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });

    // The reflex words are typed the same way: the daemon, not the box, decides what they are.
    let input = open(until("the bar", || window(&c, root, "Highdive")));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("stop"));
    pause(400);
    let g = geometry(&c, input);
    click(&c, root, g.0 + g.2 as i16 - 24, g.1 + 24);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","context":{"prompt":null,"stops":null,"typed":true},"text":"stop"}"#
    );

    // A task that opens a window takes the keyboard: what was typed waits and can still be sent.
    let input = open(until("the bar", || window(&c, root, "Highdive")));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("make it red"));
    pause(400);
    c.set_input_focus(InputFocus::PARENT, root, x11rb::CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
    pause(400);
    assert_eq!(window(&c, root, "Highdive input"), Some(input));
    c.set_input_focus(InputFocus::PARENT, input, x11rb::CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &[RETURN]);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","context":{"prompt":null,"stops":null,"typed":true},"text":"make it red"}"#
    );
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });

    let input = open(until("the bar", || window(&c, root, "Highdive")));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("never sent"));
    type_keys(&c, &[ESCAPE]);
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    // Only notices of the box opening and closing arrived, and the last one releases the hold.
    ui.daemon.set_nonblocking(true).unwrap();
    let mut last = String::new();
    while let Ok((stream, _)) = ui.daemon.accept() {
        stream.set_nonblocking(false).unwrap();
        last.clear();
        BufReader::new(&stream).read_line(&mut last).unwrap();
        assert!(last.contains("\"composing\""), "nothing was sent: {last}");
    }
    assert_eq!(last.trim(), r#"{"command":"composing","open":false}"#);
}

const TAB: u32 = 0xff09;
const UP: u32 = 0xff52;
const DOWN: u32 = 0xff54;
const F8: u32 = 0xffc5;
const RIGHT: u32 = 0xff53;
const F9: u32 = 0xffc6;

/// The tools under the words, counted from the last one, and how many there are. Close is always last.
#[derive(Clone, Copy)]
struct Tool {
    from_last: i16,
    of: i16,
}
const fn tool(from_last: i16, of: i16) -> Tool {
    Tool { from_last, of }
}
impl Tool {
    fn off(self) -> i16 {
        (self.of * 30 - 2) / 2 - 14 - 30 * self.from_last
    }
}
/// Idle: microphone, keyboard, settings, close.
const MIC: Tool = tool(3, 4);
const SETTINGS: Tool = tool(1, 4);

/// Onto the drop, which brings the pill and its tools.
fn enter(c: &RustConnection, root: Window, bar: Window) {
    point_at(c, root, at_bar(c, bar, 0, DROP_Y));
    pause(900);
}

/// Rest the pointer on a button long enough for its hint.
fn hover_tool(c: &RustConnection, root: Window, bar: Window, on: Tool) {
    enter(c, root, bar);
    point_at(c, root, at_bar(c, bar, on.off(), TOOLS_Y));
    pause(900);
}

/// The tools show when the pointer comes near: then click one.
fn click_tool(c: &RustConnection, root: Window, bar: Window, on: Tool) {
    enter(c, root, bar);
    let (x, y) = at_bar(c, bar, on.off(), TOOLS_Y);
    click(c, root, x, y);
}

/// The middle of Stop, at the right end of the row of words. The box around the bar may reach further: it keeps
/// the room of the longest playful words.
fn stop_button(c: &RustConnection, bar: Window) -> (i16, i16) {
    let at = until("Stop", || stop_at(c, bar));
    (geometry(c, bar).0 + at as i16 + 3, whole(c, bar).1 + ROW_Y)
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn clicking_the_gear_reopens_settings_without_losing_the_bar() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    let (idle, placed) = (geometry(&c, bar), whole(&c, bar));
    for _ in 0..3 {
        click_tool(&c, root, bar, SETTINGS);
        // It grew for its buttons, and the window did not move: a moved window shows its old picture for a frame.
        assert!(geometry(&c, bar).2 > idle.2 + 40);
        assert_eq!(whole(&c, bar), placed);
        let page = until("gear opens settings", || {
            window(&c, root, "Highdive settings")
        });
        assert_eq!(window(&c, root, "Highdive"), Some(bar));
        let g = geometry(&c, page);
        click(&c, root, g.0 + 20, g.1 + 40);
        pause(300);
        type_keys(&c, &[ESCAPE]);
        until("close settings", || {
            window(&c, root, "Highdive settings")
                .is_none()
                .then_some(())
        });
        assert!(ui.child.try_wait().unwrap().is_none());
        c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
            .unwrap();
        c.flush().unwrap();
        until("the bar to fold again", || {
            (geometry(&c, bar).2 == idle.2).then_some(())
        });
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_right_click_on_the_bar_offers_settings_and_quit() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    let idle = geometry(&c, bar);
    let on_drop = at_bar(&c, bar, 0, DROP_Y);
    let right_click = || {
        press(&c, root, on_drop.0, on_drop.1, 3);
        pause(900);
        geometry(&c, bar)
    };
    let menu = right_click();
    assert!(menu.3 > idle.3 + 70, "the bar opened downward: {menu:?}");
    shoot(&c, root, menu, "menu");
    assert!(right_click().3 < menu.3 - 5, "a second one closes it");
    // Leaving closes it too: a bar without the focus sees no click elsewhere.
    right_click();
    point_at(&c, root, (5, 500));
    until("the menu to close", || {
        (geometry(&c, bar).3 < idle.3 + 10).then_some(())
    });
    let choose = |y: i16| {
        right_click();
        let (x, y) = at_bar(&c, bar, 0, y);
        click(&c, root, x, y);
    };
    choose(125);
    let page = until("Settings", || window(&c, root, "Highdive settings"));
    // With no window manager the newer window covers the menu.
    c.configure_window(page, &ConfigureWindowAux::new().y(400))
        .unwrap();
    // With Settings open, which refuses to close while Highdive runs.
    choose(159);
    let left = until("Highdive to quit", || ui.child.try_wait().unwrap());
    assert!(left.success());
}

/// What the bar asks the daemon as it ends.
fn asked_to_stop(ui: &mut Ui) {
    let (mut stream, _) = accept(&ui.daemon, &mut ui.child);
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), r#"{"command":"stop"}"#);
    stream.write_all(b"{\"status\":\"stopping\"}\n").unwrap();
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_close_button_stops_a_running_task_and_quits() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    // Wider than the idle bar, so that the window's edge is the bar's own.
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: r#"open_app {"name":"An application with a very long name indeed"}"#.into(),
    });
    let bar = until("the bar", || window(&c, root, "Highdive"));
    until("Stop at the right", || stop_shown(&c, bar).then_some(()));
    // While it runs the buttons wait for the pointer: keyboard and close.
    click_tool(&c, root, bar, tool(0, 2));
    asked_to_stop(&mut ui);
    let left = until("Highdive to quit", || ui.child.try_wait().unwrap());
    assert!(left.success());
}

/// Open the settings page the way `highdive settings` does and focus it: with no window manager the
/// pointer decides who gets keys.
fn open_settings(ui: &mut Ui, c: &RustConnection, root: Window) -> Window {
    ui.send(&VoiceEvent::Open {
        page: Page::Settings,
    });
    let page = until("the settings page", || window(c, root, "Highdive settings"));
    let g = geometry(c, page);
    // An empty spot of the page: the title row.
    click(c, root, g.0 + g.2 as i16 - 20, g.1 + 40);
    // What it asks for when it opens (keys, models, voices) decides which controls there are.
    pause(750);
    page
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_settings_page_saves_choices_by_keyboard_and_keeps_comments() {
    // The stub settles which downloads are offered, so the Tab order is the same on every machine.
    let (_dir, mut ui) = bar_with_stub(
        "# my setup\ndaily_spend_cap_cents = 5 # keep my cap\nsubtitle_color = '#ffffff'\nsubtitle_background = '#000000'\n",
        VOICE_STUB,
    );
    let (c, root, w, h) = connect();
    let page = open_settings(&mut ui, &c, root);
    let has = |ui: &Ui, what: &str, line: &str| {
        until(what, || ui.config_text().contains(line).then_some(()));
    };
    // The home page in order: Model, AI provider, Voice, Reply text. There: Night, Black (chosen), Sun and Paper,
    // then the size. A look is one readable pair, saved together.
    type_keys(&c, &[TAB, TAB, TAB, TAB, RETURN, TAB, TAB, TAB, TAB]);
    type_keys(&c, &text_keys(" "));
    has(&ui, "dark text", "subtitle_color = \"#161c26\"");
    has(&ui, "on white", "subtitle_background = \"#ffffff\"");
    type_keys(&c, &[TAB, UP]);
    has(&ui, "the new size", "subtitle_size = 26");
    // Back on the home page the row it came from has the focus. Past the shortcuts: pointer speed, Instant to Slow.
    type_keys(&c, &[ESCAPE, TAB, TAB, RETURN, TAB, RIGHT, RIGHT, RIGHT]);
    has(&ui, "the pointer speed", "pointer_speed = \"slow\"");
    // The page shows what was saved: the chosen part is the highlighted one.
    pause(300);
    let g = geometry(&c, page);
    let shot = screen(&c, root, w, h);
    assert!(
        count(&shot, w, g, [0xf2, 0xf4, 0xf8]) > 1200,
        "the choice is drawn selected"
    );
    // A shortcut is pressed, not spelled: Escape keeps the old one and does not leave the page.
    type_keys(&c, &[ESCAPE]);
    shift_tab(&c);
    type_keys(&c, &[RETURN, TAB, TAB, RETURN, ESCAPE, RETURN, F9]);
    has(&ui, "the shortcut", "type_hotkey = \"F9\"");
    // Then the pointer, Permissions, Custom instructions, Memory and "Ask before risky actions".
    type_keys(&c, &[ESCAPE, TAB, TAB, TAB, TAB, TAB]);
    type_keys(&c, &text_keys(" "));
    has(&ui, "full access", r#"approvals = "never""#);
    let saved = ui.config_text();
    assert!(
        saved.contains("# my setup\n")
            && saved.contains("daily_spend_cap_cents = 5 # keep my cap\n"),
        "the user's comments and layout stay:\n{saved}"
    );

    type_keys(&c, &[ESCAPE]);
    until("the page to close", || {
        window(&c, root, "Highdive settings")
            .is_none()
            .then_some(())
    });
    assert!(
        ui.child.try_wait().unwrap().is_none(),
        "the bar is still running"
    );
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_api_key_never_reaches_config_toml_even_when_the_keyring_is_missing() {
    let mut ui = Ui::start("engine = 'anthropic'\n");
    let (c, root, w, h) = connect();
    let page = open_settings(&mut ui, &c, root);
    let before = ui.config_text();
    // The page of the provider and key: the provider, then the key field and Connect. The keyring is asked first.
    pause(750);
    type_keys(&c, &[TAB, TAB, RETURN, TAB, TAB]);
    type_keys(&c, &text_keys("sk-ant-secret-123"));
    type_keys(&c, &[TAB]);
    type_keys(&c, &[RETURN]);
    // No Secret Service is on this bus: the page says so, and the key is nowhere on disk.
    let g = geometry(&c, page);
    until("the keyring complaint", || {
        let shot = screen(&c, root, w, h);
        (reddish(&shot, w, g) > 100).then_some(())
    });
    assert_eq!(ui.config_text(), before);
    assert!(!ui.config_text().contains("sk-ant"));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_model_id_of_a_key_engine_is_saved_from_its_field_and_a_key_is_not_written_with_it() {
    let mut ui = Ui::start("engine = 'compatible'\nbase_url = 'http://127.0.0.1:9/v1'\n");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    // Model, on the home page: "Try again" (nothing answers at the address), then the search field.
    // An ID that is not listed is still taken with Return.
    pause(2000);
    type_keys(&c, &[TAB, RETURN, TAB, TAB]);
    type_keys(&c, &text_keys("google/gemini-2.5-flash"));
    type_keys(&c, &[RETURN]);
    until("the model in config.toml", || {
        ui.config_text()
            .contains(r#"model = "google/gemini-2.5-flash""#)
            .then_some(())
    });
    assert!(ui.config_text().contains("engine = 'compatible'"));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn switching_provider_needs_no_other_switch_and_clears_the_saved_model() {
    let mut ui = Ui::start("engine = 'openai'\nmodel = 'gpt-x'\n");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    // AI provider and key, "Change provider", then the first one listed.
    type_keys(&c, &[TAB, TAB, RETURN, TAB, RETURN, TAB, RETURN]);
    until("the provider switch", || {
        let saved = ui.config_text();
        (saved.contains(r#"engine = "codex""#) && saved.contains(r#"model = """#)).then_some(())
    });
}

/// A `highdive` for the settings pages: two models, and a language that has all it needs.
const PAGES_STUB: &str = r#"#!/bin/sh
case "$*" in
"setup voice languages --json")
    cat <<EOF
{"setting":"","language":"en","auto":true,"unserved":null,
 "languages":[{"code":"en","name":"English","native":"English","reflexes":true,
   "voice":{"published":true,"installed":true,"bytes":1}}],
 "whisper":{"model":"base","sizes":[{"size":"base","installed":true,"bytes":0}],"program":{"bytes":0,"error":null},"error":null},
 "local":{"suggested":{"id":"base","name":"Whisper base","bytes":0,"installed":true,"path":"base"},"gguf":{"engine_bytes":0},"retired":false}}
EOF
    ;;
"setup voice found --json") echo '{"found":[]}' ;;
models*) printf 'gpt-alpha\ngpt-beta\n' ;;
"setup controls") echo on ;;
*) exit 1 ;;
esac
"#;

/// Where the home page's first row, Model, is.
fn click_model(c: &RustConnection, root: Window, page: Window) {
    let g = geometry(c, page);
    click(c, root, g.0 + 200, g.1 + 126);
    pause(900);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn model_on_the_home_page_opens_the_list_and_back_returns_where_it_was_opened() {
    let (_dir, mut ui) = bar_with_stub("engine = \"codex\"\n", PAGES_STUB);
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    click_model(&c, root, page);
    // The thinking, then the list: Recommended (chosen), gpt-alpha, gpt-beta.
    type_keys(&c, &[TAB, TAB, DOWN, DOWN, RETURN]);
    saved(&ui, r#"model = "gpt-beta""#);
    pause(900);
    // Picking went back to the home page: one Escape more closes the window.
    type_keys(&c, &[ESCAPE]);
    closed(&c, root);
    // From the page of the provider and key, Back returns there, then home, then closes.
    open_settings(&mut ui, &c, root);
    type_keys(&c, &[TAB, TAB, RETURN, TAB, TAB, RETURN]);
    pause(600);
    for _ in 0..2 {
        type_keys(&c, &[ESCAPE]);
        pause(600);
        assert!(window(&c, root, "Highdive settings").is_some());
    }
    type_keys(&c, &[ESCAPE]);
    closed(&c, root);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn the_end_of_the_model_list_leads_to_another_provider_by_keyboard() {
    let (_dir, mut ui) = bar_with_stub("engine = \"codex\"\n", PAGES_STUB);
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    type_keys(&c, &[TAB, RETURN]);
    pause(600);
    // The last stop of the page is "Change provider".
    shift_tab(&c);
    type_keys(&c, &[RETURN]);
    pause(600);
    type_keys(&c, &[TAB, TAB, TAB, TAB, RETURN]);
    saved(&ui, r#"engine = "openai""#);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn hold_to_talk_is_one_setting_on_two_pages() {
    let (_dir, mut ui) = bar_with_stub("voice_model = \"whisper\"\n", PAGES_STUB);
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    // Keyboard shortcuts is the fifth row; Hold to talk comes first there.
    type_keys(&c, &[TAB, TAB, TAB, TAB, TAB, RETURN, TAB, RETURN, F9]);
    saved(&ui, r#"talk_hotkey = "F9""#);
    // Voice and microphone, two rows up: Off, On this computer, the speech model, Deepgram, Astra, then
    // the same key, which can be recorded again here.
    type_keys(&c, &[ESCAPE]);
    shift_tab(&c);
    shift_tab(&c);
    type_keys(&c, &[RETURN]);
    pause(600);
    shoot_page(&c, root, page, "hold-to-talk-on-voice");
    type_keys(&c, &[TAB, TAB, TAB, TAB, TAB, TAB, RETURN, F8]);
    saved(&ui, r#"talk_hotkey = "F8""#);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_new_install_has_no_provider_until_one_is_picked() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    pause(500);
    assert!(ui.config_text().is_empty(), "opening chooses nothing");
    // Without a provider, Model leads straight to the providers. The fourth one.
    type_keys(&c, &[TAB, RETURN, TAB, TAB, TAB, TAB, RETURN]);
    until("the picked provider", || {
        ui.config_text()
            .contains(r#"engine = "openai""#)
            .then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_daily_spend_cap_is_entered_in_dollars_and_saved_in_cents() {
    let mut ui = Ui::start("engine = 'compatible'\nbase_url = 'https://highdive.invalid/v1'\n");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    // The home page: its nine rows, "Ask before risky actions", then the switch of the limit, off on a new
    // install, and its field. Tab out saves.
    pause(2000);
    type_keys(&c, &[TAB; 11]);
    type_keys(&c, &text_keys(" "));
    until("a limit, once turned on", || {
        ui.config_text()
            .contains("daily_spend_cap_cents = 500")
            .then_some(())
    });
    pause(500);
    type_keys(&c, &[TAB]);
    // The field displays the saved cap (5.00), which must be replaced rather than appended to.
    type_keys(&c, &[0xff50, 0xffff, 0xffff, 0xffff, 0xffff]); // Home, then Delete.
    type_keys(&c, &text_keys("12.50"));
    type_keys(&c, &[TAB]);
    until("the cap in cents", || {
        ui.config_text()
            .contains("daily_spend_cap_cents = 1250")
            .then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_type_shortcut_opens_the_text_box_from_idle() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    until("the bar, on screen while idle", || {
        window(&c, root, "Highdive")
    });
    ui.send(&VoiceEvent::Open { page: Page::Text });
    let input = until("the text box", || window(&c, root, "Highdive input"));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("open settings"));
    type_keys(&c, &[RETURN]);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","context":{"prompt":null,"stops":null,"typed":true},"text":"open settings"}"#
    );
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_open_text_box_outlasts_whatever_the_task_does() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let open = || window(&c, root, "Highdive input");
    let focus = |on: Window| {
        c.set_input_focus(InputFocus::PARENT, on, x11rb::CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
    };
    let status = |ui: &mut Ui, state: &str, text: &str| {
        ui.send(&VoiceEvent::Status {
            state: state.into(),
            text: text.into(),
        });
        pause(250);
    };
    // A double-click opens it as a click does.
    let (x, y) = at_bar(&c, bar, 0, DROP_Y);
    for _ in 0..2 {
        click(&c, root, x, y);
        pause(60);
    }
    let input = until("the text box", open);
    focus(input);
    pause(300);
    for (state, text) in [
        ("working", "open_app {\"name\":\"Pinta\"}"),
        ("stopped", ""),
        ("working", ""),
        ("done", "Done."),
        ("model", ""),
        ("failed", "That did not work."),
        ("working", ""),
        ("question", "Which one?"),
        ("working", ""),
        ("paused", "Say continue."),
        ("stopped", ""),
    ] {
        status(&mut ui, state, text);
        assert_eq!(open(), Some(input), "gone after {state}");
    }
    // The app the stopped task had opened comes up, and the user goes back to the box.
    focus(root);
    pause(1500);
    assert_eq!(open(), Some(input), "gone with the keyboard");
    focus(input);
    pause(5500);
    assert_eq!(open(), Some(input), "gone though the keyboard came back");
    // Left alone and empty it goes.
    focus(root);
    until("the box to close", || open().is_none().then_some(()));
}

/// Clicks, keys and events in no sensible order: the bar stays, says nothing went wrong in it, and still takes a
/// request afterwards. A failure names its seed.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_bar_survives_clicks_keys_and_events_in_any_order() {
    use std::os::unix::fs::PermissionsExt;
    let seeds = std::env::var("HIGHDIVE_SEEDS").map_or(2, |n| n.parse().unwrap());
    for seed in 1..=seeds {
        println!("seed {seed}");
        let dir = tempfile::tempdir().unwrap();
        let (errors, script) = (dir.path().join("errors"), dir.path().join("bar"));
        let run = format!(
            "#!/bin/sh\nexec '{}' 2>'{}'\n",
            ui_binary().display(),
            errors.display()
        );
        std::fs::write(&script, run).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut ui = Ui::start_binary("", &[], script);
        let (c, root, _, _) = connect();
        until("the bar", || window(&c, root, "Highdive"));
        // The daemon's side of what the bar sends.
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (listener, lines) = (ui.daemon.try_clone().unwrap(), heard.clone());
        listener.set_nonblocking(false).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let _ = (&stream).write_all(b"{\"acting\":false}\n");
                lines.lock().unwrap().push(line);
            }
        });
        let mut state = seed as u64 * 7919;
        let mut any = |n: usize| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as usize % n
        };
        let states = [
            "working",
            "model",
            "capturing",
            "checking",
            "recovering",
            "waiting",
            "administrator",
            "paused",
            "stopped",
            "failed",
            "done",
            "partial",
            "question",
            "queued",
            "unqueued",
            "steer",
            "answer",
            "busy",
        ];
        let lives = [
            "ready",
            "connecting",
            "listening",
            "speaking",
            "working",
            "waiting",
            "ended",
        ];
        let texts = [
            "",
            "Done.",
            "open_app {\"name\":\"Pinta\"}",
            "plan {\"steps\":[\"a\",\"b\"],\"current\":2}",
            "مرحبا كيف الحال",
            "A longer reply that needs more than one line, to be read while something else goes on.",
        ];
        let mut done = Vec::new();
        for _ in 0..150 {
            let text = texts[any(texts.len())].to_string();
            let what = any(14);
            let event = match what {
                0..=3 => Some(VoiceEvent::Status {
                    state: states[any(states.len())].into(),
                    text,
                }),
                4 => Some(VoiceEvent::Approval {
                    id: any(3) as u64,
                    text: "Press Send".into(),
                }),
                5 => Some(VoiceEvent::Live {
                    state: lives[any(lives.len())].into(),
                    text,
                    hears: any(2) == 0,
                    screen: any(2) == 0,
                }),
                6 => Some(match any(6) {
                    0 => VoiceEvent::Listening,
                    1 => VoiceEvent::Push { down: any(2) == 0 },
                    2 => VoiceEvent::Level {
                        percent: any(101) as u8,
                    },
                    3 => VoiceEvent::Heard {
                        text,
                        done: any(2) == 0,
                    },
                    4 => VoiceEvent::Retry { text },
                    _ => VoiceEvent::Speaking {
                        active: any(2) == 0,
                    },
                }),
                7 => Some(VoiceEvent::Open { page: Page::Text }),
                _ => None,
            };
            if let Some(event) = event {
                done.push(serde_json::to_string(&event).unwrap());
                let line = serde_json::to_string(&event).unwrap() + "\n";
                if ui
                    .subscriber
                    .as_mut()
                    .unwrap()
                    .write_all(line.as_bytes())
                    .is_err()
                {
                    // It is closing: why is read below.
                    until("the bar to end", || ui.child.try_wait().unwrap());
                }
            } else {
                match what {
                    8..=10 => {
                        // Anywhere on the drop, the words or the tools; X ends Highdive, which is allowed for.
                        let Some(bar) = window(&c, root, "Highdive") else {
                            continue;
                        };
                        let y = [DROP_Y, ROW_Y, ROW_Y, TOOLS_Y][any(4)];
                        let off = any(161) as i16 - 80;
                        let (x, y) = at_bar(&c, bar, off, y);
                        done.push(format!("click {off} at {y}"));
                        for _ in 0..1 + any(2) {
                            click(&c, root, x, y);
                        }
                    }
                    11 => {
                        done.push("keys".into());
                        type_keys(&c, &text_keys("hi there"));
                    }
                    12 => {
                        done.push("escape".into());
                        type_keys(&c, &[ESCAPE]);
                    }
                    _ => {
                        let on = window(&c, root, "Highdive input")
                            .filter(|_| any(2) == 0)
                            .unwrap_or(root);
                        done.push("focus".into());
                        let _ = c
                            .set_input_focus(InputFocus::PARENT, on, x11rb::CURRENT_TIME)
                            .unwrap()
                            .check();
                    }
                }
            }
            pause(20 + any(120) as u64);
            if let Some(ended) = ui.child.try_wait().unwrap() {
                // X, which moves as the bar grows. The rest of this order is lost; anything else is a crash.
                let said = std::fs::read_to_string(&errors).unwrap();
                assert!(
                    ended.success() && said.contains("highdive: closed by the user"),
                    "seed {seed}: the bar ended ({ended:?}) after {done:#?}"
                );
                break;
            }
        }
        let wrong: Vec<_> = std::fs::read_to_string(&errors)
            .unwrap()
            .lines()
            .filter(|l| {
                l.contains("Error:") && l.contains(".qml")
                    || l.contains("Binding loop")
                    || l.contains("Unable to assign")
            })
            .map(str::to_owned)
            .collect();
        assert!(wrong.is_empty(), "seed {seed}: {wrong:#?} after {done:#?}");
        if ui.child.try_wait().unwrap().is_some() {
            continue;
        }
        // Back to rest, and a request goes through.
        ui.send(&VoiceEvent::Approval {
            id: 0,
            text: String::new(),
        });
        ui.send(&VoiceEvent::Live {
            state: "ended".into(),
            text: String::new(),
            hears: false,
            screen: false,
        });
        ui.send(&VoiceEvent::Status {
            state: "stopped".into(),
            text: String::new(),
        });
        pause(600);
        if window(&c, root, "Highdive input").is_none() {
            ui.send(&VoiceEvent::Open { page: Page::Text });
        }
        let input = until("the text box", || window(&c, root, "Highdive input"));
        let g = geometry(&c, input);
        click(&c, root, g.0 + 100, g.1 + 20);
        type_keys(&c, &text_keys("last words"));
        type_keys(&c, &[RETURN]);
        until("the request", || {
            heard
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("last words"))
                .then_some(())
        });
    }
}

/// The overlay and the settings page share the daemon's stream with the bar but not its three `gsettings` reads.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn only_the_bar_reads_the_desktops_look() {
    use std::os::unix::fs::PermissionsExt;
    let tools = tempfile::tempdir().unwrap();
    let log = tools.path().join("reads");
    let script = tools.path().join("gsettings");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho \"$*\" >> {}\necho 1.0\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        tools.path().display(),
        std::env::var("PATH").unwrap()
    );
    let _ui = Ui::start_with("", &[("PATH", &path)]);
    let reads = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    until("the bar's three reads", || (reads() >= 3).then_some(()));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(reads(), 3, "the overlay or the settings page read it too");
}

fn asked(ui: &mut Ui, reply: &str) -> String {
    let (stream, _) = accept(&ui.daemon, &mut ui.child);
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    (&stream).write_all(reply.as_bytes()).unwrap();
    line.trim().to_string()
}

/// How many pixels of this colour the bar window shows inside the given area (relative to its corner).
fn painted(c: &RustConnection, bar: Window, area: (i16, i16, u16, u16), rgb: [u8; 3]) -> usize {
    let (width, height, bgr) = pixels(c, bar);
    let (x, y, w, h) = area;
    (x..(x + w as i16).min(width as i16))
        .flat_map(|px| {
            (y..(y + h as i16).min(height as i16)).map(move |py| (px as usize, py as usize))
        })
        .filter(|&(px, py)| about(pixel(&bgr, width, px, py), rgb))
        .count()
}

/// The orb is a soft gradient: a colour is "about" this one.
fn about(p: [u8; 3], rgb: [u8; 3]) -> bool {
    p.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 12)
}

/// The part of the bar window that takes clicks: its width, height and pixels.
fn pixels(c: &RustConnection, bar: Window) -> (u16, u16, Vec<u8>) {
    let (g, image) = until("stable image bounds", || {
        let (g, all) = (geometry(c, bar), whole(c, bar));
        match c
            .get_image(
                ImageFormat::Z_PIXMAP,
                bar,
                g.0 - all.0,
                g.1 - all.1,
                g.2,
                g.3,
                !0,
            )
            .unwrap()
            .reply()
        {
            Ok(image) => Some((g, image)),
            Err(_) if geometry(c, bar) != g => None,
            Err(e) => panic!("read bar pixels: {e}"),
        }
    });
    let bgr: Vec<u8> = image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    (g.2, g.3, bgr)
}

const TEXT: [u8; 3] = [0xf5, 0xf8, 0xff];
/// The level bars, in the state's own colour.
const BLUE: [u8; 3] = [0x78, 0xc0, 0xff];
/// The pill's edge: the state's colour, toned down.
const AMBER: [u8; 3] = [157, 116, 66];
const RED: [u8; 3] = [157, 68, 75];
const GREEN: [u8; 3] = [81, 155, 129];
/// All of the bar there can be.
const ALL: (i16, i16, u16, u16) = (0, 0, 900, 500);
/// A filled button.
const STRONG: [u8; 3] = [0xf2, 0xf4, 0xf8];

/// Where the white square of Stop begins, in its grey disc at the right: from the left of the box in use.
fn stop_at(c: &RustConnection, bar: Window) -> Option<usize> {
    let (width, height, bgr) = pixels(c, bar);
    let is = |x: usize, y: usize, rgb| about(pixel(&bgr, width, x, y), rgb);
    let square = |x: usize, y: usize| {
        (0..6).all(|dx| (0..6).all(|dy| is(x + dx, y + dy, [0xf2, 0xf4, 0xf8])))
            // Red under the pointer.
            && (is(x - 5, y + 3, [0x26, 0x2a, 0x33]) || is(x - 5, y + 3, [0xff, 0x5a, 0x5f]))
    };
    // Only in the row of words, at normal or large text: the microphone's button under it is white too.
    let top = whole(c, bar).1 - geometry(c, bar).1;
    [ROW_Y, ROW_Y * 3 / 2].into_iter().find_map(|y| {
        let row = (top + y).max(8) as usize;
        let rows = row - 8..(row + 8).min(usize::from(height).saturating_sub(8));
        (usize::from(width / 2)..usize::from(width).saturating_sub(8))
            .find(|&x| rows.clone().any(|y| square(x, y)))
    })
}

fn stop_shown(c: &RustConnection, bar: Window) -> bool {
    stop_at(c, bar).is_some()
}

/// How far Stop is from the middle: it stands right behind the words.
fn reach(c: &RustConnection, bar: Window) -> usize {
    until("Stop", || stop_at(c, bar)) - usize::from(geometry(c, bar).2 / 2)
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_bar_follows_voice_agent_and_reply_state_by_state() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    let bar = until("idle bar", || window(&c, root, "Highdive"));
    // Idle is one small body with its buttons (44 high, with room for its light), below the panel and centred.
    pause(700);
    let g = geometry(&c, bar);
    assert!(g.2 < 80 && g.3 < 80, "idle is only the drop: {g:?}");
    assert!(
        g.1 >= PANEL as i16 + 8,
        "the bar sits below the panel, not on it: y = {}",
        g.1
    );

    let start = Instant::now();
    ui.send(&VoiceEvent::Push { down: true });
    until("the pill", || (geometry(&c, bar).3 > g.3).then_some(()));
    let elapsed = start.elapsed();
    eprintln!("push event to Listening {elapsed:?}");
    assert!(elapsed < Duration::from_millis(150));
    pause(600);
    let quiet = painted(&c, bar, ALL, BLUE);
    for _ in 0..22 {
        ui.send(&VoiceEvent::Level { percent: 90 });
        pause(10);
    }
    until("taller bars", || {
        (painted(&c, bar, ALL, BLUE) > quiet + 40).then_some(())
    });

    until("the word Listening", || {
        (painted(&c, bar, (0, 70, 400, 60), TEXT) > 60).then_some(())
    });
    let listening = reach(&c, bar);
    ui.send(&VoiceEvent::Push { down: false });
    ui.send(&VoiceEvent::Heard {
        text: "open settings and turn on dark mode for me".into(),
        done: false,
    });
    pause(900);
    // The user knows what they said: the pill does not repeat it.
    let request = reach(&c, bar);
    assert!(
        request < listening + 40,
        "the bar repeats the request: {request} {listening}"
    );

    // Stop remains visible past the silence timeout for a slow first response.
    pause(5200);
    assert!(stop_shown(&c, bar));
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: r#"plan {"steps":["Open the settings window","Dark mode"],"current":1}"#.into(),
    });
    pause(900);
    let long = reach(&c, bar);
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: r#"plan {"steps":["Open the settings window","Dark mode"],"current":2}"#.into(),
    });
    pause(900);
    let step = reach(&c, bar);
    assert!(
        step + 30 < long,
        "the bar kept the room of longer words: {step} {long}"
    );

    // The local check, capture, provider wait and a click all keep Stop and the words.
    for (state, text) in [
        ("checking", ""),
        ("capturing", ""),
        ("model", ""),
        ("working", "click {}"),
    ] {
        ui.send(&VoiceEvent::Status {
            state: state.into(),
            text: text.into(),
        });
        pause(600);
        assert!(reach(&c, bar).abs_diff(step) <= 2, "{state} moved the bar");
    }

    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: r#"open_app {"name":"Discord"}"#.into(),
    });
    until("Stop", || stop_shown(&c, bar).then_some(()));
    ui.send(&VoiceEvent::Status {
        state: "paused".into(),
        text: "Paused. Say continue.".into(),
    });
    until("amber", || {
        (painted(&c, bar, ALL, AMBER) > 30).then_some(())
    });
    ui.send(&VoiceEvent::Status {
        state: "failed".into(),
        text: "Could not find the Save button.".into(),
    });
    until("red", || (painted(&c, bar, ALL, RED) > 30).then_some(()));
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Opened the settings.".into(),
    });
    until("green", || {
        (painted(&c, bar, ALL, GREEN) > 30).then_some(())
    });
    // The tick goes after two seconds.
    until("the tick to go", || {
        (painted(&c, bar, ALL, GREEN) < 10).then_some(())
    });
    let _ = &ui.daemon;
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_approval_names_the_action_ignores_clicks_at_first_and_answers_once() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    ui.send(&VoiceEvent::Approval {
        id: 7,
        text: "Send \"over budget\" to Sam in Discord".into(),
    });
    let bar = until("the sheet", || {
        let w = window(&c, root, "Highdive")?;
        (geometry(&c, w).3 > 100).then_some(w)
    });
    let g = geometry(&c, bar);
    // Two equal buttons in the last row: the way out first (left), Allow right of it.
    let right = g.2 as i16 / 2 + 60;
    let allow = (g.0 + right, g.1 + g.3 as i16 - 28);
    // Settled, but not yet armed: a click at once is not an answer.
    ui.daemon.set_nonblocking(true).unwrap();
    let early = Instant::now();
    click(&c, root, allow.0, allow.1);
    pause(150);
    assert!(
        early.elapsed() < Duration::from_millis(400),
        "the test was too slow to prove it"
    );
    assert!(ui.daemon.accept().is_err(), "a click at once is ignored");
    pause(500);
    // The buttons sit in the last rows: find Allow by its white fill.
    let g = geometry(&c, bar);
    let spot = (0..g.3 as i16)
        .rev()
        .find(|&y| painted(&c, bar, (right, y, 1, 1), TEXT) == 1)
        .expect("the Allow button");
    click(&c, root, g.0 + right, g.1 + spot - 10);
    ui.daemon.set_nonblocking(false).unwrap();
    assert_eq!(
        asked(&mut ui, "{\"answered\":true}\n"),
        r#"{"command":"approve","id":7,"yes":true}"#
    );
    until("the prompt to go", || {
        (geometry(&c, bar).3 < 150).then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn bar_layout_follows_desktop_text_size_and_high_contrast() {
    let (c, root, _, _) = connect();

    // An unsupported RTL desktop locale does not switch the English interface.
    let mut ui = Ui::start_with("", &[("LANG", "he_IL.UTF-8"), ("LC_ALL", "he_IL.UTF-8")]);
    ui.send(&VoiceEvent::Listening);
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: "click {}".into(),
    });
    let bar = until("the bar", || window(&c, root, "Highdive"));
    until("Stop at the right", || stop_shown(&c, bar).then_some(()));
    assert!(painted(&c, bar, (0, 0, 40, 40), TEXT) < 100);
    drop(ui);

    // The desktop asks for bigger text and high contrast: the pill grows, and is black with a white edge.
    let mut ui = Ui::with_appearance("1.5", "true");
    ui.send(&VoiceEvent::Listening);
    ui.send(&VoiceEvent::Push { down: true });
    let bar = until("the bar", || window(&c, root, "Highdive"));
    until("a taller bar", || {
        (geometry(&c, bar).3 >= 100).then_some(())
    });
    pause(500);
    assert!(painted(&c, bar, ALL, [0, 0, 0]) > 2000, "black");
    assert!(painted(&c, bar, ALL, [255, 255, 255]) > 100, "a white edge");
    let _ = &mut ui;
}

fn backdrop(c: &RustConnection, root: Window, w: u16, h: u16) {
    let paint = |x: i16, y: i16, w: u16, h: u16, rgb: u32| {
        let id = c.generate_id().unwrap();
        c.create_window(
            0,
            id,
            root,
            x,
            y,
            w,
            h,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(rgb)
                .override_redirect(1),
        )
        .unwrap();
        c.map_window(id).unwrap();
    };
    c.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().background_pixel(0x0d1017),
    )
    .unwrap();
    c.clear_area(false, root, 0, 0, w, h).unwrap();
    paint(0, 0, w, PANEL as u16, 0x000000);
    paint(w as i16 / 2 - 420, 140, 840, h - 200, 0xe9ecf2);
    c.flush().unwrap();
}

/// The part of the screen with the bar, as a PNG, in the folder the PR keeps its pictures in when
/// HIGHDIVE_SHOTS is set to it. The page is checked either way: a shot that is one flat colour is a failure.
fn shoot(c: &RustConnection, root: Window, area: (i16, i16, u16, u16), name: &str) {
    let (w, h) = {
        let g = geometry(c, root);
        (g.2, g.3)
    };
    let (x0, y0) = (area.0.max(0) as usize, area.1.max(0) as usize);
    let (cw, ch) = (
        (area.2 as usize).min(w as usize - x0),
        (area.3 as usize).min(h as usize - y0),
    );
    let mut rgb = Vec::with_capacity(cw * ch * 3);
    // A busy machine shows a window before it has drawn in it.
    let drawn = Instant::now() + Duration::from_secs(10);
    loop {
        let bgr = screen(c, root, w, h);
        rgb.clear();
        for y in y0..y0 + ch {
            for x in x0..x0 + cw {
                rgb.extend(pixel(&bgr, w, x, y));
            }
        }
        if rgb.chunks(3).any(|p| p != &rgb[..3]) {
            break;
        }
        assert!(Instant::now() < drawn, "{name} is one flat colour");
        std::thread::sleep(Duration::from_millis(50));
    }
    let Some(dir) = std::env::var_os("HIGHDIVE_SHOTS") else {
        return;
    };
    let path = PathBuf::from(dir).join(format!("{name}.png"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), cw as u32, ch as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgb)
        .unwrap();
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn every_state_of_the_bar_is_drawn_below_the_panel() {
    let reply = "Opened Discord and sent your message to Sam.";
    let confirmation = "Send \"I am running late, start without me\" to Sam in Discord";
    let _screen = lock_screen();
    OWNED.set(true);
    let (c, root, w, h) = connect();
    backdrop(&c, root, w, h);
    {
        let mut ui = Ui::start("");
        let say = |ui: &mut Ui, state: &str, text: &str| {
            ui.send(&VoiceEvent::Status {
                state: state.into(),
                text: text.into(),
            })
        };
        ui.send(&VoiceEvent::Listening);
        let bar = until("the bar", || window(&c, root, "Highdive"));
        // Everything near the bar and the panel above it, so the picture shows where it sits.
        let shot = |name: &str| {
            let g = geometry(&c, bar);
            assert!(g.1 >= PANEL as i16, "{name}: y = {}", g.1);
            let area = (g.0 - 40, 0, g.2 + 80, (g.1 + g.3 as i16 + 70) as u16);
            shoot(&c, root, area, &format!("en/{name}"));
        };
        pause(700);
        shot("01-idle");
        hover_tool(&c, root, bar, tool(0, 4));
        shot("01-idle-hint");
        c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
            .unwrap();
        c.flush().unwrap();
        pause(700);

        ui.send(&VoiceEvent::Push { down: true });
        for level in [
            12, 30, 55, 80, 45, 70, 90, 60, 35, 65, 85, 50, 25, 40, 75, 55, 30, 60, 45, 20, 35, 50,
        ] {
            ui.send(&VoiceEvent::Level { percent: level });
            pause(15);
        }
        pause(500);
        shot("02-listening");
        hover_tool(&c, root, bar, tool(0, 1));
        shot("03-listening-hover");
        c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
            .unwrap();
        c.flush().unwrap();
        pause(700);

        ui.send(&VoiceEvent::Push { down: false });
        ui.send(&VoiceEvent::Heard {
            text: "open discord and tell Sam I am late".into(),
            done: false,
        });
        pause(500);
        shot("04-thinking");

        let steps = [
            "Open Discord",
            "Find the conversation",
            "Review the message",
        ];
        let plan = serde_json::json!({"steps": steps, "current": 1});
        say(&mut ui, "working", &format!("plan {plan}"));
        pause(450);
        shot("04-plan");
        say(&mut ui, "working", r#"open_app {"name":"Discord"}"#);
        ui.send(&VoiceEvent::Annotate {
            shapes: vec![
                Shape::Circle {
                    x: 600,
                    y: 320,
                    w: 80,
                    h: 36,
                },
                Shape::Text {
                    x: 700,
                    y: 326,
                    text: "Click Send".into(),
                },
            ],
            seconds: 20,
        });
        pause(900);
        shot("05-acting");
        hover_tool(&c, root, bar, tool(0, 2));
        shot("05-acting-hover");
        c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
            .unwrap();
        c.flush().unwrap();
        pause(700);
        say(&mut ui, "checking", "");
        pause(450);
        shot("05-checking");
        let marker = until("the marker", || window(&c, root, "Highdive overlay"));
        let m = geometry(&c, marker);
        shoot(
            &c,
            root,
            (m.0 - 40, m.1 - 40, m.2 + 80, m.3 + 80),
            "en/06-agent-marker",
        );
        ui.send(&VoiceEvent::Annotate {
            shapes: vec![],
            seconds: 0,
        });

        say(&mut ui, "paused", "Paused. Say continue.");
        pause(700);
        shot("07-paused");
        hover_tool(&c, root, bar, tool(0, 1));
        shot("07-paused-hover");
        c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
            .unwrap();
        c.flush().unwrap();
        pause(700);
        say(&mut ui, "failed", "Could not find the Save button.");
        pause(700);
        shot("08-error");
        say(&mut ui, "done", reply);
        pause(700);
        shot("09-done");
        ui.send(&VoiceEvent::Speaking { active: true });
        for level in 0..8 {
            let _ = level;
            pause(100);
        }
        shot("10-speaking");
        ui.send(&VoiceEvent::Speaking { active: false });
        pause(700);
        shot("11-reply");

        ui.send(&VoiceEvent::Approval {
            id: 1,
            text: confirmation.into(),
        });
        pause(900);
        shot("12-approval");
        ui.send(&VoiceEvent::Approval {
            id: 0,
            text: String::new(),
        });
        pause(600);

        ui.send(&VoiceEvent::Open { page: Page::Text });
        until("the text box", || window(&c, root, "Highdive input"));
        pause(600);
        shot("13-typing");
        let input = window(&c, root, "Highdive input").unwrap();
        let g = geometry(&c, input);
        click(&c, root, g.0 + 100, g.1 + 20);
        type_keys(&c, &[ESCAPE]);
        until("the box to close", || {
            window(&c, root, "Highdive input").is_none().then_some(())
        });
        drop(ui);
    }

    let mut ui = Ui::with_appearance("1.5", "true");
    ui.send(&VoiceEvent::Listening);
    ui.send(&VoiceEvent::Push { down: true });
    let bar = until("the bar", || window(&c, root, "Highdive"));
    until("larger text", || (geometry(&c, bar).3 >= 100).then_some(()));
    ui.send(&VoiceEvent::Approval {
        id: 1,
        text: confirmation.into(),
    });
    pause(1200);
    let g = geometry(&c, bar);
    shoot(
        &c,
        root,
        (g.0 - 40, 0, g.2 + 80, (g.1 + g.3 as i16 + 30) as u16),
        "en/14-high-contrast-large-text-approval",
    );
}

fn bar_with_stub_listener(config: &str) -> (tempfile::TempDir, Ui) {
    bar_with_stub(
        config,
        r#"#!/bin/sh
[ "$*" = "listen --bar" ] || exit 1
touch "$XDG_RUNTIME_DIR/started"
echo >> "$XDG_RUNTIME_DIR/starts"
while read -r line; do echo "$line" >> "$XDG_RUNTIME_DIR/lines"; done
touch "$XDG_RUNTIME_DIR/stopped"
"#,
    )
}

/// So that a Gemini model can be chosen with no keyring.
const GEMINI_KEY: (&str, &str) = ("GEMINI_API_KEY", "not-a-key");

/// The real bar beside a `highdive` that is `script`.
fn bar_with_stub(config: &str, script: &str) -> (tempfile::TempDir, Ui) {
    bar_with_stub_seen(config, script, None)
}

/// The same with these desktop settings, as `Ui::with_appearance` writes them.
fn bar_with_stub_seen(
    config: &str,
    script: &str,
    appearance: Option<&str>,
) -> (tempfile::TempDir, Ui) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("highdive-ui");
    std::fs::copy(ui_binary(), &binary).unwrap();
    let listener = dir.path().join("highdive");
    std::fs::write(&listener, script).unwrap();
    std::fs::set_permissions(listener, std::fs::Permissions::from_mode(0o700)).unwrap();
    let env: &[_] = match appearance {
        Some(_) => &[("GSETTINGS_BACKEND", "keyfile"), GEMINI_KEY],
        None => &[GEMINI_KEY],
    };
    let ui = Ui::launch(Some(config), env, binary, appearance);
    (dir, ui)
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn microphone_without_a_model_opens_settings_without_starting_a_listener() {
    let (_dir, ui) = bar_with_stub_listener("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    click_tool(&c, root, bar, MIC);
    until("the voice setup to open", || {
        window(&c, root, "Highdive settings")
    });
    assert!(!ui._runtime.path().join("started").exists());
    assert!(ui.config_text().is_empty());
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn the_listener_idles_and_the_mic_button_only_opens_and_closes_it() {
    let (_dir, ui) = bar_with_stub_listener("voice_model = \"medium\"\n");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let mark = |name| ui._runtime.path().join(name).exists();
    until("the idle listener", || mark("started").then_some(()));
    pause(750);
    assert!(!mark("lines"));
    let toggle = || click_tool(&c, root, bar, MIC);
    let lines = ui._runtime.path().join("lines");
    let said = move || std::fs::read_to_string(&lines).unwrap_or_default();
    toggle();
    until("the mic to open", || (said() == "open\n").then_some(()));
    pause(750);
    toggle();
    until("the mic to close", || {
        (said() == "open\nclose\n").then_some(())
    });
    assert!(!mark("stopped"));
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn a_crashing_listener_is_restarted_once() {
    let (_dir, ui) = bar_with_stub(
        "voice_model = \"medium\"\n",
        "#!/bin/sh\n[ \"$*\" = \"listen --bar\" ] && echo >> \"$XDG_RUNTIME_DIR/starts\"\nexit 1\n",
    );
    let starts = ui._runtime.path().join("starts");
    let started = move || std::fs::read_to_string(&starts).map_or(0, |s| s.lines().count());
    until("the second start", || (started() == 2).then_some(()));
    pause(2000);
    assert_eq!(started(), 2);
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn the_microphone_restarts_for_a_voice_change_between_utterances_and_for_nothing_else() {
    let (_dir, mut ui) = bar_with_stub_listener("voice_model = \"medium\"\n");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(500);
    let starts = ui._runtime.path().join("starts");
    let started = move || std::fs::read_to_string(&starts).map_or(0, |s| s.lines().count());
    until("start listening", || (started() == 1).then_some(()));
    click_tool(&c, root, bar, MIC);
    // The page rereads the file each time it is opened.
    let saved = |ui: &mut Ui, text: &str| {
        ui.set_config(text);
        ui.send(&VoiceEvent::Open {
            page: Page::Settings,
        });
        pause(1500);
    };
    saved(&mut ui, "voice_model = \"medium\"\nteach_me = true\n");
    assert_eq!(started(), 1, "an unrelated setting");
    ui.send(&VoiceEvent::Push { down: true });
    saved(
        &mut ui,
        "voice_model = \"medium\"\nvoice_language = \"es\"\n",
    );
    assert_eq!(started(), 1, "not in the middle of an utterance");
    ui.send(&VoiceEvent::Push { down: false });
    until("the restarted listener", || (started() == 2).then_some(()));
    pause(1000);
    assert_eq!(started(), 2);
    let lines = std::fs::read_to_string(ui._runtime.path().join("lines")).unwrap();
    assert_eq!(lines, "open\nopen\n", "the mic was on, so it is on again");
}

#[test]
#[ignore = "opens a bar with a stub helper, only inside dedicated xvfb-run"]
fn the_type_shortcut_is_held_without_the_microphone_and_again_when_it_changes() {
    let (_dir, mut ui) = bar_with_stub(
        "",
        r#"#!/bin/sh
[ "$*" = "type-key" ] || exit 1
echo start >> "$XDG_RUNTIME_DIR/keys"
cat >/dev/null
echo end >> "$XDG_RUNTIME_DIR/keys"
"#,
    );
    let (c, root, _, _) = connect();
    let log = ui._runtime.path().join("keys");
    let seen = move || std::fs::read_to_string(&log).unwrap_or_default();
    until("the shortcut", || (seen() == "start\n").then_some(()));
    pause(800);
    assert_eq!(
        seen(),
        "start\n",
        "once, though the settings are read twice"
    );
    ui.set_config("type_hotkey = \"Super+Return\"\n");
    open_settings(&mut ui, &c, root);
    until("the new shortcut", || {
        let seen = seen();
        (seen.matches("start").count() == 2 && seen.matches("end").count() == 1).then_some(())
    });
}

#[test]
#[ignore = "opens a bar with a stub updater, only inside dedicated xvfb-run"]
fn an_update_is_found_installed_and_started_only_when_pressed() {
    let (_dir, mut ui) = bar_with_stub(
        "",
        r#"#!/bin/sh
echo "$*" >> "$XDG_RUNTIME_DIR/calls"
case "$*" in
"setup update check --json")
    echo '{"current":"0.2.0","latest":"0.3.0","newer":true,"bytes":5,"downloaded":true,"packaged":true}' ;;
"setup update install --json-progress")
    echo '{"done":5,"total":5}' ;;
"setup update relaunch") ;;
*) exit 1 ;;
esac
"#,
    );
    let (c, root, _, _) = connect();
    let log = ui._runtime.path().join("calls");
    let called = move |what: &str| {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .contains(what)
    };
    let page = open_settings(&mut ui, &c, root);
    assert!(!called("update"), "a start asks nothing yet");
    // Past the rows of the home page to "Check for updates", which then is "Install".
    type_keys(&c, &[TAB; 11]);
    type_keys(&c, &text_keys(" "));
    until("the check", || called("update check").then_some(()));
    pause(500);
    shoot(&c, root, geometry(&c, page), "update");
    assert!(!called("update install"), "installing is the user's choice");
    type_keys(&c, &text_keys(" "));
    until("the new copy to be started", || {
        called("update relaunch").then_some(())
    });
    until("this one to leave", || {
        ui.child.try_wait().unwrap().map(|_| ())
    });
}

/// A `highdive` for the Voice page: English, Parakeet suggested. Files in the runtime folder say what
/// is on the computer: `found` (the list), `installed`, and how a download or a try goes.
const VOICE_STUB: &str = r#"#!/bin/sh
D="$XDG_RUNTIME_DIR"
case "$*" in
"setup voice languages --json")
    I=false; B=762000000; [ -e "$D/installed" ] && I=true && B=0
    C="$XDG_CONFIG_HOME/highdive/config.toml"
    G=$(sed -n 's/^gguf_model = "\(.*\)"$/\1/p' "$C")
    W=$(sed -n 's/^whisper_model = "\(.*\)"$/\1/p' "$C")
    E=null; [ -n "$G" ] && [ ! -e "$G" ] && E='"gone"'
    GONE=false; [ "$E" != null ] && GONE=true
    cat <<EOF
{"setting":"en","language":"en","auto":false,"unserved":null,
 "languages":[{"code":"en","name":"English","native":"English","reflexes":true,
   "voice":{"published":false,"installed":false,"bytes":0}}],
 "whisper":{"model":"$W","program":{"bytes":0,"error":null},"error":null,"sizes":[
   {"size":"tiny","installed":false,"bytes":78000000},{"size":"base","installed":false,"bytes":148000000},
   {"size":"small","installed":false,"bytes":488000000},{"size":"medium","installed":false,"bytes":1500000000},
   {"size":"large-v3-turbo","installed":false,"bytes":1600000000}]},
 "local":{"suggested":{"id":"parakeet","name":"Parakeet","bytes":$B,"installed":$I,"path":"$D/parakeet.gguf"},
   "gguf":{"model":"$G","name":null,"file":"${G##*/}","error":$E,"gone":$GONE,"engine_bytes":0},"retired":false}}
EOF
    ;;
"setup voice found --json")
    if [ -e "$D/found" ]; then cat "$D/found"; else echo '{"found":[]}'; fi ;;
"setup voice download parakeet --json-progress")
    if [ -e "$D/fail" ]; then echo "highdive: the disk is full" >&2; exit 1; fi
    echo '{"done":1,"total":4}'
    if [ -e "$D/finish" ]; then touch "$D/installed" "$D/parakeet.gguf"; exit 0; fi
    echo $$ > "$D/pid"
    exec sleep 30
    ;;
"setup voice try "*)
    if [ -e "$D/slow" ]; then
        echo "highdive: This model is slow on this computer: a short sentence took 5 s" >&2; exit 1
    fi
    ;;
*) exit 1 ;;
esac
"#;

/// Settings on its Voice page, with keyboard focus just before the first way to hear.
fn open_voice(ui: &mut Ui, c: &RustConnection, root: Window) -> Window {
    let page = open_settings(ui, c, root);
    pause(750);
    type_keys(c, &[TAB, TAB, TAB, RETURN]);
    page
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_model_download_starts_on_a_click_cancels_fails_readably_and_is_saved_after_its_try() {
    let (_dir, mut ui) = bar_with_stub("voice_language = \"en\"\n", VOICE_STUB);
    let (c, root, w, h) = connect();
    let page = open_voice(&mut ui, &c, root);
    pause(500);
    shoot_page(&c, root, page, "nothing-found");
    let file = |name: &str| ui._runtime.path().join(name);
    assert!(!file("pid").exists(), "nothing downloads without a click");
    // Off, On this computer, then Download.
    type_keys(&c, &[TAB; 3]);
    type_keys(&c, &text_keys(" "));
    let pid = until("the download", || {
        std::fs::read_to_string(file("pid"))
            .ok()
            .filter(|p| p.ends_with('\n'))
    });
    let running = PathBuf::from("/proc").join(pid.trim());
    pause(300);
    shoot_page(&c, root, page, "downloading");
    // The same button now cancels.
    type_keys(&c, &text_keys(" "));
    until("the cancelled child to end", || {
        (!running.exists()).then_some(())
    });
    pause(500);
    let g = geometry(&c, page);
    let red = |shot: &[u8]| reddish(shot, w, g);
    assert_eq!(red(&screen(&c, root, w, h)), 0, "a cancel is not an error");
    assert!(!ui.config_text().contains("voice_model = \"gguf\""));
    std::fs::write(file("fail"), "").unwrap();
    type_keys(&c, &text_keys(" "));
    until("why it failed", || {
        (red(&screen(&c, root, w, h)) > 2).then_some(())
    });
    std::fs::remove_file(file("fail")).unwrap();
    std::fs::write(file("finish"), "").unwrap();
    type_keys(&c, &text_keys(" "));
    saved(&ui, r#"voice_model = "gguf""#);
    assert!(ui.config_text().contains("parakeet.gguf"));
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_found_model_is_used_only_when_it_is_quick_enough_or_the_user_insists() {
    let (_dir, mut ui) = bar_with_stub("voice_language = \"en\"\n", VOICE_STUB);
    let file = |name: &str| ui._runtime.path().join(name);
    std::fs::write(
        file("found"),
        r#"{"found":[{"path":"/m/a.gguf","name":"Parakeet TDT 0.6B v3","app":"Handy","gguf":true,"bytes":1,"engine_bytes":0,"knows":true},
{"path":"/m/ggml-small.bin","name":"Whisper Small","app":"Vibe","gguf":false,"bytes":1,"engine_bytes":0,"knows":true},
{"path":"/m/ggml-tiny.en.bin","name":"Whisper Tiny (English only)","app":"Buzz","gguf":false,"bytes":1,"engine_bytes":0,"knows":true}]}"#,
    )
    .unwrap();
    std::fs::write(file("slow"), "").unwrap();
    let (c, root, _, _) = connect();
    let page = open_voice(&mut ui, &c, root);
    pause(500);
    shoot_page(&c, root, page, "one-found");
    // Off, On this computer, "Use it", "Other models".
    type_keys(&c, &[TAB; 4]);
    type_keys(&c, &[RETURN]);
    pause(700);
    shoot_page(&c, root, page, "several-found");
    type_keys(&c, &[ESCAPE]);
    pause(700);
    // Back on "Other models"; "Use it" is one before it.
    shift_tab(&c);
    type_keys(&c, &text_keys(" "));
    pause(900);
    shoot_page(&c, root, page, "too-slow");
    assert!(!ui.config_text().contains("voice_model = \"gguf\""));
    // "Don't use it", the smaller model, "Use it anyway".
    type_keys(&c, &[TAB, TAB]);
    type_keys(&c, &text_keys(" "));
    saved(&ui, r#"gguf_model = "/m/a.gguf""#);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn an_old_setting_and_a_file_that_is_gone_are_said_on_the_voice_page() {
    for (name, config) in [
        (
            "old-moonshine",
            "voice_model = \"medium\"\nvoice_language = \"en\"\n",
        ),
        (
            "file-gone",
            "voice_model = \"gguf\"\ngguf_model = \"/nowhere/a.gguf\"\nvoice_language = \"en\"\n",
        ),
    ] {
        let (_dir, mut ui) = bar_with_stub(config, VOICE_STUB);
        let (c, root, w, h) = connect();
        let page = open_voice(&mut ui, &c, root);
        let g = geometry(&c, page);
        until(name, || {
            (count(&screen(&c, root, w, h), w, g, [0xff, 0xbe, 0x6b]) > 20).then_some(())
        });
        shoot_page(&c, root, page, name);
    }
    // The narrowest the window goes, in the desktop's large text.
    let (_dir, mut ui) = bar_with_stub_seen(
        "voice_language = \"en\"\n",
        VOICE_STUB,
        Some("[org/gnome/desktop/interface]\ntext-scaling-factor=1.5\n"),
    );
    let (c, root, _, _) = connect();
    let page = open_voice(&mut ui, &c, root);
    c.configure_window(page, &ConfigureWindowAux::new().width(400))
        .unwrap();
    c.flush().unwrap();
    pause(1200);
    shoot_page(&c, root, page, "narrow-large-text");
}

/// Why no model could be listed is for the user to fix, so the page says how.
#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_missing_or_signed_out_program_is_explained_on_the_ai_page() {
    for (name, engine, why) in [
        ("codex-missing", "codex", "codex not found; install it"),
        (
            "codex-signed-out",
            "codex",
            "sign in to Codex with ChatGPT first",
        ),
        (
            "claude-missing",
            "claude-code",
            "could not start Claude Code: claude not found; install Claude Code",
        ),
        (
            "antigravity-missing",
            "antigravity",
            "could not start Antigravity: agy not found; install Antigravity CLI",
        ),
    ] {
        let stub = format!("#!/bin/sh\necho 'highdive: {why}' >&2\nexit 1\n");
        let (_dir, mut ui) = bar_with_stub(&format!("engine = \"{engine}\"\n"), &stub);
        let (c, root, w, h) = connect();
        let page = open_settings(&mut ui, &c, root);
        pause(750);
        type_keys(&c, &[TAB, TAB, RETURN]);
        let g = geometry(&c, page);
        until(why, || {
            (reddish(&screen(&c, root, w, h), w, g) > 100).then_some(())
        });
        shoot_page(&c, root, page, name);
    }
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_signed_out_program_is_signed_in_with_one_button() {
    for (engine, command, why) in [
        ("codex", "codex", "sign in to Codex with ChatGPT first"),
        (
            "claude-code",
            "claude",
            "sign in to Claude Code with your Claude plan first",
        ),
        (
            "antigravity",
            "antigravity",
            "sign in to Antigravity with Google first",
        ),
    ] {
        let stub = format!(
            r#"#!/bin/sh
if [ "$*" = "setup {command} --json-progress" ]; then touch "$XDG_RUNTIME_DIR/signed-in"; exit 0; fi
if [ -e "$XDG_RUNTIME_DIR/signed-in" ]; then echo a-model; exit 0; fi
echo 'highdive: {why}' >&2
exit 1
"#
        );
        let (_dir, mut ui) = bar_with_stub(&format!("engine = \"{engine}\"\n"), &stub);
        let (c, root, w, h) = connect();
        let page = open_settings(&mut ui, &c, root);
        pause(750);
        type_keys(&c, &[TAB, TAB, RETURN]);
        let g = geometry(&c, page);
        until("the notice", || {
            (reddish(&screen(&c, root, w, h), w, g) > 100).then_some(())
        });
        shoot_page(&c, root, page, &format!("{command}-sign-in"));
        // Past "Change provider" to "Sign in".
        type_keys(&c, &[TAB, TAB]);
        type_keys(&c, &text_keys(" "));
        let done = ui._runtime.path().join("signed-in");
        until("the sign-in", || done.exists().then_some(()));
        // Google's mark has a little red of its own.
        until("the notice to go", || {
            (reddish(&screen(&c, root, w, h), w, g) < 100).then_some(())
        });
    }
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn an_own_file_is_tried_from_its_path_field_before_it_is_saved() {
    let (_dir, mut ui) = bar_with_stub(
        "voice_model = \"whisper\"\nvoice_language = \"en\"\n",
        VOICE_STUB,
    );
    let (c, root, _, _) = connect();
    let page = open_voice(&mut ui, &c, root);
    // The page of the speech models: opened by the "Speech model" row, under "On this computer".
    type_keys(&c, &[TAB, TAB, TAB, RETURN]);
    pause(700);
    // "My own file" is the last row, so one back from the top of the page.
    shift_tab(&c);
    type_keys(&c, &text_keys(" "));
    shoot_page(&c, root, page, "speech-model");
    pause(300);
    // Choosing it puts the cursor in the field.
    type_keys(&c, &text_keys("/nowhere/mine.bin"));
    type_keys(&c, &[RETURN]);
    saved(&ui, r#"whisper_model = "/nowhere/mine.bin""#);
}

/// The settings window, once it is up and has drawn what it asked for.
fn settings_window(c: &RustConnection, root: Window) -> Window {
    let page = until("the settings window", || {
        window(c, root, "Highdive settings")
    });
    pause(1200);
    page
}

fn shoot_page(c: &RustConnection, root: Window, page: Window, name: &str) {
    pause(500);
    shoot(c, root, geometry(c, page), name);
}

/// The footer of the guide: "Skip setup" in the middle, going on at the right.
fn guide_button(c: &RustConnection, root: Window, page: Window, scale: f32, right: bool) {
    let g = geometry(c, page);
    let x = if right {
        g.0 + g.2 as i16 - (45.0 * scale) as i16
    } else {
        g.0 + g.2 as i16 / 2
    };
    click(c, root, x, g.1 + g.3 as i16 - (34.0 * scale) as i16);
    pause(900);
}

fn saved(ui: &Ui, line: &str) {
    until(line, || ui.config_text().contains(line).then_some(()));
}

fn closed(c: &RustConnection, root: Window) {
    until("the settings window to close", || {
        window(c, root, "Highdive settings").is_none().then_some(())
    });
}

/// The same config again: the bar comes up and nothing opens with it.
fn opens_nothing(config: &str) {
    let ui = Ui::start(config);
    let (c, root, _, _) = connect();
    until("the bar", || window(&c, root, "Highdive"));
    pause(2000);
    assert!(window(&c, root, "Highdive settings").is_none());
    drop(ui);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_new_install_is_guided_and_finishing_ends_it_for_good() {
    let ui = Ui::new_install();
    let (c, root, _, _) = connect();
    // The logo first, alone; it closes by itself.
    let logo = until("the logo", || window(&c, root, "Highdive welcome"));
    shoot_page(&c, root, logo, "welcome");
    assert!(window(&c, root, "Highdive settings").is_none());
    // Nobody asked for Settings: a first start opens it.
    let page = settings_window(&c, root);
    assert!(window(&c, root, "Highdive welcome").is_none());
    saved(&ui, "show_guide = true");
    shoot_page(&c, root, page, "guide-1-ai");
    // X11 has nothing to allow, so the AI is the only step.
    guide_button(&c, root, page, 1.0, false);
    saved(&ui, "show_guide = false");
    assert!(
        ui.config_text().contains(r#"engine = """#),
        "nothing chosen"
    );
    let config = ui.config_text();
    drop(ui);
    opens_nothing(&config);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn skip_setup_ends_the_guide_and_the_settings_page_opens_it_again() {
    // The stub stands in for `highdive models`, so choosing Codex starts no Codex.
    let (_dir, mut ui) = bar_with_stub("show_guide = true\n", VOICE_STUB);
    let (c, root, _, _) = connect();
    let page = settings_window(&c, root);
    guide_button(&c, root, page, 1.0, false);
    saved(&ui, "show_guide = false");
    shoot_page(&c, root, page, "guide-after-skip-home");
    // On the home page Shift+Tab reaches the last control, "Setup guide".
    shift_tab(&c);
    type_keys(&c, &[RETURN]);
    pause(900);
    // Open again, Escape on its first step closes the window without changing anything.
    let before = ui.config_text();
    type_keys(&c, &[ESCAPE]);
    closed(&c, root);
    assert_eq!(ui.config_text(), before);
    // Opened by hand, it ended with its window: the gear shows the settings, whose first row is Model.
    let page = open_settings(&mut ui, &c, root);
    type_keys(&c, &[TAB, RETURN, TAB, RETURN]);
    pause(300);
    saved(&ui, r#"engine = "codex""#);
    shoot_page(&c, root, page, "guide-by-hand-settings");
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn recording_problems_is_turned_on_and_off_in_settings() {
    let (_dir, mut ui) = bar_with_stub("engine = \"openai\"\n", VOICE_STUB);
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    // From the end of the home page: "Setup guide", then the switch.
    shift_tab(&c);
    shift_tab(&c);
    type_keys(&c, &text_keys(" "));
    saved(&ui, "debug_log = true");
    pause(600);
    shoot_page(&c, root, page, "record-problems-on");
    type_keys(&c, &text_keys(" "));
    saved(&ui, "debug_log = false");
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn saved_chats_are_switched_off_and_deleted_in_settings() {
    let (_dir, mut ui) = bar_with_stub("engine = \"openai\"\n", VOICE_STUB);
    let chats = ui.config.path().join("highdive/chats");
    std::fs::create_dir_all(&chats).unwrap();
    let chat = chats.join("chat-old.jsonl");
    std::fs::write(&chat, "{}\n").unwrap();
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    // From the end of the home page: "Setup guide", "Record problems", the two buttons, the switch.
    for _ in 0..5 {
        shift_tab(&c);
    }
    pause(600);
    shoot_page(&c, root, page, "save-chats");
    type_keys(&c, &text_keys(" "));
    saved(&ui, "save_chats = false");
    pause(600);
    shoot_page(&c, root, page, "save-chats-off");
    assert!(chat.exists(), "switching off keeps what is there");
    // "Delete all chats", then from "Cancel", where the question starts, to its yes.
    type_keys(&c, &[TAB, TAB]);
    type_keys(&c, &text_keys(" "));
    pause(600);
    shoot_page(&c, root, page, "delete-all-chats");
    assert!(chat.exists(), "not before the yes");
    type_keys(&c, &[TAB]);
    type_keys(&c, &text_keys(" "));
    until("the chats to be gone", || (!chat.exists()).then_some(()));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_guide_closed_midway_returns_and_is_driven_by_the_keyboard() {
    let (_dir, mut ui) = bar_with_stub("show_guide = true\n", VOICE_STUB);
    let (c, root, _, _) = connect();
    settings_window(&c, root);
    type_keys(&c, &[ESCAPE]);
    closed(&c, root);
    assert!(ui.config_text().contains("show_guide = true"));
    // Still to be done, so the gear shows it again, at its first choice.
    let page = open_settings(&mut ui, &c, root);
    type_keys(&c, &[TAB, RETURN]);
    saved(&ui, r#"engine = "codex""#);
    pause(900);
    shoot_page(&c, root, page, "guide-1-ai-chosen");
    // Escape goes back to the providers, and the chosen one again.
    type_keys(&c, &[ESCAPE]);
    pause(900);
    assert!(window(&c, root, "Highdive settings").is_some());
    type_keys(&c, &[TAB, RETURN]);
    pause(900);
    // The footer is last in the Tab order. Nothing can be tried yet, so it ends with "Skip setup".
    shift_tab(&c);
    type_keys(&c, &[RETURN]);
    saved(&ui, "show_guide = false");
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_finished_guide_runs_the_first_task_with_one_button() {
    let stub = VOICE_STUB.replace("*) exit 1 ;;", "models) echo gpt-test ;;\n*) exit 1 ;;");
    let (_dir, mut ui) = bar_with_stub("show_guide = true\n", &stub);
    let (c, root, _, _) = connect();
    let page = settings_window(&c, root);
    // The six most have, then "More providers", where typing finds the others.
    shoot_page(&c, root, page, "guide-providers");
    type_keys(&c, &[TAB; 7]);
    type_keys(&c, &[RETURN]);
    shoot_page(&c, root, page, "guide-more-providers");
    type_keys(&c, &"openr".chars().map(u32::from).collect::<Vec<_>>());
    pause(300);
    shoot_page(&c, root, page, "guide-found-provider");
    type_keys(&c, &[RETURN]);
    saved(&ui, r#"engine = "openrouter""#);
    pause(900);
    type_keys(&c, &[ESCAPE]);
    pause(900);
    type_keys(&c, &[TAB, RETURN]);
    saved(&ui, r#"engine = "codex""#);
    pause(1500);
    shoot_page(&c, root, page, "guide-try");
    assert!(ui.config_text().contains("show_guide = true"), "not yet");
    guide_button(&c, root, page, 1.0, true);
    closed(&c, root);
    saved(&ui, "show_guide = false");
    let (stream, _) = accept(&ui.daemon, &mut ui.child);
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    assert!(line.contains("Look at my screen"), "{line}");
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_provider_used_before_stands_beside_the_common_ones() {
    let (_dir, ui) = bar_with_stub(
        "show_guide = true\nsaved_models = { mistral = 'mistral-large-latest' }\n",
        VOICE_STUB,
    );
    let (c, root, _, _) = connect();
    let page = settings_window(&c, root);
    shoot_page(&c, root, page, "guide-used-provider");
    // After the six common ones, where "More providers" would be.
    type_keys(&c, &[TAB; 7]);
    type_keys(&c, &[RETURN]);
    saved(&ui, r#"engine = "mistral""#);
    saved(&ui, r#"model = "mistral-large-latest""#);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_existing_config_is_not_guided() {
    opens_nothing("");
    opens_nothing("engine = 'openai'\n");
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn gnome_wayland_is_guided_through_what_it_has_to_allow() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("highdive-ui");
    std::fs::copy(ui_binary(), &binary).unwrap();
    let script = dir.path().join("highdive");
    let cases = r#""doctor --gnome-bridge")
    echo >> "$D/checks"
    if [ ! -e "$D/extension" ]; then
        echo "FAIL  Highdive's GNOME Shell extension is disabled."
        printf '      Press Turn on under Permissions in Settings, or run highdive setup extension.\n'
        exit 1
    fi
    echo "INFO  The Highdive GNOME extension is on (version 8)."
    if [ -e "$D/allowed" ]; then echo "PASS  Screen and input access is saved."; exit 0; fi
    echo "FAIL  Screen and input access is not allowed (missing)."
    printf '      Press Allow under Permissions in Settings, or run highdive setup screen.\n'
    exit 1 ;;
"setup extension --json-progress") touch "$D/extension" ;;
"setup screen --json-progress") touch "$D/allowed" ;;
"setup controls on --json-progress") touch "$D/listed" ;;
"setup controls off --json-progress") rm "$D/listed" ;;
"setup controls") if [ -e "$D/listed" ]; then echo on; else echo off; fi ;;
*) exit 1 ;;"#;
    std::fs::write(&script, VOICE_STUB.replace("*) exit 1 ;;", cases)).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let ui = Ui::start_binary(
        "show_guide = true\n",
        &[
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ],
        binary,
    );
    let (c, root, _, _) = connect();
    let page = settings_window(&c, root);
    guide_button(&c, root, page, 1.0, true);
    shoot_page(&c, root, page, "guide-2-permissions");
    assert!(
        !ui._runtime.path().join("allowed").exists(),
        "nothing is asked for without a click"
    );
    let checks = || {
        std::fs::read_to_string(ui._runtime.path().join("checks"))
            .unwrap_or_default()
            .len()
    };
    // The first button turns the extension on, and then checks.
    let extension = ui._runtime.path().join("extension");
    assert!(!extension.exists());
    type_keys(&c, &[TAB]);
    type_keys(&c, &text_keys(" "));
    until("the extension to be on", || {
        extension.exists().then_some(())
    });
    pause(900);
    let before = checks();
    type_keys(&c, &text_keys(" "));
    until("Check to run the check", || {
        (checks() > before).then_some(())
    });
    pause(500);
    let before = checks();
    // Then Allow.
    type_keys(&c, &[TAB]);
    type_keys(&c, &text_keys(" "));
    until("setup screen to run", || {
        ui._runtime.path().join("allowed").exists().then_some(())
    });
    until("the check after allowing", || {
        (checks() > before).then_some(())
    });
    pause(900);
    shoot_page(&c, root, page, "guide-2-permissions-allowed");
    // Then the switch for the controls of apps, which a new install turned on: off, and on again.
    let listed = || ui._runtime.path().join("listed").exists();
    assert!(listed());
    type_keys(&c, &[TAB]);
    type_keys(&c, &text_keys(" "));
    until("the controls to be off", || (!listed()).then_some(()));
    pause(900);
    type_keys(&c, &text_keys(" "));
    until("the controls to be on", || listed().then_some(()));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_guide_follows_desktop_text_size() {
    let ui = Ui::launch(
        Some("show_guide = true\n"),
        &[("GSETTINGS_BACKEND", "keyfile")],
        ui_binary(),
        Some(
            "[org/gnome/desktop/interface]\ntext-scaling-factor=1.5\n\n[org/gnome/desktop/a11y/interface]\nhigh-contrast=true\n",
        ),
    );
    let (c, root, _, _) = connect();
    let page = settings_window(&c, root);
    until("the larger page", || {
        (geometry(&c, page).2 >= 700).then_some(())
    });
    shoot_page(&c, root, page, "guide-large-text");
    guide_button(&c, root, page, 1.5, false);
    saved(&ui, "show_guide = false");
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn disconnect_quits_the_ui_even_with_settings_open() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    ui.subscriber = None;
    let status = until("the UI to exit after daemon shutdown", || {
        ui.child.try_wait().unwrap()
    });
    assert!(status.success());
}

type Properties = std::collections::HashMap<String, zbus::OwnedVariant>;
type MenuLayout = (i32, Properties, Vec<zbus::OwnedVariant>);

/// The part of a desktop's tray that items sign up with.
struct Watcher(std::sync::mpsc::Sender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        // Some items name themselves by object path alone.
        let name = if service.starts_with('/') {
            header.sender().unwrap().to_string()
        } else {
            service.to_owned()
        };
        let _ = self.0.send(name);
    }

    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        Vec::new()
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_tray_icon_registers_with_its_menu_and_quit_closes_highdive() {
    // A bus of its own: the session's may be a real desktop with a real tray.
    let mut own = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut bus = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(own.stdout.take().unwrap()),
        &mut bus,
    )
    .unwrap();
    let bus = bus.trim().to_owned();
    let address = bus.clone();
    let (items, registered) = std::sync::mpsc::channel();
    let (ready, serving) = std::sync::mpsc::channel();
    // On its own thread: the bar asks the tray about itself while it starts.
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async move {
                let _tray = zbus::connection::Builder::address(address.as_str())
                    .name("org.kde.StatusNotifierWatcher")
                    .serve_at("/StatusNotifierWatcher", Watcher(items))
                    .build()
                    .await
                    .unwrap();
                ready.send(()).unwrap();
                std::future::pending::<()>().await;
            });
    });
    serving.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut ui = Ui::start_with("", &[("DBUS_SESSION_BUS_ADDRESS", &bus)]);
    let item = registered
        .recv_timeout(Duration::from_secs(10))
        .expect("the tray icon registered");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let quit = runtime.block_on(async {
        let c = zbus::connection::Builder::address(bus.as_str())
            .build()
            .await
            .unwrap();
        let icon = zbus::Proxy::new(
            &c,
            item.as_str(),
            "/StatusNotifierItem",
            "org.kde.StatusNotifierItem",
        )
        .await
        .unwrap();
        let pixmaps: Vec<(i32, i32, Vec<u8>)> = icon.get_property("IconPixmap").await.unwrap();
        let name: String = icon.get_property("IconName").await.unwrap_or_default();
        assert!(!pixmaps.is_empty() || !name.is_empty(), "no icon");
        let path: zbus::OwnedObjectPath = icon.get_property("Menu").await.unwrap();
        let menu = zbus::Proxy::new(&c, item.as_str(), path, "com.canonical.dbusmenu")
            .await
            .unwrap();
        let (_, (_, _, entries)): (u32, MenuLayout) = menu
            .call("GetLayout", &(0i32, -1i32, Vec::<&str>::new()))
            .await
            .unwrap();
        let entries: Vec<(i32, String)> = entries
            .into_iter()
            .map(|entry| {
                let (id, properties, _) = MenuLayout::try_from(entry).unwrap();
                let label = properties
                    .get("label")
                    .and_then(|v| v.downcast_ref::<&str>().ok())
                    .unwrap_or_default()
                    .replace('_', "");
                (id, label)
            })
            .collect();
        let labels: Vec<&str> = entries
            .iter()
            .map(|(_, l)| l.as_str())
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(
            labels,
            ["Type", "Start listening", "Settings", "Quit Highdive"]
        );
        let quit = entries.last().unwrap().0;
        let data = zbus::Variant::from(0i32);
        let _: () = menu
            .call("Event", &(quit, "clicked", data, 0u32))
            .await
            .unwrap();
        quit
    });
    assert!(quit > 0);
    asked_to_stop(&mut ui);
    let left = until("Highdive to quit", || ui.child.try_wait().unwrap());
    let _ = own.kill();
    let _ = own.wait();
    assert!(left.success());
}

fn status(ui: &mut Ui, state: &str, text: &str) {
    ui.send(&VoiceEvent::Status {
        state: state.into(),
        text: text.into(),
    });
}

/// How far the bar's own black body reaches is all the agent's picture depends on.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn playful_words_fill_the_wait_without_moving_the_bar() {
    let mut ui = Ui::start("");
    let (c, root, w, h) = connect();
    status(&mut ui, "working", "click {}");
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(1200);
    // The room of the longest words is taken at once: the box the agent's pictures leave out stays.
    let room = geometry(&c, bar);
    let shot = |name: &str| {
        let g = geometry(&c, bar);
        shoot(&c, root, (g.0 - 40, g.1 - 10, g.2 + 80, g.3 + 20), name);
    };
    shot("musing-0");
    // The end of the words, left of Stop. Some words are as wide as others, so Stop may stay where it is.
    let (x, y) = stop_button(&c, bar);
    let words = || {
        let seen = screen(&c, root, w, h);
        let at = |y: i16| (y as usize * usize::from(w) + x as usize) * 3;
        (y - 5..y + 5)
            .flat_map(|y| seen[at(y) - 3 * 60..at(y) - 3 * 14].to_vec())
            .collect::<Vec<_>>()
    };
    let first = words();
    pause(2300);
    assert!(words() != first, "no playful words after two seconds");
    for n in 1..4 {
        let now = geometry(&c, bar);
        assert!(
            now.0.abs_diff(room.0) <= 1 && now.2.abs_diff(room.2) <= 1 && now.3 == room.3,
            "new words changed the box: {room:?} {now:?}"
        );
        shot(&format!("musing-{n}"));
        pause(5000);
    }
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn a_message_during_a_task_does_not_move_stop_from_under_the_pointer() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    status(&mut ui, "working", "click {}");
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(600);
    enter(&c, root, bar);
    let (x, y) = stop_button(&c, bar);
    point_at(&c, root, (x, y));
    for words in ["continue", LONG] {
        status(&mut ui, "steer", words);
        status(
            &mut ui,
            "working",
            &format!(r#"open_app {{"name":"{words}"}}"#),
        );
        pause(900);
        let now = stop_button(&c, bar);
        assert!(
            now.0.abs_diff(x) <= 2,
            "Stop moved from {x} to {}: {words}",
            now.0
        );
    }
    click(&c, root, x, y);
    let (mut stream, _) = accept(&ui.daemon, &mut ui.child);
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), r#"{"command":"stop"}"#);
    stream.write_all(b"{\"status\":\"stopping\"}\n").unwrap();
}

/// The drop's and the pill's own shapes take clicks; beside the drop they go to the app below.
#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn only_the_drop_and_the_pill_take_clicks_and_the_drop_opens_the_text_box() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(700);
    let parts = || {
        shape::get_rectangles(&c, bar, shape::SK::INPUT)
            .unwrap()
            .reply()
            .unwrap()
            .rectangles
    };
    assert_eq!(parts().len(), 1, "idle is the drop alone: {:?}", parts());
    status(
        &mut ui,
        "failed",
        "A long enough reason to make the pill wide.",
    );
    pause(900);
    let all = parts();
    let under = |x: i16, y: i16| {
        all.iter()
            .any(|r| x >= r.x && x < r.x + r.width as i16 && y >= r.y && y < r.y + r.height as i16)
    };
    let middle = whole(&c, bar).2 as i16 / 2;
    assert!(under(middle, DROP_Y) && under(middle, ROW_Y), "{all:?}");
    assert!(under(middle - 60, ROW_Y), "the pill: {all:?}");
    assert!(!under(middle - 60, DROP_Y), "beside the drop: {all:?}");
    assert!(!under(middle, TOOLS_Y + 30), "below the pill: {all:?}");
    status(&mut ui, "stopped", "");
    pause(900);
    assert_eq!(parts().len(), 1, "{:?}", parts());
}

const LONG: &str = "no, not that one: open the spreadsheet with last month's numbers, fix the total in the third column, then save it and send it to Sam";

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_users_words_and_the_pointer_leave_no_room_behind() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    status(&mut ui, "working", "click {}");
    let bar = until("the bar", || window(&c, root, "Highdive"));
    // With no step to tell, its playful words come after two seconds.
    pause(3000);
    let width = |c: &RustConnection| geometry(c, bar).2;
    let busy = width(&c);
    // A correction is confirmed inside the bar without widening what takes clicks.
    status(&mut ui, "steer", LONG);
    pause(900);
    assert_eq!(width(&c), busy, "a message widened the bar");
    // The pointer's buttons take room only while it is there.
    let height = geometry(&c, bar).3;
    enter(&c, root, bar);
    assert!(geometry(&c, bar).3 > height);
    c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
        .unwrap();
    c.flush().unwrap();
    // It may settle narrower still: at first it had the room of the idle bar's words. The message that
    // ends meanwhile starts the eight seconds again.
    let end = Instant::now() + Duration::from_secs(30);
    while width(&c) > busy || geometry(&c, bar).3 > height {
        assert!(Instant::now() < end, "the buttons' room stayed");
        pause(200);
    }
    // A long step widens it, short ones keep it still for a while, and it settles back later.
    status(
        &mut ui,
        "working",
        r#"open_app {"name":"An application with a very long name indeed"}"#,
    );
    pause(900);
    let wide = width(&c);
    assert!(wide > busy + 100, "{wide} {busy}");
    status(&mut ui, "working", "click {}");
    pause(1500);
    assert_eq!(width(&c), wide, "it moved with every step");
    let end = Instant::now() + Duration::from_secs(20);
    while width(&c) == wide {
        assert!(Instant::now() < end, "the unused room stayed");
        pause(200);
    }
    assert!(width(&c) <= busy, "{} {busy}", width(&c));
    // Words that were heard and needed no task, on the idle bar.
    status(&mut ui, "stopped", "");
    pause(900);
    let idle = width(&c);
    ui.send(&VoiceEvent::Heard {
        text: LONG.into(),
        done: true,
    });
    until("the words", || (width(&c) > idle).then_some(()));
    until("the drop alone again", || (width(&c) == idle).then_some(()));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_answer_stays_while_the_task_goes_on_and_a_wait_for_the_user_is_shown() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    status(&mut ui, "working", "click {}");
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let reply = |c: &RustConnection| window(c, root, "Highdive reply");
    status(
        &mut ui,
        "answer",
        "The total is 42. I am still saving the file.",
    );
    until("the answer", || reply(&c));
    for state in ["checking", "capturing", "model", "working"] {
        status(&mut ui, state, "");
    }
    pause(900);
    assert!(reply(&c).is_some(), "the next step took the answer away");
    assert!(stop_shown(&c, bar), "the task goes on");
    // A task that ends without a last word leaves it too; Stop does not.
    status(&mut ui, "stopped", "");
    until("the answer to go", || reply(&c).is_none().then_some(()));

    status(&mut ui, "working", "click {}");
    status(&mut ui, "waiting", "Enter your password in the window.");
    until("amber", || {
        (painted(&c, bar, ALL, AMBER) > 30).then_some(())
    });
    until("what to do", || reply(&c));
    pause(5000);
    assert!(reply(&c).is_some() && stop_shown(&c, bar), "it stays");
    shoot_all(&c, root, "en/15-waiting");
    status(&mut ui, "waiting", "");
    until("the text to go", || reply(&c).is_none().then_some(()));
    until("work again", || {
        (painted(&c, bar, ALL, AMBER) < 10).then_some(())
    });
    assert!(stop_shown(&c, bar));
    // A wait for an administrator's window carries the button that restarts with those rights.
    // Below the drop, whose shine is white too.
    let button = |c: &RustConnection| painted(c, bar, (0, 70, 600, 50), STRONG);
    assert!(button(&c) < 500);
    status(
        &mut ui,
        "administrator",
        "Waiting: the app in front runs as administrator.",
    );
    until("the restart button", || (button(&c) > 2000).then_some(()));
    pause(1500);
    shoot_all(&c, root, "en/15b-administrator");
    status(&mut ui, "waiting", "");
    until("the button to go", || (button(&c) < 500).then_some(()));
}

/// The top of the screen, as `shoot` keeps it.
fn shoot_all(c: &RustConnection, root: Window, name: &str) {
    let g = geometry(c, root);
    shoot(
        c,
        root,
        (i16::try_from(g.2 / 2).unwrap() - 320, 0, 640, 420),
        name,
    );
}

fn clipboard(text: &str) {
    let mut xclip = Command::new("xclip")
        .args(["-selection", "clipboard"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("xclip");
    xclip
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(xclip.wait().unwrap().success());
}

/// Control and a letter.
fn press_control(c: &RustConnection, letter: u32) {
    let (first, last) = (c.setup().min_keycode, c.setup().max_keycode);
    let keys = c
        .get_keyboard_mapping(first, last - first + 1)
        .unwrap()
        .reply()
        .unwrap();
    let code = |sym: u32| {
        let at = keys
            .keysyms
            .chunks(usize::from(keys.keysyms_per_keycode))
            .position(|k| k.contains(&sym))
            .unwrap();
        first + u8::try_from(at).unwrap()
    };
    // Control_L.
    let (control, v) = (code(0xffe3), code(letter));
    for (kind, key) in [
        (KEY_PRESS_EVENT, control),
        (KEY_PRESS_EVENT, v),
        (KEY_RELEASE_EVENT, v),
        (KEY_RELEASE_EVENT, control),
    ] {
        c.xtest_fake_input(kind, key, 0, 0, 0, 0, 0).unwrap();
    }
    c.flush().unwrap();
    pause(400);
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_text_box_grows_to_six_lines_keeps_line_breaks_and_says_when_it_cuts() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Open { page: Page::Text });
    let input = until("the text box", || window(&c, root, "Highdive input"));
    pause(400);
    let g = geometry(&c, input);
    let one = g.3;
    assert_eq!(one, 50);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("first line"));
    let shift = shift_code(&c);
    c.xtest_fake_input(KEY_PRESS_EVENT, shift, 0, 0, 0, 0, 0)
        .unwrap();
    type_keys(&c, &[RETURN]);
    c.xtest_fake_input(KEY_RELEASE_EVENT, shift, 0, 0, 0, 0, 0)
        .unwrap();
    type_keys(&c, &text_keys("second"));
    pause(400);
    let two = geometry(&c, input).3;
    assert!(two > one + 15, "{one} {two}");
    shoot_all(&c, root, "en/16-typing-two-lines");
    type_keys(&c, &[RETURN]);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","context":{"prompt":null,"stops":null,"typed":true},"text":"first line\nsecond"}"#
    );

    ui.send(&VoiceEvent::Open { page: Page::Text });
    let input = until("the text box", || window(&c, root, "Highdive input"));
    pause(400);
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    let lines: String = (1..=20).map(|n| format!("line {n}\n")).collect();
    clipboard(&lines);
    press_control(&c, u32::from(b'v'));
    let six = geometry(&c, input).3;
    assert!(
        six > two + 60 && six < 200,
        "six lines, then it scrolls: {six}"
    );
    shoot_all(&c, root, "en/17-typing-six-lines");
    // Far too much: the end is cut, and the box says so.
    let long = "word ".repeat(2000);
    clipboard(&long);
    press_control(&c, u32::from(b'v'));
    let cut = geometry(&c, input).3;
    assert!(cut > six, "no word about the cut: {cut} {six}");
    shoot_all(&c, root, "en/18-typing-cut");
    // What the box holds, by copying all of it.
    press_control(&c, u32::from(b'a'));
    press_control(&c, u32::from(b'c'));
    let held = Command::new("xclip")
        .args(["-selection", "clipboard", "-o"])
        .output()
        .unwrap();
    let text = String::from_utf8(held.stdout).unwrap();
    assert!(
        text.starts_with("line 1\nline 2\n"),
        "nothing older is lost"
    );
    assert_eq!(text.chars().count(), 8000);
    // Counted as characters, not as the two units Qt keeps an emoji in: 5000 fit.
    clipboard(&"🙂".repeat(5000));
    press_control(&c, u32::from(b'v'));
    // So that what is read back is the box's and not what was put there.
    type_keys(&c, &text_keys("x"));
    until("all of them in the box", || {
        press_control(&c, u32::from(b'a'));
        press_control(&c, u32::from(b'c'));
        let held = Command::new("xclip")
            .args(["-selection", "clipboard", "-o"])
            .output()
            .unwrap();
        (String::from_utf8(held.stdout).unwrap().chars().count() == 5001).then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn asking_for_settings_again_brings_back_a_minimized_window() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    // There is no window manager: do what one does to minimize a window.
    let state = c
        .intern_atom(false, b"WM_STATE")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    c.change_property32(PropMode::REPLACE, page, state, state, &[3, 0])
        .unwrap();
    c.unmap_window(page).unwrap();
    c.flush().unwrap();
    pause(600);
    assert!(window(&c, root, "Highdive settings").is_none());
    ui.send(&VoiceEvent::Open {
        page: Page::Settings,
    });
    until("the page back", || window(&c, root, "Highdive settings"));
}

/// One look at Settings: how big, how narrow, and on what config.
struct Look {
    name: &'static str,
    config: &'static str,
    scale: &'static str,
    text: &'static str,
    narrow: bool,
}

fn look(look: &Look) -> (tempfile::TempDir, Ui) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("highdive-ui");
    std::fs::copy(ui_binary(), &binary).unwrap();
    let stub = dir.path().join("highdive");
    std::fs::write(&stub, PAGES_STUB).unwrap();
    std::fs::set_permissions(stub, std::fs::Permissions::from_mode(0o700)).unwrap();
    let appearance = format!(
        "[org/gnome/desktop/interface]\ntext-scaling-factor={}\n",
        look.text
    );
    let ui = Ui::launch(
        Some(look.config),
        &[
            ("GSETTINGS_BACKEND", "keyfile"),
            ("QT_SCALE_FACTOR", look.scale),
            // Never sent: the stub lists the models.
            ("OPENAI_API_KEY", "not-a-key"),
        ],
        binary,
        Some(&appearance),
    );
    (dir, ui)
}

/// How far the page moved up between two pictures: the distance at which most rows that show something agree.
fn moved(before: &[u8], after: &[u8], w: u16, page: (i16, i16, u16, u16)) -> usize {
    let row = |bgr: &[u8], y: usize| {
        let at = (y * usize::from(w) + page.0 as usize + 30) * 3;
        bgr[at..at + (usize::from(page.2) - 60) * 3].to_vec()
    };
    let (top, bottom) = (
        page.1 as usize + 90,
        page.1 as usize + usize::from(page.3) - 10,
    );
    let rows = |bgr: &[u8]| (top..bottom).map(|y| row(bgr, y)).collect::<Vec<_>>();
    let (before, after) = (rows(before), rows(after));
    let agree = |by: usize| {
        let same =
            |y: &usize| after[*y] == before[y + by] && after[*y][..30] != after[*y][300..330];
        (0..before.len() - by).filter(same).count()
    };
    (0..before.len() - 40).max_by_key(|by| agree(*by)).unwrap()
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_wheel_moves_the_settings_as_far_as_it_was_turned() {
    let mut ui = Ui::start("engine = \"openai\"\n");
    let (c, root, w, h) = connect();
    let page = open_settings(&mut ui, &c, root);
    pause(1200);
    let g = geometry(&c, page);
    let turn = |button: u8, notches: usize| {
        let before = screen(&c, root, w, h);
        for _ in 0..notches {
            press(&c, root, g.0 + g.2 as i16 / 2, g.1 + g.3 as i16 / 2, button);
            pause(30);
        }
        pause(700);
        let after = screen(&c, root, w, h);
        if button == 5 {
            moved(&before, &after, w, g)
        } else {
            moved(&after, &before, w, g)
        }
    };
    let one = turn(5, 1);
    let three = turn(5, 3);
    let back = turn(4, 3);
    eprintln!("one notch {one}, three quick ones {three}, back {back}");
    assert!((80..=130).contains(&one), "{one}");
    assert!(
        three.abs_diff(3 * one) <= 3,
        "{three} for three times {one}"
    );
    assert!(back.abs_diff(three) <= 3, "{back} back from {three}");
}

/// Every page as PNGs under `HIGHDIVE_SHOTS`, and each one drawn whatever the size.
fn settings_pages(name: &'static str, scale: &'static str, text: &'static str, narrow: bool) {
    // The provider's own model, which has thinking levels to choose from.
    const FULL: &str =
        "engine = \"openai\"\nvoice_model = \"medium\"\ndaily_spend_cap_cents = 500\n";
    draw_settings(
        Look {
            name,
            config: FULL,
            scale,
            text,
            narrow,
        },
        true,
    );
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn every_settings_page_is_drawn() {
    settings_pages("100", "1", "1.0", false);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn every_settings_page_is_drawn_at_150_percent() {
    settings_pages("150", "1.5", "1.0", false);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn every_settings_page_is_drawn_with_large_text() {
    settings_pages("large-text", "1", "1.5", false);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn every_settings_page_is_drawn_narrow() {
    settings_pages("narrow", "1", "1.0", true);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn every_settings_page_is_drawn_narrow_with_large_text() {
    settings_pages("narrow-large-text", "1", "1.5", true);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn settings_are_drawn_for_each_kind_of_provider() {
    const LONG: &str = "engine = \"openai\"\nmodel = \"meta-llama/llama-4-maverick-17b-128e-instruct-preview-2026-extended\"\n";
    for (name, config) in [
        ("no-provider", ""),
        ("long-model", LONG),
        ("no-key", "engine = \"anthropic\"\n"),
        ("databricks", "engine = \"databricks\"\n"),
    ] {
        draw_settings(
            Look {
                name,
                config,
                scale: "1",
                text: "1.0",
                narrow: false,
            },
            false,
        );
    }
}

fn draw_settings(it: Look, every: bool) {
    let (_dir, mut ui) = look(&it);
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    if it.narrow {
        c.configure_window(page, &ConfigureWindowAux::new().width(400))
            .unwrap();
        c.flush().unwrap();
    }
    pause(1500);
    let shot = |what: &str| shoot_page(&c, root, page, &format!("{}-{what}", it.name));
    let keys = |keys: &[u32]| {
        type_keys(&c, keys);
        pause(600);
    };
    shot("home");
    shift_tab(&c);
    pause(600);
    shot("home-bottom");
    // Closed and opened again, it is at the top with nothing focused.
    keys(&[ESCAPE]);
    closed(&c, root);
    let reopen = |ui: &mut Ui| {
        open_settings(ui, &c, root);
        pause(900);
    };
    reopen(&mut ui);
    if !every {
        // Model, then the provider's page.
        keys(&[TAB, RETURN]);
        shot("model");
        if !it.config.is_empty() {
            keys(&[ESCAPE, TAB, RETURN]);
            shot("provider");
        }
        return;
    }
    // Above the title there is only the page's own colour: the software renderer once left icons of
    // rows scrolled out of the list there.
    let bare_top = |what: &str| {
        let g = geometry(&c, page);
        let (_, _, w, h) = geometry(&c, root);
        let pixels = screen(&c, root, w, h);
        let stray = count_if(&pixels, w, (g.0, g.1, g.2, 14), |p| p != [0x07, 0x08, 0x0b]);
        assert_eq!(
            stray, 0,
            "{}-{what}: something is drawn above the title",
            it.name
        );
    };
    let rows = [
        "model",
        "provider",
        "voice",
        "reply-text",
        "shortcuts",
        "pointer",
        "permissions",
        "instructions",
        "memory",
    ];
    for row in rows {
        keys(&[TAB, RETURN]);
        shot(row);
        bare_top(row);
        if row == "provider" {
            keys(&[TAB, RETURN]);
            shot("choose-a-provider");
            keys(&[ESCAPE]);
        }
        if row == "voice" {
            shift_tab(&c);
            pause(600);
            shot("voice-bottom");
            keys(&[RETURN]);
            shot("spoken-language");
            keys(&[ESCAPE]);
            // Back on the row of the language: how well it hears is above the key and the switch.
            for _ in 0..3 {
                shift_tab(&c);
            }
            keys(&[RETURN]);
            shot("how-well");
            keys(&[ESCAPE]);
        }
        keys(&[ESCAPE]);
    }
}

/// The listener, the connection check and what the voice page asks, as one stub `highdive`.
fn live_stub() -> String {
    VOICE_STUB.replacen(
        "case \"$*\" in\n",
        r#"case "$*" in
"listen --bar") while read -r line; do echo "$line" >> "$D/lines"; done ;;
models*) printf 'gemini-a\ngemini-b\ngemini-4-live\n' ;;
"#,
        1,
    )
}

/// A talk; "ready" is a session for typed requests, whose microphone is closed.
fn live(ui: &mut Ui, state: &str, text: &str, screen: bool) {
    ui.send(&VoiceEvent::Live {
        state: state.into(),
        text: text.into(),
        hears: state != "ready",
        screen,
    });
}

const LARGE_TEXT: &str = "[org/gnome/desktop/interface]\ntext-scaling-factor=1.5\n";

fn pick_live_model(prefix: &str, appearance: Option<&str>) {
    let config = "engine = \"gemini\"\nvoice_language = \"en\"\n";
    let (_dir, mut ui) = bar_with_stub_seen(config, &live_stub(), appearance);
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    let shot = |name: &str| {
        pause(900);
        shoot_page(&c, root, page, &format!("{prefix}{name}"));
    };
    shot("1-home");
    type_keys(&c, &[TAB, RETURN]);
    shot("2-models");
    // Recommended (chosen), Gemini Live, Gemini 4 Live. The one the provider lists too is there once.
    shift_tab(&c);
    shift_tab(&c);
    type_keys(&c, &[DOWN, DOWN, RETURN]);
    saved(&ui, r#"live_model = "gemini-4-live""#);
    saved(&ui, "live_screen = true");
    shot("3-picked");
    // Its page stays, with the switch above the list. Off counts at once.
    shift_tab(&c);
    type_keys(&c, &text_keys(" "));
    saved(&ui, "live_screen = false");
    shot("4-screen-off");
    type_keys(&c, &[ESCAPE]);
    shot("5-home");
    type_keys(&c, &[RETURN]);
    pause(900);
    // Any other model ends it.
    shift_tab(&c);
    shift_tab(&c);
    type_keys(&c, &[UP, UP, RETURN]);
    saved(&ui, r#"live_model = """#);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_live_model_is_picked_in_the_model_list() {
    pick_live_model("live-pick-", None);
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_live_model_is_picked_with_large_text() {
    pick_live_model("live-pick-large-", Some(LARGE_TEXT));
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_typed_live_model_brings_its_maker() {
    // Enough models for the list to have its search field, which takes a typed id.
    let stub = PAGES_STUB.replace("gpt-beta\\n", "gpt-beta\\nb\\nc\\nd\\ne\\nf\\ng\\n");
    let config = "engine = \"compatible\"\nbase_url = \"http://localhost:9/v1\"\nmodel = \"x\"\n";
    let (_dir, mut ui) = bar_with_stub(config, &stub);
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    pause(900);
    type_keys(&c, &[TAB, RETURN]);
    pause(900);
    type_keys(&c, &[TAB]);
    type_keys(&c, &text_keys("gemini-live-1"));
    type_keys(&c, &[RETURN]);
    saved(&ui, r#"live_model = "gemini-live-1""#);
}

/// The ink of the settings page in a part of it: every row of pixels that is not the background there.
fn inked(c: &RustConnection, root: Window, page: Window, x: (i16, i16), y: (i16, i16)) -> Vec<i16> {
    let g = geometry(c, page);
    let (_, _, w, h) = geometry(c, root);
    let bgr = screen(c, root, w, h);
    let at = |px: i16, py: i16| pixel(&bgr, w, (g.0 + px) as usize, (g.1 + py) as usize);
    (y.0..y.1)
        .filter(|&py| {
            let bare = at(x.0, py);
            (x.0..x.1).any(|px| at(px, py).iter().zip(bare).any(|(a, b)| a.abs_diff(b) > 40))
        })
        .collect()
}

/// The arrows of the rows on the settings page: the left edge of their ink and their middle.
fn arrows(c: &RustConnection, root: Window, page: Window) -> Vec<(i16, i16)> {
    let g = geometry(c, page);
    let (_, _, w, h) = geometry(c, root);
    let bgr = screen(c, root, w, h);
    let arrow = |px: i16, py: i16| {
        let p = pixel(&bgr, w, (g.0 + px) as usize, (g.1 + py) as usize);
        about(p, [0x6b, 0x72, 0x80])
    };
    let across = g.2 as i16 - 70..g.2 as i16 - 20;
    let mut found: Vec<(i16, i16, i16)> = Vec::new();
    for py in 80..g.3 as i16 {
        let Some(left) = across.clone().find(|&px| arrow(px, py)) else {
            continue;
        };
        match found.last_mut() {
            Some((x, _, end)) if py - *end < 8 => (*x, *end) = ((*x).min(left), py),
            _ => found.push((left, py, py)),
        }
    }
    found
        .into_iter()
        .map(|(x, top, end)| (x, (top + end) / 2))
        .collect()
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn a_settings_rows_value_is_level_with_its_arrow() {
    // The voice row has a hint under its name and a value beside it.
    let (_dir, mut ui) = bar_with_stub(
        "voice_language = \"en\"\nlive_model = \"gemini-live-1\"\nlive_screen = true\n",
        &live_stub(),
    );
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    pause(900);
    shoot_page(&c, root, page, "rows-home");
    let mut valued = 0;
    for (left, middle) in arrows(&c, root, page) {
        // The end of the value, where no hint may be either.
        let ink = inked(
            &c,
            root,
            page,
            (left - 44, left - 6),
            (middle - 26, middle + 27),
        );
        let (Some(&top), Some(&bottom)) = (ink.first(), ink.last()) else {
            continue;
        };
        valued += 1;
        assert!(
            ((top + bottom) / 2 - middle).abs() <= 3,
            "the value beside the arrow at {middle} spans {top} to {bottom}"
        );
    }
    assert!(valued >= 4, "only {valued} rows with a value");
}

#[test]
#[ignore = "opens windows with a stub highdive, only inside dedicated xvfb-run"]
fn settings_say_that_the_live_model_is_running() {
    let on = "voice_language = \"en\"\nlive_model = \"gemini-live-1\"\nlive_screen = true\n";
    let (_dir, mut ui) = bar_with_stub(on, &live_stub());
    let (c, root, _, _) = connect();
    let page = open_settings(&mut ui, &c, root);
    pause(900);
    // The line under "Highdive", right of the dots.
    let header = || {
        pause(900);
        let g = geometry(&c, page);
        let (_, _, w, h) = geometry(&c, root);
        let bgr = screen(&c, root, w, h);
        (40..66)
            .flat_map(|y| (80..300).map(move |x| (g.0 + x, g.1 + y)))
            .map(|(x, y)| pixel(&bgr, w, x as usize, y as usize))
            .collect::<Vec<_>>()
    };
    let idle = header();
    live(&mut ui, "listening", "", false);
    assert!(header() != idle, "a talk runs and Settings does not say so");
    shoot_page(&c, root, page, "live-running");
    live(&mut ui, "ended", "", false);
    assert!(
        header() == idle,
        "the talk ended and Settings still says so"
    );
    // One that sees the screen is not to see Settings. There is no window manager, so this looks
    // for the request to one.
    let root_events = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    c.change_window_attributes(root, &root_events)
        .unwrap()
        .check()
        .unwrap();
    live(&mut ui, "connecting", "", true);
    until("Settings to be minimized", || {
        while let Some(event) = c.poll_for_event().unwrap() {
            if let x11rb::protocol::Event::ClientMessage(m) = event
                && m.window == page
                && m.data.as_data32()[0] == 3
            {
                return Some(());
            }
        }
        None
    });
    live(&mut ui, "ended", "", false);
    let none = ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT);
    c.change_window_attributes(root, &none).unwrap();
}

/// Every state of a live model's session, as the bar draws it.
fn show_live_states(ui: &mut Ui, prefix: &str) {
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let shot = |name: &str| {
        pause(900);
        let g = geometry(&c, bar);
        let w = geometry(&c, root).2 as i16;
        let area = (0, 0, w as u16, (g.1 + g.3 as i16 + 150) as u16);
        shoot(&c, root, area, &format!("{prefix}{name}"));
    };
    for state in [
        "connecting",
        "listening",
        "speaking",
        "working",
        "waiting",
        "ready",
    ] {
        live(ui, state, "", false);
        until("Stop beside every live state", || {
            stop_shown(&c, bar).then_some(())
        });
        shot(state);
    }
    // A step it takes is named, and what came of it is left to its own words.
    live(ui, "working", "", true);
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: r#"open_app {"name":"Calculator"}"#.into(),
    });
    shot("step");
    ui.send(&VoiceEvent::Status {
        state: "failed".into(),
        text: "no such app".into(),
    });
    shot("step-failed");
    live(ui, "listening", "", true);
    shot("sees-screen");
    // The model's words, while the state stays.
    live(ui, "said", "Discord is open.", true);
    until("the words", || window(&c, root, "Highdive reply"));
    live(ui, "said", "Discord is open. What shall I write?", true);
    assert!(stop_shown(&c, bar));
    shot("said");
    live(
        ui,
        "speaking",
        "The video library could not be downloaded. It cannot see your screen.",
        false,
    );
    shot("blind");
    ui.send(&VoiceEvent::Approval {
        id: 7,
        text: "Delete the file report.txt".into(),
    });
    shot("approval");
    ui.send(&VoiceEvent::Approval {
        id: 0,
        text: String::new(),
    });
    live(
        ui,
        "ended",
        "The talk ended after two quiet minutes.",
        false,
    );
    until("the bar to be idle", || {
        (!stop_shown(&c, bar)).then_some(())
    });
    shot("ended");
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn the_bar_says_live_in_every_state_and_ends_it_at_once() {
    let (_dir, mut ui) = bar_with_stub("live_model = \"gemini-live-1\"\n", &live_stub());
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(750);
    let lines = ui._runtime.path().join("lines");
    let said = move || std::fs::read_to_string(&lines).unwrap_or_default();
    let heard = |what: &str| until(what, || (said() == what).then_some(()));
    // No speech model is chosen, and the button still starts it.
    click_tool(&c, root, bar, MIC);
    heard("open\n");
    live(&mut ui, "listening", "", false);
    pause(900);
    // The button with a task's Stop beside it: microphone, keyboard, close.
    click_tool(&c, root, bar, tool(2, 3));
    heard("open\nclose\n");
    live(&mut ui, "ended", "Ended by you.", false);
    pause(900);
    // The talk key starts it without a click; Stop ends it without waiting for an answer.
    live(&mut ui, "connecting", "", false);
    live(&mut ui, "speaking", "", false);
    until("Stop", || stop_shown(&c, bar).then_some(()));
    pause(900);
    let (x, y) = stop_button(&c, bar);
    click(&c, root, x, y);
    heard("open\nclose\nclose\n");
    asked_to_stop(&mut ui);
    until("the bar to be idle", || {
        (!stop_shown(&c, bar)).then_some(())
    });
    c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, 5, 500, 0)
        .unwrap();
    c.flush().unwrap();
    show_live_states(&mut ui, "bar-");
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn a_typed_request_reaches_the_live_model_with_its_microphone_closed() {
    let (_dir, mut ui) = bar_with_stub("live_model = \"gemini-4-live\"\n", &live_stub());
    let (c, root, _, _) = connect();
    let bar = until("the bar", || window(&c, root, "Highdive"));
    pause(750);
    let (x, y) = at_bar(&c, bar, 0, DROP_Y);
    click(&c, root, x, y);
    let input = until("the text box", || window(&c, root, "Highdive input"));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("open paint"));
    type_keys(&c, &[RETURN]);
    // The daemon says whose request it is.
    loop {
        let (mut stream, _) = accept(&ui.daemon, &mut ui.child);
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        if line.contains("open paint") {
            stream.write_all(b"{\"live\":true}\n").unwrap();
            break;
        }
        stream.write_all(b"{}\n").unwrap();
    }
    let lines = ui._runtime.path().join("lines");
    until("the request in the listener", || {
        (std::fs::read_to_string(&lines).unwrap_or_default() == "\"open paint\"\n").then_some(())
    });
    live(&mut ui, "ready", "", false);
    pause(900);
    // The button opens the microphone; it does not close what never listened.
    click_tool(&c, root, bar, tool(2, 3));
    until("the microphone to open", || {
        (std::fs::read_to_string(&lines).unwrap_or_default() == "\"open paint\"\nopen\n")
            .then_some(())
    });
}

#[test]
#[ignore = "opens a bar with a stub voice process, only inside dedicated xvfb-run"]
fn the_live_bar_fits_large_text() {
    let (_dir, mut ui) = bar_with_stub_seen(
        "live_model = \"gemini-live-1\"\n",
        &live_stub(),
        Some(LARGE_TEXT),
    );
    show_live_states(&mut ui, "large-bar-");
}
