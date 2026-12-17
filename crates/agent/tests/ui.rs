//! The real bar and overlay (the `highdive-ui` binary, built first with `cargo build -p highdive-ui`) on a
//! real X server, with a scripted daemon on the control socket. Lives here because the ui crate's own
//! test targets cannot link its Qt bridge. Run only inside a dedicated xvfb-run, never on a live desktop:
//! they open windows and click.
#![cfg(target_os = "linux")]
use highdive_core::{VoiceEvent, overlay::Shape};
use highdive_desktop::{capture::filter::blank, x11::X11};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    process::{Child, Command},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{shape, xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
};

/// One screen for all the tests: each one needs it to itself.
static SCREEN: Mutex<()> = Mutex::new(());

struct Ui {
    _screen: MutexGuard<'static, ()>,
    child: Child,
    _runtime: tempfile::TempDir,
    config: tempfile::TempDir,
    daemon: UnixListener,
    /// The bar's and the overlay's subscriptions: events written here show on both.
    subscribers: Vec<UnixStream>,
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
    /// `config` is the text of config.toml.
    fn start(config: &str) -> Self {
        let screen = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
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
        std::fs::write(home.path().join("highdive/config.toml"), config).unwrap();
        let mut child = Command::new(ui_binary())
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("XDG_CONFIG_HOME", home.path())
            .env("QT_QUICK_BACKEND", "software")
            .env_remove("WAYLAND_DISPLAY")
            .spawn()
            .unwrap();
        let subscribers = (0..2)
            .map(|_| {
                let (mut stream, _) = accept(&daemon, &mut child);
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                assert_eq!(line.trim(), r#"{"command":"subscribe"}"#);
                stream.write_all(b"{\"status\":\"running\"}\n").unwrap();
                stream
            })
            .collect();
        Self {
            _screen: screen,
            child,
            _runtime: runtime,
            config: home,
            daemon,
            subscribers,
        }
    }

    /// A new config.toml, as the agent's `set_subtitle_style` writes it.
    fn set_config(&self, text: &str) {
        std::fs::write(self.config.path().join("highdive/config.toml"), text).unwrap();
    }

    fn send(&mut self, event: &VoiceEvent) {
        let mut line = serde_json::to_vec(event).unwrap();
        line.push(b'\n');
        for stream in &mut self.subscribers {
            stream.write_all(&line).unwrap();
        }
    }
}

fn connect() -> (RustConnection, Window, u16, u16) {
    let (c, screen) = x11rb::connect(None).unwrap();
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

/// The mapped top-level window with this title.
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
            mapped && named
        })
}

const RED: [u8; 3] = [0xff, 0x4d, 0x45];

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

    // The ellipse is centred on the rectangle, grown by 6, and the stroke is 4 wide: its right end is at x = 306.
    until("the circle", || {
        near(pixel(&screen(&c, root, w, h), w, 306, 180), RED).then_some(())
    });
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
            .any(|r| (r.x..r.x + r.width).contains(&306) && (r.y..r.y + r.height).contains(&180)),
        "{own:?}"
    );
    let mut frame = screen(&c, root, w, h);
    assert!(near(pixel(&frame, w, 306, 180), RED));
    blank(&mut frame, usize::from(w), &own);
    assert_eq!(
        pixel(&frame, w, 306, 180),
        [0, 0, 0],
        "the circle is gone from the model's copy"
    );
    assert_eq!(
        frame.iter().filter(|&&b| b > 0xf0).count(),
        0,
        "so is the label: nothing bright is left on screen"
    );

    // Clearing takes the window down.
    ui.send(&VoiceEvent::Annotate {
        shapes: vec![],
        seconds: 0,
    });
    until("the overlay to go", || {
        window(&c, root, "Highdive overlay").is_none().then_some(())
    });
    let _ = &ui.daemon;
}

fn geometry(c: &RustConnection, w: Window) -> (i16, i16, u16, u16) {
    let g = c.get_geometry(w).unwrap().reply().unwrap();
    (g.x, g.y, g.width, g.height)
}

