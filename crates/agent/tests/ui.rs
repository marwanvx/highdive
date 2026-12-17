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
    /// The subscriptions of the bar, the overlay and the settings page: events written here reach all three.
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
            // The page talks to the keyring on the session bus: never to the owner's.
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .spawn()
            .unwrap();
        let subscribers = (0..3)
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
    // X11 can map or resize the window before Qt paints the corresponding frame.
    let height = until("yellow text on navy in a bar taller than 52 px", || {
        let area = geometry(&c, window(&c, root, "Highdive")?);
        if area.3 <= 52 {
            return None;
        }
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
    until("white text with no yellow left in a taller bar", || {
        let area = geometry(&c, window(&c, root, "Highdive")?);
        if area.3 <= height {
            return None;
        }
        let shot = screen(&c, root, w, h);
        (count(&shot, w, area, [0xff; 3]) > 100 && count(&shot, w, area, [0xff, 0xe1, 0x4d]) == 0)
            .then_some(())
    });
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

const TAB: u32 = 0xff09;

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
    page
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_settings_page_saves_choices_by_keyboard_keeps_comments_and_refuses_unreadable_subtitles() {
    let mut ui = Ui::start(
        "# my setup\nlanguage = 'ar' # always Arabic\nsubtitle_color = '#ffffff'\nsubtitle_background = '#000000'\n",
    );
    let (c, root, w, h) = connect();
    let page = open_settings(&mut ui, &c, root);
    // Tab walks the pills in page order (engine 5, speed 2, sharing 2, then pointer speed: instant, fast,
    // normal, slow); Space picks the one that has the focus.
    for _ in 0..13 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &text_keys(" "));
    until("the pointer speed in config.toml", || {
        ui.config_text()
            .contains("pointer_speed = \"slow\"")
            .then_some(())
    });
    let saved = ui.config_text();
    assert!(
        saved.contains("# my setup\n") && saved.contains("language = 'ar' # always Arabic\n"),
        "the user's comments and layout stay:\n{saved}"
    );

    // The page shows what was saved: the chosen pill is the highlighted one.
    let g = geometry(&c, page);
    let shot = screen(&c, root, w, h);
    assert!(
        count(&shot, w, g, [0x2d, 0x4a, 0x6e]) > 2000,
        "chosen pills are drawn selected"
    );

    // Approvals follow Teach me. Pick Full access with the keyboard.
    for _ in 13..26 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &[RETURN]);
    until("full access in config.toml", || {
        ui.config_text()
            .contains(r#"approvals = "never""#)
            .then_some(())
    });
    let saved = ui.config_text();

    // Background white under white text cannot be read: refused, nothing is written, the page says why.
    // (pointer 13, talking 14-15, language 16-18, model 19-22, teach 23-24, approvals 25-26, cap 27, colours 28-37, then
    // backgrounds from 38: white is the first.)
    for _ in 26..38 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &text_keys(" "));
    until("the refusal on the page", || {
        let shot = screen(&c, root, w, h);
        (count(&shot, w, g, [0xff, 0x8a, 0x8a]) > 30).then_some(())
    });
    assert_eq!(ui.config_text(), saved, "an unreadable pair writes nothing");

    // Bigger (after the 20 swatches and Smaller) is a valid change: 17 px becomes 19.
    for _ in 0..11 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &[RETURN]);
    until("the new size", || {
        ui.config_text()
            .contains("subtitle_size = 19")
            .then_some(())
    });
    assert!(
        ui.config_text()
            .contains("language = 'ar' # always Arabic\n")
    );

    // Escape closes the page without ending the app.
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
    ui.send(&VoiceEvent::Open {
        page: Page::Settings,
    });
    until("the page again", || window(&c, root, "Highdive settings"));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn an_api_key_never_reaches_config_toml_even_when_the_keyring_is_missing() {
    let mut ui = Ui::start("engine = 'anthropic'\n");
    let (c, root, w, h) = connect();
    let page = open_settings(&mut ui, &c, root);
    let before = ui.config_text();
    // Engine pills 1-5, then the key field (6) and Save (7).
    for _ in 0..6 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &text_keys("sk-ant-secret-123"));
    type_keys(&c, &[TAB]);
    type_keys(&c, &[RETURN]);
    // No Secret Service is on this bus: the page says so, and the key is nowhere on disk.
    let g = geometry(&c, page);
    until("the keyring complaint", || {
        let shot = screen(&c, root, w, h);
        (count(&shot, w, g, [0xff, 0x8a, 0x8a]) > 30).then_some(())
    });
    assert_eq!(ui.config_text(), before);
    assert!(!ui.config_text().contains("sk-ant"));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_model_id_of_a_key_engine_is_saved_from_its_field_and_a_key_is_not_written_with_it() {
    let mut ui = Ui::start("engine = 'compatible'\n");
    let (c, root, _, _) = connect();
    open_settings(&mut ui, &c, root);
    // Engine pills 1-5, key field 6, Save 7, then the model id field; Tab out of it saves.
    for _ in 0..8 {
        type_keys(&c, &[TAB]);
    }
    type_keys(&c, &text_keys("google/gemini-2.5-flash"));
    type_keys(&c, &[TAB]);
    until("the model in config.toml", || {
        ui.config_text()
            .contains(r#"model = "google/gemini-2.5-flash""#)
            .then_some(())
    });
    assert!(ui.config_text().contains("engine = 'compatible'"));
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn the_type_shortcut_opens_the_text_box_from_idle() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    assert!(
        window(&c, root, "Highdive").is_none(),
        "nothing shows when idle"
    );
    ui.send(&VoiceEvent::Open { page: Page::Text });
    let input = until("the text box", || window(&c, root, "Highdive input"));
    let g = geometry(&c, input);
    click(&c, root, g.0 + 100, g.1 + 20);
    type_keys(&c, &text_keys("open settings"));
    type_keys(&c, &[RETURN]);
    assert_eq!(said(&mut ui), r#"{"command":"say","text":"open settings"}"#);
    until("the box to close", || {
        window(&c, root, "Highdive input").is_none().then_some(())
    });
}

#[test]
#[ignore = "opens windows, run only inside a dedicated xvfb-run"]
fn conversation_panel_tracks_voice_and_reply() {
    let mut ui = Ui::start("");
    let (c, root, _, _) = connect();
    ui.send(&VoiceEvent::Listening);
    let bar = until("idle bar", || window(&c, root, "Highdive"));
    let painted_from = |rgb: [u8; 3], offset: usize| {
        let start = Instant::now();
        loop {
            let g = geometry(&c, bar);
            let image = c
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    bar,
                    0,
                    0,
                    g.2.min(160),
                    g.3.min(32),
                    !0,
                )
                .unwrap()
                .reply()
                .unwrap();
            if image
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .any(|(i, p)| {
                    i % usize::from(g.2.min(160)) >= offset && near([p[2], p[1], p[0]], rgb)
                })
            {
                return g.3;
            }
            assert!(start.elapsed() < Duration::from_secs(3), "missing {rgb:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let painted = |rgb| painted_from(rgb, 0);
    painted([126, 191, 255]);
    let start = Instant::now();
    ui.send(&VoiceEvent::Push { down: true });
    let listening = painted([99, 230, 190]);
    let elapsed = start.elapsed();
    eprintln!("push event to Listening pixels {elapsed:?}");
    assert!(elapsed < Duration::from_millis(100));
    ui.send(&VoiceEvent::Level { percent: 70 });
    painted_from([99, 230, 190], 50);
    ui.send(&VoiceEvent::Partial {
        text: "سامع".into(),
    });
    until("partial transcript", || {
        (geometry(&c, bar).3 > listening).then_some(())
    });
    ui.send(&VoiceEvent::Push { down: false });
    painted([255, 212, 133]);
    ui.send(&VoiceEvent::Heard {
        text: "سامعني؟".into(),
        done: false,
    });
    ui.send(&VoiceEvent::Status {
        state: "working".into(),
        text: "screenshot".into(),
    });
    let acting = painted([255, 157, 122]);
    ui.send(&VoiceEvent::Status {
        state: "done".into(),
        text: "أيوه، سامعك.".into(),
    });
    ui.send(&VoiceEvent::Speaking { active: true });
    assert!(painted([201, 167, 255]) > acting);
    ui.send(&VoiceEvent::Speaking { active: false });
    painted([126, 191, 255]);
    ui.send(&VoiceEvent::Push { down: true });
    assert!(
        painted([99, 230, 190]) > listening,
        "prior turn remains visible"
    );
}
