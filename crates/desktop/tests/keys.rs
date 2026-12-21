#![cfg(target_os = "linux")]
//! Double Escape on a throwaway X server. Run with
//! `xvfb-run -a env XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 cargo test -p highdive-desktop --test keys -- --ignored --nocapture`.
use highdive_desktop::keys::{Keys, Press, watch};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*, xtest},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// Tests share one X server and its focus, so they run one at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn connect() -> (RustConnection, Window) {
    for _ in 0..9 {
        if let Ok((c, screen)) = x11rb::connect(None) {
            let root = c.setup().roots[screen].root;
            return (c, root);
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("no X server: run inside xvfb-run");
}

fn tap(c: &RustConnection, root: Window, code: u32) {
    for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
        xtest::fake_input(c, kind, code as u8, 0, root, 0, 0, 0).unwrap();
    }
    c.flush().unwrap();
}

/// A window with focus that records the keys it receives, like the app the user is typing in.
fn app(c: &RustConnection, root: Window) -> Window {
    let win = c.generate_id().unwrap();
    c.create_window(
        0,
        win,
        root,
        0,
        0,
        100,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().event_mask(EventMask::KEY_PRESS),
    )
    .unwrap();
    c.map_window(win).unwrap();
    c.set_input_focus(InputFocus::PARENT, win, 0u32).unwrap();
    c.sync().unwrap();
    win
}

fn received(c: &RustConnection, code: u32) -> usize {
    let mut n = 0;
    c.sync().unwrap();
    while let Some(e) = c.poll_for_event().unwrap() {
        if matches!(e, Event::KeyPress(k) if u32::from(k.detail) == code) {
            n += 1;
        }
    }
    n
}

fn guard() -> std::sync::MutexGuard<'static, ()> {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
fn injected_escape_is_seen_as_ours() {
    let _serial = guard();
    let keys = Keys::connect().unwrap();
    let (c, root) = connect();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(keys.next()).unwrap());
    thread::sleep(Duration::from_millis(100));
    tap(&c, root, 9);
    let press = rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(
        press,
        Press {
            escape: true,
            physical: false
        }
    );
}

#[test]
#[ignore = "injects input, run only inside a dedicated xvfb-run"]
fn double_escape_stops_in_time_one_does_not_and_the_app_gets_every_press() {
    let _serial = guard();
    let (c, root) = connect();
    let _win = app(&c, root);
    let escape = Keys::connect().unwrap().escape;
    let (stopped, ours) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let flag = stopped.clone();
    // Injected presses count here only because the test has no physical keyboard.
    watch(
        || Some(Duration::from_millis(600)),
        true,
        move || flag.store(true, Ordering::SeqCst),
    )
    .unwrap();
    let flag = ours.clone();
    watch(
        || Some(Duration::from_millis(600)),
        false,
        move || flag.store(true, Ordering::SeqCst),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(200));

    tap(&c, root, escape);
    thread::sleep(Duration::from_millis(900));
    assert!(!stopped.load(Ordering::SeqCst), "one Escape closes a menu");

    // Two presses 50 ms apart; the clock starts when the second one leaves for the server.
    tap(&c, root, escape);
    thread::sleep(Duration::from_millis(50));
    let second = Instant::now();
    tap(&c, root, escape);
    while !stopped.load(Ordering::SeqCst) && second.elapsed() < Duration::from_secs(1) {
        thread::sleep(Duration::from_millis(1));
    }
    let took = second.elapsed();
    println!("second Escape to stop: {took:?}");
    assert!(stopped.load(Ordering::SeqCst), "double Escape stops");
    assert!(took < Duration::from_millis(200), "{took:?}");
    // The agent's own Escape (the XTEST device here) is never the user's stop.
    assert!(!ours.load(Ordering::SeqCst));
    assert_eq!(received(&c, escape), 3, "the app got every Escape");
}
