//! The agent's pointer, keyboard and scroll tools against a real X server, through the executor and
//! the X11 backend. No portal is involved. Run only inside a dedicated xvfb-run.
#![cfg(target_os = "linux")]
use highdive_agent::{run::Tools, tools::parse, x11::X11Desktop};
use highdive_desktop::{keymap::Keymap, x11::X11};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
};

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
                    | EventMask::BUTTON1_MOTION,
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

    let above = c.generate_id().unwrap();
    c.create_window(
        0,
        above,
        root,
        45,
        35,
        20,
        20,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0xff0000u32)
            .override_redirect(1),
    )
    .unwrap()
    .check()
    .unwrap();
    c.map_window(above).unwrap().check().unwrap();

    let approvals = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = approvals.clone();
    let mut tools = Tools::new(X11Desktop::new(retry(X11::connect)), move |_| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        true
    });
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
    let shot = run("screenshot", "{}").await.image.unwrap();
    assert_eq!((shot.width, shot.height), (200, 120));
    for (i, pixel) in shot.bgr.as_chunks::<3>().0.iter().enumerate() {
        let covered = (5..25).contains(&(i % 200)) && (5..25).contains(&(i / 200));
        assert_eq!(*pixel, if covered { [0; 3] } else { [0x56, 0x34, 0x12] });
    }

    run("click", r#"{"at":{"x":100,"y":60}}"#).await;
    run("type_text", r#"{"text":"hi"}"#).await;
    run("press_keys", r#"{"keys":["ctrl","a"]}"#).await;
    run("drag", r#"{"from":{"x":60,"y":50},"to":{"x":120,"y":90}}"#).await;
    run(
        "scroll",
        r#"{"direction":"down","amount":2,"at":{"x":100,"y":60}}"#,
    )
    .await;
    // Enter with an unknown target asks the trusted prompt (which approves here).
    run("press_keys", r#"{"keys":["enter"]}"#).await;
    drop(run);

    c.get_input_focus().unwrap().reply().unwrap();
    let mut buttons = vec![];
    let mut keys = vec![];
    while let Some(event) = c.poll_for_event().unwrap() {
        match event {
            Event::ButtonPress(e) => buttons.push((true, e.detail, (e.event_x, e.event_y))),
            Event::ButtonRelease(e) => buttons.push((false, e.detail, (e.event_x, e.event_y))),
            Event::KeyPress(e) => {
                keys.push((u32::from(e.detail) - 8, u32::from(u16::from(e.state))))
            }
            _ => {}
        }
    }
    // Model coordinates are now relative to the window at (40, 30).
    assert_eq!(
        buttons,
        [
            (true, 1, (100, 60)),
            (false, 1, (100, 60)),
            (true, 1, (60, 50)),
            (false, 1, (120, 90)),
            (true, 5, (100, 60)),
            (false, 5, (100, 60)),
            (true, 5, (100, 60)),
            (false, 5, (100, 60)),
        ]
    );
    let keymap = Keymap::from_names("evdev", "pc105", "us", "", "").unwrap();
    assert_eq!(keymap.decode(&keys[..2]), "hi");
    assert_eq!(keys[4].0, 28, "Enter was sent after approval");
    assert_eq!(keys[2].0, 29, "Control goes down first");
    assert_eq!(keys[3].0, 30);
    assert_ne!(keys[3].1 & 4, 0, "Control is held for a");
    // Pointer, text, shortcut and scroll input is reversible; only the Enter asked.
    assert_eq!(approvals.load(std::sync::atomic::Ordering::SeqCst), 1);
}
