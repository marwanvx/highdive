#![cfg(target_os = "linux")]
//! The user's pointer under Highdive's own, on an X server this test starts itself: its framebuffer file holds the
//! pointer as drawn, which no X request shows. Run with
//! `cargo test -p highdive-desktop --test cursor -- --ignored`; needs Xvfb.
use highdive_desktop::cursor::Cursor;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{xinput, xproto::*, xtest},
    wrapper::ConnectionExt as _,
};

#[test]
#[ignore = "starts an X server"]
fn our_movement_hides_the_users_pointer_and_theirs_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Command::new("Xvfb")
        .args(["-displayfd", "1", "-nolisten", "tcp"])
        .args(["-screen", "0", "200x200x24", "-fbdir"])
        .arg(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut display = String::new();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut display)
        .unwrap();
    // SAFETY: the only test of this program, before any other thread starts.
    unsafe { std::env::set_var("DISPLAY", format!(":{}", display.trim())) };
    let (c, screen) = x11rb::connect(None).unwrap();
    let root = c.setup().roots[screen].root;

    let (font, cursor) = (c.generate_id().unwrap(), c.generate_id().unwrap());
    c.open_font(font, b"cursor").unwrap().check().unwrap();
    c.create_glyph_cursor(cursor, font, font, 0, 1, 0, 0, 0, u16::MAX, 0, 0)
        .unwrap()
        .check()
        .unwrap();
    let look = ChangeWindowAttributesAux::new()
        .background_pixel(0)
        .cursor(cursor);
    c.change_window_attributes(root, &look).unwrap();
    c.clear_area(false, root, 0, 0, 0, 0).unwrap();

    let events = c
        .extension_information("XInputExtension")
        .unwrap()
        .unwrap()
        .first_event;
    xinput::xi_query_version(&c, 2, 1).unwrap().reply().unwrap();
    let mouse = xinput::xi_query_device(&c, 0u16)
        .unwrap()
        .reply()
        .unwrap()
        .infos
        .into_iter()
        .find(|d| {
            d.type_ == xinput::DeviceType::SLAVE_POINTER
                && !String::from_utf8_lossy(&d.name).contains("XTEST")
        })
        .unwrap()
        .deviceid;
    let ours = |x| {
        xtest::fake_input(&c, MOTION_NOTIFY_EVENT, 0, 0, root, x, 100, 0).unwrap();
        c.sync().unwrap();
    };
    // XTEST can also speak for the server's own mouse.
    let user = |kind| {
        xtest::fake_input(&c, events + kind, 1, 0, 0u32, 0, 0, mouse as u8).unwrap();
        c.sync().unwrap();
    };
    let shown = |want: bool, when: &str| {
        let end = Instant::now() + Duration::from_secs(2);
        // Long enough for a change that must not come.
        thread::sleep(Duration::from_millis(100));
        loop {
            let picture = std::fs::read(dir.path().join("Xvfb_screen0")).unwrap();
            let shown = picture[picture.len() - 200 * 200 * 4..]
                .chunks(4)
                .any(|p| p[..3] != [0; 3]);
            if shown == want {
                return;
            }
            assert!(Instant::now() < end, "{when}: shown is {shown}");
            thread::sleep(Duration::from_millis(20));
        }
    };

    ours(50);
    shown(true, "before a task");
    let task = Cursor::start().unwrap();
    shown(true, "an arrow and no movement");
    ours(60);
    shown(false, "we moved it");
    user(xinput::DEVICE_BUTTON_PRESS_EVENT);
    shown(true, "the user clicked");
    user(xinput::DEVICE_BUTTON_RELEASE_EVENT);
    ours(70);
    shown(false, "we moved it again");
    drop(task);
    shown(true, "the task ended");
    ours(80);
    shown(true, "moved after the task");

    drop(c);
    server.kill().unwrap();
    server.wait().unwrap();
}
