#![cfg(target_os = "linux")]
use highdive_desktop::{
    adapters::{Adapter, Button, Capture, Input, InputEvent::*},
    x11::X11,
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
};

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
async fn window_events_and_pixels() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let (c, screen) = x11rb::connect(None).unwrap();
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
    let mut x = X11::connect().unwrap();
    assert!(!x.capabilities().physical_input);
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
        DoubleClick(Button::Right),
        Chord(vec![29, 30]),
        Scroll { dx: -1, dy: 2 },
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
        assert_eq!(pos, (21, 22));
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

use highdive_desktop::adapters::InputEvent;
fn authorize(event: InputEvent) -> highdive_core::action::Authorized {
    use highdive_core::action::*;
    let target = if matches!(event, InputEvent::Chord(_)) {
        Target::Focused
    } else {
        Target::Pointer
    };
    let action = Action {
        source: Source::DirectApi,
        target,
        effect: Effect::Input(event),
    };
    let mut executor = Executor::new(action.target.clone(), action.effect.clone());
    let Err(Blocked::Confirm(prompt)) = executor.execute(action.clone(), |a| a) else {
        panic!("expected preview")
    };
    executor.approve(prompt);
    executor
        .execute(action, |a| a)
        .unwrap_or_else(|_| panic!("blocked test input"))
}

#[test]
#[ignore = "requires XDG_SESSION_TYPE=x11 inside xvfb-run"]
fn doctor_recognizes_x11() {
    assert_eq!(std::env::var("XDG_SESSION_TYPE").as_deref(), Ok("x11"));
    assert!(highdive_desktop::doctor::check());
}
