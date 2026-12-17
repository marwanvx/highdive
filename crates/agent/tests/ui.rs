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
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{shape, xproto::*},
    rust_connection::RustConnection,
};

struct Ui {
    child: Child,
    _runtime: tempfile::TempDir,
    _config: tempfile::TempDir,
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

impl Ui {
    /// `config` is the text of config.toml.
    fn start(config: &str) -> Self {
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
        let child = Command::new(ui_binary())
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("XDG_CONFIG_HOME", home.path())
            .env("QT_QUICK_BACKEND", "software")
            .env_remove("WAYLAND_DISPLAY")
            .spawn()
            .unwrap();
        let subscribers = (0..2)
            .map(|_| {
                let (mut stream, _) = daemon.accept().unwrap();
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
            child,
            _runtime: runtime,
            _config: home,
            daemon,
            subscribers,
        }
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