fn count(bgr: &[u8], w: u16, area: (i16, i16, u16, u16), color: [u8; 3]) -> usize {
    let (x, y, aw, ah) = area;
    (x..x + aw as i16)
        .flat_map(|px| (y..y + ah as i16).map(move |py| (px as usize, py as usize)))
        .filter(|&(px, py)| near(pixel(bgr, w, px, py), color))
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
    let bar = until("the bar", || window(&c, root, "Highdive"));
    let area = geometry(&c, bar);
    // A 30 px line makes the bar taller than the 52 px default.
    assert!(area.3 > 52, "bar height {}", area.3);
    let shot = screen(&c, root, w, h);
    assert!(
        count(&shot, w, area, [0xff, 0xe1, 0x4d]) > 60,
        "yellow text"
    );
    assert!(
        count(&shot, w, area, [0x0b, 0x1f, 0x4d]) > 1000,
        "navy background"
    );
    assert_eq!(
        count(&shot, w, area, [0xf5, 0xf8, 0xff]),
        0,
        "none of the default text colour"
    );

    // The agent changes the style: the next status line brings the new look, no restart.
    ui.set_config(
        "subtitle_color = '#ffffff'\nsubtitle_background = '#000000'\nsubtitle_size = 44\n",
    );
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "Bigger now".into(),
    });
    let bigger = until("a taller bar", || {
        let g = geometry(&c, window(&c, root, "Highdive")?);
        (g.3 > area.3).then_some(g)
    });
    let shot = screen(&c, root, w, h);
    assert!(
        count(&shot, w, bigger, [0xff, 0xff, 0xff]) > 100,
        "white text"
    );
    assert_eq!(
        count(&shot, w, bigger, [0xff, 0xe1, 0x4d]),
        0,
        "no yellow left"
    );
}

fn click(c: &RustConnection, root: Window, x: i16, y: i16) {
    c.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, 0, root, x, y, 0)
        .unwrap();
    c.xtest_fake_input(BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0)
        .unwrap();
    c.xtest_fake_input(BUTTON_RELEASE_EVENT, 1, 0, root, 0, 0, 0)
        .unwrap();
    c.flush().unwrap();
}

/// Type text on the keyboard the X server has, with real key events.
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

/// The line the daemon is sent by the text box, answered as the daemon answers a reflex.
fn said(ui: &mut Ui) -> String {
    let (stream, _) = accept(&ui.daemon, &mut ui.child);
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    (&stream).write_all(b"{\"acting\":false}\n").unwrap();
    line.trim().to_string()
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_text_box_takes_typed_requests_and_escape_closes_it_without_sending() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: "Opening settings".into(),
    });
    let controls = until("the controls", || window(&c, root, "Highdive controls"));
    let open = |controls: Window| {
        // The Type button is the first of the row.
        let g = geometry(&c, controls);
        click(&c, root, g.0 + 40, g.1 + g.3 as i16 / 2);
        until("the text box", || window(&c, root, "Highdive input"))
    };

    // Typed with real key events into the box, sent with Enter, and the box closes.
    let input = open(controls);
    let g = geometry(&c, input);
    // Without a window manager the pointer decides which window gets keys.
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("open the settings"));
    type_keys(&c, &[RETURN]);
    assert_eq!(
        said(&mut ui),
        r#"{"command":"say","text":"open the settings"}"#
    );
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });

    // The reflex words are typed the same way: the daemon, not the box, decides what they are.
    let input = open(until("the controls", || {
        window(&c, root, "Highdive controls")
    }));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("stop"));
    type_keys(&c, &[RETURN]);
    assert_eq!(said(&mut ui), r#"{"command":"say","text":"stop"}"#);

    // Escape closes the box and sends nothing.
    let input = open(until("the controls", || {
        window(&c, root, "Highdive controls")
    }));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("never sent"));
    type_keys(&c, &[ESCAPE]);
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    ui.daemon.set_nonblocking(true).unwrap();
    assert!(ui.daemon.accept().is_err(), "nothing was sent");
}
