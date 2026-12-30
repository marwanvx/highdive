#![cfg(target_os = "linux")]
use highdive_desktop::{
    adapters::{Button, Capture, Input, InputEvent::*},
    x11::X11,
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event, randr,
        shape::{ConnectionExt as _, SK, SO},
        xproto::*,
    },
    wrapper::ConnectionExt as _,
};

/// Xvfb sometimes resets a connection made while another client is going away; retry that.
fn retry<T, E: std::fmt::Debug>(mut connect: impl FnMut() -> Result<T, E>) -> T {
    for _ in 0..9 {
        if let Ok(v) = connect() {
            return v;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    connect().unwrap()
}

/// Tests share one X server and its focus, so input tests run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn window_events_and_pixels() {
    let _serial = SERIAL.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = &c.setup().roots[screen];
    let win = c.generate_id().unwrap();
    let mask = EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::KEY_PRESS
        | EventMask::KEY_RELEASE;
    c.create_window(
        0,
        win,
        root.root,
        40,
        30,
        160,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0x123456u32)
            .event_mask(mask),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();
    let mut x = retry(X11::connect);
    for event in [
        Move { x: -1., y: 0. },
        Move { x: 0., y: 65535. },
        Scroll {
            dx: 1,
            dy: i32::MIN,
        },
        Chord(vec![29, u32::MAX]),
        Chord(vec![29, 29]),
    ] {
        assert!(x.dispatch(authorize(event)).await.is_err());
    }
    for event in [
        Move { x: 60.7, y: 52. },
        Click(Button::Left),
        Move { x: 60.7, y: 52. },
        DoubleClick(Button::Right),
        Chord(vec![29, 30]),
        Move { x: 60.7, y: 52. },
        Scroll { dx: -1, dy: 2 },
        Move { x: 60.7, y: 52. },
        Scroll { dx: 1, dy: -1 },
    ] {
        x.dispatch(authorize(event)).await.unwrap();
    }
    c.get_input_focus().unwrap().reply().unwrap();
    let mut events = vec![];
    while let Some(event) = c.poll_for_event().unwrap() {
        let (kind, detail, pos) = match event {
            Event::ButtonPress(e) | Event::ButtonRelease(e) => {
                (e.response_type, e.detail, (e.event_x, e.event_y))
            }
            Event::KeyPress(e) | Event::KeyRelease(e) => {
                (e.response_type, e.detail, (e.event_x, e.event_y))
            }
            _ => continue,
        };
        if kind == 4 || kind == 5 {
            assert_eq!(pos, (21, 22));
        }
        events.push((kind, detail));
    }
    assert_eq!(
        events,
        [
            (4, 1),
            (5, 1),
            (4, 3),
            (5, 3),
            (4, 3),
            (5, 3),
            (2, 37),
            (2, 38),
            (3, 38),
            (3, 37),
            (4, 5),
            (5, 5),
            (4, 5),
            (5, 5),
            (4, 6),
            (5, 6),
            (4, 4),
            (5, 4),
            (4, 7),
            (5, 7)
        ]
    );
    let frame = x.capture().await.unwrap();
    assert_eq!(
        (frame.width, frame.height),
        (root.width_in_pixels, root.height_in_pixels)
    );
    let offset = (52 * usize::from(frame.width) + 61) * 4;
    assert_eq!(&frame.bgrx[offset..offset + 3], &[0x56, 0x34, 0x12]);
}

fn text(text: &str, sensitive: bool) -> InputEvent {
    InputEvent::Text(highdive_core::action::Text {
        text: text.into(),
        sensitive,
    })
}

fn setxkbmap(layout: &str, variant: &str) {
    let status = std::process::Command::new("setxkbmap")
        .args(["-layout", layout, "-variant", variant])
        .status()
        .unwrap();
    assert!(status.success());
}

fn locked_group(c: &impl Connection) -> u8 {
    use x11rb::protocol::xkb;
    xkb::use_extension(c, 1, 0).unwrap().reply().unwrap();
    xkb::get_state(c, xkb::ID::USE_CORE_KBD.into())
        .unwrap()
        .reply()
        .unwrap()
        .locked_group
        .into()
}

fn lock_group(c: &impl Connection, group: u8) {
    use x11rb::protocol::xkb;
    xkb::use_extension(c, 1, 0).unwrap().reply().unwrap();
    xkb::latch_lock_state(
        c,
        xkb::ID::USE_CORE_KBD.into(),
        0u8.into(),
        0u8.into(),
        true,
        group.into(),
        0u8.into(),
        false,
        0,
    )
    .unwrap()
    .check()
    .unwrap();
}

/// Key presses the test window received as (evdev code, server state).
fn presses(c: &impl Connection) -> Vec<(u32, u32)> {
    c.get_input_focus().unwrap().reply().unwrap();
    let mut out = vec![];
    while let Some(event) = c.poll_for_event().unwrap() {
        if let Event::KeyPress(e) = event {
            out.push((u32::from(e.detail) - 8, u32::from(u16::from(e.state))));
        }
    }
    out
}

#[tokio::test]
#[ignore = "changes the keyboard layout, run only inside a dedicated xvfb-run"]
async fn exact_text_and_shortcuts_per_layout() {
    use highdive_desktop::keymap::{Active, Keymap, Modifier};
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let _serial = SERIAL.lock().await;
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    // Only XKB-aware clients see the layout group in event state, as toolkits do.
    x11rb::protocol::xkb::use_extension(&c, 1, 0)
        .unwrap()
        .reply()
        .unwrap();
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        root,
        0,
        0,
        50,
        50,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().event_mask(EventMask::KEY_PRESS),
    )
    .unwrap();
    c.map_window(win).unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32).unwrap();
    c.get_input_focus().unwrap().reply().unwrap();
    let mut x = retry(X11::connect);
    let greek = "γεια σου";
    // What the window received, decoded with the layout's own keymap, must be the text.
    let cases = [
        ("fr", "", "Bonjour, ça va ? 12 é è à ù ê ï €", "AZERTY"),
        ("de", "", "Zürich ß @ € Öl yz {} \\", "QWERTZ"),
        ("us", "intl", "it's \"quoted\" ~ ^ é ñ ü ç ê", "dead keys"),
        ("gr", "", greek, "Greek"),
    ];
    for (layout, variant, expected, name) in cases {
        setxkbmap(layout, variant);
        let keymap = Keymap::from_names("evdev", "pc105", layout, variant, "").unwrap();
        x.dispatch(authorize(text(expected, false)))
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(keymap.decode(&presses(&c)), expected, "{name}");
    }
    // Shortcuts name a character, not a position: Ctrl+A is the key that types a.
    for (layout, ch, evdev) in [("fr", 'a', 16), ("de", 'z', 21), ("us", 'z', 44)] {
        setxkbmap(layout, "");
        let keymap = Keymap::from_names("evdev", "pc105", layout, "", "").unwrap();
        let chord = keymap
            .shortcut(&[Modifier::Ctrl], ch, Active::default(), false)
            .unwrap();
        assert_eq!(chord, [29, evdev]);
        x.dispatch(authorize(Chord(chord))).await.unwrap();
        let got = presses(&c);
        assert_eq!(got.last().map(|p| p.0), Some(evdev));
        assert_eq!(keymap.decode(&got[1..]), ch.to_string());
        assert_ne!(got[1].1 & 4, 0, "Control is held");
    }
    // Layout switch: the user's group is restored, and typing follows a group the user picked.
    setxkbmap("us,gr", "");
    let both = Keymap::from_names("evdev", "pc105", "us,gr", "", "").unwrap();
    let mixed = format!("hello {greek} world");
    x.dispatch(authorize(text(&mixed, false))).await.unwrap();
    assert_eq!(both.decode(&presses(&c)), mixed);
    assert_eq!(locked_group(&c), 0);
    lock_group(&c, 1);
    x.dispatch(authorize(text("abc δ", false))).await.unwrap();
    assert_eq!(both.decode(&presses(&c)), "abc δ");
    assert_eq!(locked_group(&c), 1);
    // Text the keymap cannot type is refused, sensitive or not, and nothing reaches the window.
    setxkbmap("fr", "");
    let err = x
        .dispatch(authorize(text("пароль", true)))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
    let err = x
        .dispatch(authorize(text("日本", false)))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Unsupported);
    assert!(presses(&c).is_empty());
    setxkbmap("us", "");
}

