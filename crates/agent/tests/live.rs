//! The whole path on a real X server: a request goes through the daemon's control socket to the
//! agent, whose scripted engine clicks and types in a GTK window through the executor and the X11
//! backend, with typing read back over AT-SPI. No portal is involved. Run only inside a dedicated
//! `xvfb-run -a dbus-run-session`, see docs/ARCHITECTURE.md.
#![cfg(target_os = "linux")]
use highdive_agent::{
    agent::Agent,
    engine::{Engine, Input, RawCall},
    serve::{Link, worker},
    tools::ToolSpec,
    x11::X11Desktop,
};
use highdive_core::{
    ask_at, run_in,
    task::{EndKind, TaskEvent},
};
use highdive_desktop::x11::X11;
use std::{collections::VecDeque, io, path::Path, process::Command, time::Duration};

struct Script(VecDeque<Vec<RawCall>>);

/// Bytes this thread's stack has ever needed: stack pages are only backed once touched.
fn stack_used() -> usize {
    let here = 0u8;
    let here = std::hint::black_box(&here) as *const u8 as usize;
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
    let mut inside = false;
    for line in smaps.lines() {
        let range = line
            .split_once(' ')
            .and_then(|(range, _)| range.split_once('-'));
        if let Some((Ok(from), Ok(to))) = range.map(|(from, to)| {
            (
                usize::from_str_radix(from, 16),
                usize::from_str_radix(to, 16),
            )
        }) {
            inside = (from..to).contains(&here);
        } else if inside && let Some(kb) = line.strip_prefix("Rss:") {
            return kb.trim().trim_end_matches(" kB").parse::<usize>().unwrap() * 1024;
        }
    }
    panic!("the current stack is not in /proc/self/smaps");
}

impl Engine for Script {
    async fn turn(&mut self, _: &'static [ToolSpec], _: Input) -> io::Result<Vec<RawCall>> {
        let used = stack_used();
        println!("stack used: {used}");
        // A stack overflow aborts the daemon; fail while there is still plenty of room.
        assert!(
            used < highdive_core::WORKER_STACK / 8,
            "the worker needs {used} bytes of stack"
        );
        let mut batch = self.0.pop_front().unwrap_or_default();
        for (index, call) in batch.iter_mut().enumerate() {
            call.id = format!("fixture-{index}");
        }
        Ok(batch)
    }
}

