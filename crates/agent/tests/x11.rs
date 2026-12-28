//! The agent's pointer, keyboard and scroll tools against a real X server, through the executor and
//! the X11 backend. No portal is involved. Run only inside a dedicated xvfb-run.
#![cfg(target_os = "linux")]
use highdive_agent::{run::Tools, tools::parse, x11::X11Desktop};
use highdive_core::action::{Action, Effect, InputEvent, Risk, Target};
use highdive_desktop::{coords::Limit, keymap::Keymap, x11::X11};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
};

/// One pointer and one keyboard for the whole binary: the tests move it and read where it is, so they take turns.
static SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn retry<T, E: std::fmt::Debug>(mut connect: impl FnMut() -> Result<T, E>) -> T {
    for _ in 0..9 {
        if let Ok(v) = connect() {
            return v;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    connect().unwrap()
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn real_click_type_drag_and_scroll_through_the_executor() {
    let _server = SERVER.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    assert!(
        std::process::Command::new("setxkbmap")
            .args(["-layout", "us"])
            .status()
            .unwrap()
            .success()
    );
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        root,
        40,
        30,
        200,
        120,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0x123456u32)
            .event_mask(
                EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::KEY_PRESS
                    | EventMask::BUTTON_MOTION,
            ),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();

    let probe = retry(X11::connect);
    assert_eq!(probe.focused_id().unwrap(), u64::from(win));
    c.set_input_focus(InputFocus::NONE, 0u32, 0u32)
        .unwrap()
        .check()
        .unwrap();
    assert!(probe.focused_id().is_err());
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();

    let approvals = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = approvals.clone();
    let mut tools = Tools::new(X11Desktop::new(retry(X11::connect)), move |preview| {
        let expected = Action {
            target: Target::Focused,
            effect: match counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                0 => Effect::ClipboardRead,
                1 => Effect::Input(InputEvent::Chord(vec![28])),
                _ => panic!("unexpected approval"),
            },
        };
        assert!(
            preview.action() == &expected,
            "only clipboard read and Enter in an unknown field need confirmation"
        );
        assert_eq!(
            preview.action().risk_in(preview.context()),
            Risk::Irreversible,
            "the action policy treats both as irreversible"
        );
        std::future::ready(true)
    });
    tools.set_glide(std::time::Duration::ZERO);
    let mut run = async |name: &str, args: &str| {
        let r = tools.run("1", parse(name, args).unwrap()).await;
        // The window never repaints, so verification reports the true outcome for actions that
        // should change it; the input was still delivered, which the event log below proves.
        assert!(
            r.ok || r.text.contains("no visible change"),
            "{name}: {}",
            r.text
        );
        r
    };
    // A window above the focused client crosses its edge. Neither the overlap nor
    // the part outside the client may be included in the outgoing image, which is the window.
    let other = c.generate_id().unwrap();
    c.create_window(
        0,
        other,
        root,
        200,
        100,
        100,
        80,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(0xff00ffu32),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(other).unwrap().check().unwrap();
    let shot = run("screenshot", "{}").await.image.unwrap();
    assert_eq!((shot.width, shot.height), (200, 120));
    let start = (80 * shot.width as usize + 180) * 3;
    assert_eq!(&shot.bgr[start..start + 3], &[0; 3]);
    c.destroy_window(other).unwrap().check().unwrap();
    let offset = (5 * shot.width as usize + 5) * 3;
    assert_eq!(shot.bgr[offset..offset + 3], [0x56, 0x34, 0x12]);

    run("click", r#"{"at":{"x":60,"y":30}}"#).await;
    run("type_text", r#"{"text":"hi"}"#).await;
    run("press_keys", r#"{"keys":["ctrl","a"]}"#).await;
    run("drag", r#"{"from":{"x":20,"y":20},"to":{"x":80,"y":60}}"#).await;
    run(
        "scroll",
        r#"{"direction":"down","pages":0.33,"at":{"x":60,"y":30}}"#,
    )
    .await;
    // Nothing in the test window says Enter would send or pay, so it does not ask.
    run("clipboard_write", r#"{"text":"ordinary text"}"#).await;
    assert_eq!(run("clipboard_read", "{}").await.text, "ordinary text");
    run("press_keys", r#"{"keys":["enter"]}"#).await;
    run(
        "drag",
        r#"{"from":{"x":20,"y":20},"path":[{"x":20,"y":70}],"to":{"x":100,"y":70},"button":"middle"}"#,
    )
    .await;
    run("click", r#"{"at":{"x":60,"y":30},"keys":["ctrl"]}"#).await;
    drop(run);

    c.get_input_focus().unwrap().reply().unwrap();
    let mut drag_samples = vec![];
    let mut buttons = vec![];
    let mut with_ctrl = vec![];
    let mut keys = vec![];
    while let Some(event) = c.poll_for_event().unwrap() {
        match event {
            Event::MotionNotify(e) => drag_samples.push((e.event_x, e.event_y)),
            Event::ButtonPress(e) if u16::from(e.state) & 4 != 0 => with_ctrl.push(e.detail),
            Event::ButtonPress(e) => buttons.push((true, e.detail, (e.event_x, e.event_y))),
            Event::ButtonRelease(e) => buttons.push((false, e.detail, (e.event_x, e.event_y))),
            Event::KeyPress(e) => {
                keys.push((u32::from(e.detail) - 8, u32::from(u16::from(e.state))))
            }
            _ => {}
        }
    }
    assert!(
        drag_samples
            .iter()
            .any(|&(x, y)| (21..80).contains(&x) && (21..60).contains(&y)),
        "missing intermediate held motion {drag_samples:?}"
    );
    assert!(
        drag_samples.contains(&(20, 70)),
        "the corner of the path {drag_samples:?}"
    );
    assert_eq!(with_ctrl, [1], "Control was down for the last click only");
    // The picture is the window, so its points are the window's own.
    assert_eq!(
        buttons,
        [
            (true, 1, (60, 30)),
            (false, 1, (60, 30)),
            (true, 1, (20, 20)),
            (false, 1, (80, 60)),
            (true, 5, (60, 30)),
            (false, 5, (60, 30)),
            (true, 2, (20, 20)),
            (false, 2, (100, 70)),
            (false, 1, (60, 30)),
        ]
    );
    let keymap = Keymap::from_names("evdev", "pc105", "us", "", "").unwrap();
    assert_eq!(keymap.decode(&keys[..2]), "hi");
    assert_eq!(keys[4].0, 28, "Enter was sent");
    assert_eq!(keys[2].0, 29, "Control goes down first");
    assert_eq!(keys[3].0, 30);
    assert_ne!(keys[3].1 & 4, 0, "Control is held for a");

    assert_eq!(
        approvals.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "only clipboard_read asks for confirmation"
    );
}

async fn watched<F: Future>(go: F) -> (F::Output, Vec<(i16, i16)>, std::time::Duration) {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let (c, screen) = retry(|| x11rb::connect(None));
            let root = c.setup().roots[screen].root;
            let mut path: Vec<(i16, i16)> = vec![];
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let p = c.query_pointer(root).unwrap().reply().unwrap();
                if path.last() != Some(&(p.root_x, p.root_y)) {
                    path.push((p.root_x, p.root_y));
                }
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            path
        })
    };
    let began = std::time::Instant::now();
    let out = go.await;
    let took = began.elapsed();
    std::thread::sleep(std::time::Duration::from_millis(30));
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    (out, seen.join().unwrap(), took)
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn the_real_pointer_jumps_at_every_pointer_speed() {
    let _server = SERVER.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        root,
        40,
        30,
        300,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(0x123456u32),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();
    let mut tools = Tools::new(X11Desktop::new(retry(X11::connect)), |_| {
        std::future::ready(true)
    });
    assert!(tools.run("1", parse("screenshot", "{}").unwrap()).await.ok);
    let go = async |tools: &mut Tools<X11Desktop>, x: u32, y: u32| {
        let args = format!(r#"{{"at":{{"x":{x},"y":{y}}}}}"#);
        let r = tools.run("1", parse("move", &args).unwrap()).await;
        assert!(r.ok, "{}", r.text);
        r.text
    };

    // The window is at (40, 30), and points count from its corner.
    // Instant: from a known spot, the pointer is on the target at once, never seen anywhere between.
    go(&mut tools, 20, 20).await;
    let (said_instant, path, took) = watched(go(&mut tools, 250, 150)).await;
    assert_eq!(path.last(), Some(&(290, 180)), "{path:?}");
    assert!(
        path.len() <= 2 && took < std::time::Duration::from_millis(150),
        "{path:?} {took:?}"
    );

    // A slow speed is for Highdive's own arrow: the real pointer still goes straight there.
    tools.set_glide(std::time::Duration::from_millis(600));
    let (said_slow, path, took) = watched(go(&mut tools, 20, 20)).await;
    assert_eq!(path.last(), Some(&(60, 50)), "{path:?}");
    assert!(
        path.len() <= 2 && took < std::time::Duration::from_millis(150),
        "{path:?} {took:?}"
    );
    assert_eq!(said_instant, said_slow, "the same result either way");
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn a_point_is_refused_once_its_window_moved_or_another_covers_it() {
    use highdive_agent::desktop::Desktop;
    let _server = SERVER.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    let pid = c
        .intern_atom(false, b"_NET_WM_PID")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    let window = |at: (i16, i16), popup: bool, owner: u32| {
        let id = c.generate_id().unwrap();
        c.create_window(
            0,
            id,
            root,
            at.0,
            at.1,
            100,
            80,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().override_redirect(u32::from(popup)),
        )
        .unwrap();
        c.change_property(
            PropMode::REPLACE,
            id,
            pid,
            AtomEnum::CARDINAL,
            32,
            1,
            &owner.to_ne_bytes(),
        )
        .unwrap();
        c.map_window(id).unwrap().check().unwrap();
        id
    };
    let target = window((40, 30), false, 1000);
    c.set_input_focus(InputFocus::PARENT, target, 0u32)
        .unwrap()
        .check()
        .unwrap();
    let mut desktop = X11Desktop::new(retry(X11::connect));
    desktop.frame(vec![]).await.unwrap();
    // In the picture, and on the screen.
    let (point, spot) = ((60., 30.), (100., 60.));
    let mut reaches = async || {
        let located = desktop.locate(point.0, point.1).await.map(drop);
        // Element ids never pass through `locate`.
        let context = desktop.context(Some(spot)).await;
        assert_eq!(located.is_ok(), context.window.is_some(), "{located:?}");
        located.map_err(|e| e.to_string())
    };
    assert_eq!(reaches().await, Ok(()));

    let other = window((90, 50), false, 2000);
    let why = reaches().await.unwrap_err();
    assert!(why.contains("over that point"), "{why}");
    c.destroy_window(other).unwrap().check().unwrap();

    // The application's own menu is part of it.
    let menu = window((90, 50), true, 1000);
    assert_eq!(reaches().await, Ok(()));
    c.destroy_window(menu).unwrap().check().unwrap();
    let banner = window((90, 50), true, 2000);
    assert!(reaches().await.is_err(), "another program's banner");
    c.destroy_window(banner).unwrap().check().unwrap();

    c.configure_window(target, &ConfigureWindowAux::new().x(60))
        .unwrap()
        .check()
        .unwrap();
    let why = reaches().await.unwrap_err();
    assert!(why.contains("moved"), "{why}");
    c.destroy_window(target).unwrap().check().unwrap();
}

/// A model that sees at most half the window's width gets a smaller picture, and its points
/// still land where it saw them; a zoom reads the full capture.
#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn points_of_a_shrunk_picture_land_where_the_model_saw_them() {
    let _server = SERVER.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = &c.setup().roots[screen];
    let (width, height) = (
        u32::from(root.width_in_pixels),
        u32::from(root.height_in_pixels),
    );
    // A window in the lower right part, where a scale mistake is far off.
    let (left, top) = (width as i16 * 3 / 5, height as i16 * 3 / 5);
    let (wide, high) = (width * 2 / 5, height * 2 / 5);
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        root.root,
        left,
        top,
        wide as u16,
        high as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0x123456u32)
            .event_mask(EventMask::BUTTON_PRESS),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();

    let mut desktop = X11Desktop::new(retry(X11::connect));
    let edge = wide / 2;
    let limit = Limit {
        edge,
        short: edge,
        patch: 28,
        patches: u32::MAX,
    };
    desktop.limit = Some(limit);
    let mut tools = Tools::new(desktop, |_| std::future::ready(false));
    tools.set_glide(std::time::Duration::ZERO);
    let shot = tools.run("1", parse("screenshot", "{}").unwrap()).await;
    let shot = shot.image.unwrap();
    assert_eq!((shot.width, shot.height), limit.size(wide, high));
    let scale = f64::from(wide) / f64::from(shot.width);
    // The window's middle as the model sees it.
    let x = f64::from(wide / 2) / scale;
    let y = f64::from(high / 2) / scale;
    let at = (y as usize * shot.width as usize + x as usize) * 3;
    assert_eq!(shot.bgr[at..at + 3], [0x56, 0x34, 0x12]);

    let zoom = format!(r#"{{"region":{{"x":{},"y":{},"w":20,"h":10}}}}"#, x, y);
    let zoom = tools.run("2", parse("zoom", &zoom).unwrap()).await;
    let zoom = zoom.image.unwrap();
    assert!(
        f64::from(zoom.width) >= (20. * scale).floor(),
        "a crop of the full capture, {}",
        zoom.width
    );
    assert_eq!(zoom.bgr[..3], [0x56, 0x34, 0x12]);

    let click = format!(r#"{{"at":{{"x":{x},"y":{y}}}}}"#);
    let _ = tools.run("3", parse("click", &click).unwrap()).await;
    c.get_input_focus().unwrap().reply().unwrap();
    let pressed = std::iter::from_fn(|| c.poll_for_event().unwrap())
        .find_map(|event| match event {
            Event::ButtonPress(e) => Some((e.event_x, e.event_y)),
            _ => None,
        })
        .expect("the click arrived");
    assert!(
        i32::from(pressed.0).abs_diff(wide as i32 / 2) <= 1
            && i32::from(pressed.1).abs_diff(high as i32 / 2) <= 1,
        "{pressed:?}"
    );
    c.destroy_window(win).unwrap().check().unwrap();
}

#[tokio::test]
#[ignore = "changes the server's monitors, run only inside a dedicated xvfb-run"]
async fn the_monitors_and_the_shown_windows_place_among_them_are_known() {
    use highdive_agent::desktop::Desktop;
    use x11rb::protocol::randr::{self, ConnectionExt as _};
    let _server = SERVER.lock().await;
    let (c, screen) = retry(|| x11rb::connect(None));
    let (root, width, height) = {
        let screen = &c.setup().roots[screen];
        (screen.root, screen.width_in_pixels, screen.height_in_pixels)
    };
    // Two monitors side by side, the first taking the server's one output with it.
    let outputs = c
        .randr_get_screen_resources(root)
        .unwrap()
        .reply()
        .unwrap()
        .outputs;
    let half = width / 2;
    let names = ["HIGHDIVE-LEFT", "HIGHDIVE-RIGHT"];
    let monitors = names.map(|name| {
        c.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    });
    for (name, x, outputs) in [(monitors[0], 0, outputs), (monitors[1], half, vec![])] {
        let monitor = randr::MonitorInfo {
            name,
            primary: x == 0,
            automatic: false,
            x: x as i16,
            y: 0,
            width: half,
            height,
            width_in_millimeters: 100,
            height_in_millimeters: 100,
            outputs,
        };
        c.randr_set_monitor(root, monitor).unwrap().check().unwrap();
    }
    let win = c.generate_id().unwrap();
    let aux = CreateWindowAux::new().background_pixel(0x123456u32);
    let x = half as i16 + 20;
    c.create_window(
        0,
        win,
        root,
        x,
        30,
        100,
        80,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &aux,
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(win).unwrap().check().unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32)
        .unwrap()
        .check()
        .unwrap();

    let mut desktop = X11Desktop::new(retry(X11::connect));
    assert!(desktop.screens().is_none(), "no frame yet");
    desktop.frame(vec![]).await.unwrap();
    let began = std::time::Instant::now();
    let (screens, window) = desktop.screens().unwrap();
    eprintln!("screens took {:?}", began.elapsed());
    let mut at: Vec<_> = screens.iter().map(|s| (s.x, s.width)).collect();
    at.sort_unstable();
    let half = i32::from(half);
    assert_eq!(at, [(0, half), (half, half)]);
    assert_eq!((window.x, window.width), (i32::from(x), 100));

    c.destroy_window(win).unwrap().check().unwrap();
    for name in monitors {
        c.randr_delete_monitor(root, name).unwrap().check().unwrap();
    }
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn the_pointer_is_borrowed_for_a_click_or_a_scroll_and_a_hover_keeps_it() {
    use highdive_core::action::{Button, Context, Executor};
    use highdive_desktop::adapters::Input;
    let _server = SERVER.lock().await;
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = retry(|| x11rb::connect(None));
    let root = c.setup().roots[screen].root;
    // What the user does with their hand and buttons.
    let user_moves = |x: i16, y: i16| {
        c.warp_pointer(0u32, root, 0, 0, 0, 0, x, y)
            .unwrap()
            .check()
            .unwrap();
    };
    let user_button = |kind: u8| {
        use x11rb::protocol::xtest::ConnectionExt as _;
        c.xtest_fake_input(kind, 1, 0, root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
    };
    let at = || {
        let p = c.query_pointer(root).unwrap().reply().unwrap();
        (p.root_x, p.root_y)
    };
    let mut x11 = retry(X11::connect);
    let send = async |x11: &mut X11, event: InputEvent| {
        let target = match event {
            InputEvent::Chord(_) => Target::Focused,
            _ => Target::Pointer,
        };
        let action = Action {
            target,
            effect: Effect::Input(event),
        };
        let mut executor = Executor::new(action.target.clone(), action.effect.clone());
        let context = Context::focused(1);
        let authorized = match executor.execute_in(action.clone(), context.clone(), |a| a) {
            Ok(authorized) => authorized,
            Err(highdive_core::action::Blocked::Confirm(prompt)) => {
                executor.approve(prompt);
                let again = executor.execute_in(action, context, |a| a);
                again.unwrap_or_else(|_| panic!("blocked test input"))
            }
            Err(_) => panic!("blocked test input"),
        };
        x11.dispatch(authorized).await.map(drop)
    };
    let spot = InputEvent::Move { x: 100., y: 80. };
    let click = InputEvent::Click(Button::Left);

    user_moves(500, 400);
    send(&mut x11, spot.clone()).await.unwrap();
    send(&mut x11, click.clone()).await.unwrap();
    assert_eq!(at(), (500, 400), "back after the click");

    send(&mut x11, spot.clone()).await.unwrap();
    user_moves(130, 90);
    send(&mut x11, InputEvent::Scroll { dx: 0, dy: 1 })
        .await
        .unwrap();
    assert_eq!(at(), (530, 410), "plus what the hand moved");

    send(&mut x11, spot.clone()).await.unwrap();
    send(&mut x11, InputEvent::Scroll { dx: 0, dy: 121 })
        .await
        .unwrap_err();
    assert_eq!(at(), (530, 410), "back after an input that failed");

    send(&mut x11, spot.clone()).await.unwrap();
    send(&mut x11, InputEvent::Chord(vec![42])).await.unwrap();
    assert_eq!(at(), (530, 410), "keys end a hover");
    send(&mut x11, spot.clone()).await.unwrap();
    assert_eq!(at(), (100, 80), "a hover stays");
    x11.release_pointer();
    assert_eq!(at(), (530, 410));
    send(&mut x11, spot.clone()).await.unwrap();
    user_moves(300, 300);
    x11.release_pointer();
    assert_eq!(at(), (300, 300), "the user took it: it is theirs");

    user_button(BUTTON_PRESS_EVENT);
    let started = std::time::Instant::now();
    let held = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        user_button(BUTTON_RELEASE_EVENT);
    };
    let (sent, ()) = tokio::join!(send(&mut x11, spot.clone()), held);
    sent.unwrap();
    assert!(started.elapsed() >= std::time::Duration::from_millis(300));
    x11.release_pointer();
}