/// A reparenting window manager puts the titled client inside an untitled frame under the root.
#[tokio::test]
#[ignore = "run only inside a dedicated xvfb-run"]
async fn own_windows_found_inside_a_window_manager_frame() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let _serial = SERIAL.lock().await;
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    let atom = |name: &str| {
        c.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    };
    let window = |parent, (x, y, w, h)| {
        let id = c.generate_id().unwrap();
        c.create_window(
            0,
            id,
            parent,
            x,
            y,
            w,
            h,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap()
        .check()
        .unwrap();
        c.map_window(id).unwrap().check().unwrap();
        id
    };
    let title = |id, text: &str| {
        c.change_property8(
            PropMode::REPLACE,
            id,
            atom("_NET_WM_NAME"),
            atom("UTF8_STRING"),
            text.as_bytes(),
        )
        .unwrap()
        .check()
        .unwrap();
    };
    // The frame is bigger than the client: title bar and border belong to the window as well.
    let frame = window(root, (100, 50, 220, 160));
    let ours = window(frame, (4, 24, 212, 132));
    title(ours, "Highdive bar");
    let other_frame = window(root, (400, 300, 80, 60));
    title(window(other_frame, (0, 10, 80, 50)), "Some other app");
    c.change_property32(
        PropMode::REPLACE,
        root,
        atom("_NET_CLIENT_LIST"),
        AtomEnum::WINDOW,
        &[ours],
    )
    .unwrap()
    .check()
    .unwrap();
    let found = retry(X11::connect).own_windows().unwrap();
    let hit = |x, y| {
        found
            .iter()
            .any(|r| (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y))
    };
    assert!(
        hit(101, 51) && hit(319, 209),
        "the whole frame is masked: {found:?}"
    );
    assert!(!hit(405, 305), "another app's frame is not: {found:?}");
    // Of the bar over another app's window only the part in use is hidden: the rest of its window
    // shows that app.
    let app = window(root, (0, 0, 640, 480));
    let bar = window(root, (100, 40, 380, 300));
    title(bar, "Highdive");
    let part = Rectangle {
        x: 80,
        y: 10,
        width: 200,
        height: 40,
    };
    c.shape_rectangles(
        SO::SET,
        SK::INPUT,
        ClipOrdering::UNSORTED,
        bar,
        0,
        0,
        &[part],
    )
    .unwrap()
    .check()
    .unwrap();
    c.set_input_focus(InputFocus::PARENT, app, x11rb::CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
    let scene = retry(X11::connect).model_scene(1).unwrap();
    assert!(scene.occluders.is_empty(), "{:?}", scene.occluders);
    assert!(
        (scene.overlays.iter()).any(|r| (r.x, r.y, r.width, r.height) == (180, 50, 200, 40)),
        "{:?}",
        scene.overlays
    );
    for id in [app, bar] {
        c.destroy_window(id).unwrap().check().unwrap();
    }
    c.change_property32(
        PropMode::REPLACE,
        root,
        atom("_NET_CLIENT_LIST"),
        AtomEnum::WINDOW,
        &[],
    )
    .unwrap()
    .check()
    .unwrap();
    for id in [frame, other_frame] {
        c.destroy_window(id).unwrap().check().unwrap();
    }
}

#[tokio::test]
#[ignore = "changes the monitor layout, run only inside a dedicated xvfb-run"]
async fn monitors_and_hotplug() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let _serial = SERIAL.lock().await;
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    let mut x = retry(X11::connect);
    let outputs = randr::get_screen_resources(&c, root)
        .unwrap()
        .reply()
        .unwrap()
        .outputs;
    let monitor = |name: &str, x, width, outputs: &[u32]| {
        let name = c
            .intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        randr::set_monitor(
            &c,
            root,
            randr::MonitorInfo {
                name,
                primary: false,
                automatic: false,
                x,
                y: 0,
                width,
                height: 600,
                width_in_millimeters: 0,
                height_in_millimeters: 0,
                outputs: outputs.to_vec(),
            },
        )
        .unwrap()
        .check()
        .unwrap();
        name
    };
    let left = monitor("left", 0, 640, &outputs);
    let right = monitor("right", 640, 640, &[]);
    assert_eq!(x.layout().unwrap().generation(), 1);
    let click = x.layout().unwrap().to_model(700., 10.).unwrap();
    assert_eq!((click.x, click.y), (60., 10.));
    assert_eq!(x.layout().unwrap().to_logical(&click).unwrap(), (700., 10.));
    // Unplug the right monitor and plug a different one in: the old click must not land.
    randr::delete_monitor(&c, root, right)
        .unwrap()
        .check()
        .unwrap();
    monitor("right", 700, 500, &[]);
    assert!(x.layout().unwrap().to_logical(&click).is_err());
    let again = x.layout().unwrap().to_model(700., 10.).unwrap();
    assert_eq!(x.layout().unwrap().to_logical(&again).unwrap(), (700., 10.));
    for name in ["right", "left"] {
        let atom = c
            .intern_atom(true, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        randr::delete_monitor(&c, root, atom)
            .unwrap()
            .check()
            .unwrap();
    }
    let _ = left;
}

use highdive_desktop::adapters::InputEvent;
fn authorize(event: InputEvent) -> highdive_core::action::Authorized {
    use highdive_core::action::*;
    let target = if matches!(event, InputEvent::Chord(_) | InputEvent::Text(_)) {
        Target::Focused
    } else {
        Target::Pointer
    };
    let action = Action {
        target,
        effect: Effect::Input(event),
    };
    let mut executor = Executor::new(action.target.clone(), action.effect.clone());
    let context = highdive_core::action::Context::focused(1);
    match executor.execute_in(action.clone(), context.clone(), |a| a) {
        Ok(authorized) => authorized,
        Err(Blocked::Confirm(prompt)) => {
            executor.approve(prompt);
            executor
                .execute_in(action, context, |a| a)
                .unwrap_or_else(|_| panic!("blocked test input"))
        }
        Err(_) => panic!("blocked test input"),
    }
}

#[test]
#[ignore = "requires XDG_SESSION_TYPE=x11 inside xvfb-run"]
fn doctor_recognizes_x11() {
    assert_eq!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("x11"));
    assert!(highdive_desktop::doctor::check());
}