fn call(name: &str, args: &str) -> RawCall {
    RawCall {
        id: String::new(),
        name: name.into(),
        args: args.into(),
    }
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn a_request_clicks_and_types_in_a_gtk_window_through_the_daemon() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    assert!(
        Command::new("setxkbmap")
            .args(["-layout", "us"])
            .status()
            .unwrap()
            .success()
    );
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("clicks.log");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/window.py");
    let mut gtk = Command::new("python3")
        .arg("-I")
        .arg(&fixture)
        .arg(&log)
        // Never show it on the owner's Wayland desktop.
        .env("GDK_BACKEND", "x11")
        .env_remove("WAYLAND_DISPLAY")
        .spawn()
        .unwrap();
    // The window sits at (40, 30): the entry is at (60, 50) 240x30, the button at (60, 110) 120x40.
    let ready = dir.path().join("clicks.log.ready");
    wait_for("the GTK window", || {
        std::fs::read_to_string(&ready).is_ok_and(|id| !id.is_empty())
    });
    // No window manager here, so give the window the keyboard focus the way one would.
    let xid: u32 = std::fs::read_to_string(&ready).unwrap().parse().unwrap();
    let (c, _) = x11rb::connect(None).unwrap();
    x11rb::protocol::xproto::set_input_focus(
        &c,
        x11rb::protocol::xproto::InputFocus::PARENT,
        xid,
        0u32,
    )
    .unwrap()
    .check()
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    let script = vec![
        vec![call("screenshot", "{}")],
        vec![
            call("click", r#"{"at":{"x":180,"y":65}}"#),
            call("type_text", r#"{"text":"hello"}"#),
            call("read_text", r#"{"region":{"x":170,"y":55,"w":20,"h":20}}"#),
            call("press_keys", r#"{"keys":["shift"]}"#),
            call("click", r#"{"at":{"x":120,"y":130}}"#),
        ],
        vec![call("done", r#"{"summary":"greeted","success":true}"#)],
    ];
    let root = dir.path().to_owned();
    let worker = worker(move |link: Link| {
        let script = script.clone();
        async move {
            let x11 = X11::connect().map_err(|e| e.to_string())?;
            Ok(Agent::new(
                Script(script.into()),
                link.tools(X11Desktop::new(x11).with_overlay(link.clone())),
            ))
        }
    });
    let serving = root.clone();
    std::thread::spawn(move || run_in(&serving, worker).unwrap());
    let socket = root.join("control.sock");
    wait_for("the daemon socket", || socket.exists());

    let mut lines = vec![];
    let end = ask_at(
        &socket,
        "greet hello",
        |e| {
            if let TaskEvent::Result { ok, text } = e {
                lines.push((*ok, text.clone()));
            }
        },
        |_| Some(false),
    )
    .await
    .unwrap();
    let _ = gtk.kill();
    let _ = gtk.wait();
    println!("{lines:#?}");
    assert_eq!((end.kind, end.success), (EndKind::Done, true), "{end:?}");
    assert!(lines.iter().all(|(ok, _)| *ok), "{lines:#?}");
    assert!(
        lines
            .iter()
            .any(|(_, t)| t.contains("the same field shows exactly the expected edit")),
        "typing was read back through AT-SPI: {lines:#?}"
    );
    assert!(
        lines.iter().any(|(_, t)| t == "text: \"hello\""),
        "read_text returned the entry's value: {lines:#?}"
    );
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "clicked hello\n");
}

#[tokio::test]
#[ignore = "injects input, run only inside a dedicated xvfb-run and dbus-run-session"]
async fn a_button_and_a_field_are_operated_through_accessibility_without_moving_the_pointer() {
    use highdive_agent::{run::Tools, tools::parse};
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("clicks.log");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/window.py");
    let mut gtk = Command::new("python3")
        .arg("-I")
        .arg(&fixture)
        .arg(&log)
        .env("GDK_BACKEND", "x11")
        .env_remove("WAYLAND_DISPLAY")
        .spawn()
        .unwrap();
    let ready = dir.path().join("clicks.log.ready");
    wait_for("the GTK window", || {
        std::fs::read_to_string(&ready).is_ok_and(|id| !id.is_empty())
    });
    let xid: u32 = std::fs::read_to_string(&ready).unwrap().parse().unwrap();
    let (c, screen) = x11rb::connect(None).unwrap();
    c.set_input_focus(x11rb::protocol::xproto::InputFocus::PARENT, xid, 0u32)
        .unwrap()
        .check()
        .unwrap();
    // The owner's pointer, somewhere that is neither on the button nor on the entry.
    let root = c.setup().roots[screen].root;
    c.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, 700, 500)
        .unwrap()
        .check()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let parked = highdive_desktop::x11::pointer_position().unwrap();
    assert_eq!(parked, (700., 500.));

    let mut tools = Tools::new(X11Desktop::new(X11::connect().unwrap()), |_| {
        std::future::ready(true)
    });
    let mut run = async |name: &str, args: &str| tools.run("1", parse(name, args).unwrap()).await;
    assert!(run("screenshot", "{}").await.ok);
    let map = run("elements", "").await;
    assert!(map.ok, "{}", map.text);
    let id = |role: &str| {
        map.text
            .lines()
            .find(|l| l.contains(role))
            .and_then(|l| {
                l.trim()
                    .split(|c: char| !c.is_ascii_digit())
                    .find(|s| !s.is_empty())
            })
            .unwrap_or_else(|| panic!("no {role} in {}", map.text))
            .to_owned()
    };
    let (entry, button) = (id("textbox"), id("Greet"));
    let typed = run(
        "type_text",
        &format!(r#"{{"element":"{entry}","text":"hello"}}"#),
    )
    .await;
    assert!(
        typed.ok
            && typed
                .text
                .contains("the same field shows exactly the expected edit"),
        "{}",
        typed.text
    );
    let clicked = run("click", &format!(r#"{{"element":"{button}"}}"#)).await;
    assert!(clicked.ok, "{}", clicked.text);
    let _ = gtk.kill();
    let _ = gtk.wait();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "clicked hello\n");
    assert_eq!(
        highdive_desktop::x11::pointer_position().unwrap(),
        parked,
        "the owner's pointer never moved"
    );
}
