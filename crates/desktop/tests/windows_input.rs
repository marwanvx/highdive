#![cfg(windows)]
//! Input, held keys and the key watch on the real desktop of a throwaway Windows machine; see
//! `docs/DEVELOPMENT.md`. "The user" here is input without Highdive's mark, as from any other program.

mod normal_user;
mod support;

use highdive_core::action::{Action, Blocked, Context, Effect, Executor, Target, Text};
use highdive_desktop::{
    Injector, KeyWatch, Notice, Win32,
    adapters::{Button, HeldButton, Input, InputEvent},
};
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use support::{TestWindow, desktop, testwin, wait_until};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING},
};

const DOUBLE: Duration = Duration::from_millis(600);

fn rig() -> (Injector, KeyWatch, Receiver<Notice>, Win32) {
    let desktop = desktop();
    let (notices, noticed) = channel();
    let watch = KeyWatch::start(
        || Some(DOUBLE),
        move |notice| {
            let _ = notices.send(notice);
        },
    )
    .unwrap();
    (
        Injector::new(desktop, watch.clone()),
        watch,
        noticed,
        desktop,
    )
}

async fn act(injector: &mut Injector, event: InputEvent) -> io::Result<Option<HeldButton>> {
    let target = match event {
        InputEvent::Chord(_) | InputEvent::Hold(_) | InputEvent::Text(_) => Target::Focused,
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
        Err(Blocked::Confirm(prompt)) => {
            executor.approve(prompt);
            executor
                .execute_in(action, context, |a| a)
                .unwrap_or_else(|_| panic!("blocked test input"))
        }
        Err(_) => panic!("blocked test input"),
    };
    injector.dispatch(authorized).await
}

fn text(text: impl Into<String>) -> InputEvent {
    InputEvent::Text(Text {
        text: text.into(),
        sensitive: false,
    })
}

fn chord(codes: &[u32]) -> InputEvent {
    InputEvent::Chord(codes.to_vec())
}

async fn move_to(injector: &mut Injector, (x, y): (f64, f64)) {
    act(injector, InputEvent::Move { x, y }).await.unwrap();
}

// The user: the same calls as any other program makes, without the mark.

fn user(events: &[INPUT]) {
    // SAFETY: a slice of initialized events and the size of one.
    let taken = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    assert_eq!(taken as usize, events.len());
}

fn vk(key: VIRTUAL_KEY, down: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: if down {
                    Default::default()
                } else {
                    KEYEVENTF_KEYUP
                },
                ..Default::default()
            },
        },
    }
}

fn tap(key: VIRTUAL_KEY) {
    user(&[vk(key, true), vk(key, false)]);
}

fn mouse_by(dx: i32, dy: i32) {
    user(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    }]);
}

fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes no pointer.
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}

fn handle(window: u64) -> HWND {
    HWND(window as usize as *mut _)
}

fn key_down(vk: u64) -> impl Fn(&Value) -> bool {
    move |e| e["kind"] == "key" && e["vk"] == vk && e["down"] == true
}

fn mouse(control: &'static str, action: &'static str) -> impl Fn(&Value) -> bool {
    move |e| e["kind"] == "mouse" && e["control"] == control && e["action"] == action
}

/// Gives the test window's text field the keyboard: a window brought back from behind does not have it.
async fn click_edit(injector: &mut Injector, window: &TestWindow) {
    move_to(injector, window.center("edit")).await;
    act(injector, InputEvent::Click(Button::Left))
        .await
        .unwrap();
}

fn edit_of(window: u64) -> Option<HWND> {
    unsafe extern "system" fn find(child: HWND, found: LPARAM) -> BOOL {
        let mut name = [0u16; 64];
        // SAFETY: writes at most the buffer; `found` is the local below.
        unsafe {
            let length = GetClassNameW(child, &mut name) as usize;
            let password = GetWindowLongPtrW(child, GWL_STYLE) as i32 & ES_PASSWORD != 0;
            if !password && String::from_utf16_lossy(&name[..length]).contains("Edit") {
                *(found.0 as *mut Option<HWND>) = Some(child);
                return false.into();
            }
        }
        true.into()
    }
    let mut found: Option<HWND> = None;
    // SAFETY: the callback only uses the local while this call runs.
    let _ = unsafe {
        EnumChildWindows(
            Some(handle(window)),
            Some(find),
            LPARAM(&raw mut found as isize),
        )
    };
    found
}

fn message(window: HWND, message: u32, wparam: usize, lparam: isize) -> Option<usize> {
    let mut result = 0;
    // SAFETY: the pointers in the parameters outlive the call; Windows carries these messages' text across.
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            message,
            WPARAM(wparam),
            LPARAM(lparam),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut result),
        )
    };
    (sent.0 != 0).then_some(result)
}

fn content(edit: isize) -> Option<String> {
    let edit = HWND(edit as *mut _);
    let mut units = vec![0u16; message(edit, WM_GETTEXTLENGTH, 0, 0)? + 1];
    let length = message(edit, WM_GETTEXT, units.len(), units.as_mut_ptr() as isize)?;
    Some(String::from_utf16_lossy(&units[..length]))
}

fn clear(edit: isize) {
    let empty = HSTRING::new();
    message(HWND(edit as *mut _), WM_SETTEXT, 0, empty.as_ptr() as isize).unwrap();
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn input_is_refused_when_the_frame_no_longer_holds() {
    let (mut injector, watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&["--title", "Highdive target"]);
    let other = TestWindow::open(&["--title", "Highdive other", "--at", "720", "40"]);
    desktop.focus(window.id()).await.unwrap();
    let edit = edit_of(window.id()).unwrap().0 as isize;

    async fn refused(injector: &mut Injector, event: InputEvent, why: &str) {
        let error = act(injector, event).await.unwrap_err();
        println!("refused: {error}");
        assert!(error.to_string().contains(why), "{error}");
    }

    click_edit(&mut injector, &window).await;
    injector.saw(window.id());
    act(&mut injector, text("first")).await.unwrap();
    let note = injector.take_note().unwrap();
    assert!(note.contains("not confirmed"), "no read back: {note}");
    injector.read_back(Box::new(move || content(edit)));
    act(&mut injector, text(" second")).await.unwrap();
    assert_eq!(injector.take_note(), None, "read back and complete");
    window.until_state("both texts", |s| s["edit"] == "first second");

    tap(VK_SHIFT);
    wait_until("the watch to see it", || {
        (watch.actions() > 0).then_some(())
    });
    refused(&mut injector, text("no"), "keyboard or mouse was used").await;
    injector.acknowledge();
    act(&mut injector, text("!")).await.unwrap();

    injector.saw(window.id());
    let before = watch.touches();
    mouse_by(5, 0);
    wait_until("the movement to be seen", || {
        (watch.touches() > before).then_some(())
    });
    act(&mut injector, text("?"))
        .await
        .expect("a moved mouse alone is not taking over");

    injector.saw(window.id());
    // SAFETY: a window handle and numbers.
    unsafe {
        SetWindowPos(
            handle(window.id()),
            None,
            80,
            60,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER,
        )
        .unwrap();
    }
    refused(&mut injector, text("no"), "moved").await;

    injector.saw(window.id());
    desktop.focus(other.id()).await.unwrap();
    refused(&mut injector, text("no"), "another window is in front").await;
    desktop.focus(window.id()).await.unwrap();
    click_edit(&mut injector, &window).await;

    user(&[vk(VK_SHIFT, true)]);
    injector.saw(window.id());
    // The key press may reach the watch after the frame: either refusal keeps the input back.
    let held = act(&mut injector, text("no")).await;
    user(&[vk(VK_SHIFT, false)]);
    println!("refused: {}", held.unwrap_err());
    injector.forget();
    user(&[vk(VK_SHIFT, true)]);
    refused(&mut injector, text("no"), "held down").await;
    user(&[vk(VK_SHIFT, false)]);

    let (x, y) = window.center("list");
    let cover = TestWindow::open(&[
        "--title",
        "Highdive cover",
        "--topmost",
        "--borderless",
        "--at",
        &(x as i32 - 50).to_string(),
        &(y as i32 - 30).to_string(),
        "--size",
        "200",
        "200",
    ]);
    desktop.focus(window.id()).await.unwrap();
    injector.saw(window.id());
    move_to(&mut injector, (x + 20., y + 40.)).await;
    refused(
        &mut injector,
        InputEvent::Click(Button::Left),
        "another window is over that point",
    )
    .await;
    drop(cover);

    let state = window.state();
    assert_eq!(state["edit"], "first second!?", "nothing refused arrived");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn keys_that_never_report_a_release_do_not_block_input() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    click_edit(&mut injector, &window).await;
    // As a Japanese keyboard sends Eisu, Hankaku/Zenkaku and Kana: a press and nothing after it.
    for key in [0x15, 0x19, 0xF0, 0xF3, 0xF4].map(VIRTUAL_KEY) {
        user(&[vk(key, true)]);
        wait_until("the key to show as held", || down(key).then_some(()));
        injector.forget();
        let typed = act(&mut injector, text("a")).await;
        user(&[vk(key, false)]);
        typed.unwrap_or_else(|refused| panic!("{key:?}: {refused}"));
    }
    for lock in [VK_CAPITAL, VK_NUMLOCK, VK_SCROLL] {
        tap(lock);
        injector.forget();
        let typed = act(&mut injector, text("a")).await;
        tap(lock);
        typed.unwrap_or_else(|refused| panic!("{lock:?} on: {refused}"));
    }
    window.until_state("every text", |s| s["edit"] == "a".repeat(8).as_str());
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn text_the_field_rewrites_is_typed_on_and_noted() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    click_edit(&mut injector, &window).await;
    let edit = edit_of(window.id()).unwrap().0 as isize;
    injector.saw(window.id());
    // What the field would show in an app that corrects while typing.
    injector.read_back(Box::new(move || {
        content(edit).map(|t| t.replace("(c)", "\u{a9}").replace("...", "\u{2026}"))
    }));
    let sentence = "Copyright (c) the authors, and so on... ".repeat(3);
    let start = Instant::now();
    act(&mut injector, text(&sentence)).await.unwrap();
    let note = injector.take_note().expect("nothing confirmed it");
    println!("{note} ({:?})", start.elapsed());
    assert!(note.contains("not confirmed"), "{note}");
    // A rewritten group is not waited for as long as a missing one.
    assert!(start.elapsed() < Duration::from_secs(6));
    window.until_state("all of it, once", |s| s["edit"] == sentence.as_str());
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_frozen_app_gives_not_confirmed() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&["--title", "Highdive freezes"]);
    desktop.focus(window.id()).await.unwrap();
    injector.saw(window.id());
    assert!(window.command("freeze"));

    let start = Instant::now();
    act(&mut injector, text("short")).await.unwrap();
    let note = injector.take_note().expect("a frozen app confirms nothing");
    println!("{note} ({:?})", start.elapsed());
    assert!(note.contains("not confirmed"), "{note}");

    act(&mut injector, chord(&[30])).await.unwrap();
    assert!(injector.take_note().unwrap().contains("not confirmed"));

    let start = Instant::now();
    let error = act(&mut injector, text("x".repeat(500))).await.unwrap_err();
    println!("{error} ({:?})", start.elapsed());
    assert!(error.to_string().contains("not confirmed"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(3));
    window.command("thaw");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn lost_text_is_reported_and_not_typed_again() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    injector.saw(window.id());
    let long: String = ('a'..='z').cycle().take(100).collect();

    injector.read_back(Box::new(|| Some(String::new())));
    let error = act(&mut injector, text(&long)).await.unwrap_err();
    println!("{error}");
    assert!(error.to_string().contains("did not change"), "{error}");

    let mut reads = 0;
    injector.read_back(Box::new(move || {
        reads += 1;
        Some(if reads == 1 {
            String::new()
        } else {
            "abc".into()
        })
    }));
    let error = act(&mut injector, text(&long)).await.unwrap_err();
    println!("{error}");
    assert!(
        error.to_string().contains("characters are missing"),
        "{error}"
    );
    // One group each time, once.
    let group: String = long.chars().take(32).collect();
    window.until_state("two groups", |s| s["edit"] == group.repeat(2).as_str());
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn typing_stops_for_the_user_and_for_a_cancel() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    injector.saw(window.id());

    let hands = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(200));
        tap(VK_SHIFT);
    });
    let error = act(&mut injector, text("a".repeat(2000)))
        .await
        .unwrap_err();
    hands.join().unwrap();
    println!("{error}");
    assert!(error.to_string().contains("while typing"), "{error}");

    let edit = edit_of(window.id()).unwrap().0 as isize;
    clear(edit);
    injector.saw(window.id());
    let typing = act(&mut injector, text("b".repeat(2000)));
    let stopped = tokio::time::timeout(Duration::from_millis(200), typing).await;
    assert!(stopped.is_err(), "the typing was not cancelled");
    let length = |s: &Value| s["edit"].as_str().unwrap().len();
    std::thread::sleep(Duration::from_millis(300));
    let first = length(&window.state());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(length(&window.state()), first, "typed on after the cancel");
    println!("cancelled after {first} of 2000 characters");
    assert!(first > 0 && first < 2000);
    assert!(!down(VK_B));
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn held_keys_and_buttons_are_released_on_drop_and_panic() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let (x, y) = window.center("canvas");
    for panics in [false, true] {
        move_to(&mut injector, (x, y)).await;
        let since = window.mark();
        let shift = act(&mut injector, InputEvent::Hold(vec![42]))
            .await
            .unwrap();
        let drag = InputEvent::Drag {
            x: x + 40.,
            y,
            button: Button::Left,
        };
        let button = act(&mut injector, drag).await.unwrap();
        move_to(&mut injector, (x + 40., y)).await;
        // A second press soon after the first one is a double click to the window.
        window.wait(since, "the drag", |e| {
            mouse("canvas", "down")(e) || mouse("canvas", "double")(e)
        });
        assert!(down(VK_SHIFT) && down(VK_LBUTTON));
        let held = (shift, button);
        if panics {
            let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _held = held;
                panic!("on purpose, while keys are held");
            }));
            assert!(unwound.is_err());
        } else {
            drop(held);
        }
        window.wait(since, "the button up", mouse("canvas", "up"));
        wait_until("Shift up", || {
            (!down(VK_SHIFT) && !down(VK_LBUTTON)).then_some(())
        });
    }
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn clicks_follow_within_the_double_click_time_and_scroll_goes_both_ways() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let at = window.center("canvas");
    move_to(&mut injector, at).await;
    let since = window.mark();
    act(&mut injector, InputEvent::DoubleClick(Button::Left))
        .await
        .unwrap();
    // The pointer went back to the user after the first: move there again, as the agent does.
    move_to(&mut injector, at).await;
    act(&mut injector, InputEvent::Click(Button::Left))
        .await
        .unwrap();
    let presses = |events: &[Value]| {
        events
            .iter()
            .filter(|e| mouse("canvas", "down")(e) || mouse("canvas", "double")(e))
            .cloned()
            .collect::<Vec<_>>()
    };
    window.until_events(since, "three presses", |e| presses(e).len() == 3);
    let three = presses(&window.events(since));
    let micros = three[2]["t"].as_u64().unwrap() - three[0]["t"].as_u64().unwrap();
    // SAFETY: takes no pointer.
    let limit = unsafe { GetDoubleClickTime() };
    println!("triple click in {micros} us; the system allows {limit} ms between two");
    assert!(micros < u64::from(limit) * 1000);
    assert!(
        three
            .iter()
            .all(|e| e["x"].as_f64() == Some(at.0) && e["y"].as_f64() == Some(at.1))
    );
    for (dx, dy, action) in [(0, 2, "wheel"), (-2, 0, "hwheel")] {
        move_to(&mut injector, at).await;
        let since = window.mark();
        act(&mut injector, InputEvent::Scroll { dx, dy })
            .await
            .unwrap();
        let turned = window.wait(since, action, mouse("canvas", action));
        assert_eq!(turned["delta"], -240, "{action}");
    }
}

/// An ordinary account's rights: the runner itself is an administrator.
#[test]
#[ignore = "takes over the screen"]
fn a_standard_user_can_type_and_stop() {
    let _desktop = desktop();
    let higher = TestWindow::open(&["--title", "Highdive elevated", "--at", "720", "300"]);
    normal_user::run(
        "as_a_standard_user",
        &[("HIGHDIVE_TEST_HIGHER", higher.id().to_string())],
    );
}

#[tokio::test]
#[ignore = "run by the test above"]
async fn as_a_standard_user() {
    let Ok(higher) = std::env::var("HIGHDIVE_TEST_HIGHER") else {
        return;
    };
    let higher: u64 = higher.parse().unwrap();
    let (mut injector, watch, noticed, desktop) = rig();
    let mut own = TestWindow::open(&["--title", "Highdive own"]);
    desktop.focus(own.id()).await.unwrap();
    injector.saw(own.id());
    act(&mut injector, text("no rights needed")).await.unwrap();
    own.until_state("the text", |s| s["edit"] == "no rights needed");
    escape();
    escape();
    assert_eq!(
        noticed.recv_timeout(Duration::from_secs(2)),
        Ok(Notice::Stop)
    );

    desktop.focus(higher).await.unwrap();
    injector.forget();
    let refused = act(&mut injector, text("must not arrive"))
        .await
        .unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
    // What the watch can see while an administrator window has the keyboard.
    println!(
        "with an administrator window in front, probe: {:?}",
        watch.probe()
    );
    while noticed.try_recv().is_ok() {}
    std::thread::sleep(DOUBLE);
    escape();
    escape();
    println!(
        "double Escape there: {:?}",
        noticed.recv_timeout(Duration::from_secs(1))
    );
}

/// What the guard is told, not what the screen shows: Windows has no call that says whether the pointer is hidden.
#[tokio::test]
#[ignore = "takes over the screen"]
async fn the_users_pointer_is_hidden_from_our_movement_until_theirs() {
    let (mut injector, _watch, _noticed, _) = rig();
    let told = std::env::temp_dir().join(format!("highdive-guard-{}", std::process::id()));
    let mut guard = Command::new(testwin());
    guard.arg("--guard-lines").arg(&told);
    injector.guard(guard).unwrap();
    let lines = |want: &str| {
        wait_until(want, || {
            (std::fs::read_to_string(&told).ok()? == want).then_some(())
        });
    };
    move_to(&mut injector, (200., 200.)).await;
    injector.arrow(true);
    move_to(&mut injector, (210., 200.)).await;
    move_to(&mut injector, (220., 200.)).await;
    lines("pointer\n");
    mouse_by(30, 10);
    lines("pointer\n\n");
    move_to(&mut injector, (230., 200.)).await;
    lines("pointer\n\npointer\n");
    injector.arrow(false);
    lines("pointer\n\npointer\n\n");
    move_to(&mut injector, (240., 200.)).await;
    drop(injector);
    lines("pointer\n\npointer\n\n");
    std::fs::remove_file(told).unwrap();
}

/// Holds Shift and a mouse button in a process that is then killed.
#[tokio::test]
#[ignore = "run by the test below"]
async fn as_a_holder() {
    let Ok(guarded) = std::env::var("HIGHDIVE_TEST_HOLDER") else {
        return;
    };
    let (mut injector, _watch, _noticed, _) = rig();
    if guarded == "1" {
        let mut guard = Command::new(testwin());
        guard.arg("--release-guard");
        injector.guard(guard).unwrap();
    }
    let _shift = act(&mut injector, InputEvent::Hold(vec![42]))
        .await
        .unwrap();
    let drag = InputEvent::Drag {
        x: 0.,
        y: 0.,
        button: Button::Left,
    };
    let _button = act(&mut injector, drag).await.unwrap();
    println!("held");
    std::thread::sleep(Duration::from_secs(60));
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn killing_the_process_leaves_nothing_held() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    for guarded in ["0", "1"] {
        move_to(&mut injector, window.center("canvas")).await;
        let mut holder = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "as_a_holder", "--ignored", "--nocapture"])
            .env("HIGHDIVE_TEST_HOLDER", guarded)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(holder.stdout.take().unwrap());
        assert!(
            output
                .lines()
                .map_while(Result::ok)
                .any(|l| l.ends_with("held")),
            "the holder never held"
        );
        wait_until("both held", || {
            (down(VK_SHIFT) && down(VK_LBUTTON)).then_some(())
        });
        holder.kill().unwrap();
        holder.wait().unwrap();
        if guarded == "1" {
            wait_until("both released", || {
                (!down(VK_SHIFT) && !down(VK_LBUTTON)).then_some(())
            });
        } else {
            std::thread::sleep(Duration::from_secs(1));
            println!(
                "without a guard, after the kill: Shift down {}, button down {}",
                down(VK_SHIFT),
                down(VK_LBUTTON)
            );
            user(&[vk(VK_SHIFT, false)]);
            user(&[INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        ..Default::default()
                    },
                },
            }]);
        }
    }
}

/// Makes `window`'s thread use another layout, as the user's language switch does.
fn switch_layout(window: u64, klid: &str) {
    // SAFETY: the string outlives the call; the message carries no pointer.
    unsafe {
        let layout = LoadKeyboardLayoutW(&HSTRING::from(klid), KLF_NOTELLSHELL).unwrap();
        PostMessageW(
            Some(handle(window)),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(layout.0 as isize),
        )
        .unwrap();
        let thread = GetWindowThreadProcessId(handle(window), None);
        wait_until("the layout", || {
            (GetKeyboardLayout(thread) == layout).then_some(())
        });
    }
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn shortcuts_follow_the_layout_of_the_target_window() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let edit = edit_of(window.id()).unwrap().0 as isize;
    let layouts = [
        ("US", "00000409"),
        ("German", "00000407"),
        ("French", "0000040c"),
        ("Arabic", "00000401"),
        ("Dvorak", "00010409"),
    ];
    let mixed = "@€{^´`~ éàç ß ñ مرحبا שלום 你好 🙂 e\u{301}";
    for locks in [false, true] {
        if locks {
            // Caps Lock and Num Lock.
            act(&mut injector, chord(&[58])).await.unwrap();
            act(&mut injector, chord(&[69])).await.unwrap();
        }
        for (name, klid) in layouts {
            switch_layout(window.id(), klid);
            let mut codes = Vec::new();
            for c in ['a', 'c', 'v', 'x', 'z', 'r', '1'] {
                let code = desktop.key_code(c, window.id(), false).unwrap();
                codes.push(code);
                let since = window.mark();
                act(&mut injector, chord(&[29, code])).await.unwrap();
                let wanted = u64::from(c.to_ascii_uppercase() as u32);
                window.wait(since, &format!("Ctrl+{c} under {name}"), key_down(wanted));
            }
            println!("{name} (locks {locks}): codes for a c v x z r 1 = {codes:?}");
            let identity = desktop.identity(window.id()).unwrap();
            let code = |c| desktop.key_code(c, window.id(), false).unwrap();
            assert_eq!(identity.run_keys, [code('r'), code('x')], "{name}");
            clear(edit);
            act(&mut injector, text(mixed)).await.unwrap();
            window.until_state("the same text in any layout", |s| s["edit"] == mixed);
        }
        // Characters that need AltGr or a dead key have no shortcut key: they are typed as text.
        switch_layout(window.id(), "00000407");
        for c in ['@', '€', '{', '^', '´'] {
            let code = desktop.key_code(c, window.id(), false);
            assert!(code.is_err(), "German {c:?} gave {code:?}");
        }
        // Pressed alone, a digit that needs Shift is typed as text too.
        switch_layout(window.id(), "0000040c");
        assert!(desktop.key_code('3', window.id(), true).is_err());
        assert!(desktop.key_code('a', window.id(), true).is_ok());
        switch_layout(window.id(), "00000409");
        // Arrows, right Ctrl and the keypad Enter are the extended keys, not the keypad's.
        for (code, vk) in [
            (103, 0x26),
            (105, 0x25),
            (106, 0x27),
            (108, 0x28),
            (97, 0x11),
            (96, 0x0d),
        ] {
            let since = window.mark();
            act(&mut injector, chord(&[code])).await.unwrap();
            let pressed = window.wait(since, "an extended key", key_down(vk));
            assert_eq!(pressed["extended"], true, "evdev {code}");
        }
    }
    for code in [58, 69] {
        let since = window.mark();
        act(&mut injector, chord(&[code])).await.unwrap();
        let wanted = if code == 58 { 0x14 } else { 0x90 };
        window.wait(since, "the lock key itself", key_down(wanted));
    }
}

fn escape() {
    tap(VK_ESCAPE);
}

fn quiet(noticed: &Receiver<Notice>, what: &str) {
    let notice = noticed.recv_timeout(Duration::from_millis(400));
    assert!(notice.is_err(), "{what}: {notice:?}");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn double_escape_stops_at_once_and_our_own_does_not() {
    let (mut injector, watch, noticed, desktop) = rig();
    let mut window = TestWindow::open(&["--title", "Highdive under Escape"]);
    desktop.focus(window.id()).await.unwrap();

    escape();
    quiet(&noticed, "one Escape");
    std::thread::sleep(DOUBLE);
    user(&[
        vk(VK_ESCAPE, true),
        vk(VK_ESCAPE, true),
        vk(VK_ESCAPE, true),
        vk(VK_ESCAPE, false),
    ]);
    quiet(&noticed, "a held Escape repeating");
    std::thread::sleep(DOUBLE);
    escape();
    tap(VK_A);
    escape();
    quiet(&noticed, "another key in between");
    std::thread::sleep(DOUBLE);
    escape();
    std::thread::sleep(DOUBLE + Duration::from_millis(100));
    escape();
    quiet(&noticed, "too slow");
    std::thread::sleep(DOUBLE);
    act(&mut injector, chord(&[1])).await.unwrap();
    act(&mut injector, chord(&[1])).await.unwrap();
    quiet(&noticed, "our own two");
    escape();
    act(&mut injector, chord(&[1])).await.unwrap();
    quiet(&noticed, "one of the user's and one of ours");
    std::thread::sleep(DOUBLE);

    assert!(window.command("freeze"));
    let mut times = Vec::new();
    for _ in 0..30 {
        escape();
        let start = Instant::now();
        escape();
        let notice = noticed.recv_timeout(Duration::from_secs(2));
        times.push(start.elapsed());
        assert_eq!(notice, Ok(Notice::Stop));
    }
    times.sort();
    println!(
        "double Escape to Stop with a frozen app in front: median {:?}, worst {:?}",
        times[times.len() / 2],
        times[times.len() - 1]
    );
    assert!(times[times.len() - 1] < Duration::from_millis(200));
    window.command("thaw");

    // Every press counted: nothing is missed, so Raw Input is not needed here.
    let before = watch.actions();
    for _ in 0..1000 {
        tap(VK_SHIFT);
    }
    wait_until("all 1000 presses", || {
        (watch.actions() == before + 1000).then_some(())
    });

    let mut probes = Vec::new();
    for _ in 0..200 {
        let start = Instant::now();
        watch.probe().unwrap();
        probes.push(start.elapsed());
    }
    probes.sort();
    println!(
        "a movement and a key through the hooks and back: median {:?}, worst {:?}",
        probes[100], probes[199]
    );
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn taking_the_mouse_is_reported_in_a_drag_and_our_own_movements_are_not() {
    let (mut injector, watch, noticed, desktop) = rig();
    let screen = desktop.monitors().unwrap()[0].rect;
    let middle = (f64::from(screen.width / 2), f64::from(screen.height / 2));
    for i in 0..20 {
        move_to(&mut injector, (middle.0 + f64::from(i), middle.1)).await;
    }
    quiet(&noticed, "our own movements");
    mouse_by(30, 10);
    quiet(&noticed, "a hover is not a takeover");
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    let (x, y) = window.center("edit");
    move_to(&mut injector, (x, y)).await;
    let drag = InputEvent::Drag {
        x: x + 20.,
        y,
        button: Button::Left,
    };
    let held = act(&mut injector, drag).await.unwrap();
    mouse_by(0, 0);
    quiet(&noticed, "a movement by nothing");
    mouse_by(30, 10);
    assert_eq!(
        noticed.recv_timeout(Duration::from_secs(2)),
        Ok(Notice::TookOver)
    );
    mouse_by(30, 10);
    quiet(&noticed, "told once");
    drop(held);
    injector.release_pointer();
    mouse_by(30, 10);
    quiet(&noticed, "the pointer was given back");
    drop(watch);
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn the_pointer_stays_where_a_step_ended_and_is_aimed_again_before_an_input() {
    let (mut injector, _watch, noticed, desktop) = rig();
    let window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    // The user moves their mouse to a corner before the screenshot.
    let settle = || std::thread::sleep(Duration::from_millis(100));
    mouse_by(-20000, -20000);
    mouse_by(100, 100);
    settle();
    injector.saw(window.id());
    let home = desktop.cursor().unwrap();
    move_to(&mut injector, window.center("edit")).await;
    let click = InputEvent::Click(Button::Left);
    act(&mut injector, click.clone()).await.unwrap();
    let target = desktop.cursor().unwrap();
    assert_ne!(target, home);
    injector.release_pointer();
    assert_eq!(desktop.cursor().unwrap(), target);
    move_to(&mut injector, window.center("edit")).await;
    mouse_by(30, 10);
    settle();
    assert_ne!(desktop.cursor().unwrap(), target);
    act(&mut injector, click).await.unwrap();
    assert_eq!(desktop.cursor().unwrap(), target, "aimed again");
    quiet(&noticed, "a hand during a click is not a takeover");
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn a_removed_watch_is_noticed_before_input_goes_out() {
    let (mut injector, watch, noticed, desktop) = rig();
    let mut window = TestWindow::open(&[]);
    desktop.focus(window.id()).await.unwrap();
    injector.saw(window.id());
    watch.remove_hooks();
    std::thread::sleep(Duration::from_millis(50));
    let error = act(&mut injector, text("unwatched")).await.unwrap_err();
    println!("{error}");
    assert_eq!(
        noticed.recv_timeout(Duration::from_secs(2)),
        Ok(Notice::Lost)
    );
    assert_eq!(window.state()["edit"], "");
    injector.saw(window.id());
    act(&mut injector, text("watched")).await.unwrap();
    window.until_state("typing again", |s| s["edit"] == "watched");
    escape();
    escape();
    assert_eq!(
        noticed.recv_timeout(Duration::from_secs(2)),
        Ok(Notice::Stop)
    );
}

#[test]
#[ignore = "takes over the screen"]
fn the_talk_key_reports_both_edges_and_says_when_it_is_taken() {
    let (_injector, watch, noticed, _) = rig();
    println!(
        "Super+Alt+Space, the default: {:?}",
        watch.talk_key("Super+Alt+Space")
    );
    println!("Ctrl+Alt+Space: {:?}", watch.talk_key("Ctrl+Alt+Space"));
    watch.talk_key("Ctrl+Alt+F9").unwrap();
    let next = || noticed.recv_timeout(Duration::from_secs(2));

    // Held with its repeats, released key first.
    user(&[vk(VK_LCONTROL, true), vk(VK_LMENU, true)]);
    user(&[vk(VK_F9, true), vk(VK_F9, true), vk(VK_F9, true)]);
    assert_eq!(next(), Ok(Notice::Talk(true)));
    quiet(&noticed, "repeats");
    user(&[vk(VK_F9, false)]);
    assert_eq!(next(), Ok(Notice::Talk(false)));
    // Released modifier first.
    user(&[vk(VK_F9, true)]);
    assert_eq!(next(), Ok(Notice::Talk(true)));
    user(&[vk(VK_LMENU, false)]);
    assert_eq!(next(), Ok(Notice::Talk(false)));
    user(&[vk(VK_F9, false), vk(VK_LCONTROL, false)]);
    // Without its modifiers it is another key.
    tap(VK_F9);
    quiet(&noticed, "F9 alone");

    // Another program's shortcut.
    let (ready, registered) = channel();
    let (done, finished) = channel::<()>();
    let other = std::thread::spawn(move || {
        // SAFETY: a hotkey of this thread, which ends with it.
        unsafe { RegisterHotKey(None, 7, MOD_CONTROL | MOD_ALT, VK_F8.0.into()) }.unwrap();
        ready.send(()).unwrap();
        let _ = finished.recv();
    });
    registered.recv().unwrap();
    let taken = watch.talk_key("Ctrl+Alt+F8").unwrap_err();
    println!("{taken}");
    assert_eq!(taken.kind(), io::ErrorKind::AddrInUse);
    let unknown = watch.talk_key("Hyper+x").unwrap_err();
    println!("{unknown}");
    assert_eq!(unknown.kind(), io::ErrorKind::InvalidInput);
    drop(done);
    other.join().unwrap();
}

fn describe(desktop: &Win32, window: u64) -> String {
    let mut class = [0u16; 128];
    // SAFETY: writes at most the buffer.
    let length = unsafe { GetClassNameW(handle(window), &mut class) } as usize;
    let identity = desktop.identity(window);
    format!(
        "class {:?}, identity {:?}",
        String::from_utf16_lossy(&class[..length]),
        identity.map(|w| (w.app, w.package, w.title))
    )
}

/// The Start menu and its search, however opened, can be identified and let focus go.
#[tokio::test]
#[ignore = "takes over the screen"]
async fn an_open_start_menu_or_search_lets_focus_go() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let window = TestWindow::open(&[]);
    let mut seen = Vec::new();
    // The Windows key, Win+S and Win+Q.
    for (name, keys) in [
        ("Win", vec![125]),
        ("Win+S", vec![125, 31]),
        ("Win+Q", vec![125, 16]),
    ] {
        desktop.focus(window.id()).await.unwrap();
        act(&mut injector, chord(&keys)).await.unwrap();
        let end = Instant::now() + Duration::from_secs(8);
        let mut front = desktop.focused();
        while Instant::now() < end && front.is_none_or(|f| f == window.id()) {
            std::thread::sleep(Duration::from_millis(100));
            front = desktop.focused();
        }
        // Search may take over from Start a moment later.
        std::thread::sleep(Duration::from_secs(2));
        let front = desktop.focused().filter(|&f| f != window.id());
        match front {
            Some(front) => {
                println!("{name} opened {}", describe(&desktop, front));
                seen.push((name, front, desktop.identity(front)));
            }
            None => println!("{name} opened nothing"),
        }
        // Switching away from an open menu must work, or say why not.
        let back = desktop.focus(window.id()).await;
        println!("{name}: back to the test window while it was open: {back:?}");
        if back.is_err() {
            act(&mut injector, chord(&[1])).await.unwrap();
            act(&mut injector, chord(&[1])).await.unwrap();
            wait_until("the menu to close", || {
                desktop.focused().filter(|&f| Some(f) != front).map(drop)
            });
        }
    }
    for top in desktop.tops().unwrap() {
        if top.class == "Shell_TrayWnd" {
            println!("the taskbar: {}", describe(&desktop, top.id));
        }
    }
    assert!(
        seen.iter().any(|(.., identity)| identity.is_some()),
        "no Start menu or search could be opened and identified here"
    );
}

/// 500 characters of the kinds that get lost or mangled, without line ends.
fn mixed(seed: usize) -> String {
    const PIECES: [&str; 16] = [
        "the quick brown fox ",
        "JUMPS! ",
        "0123456789 ",
        "a+b=(c*d)/e; ",
        "Grüße, façade, año ",
        "e\u{301}a\u{308} ",
        "مرحبا بالعالم ",
        "שלום עולם ",
        "你好，世界 ",
        "こんにちは ",
        "🙂🚀 ",
        "👩\u{200d}💻 ",
        "𝔘𝔫𝔦 ",
        "\"quoted\" 'single' ",
        "~`^|\\{}[]<> ",
        "@#$%&_- ",
    ];
    let mut text = String::new();
    let mut at = seed;
    while text.chars().count() < 500 {
        text.push_str(PIECES[at % PIECES.len()]);
        at += 7;
    }
    text.chars().take(500).collect()
}

/// Waits for the field to hold the text; false when it never does.
type Arrived = Box<dyn FnMut(&mut Injector, &str) -> bool>;

struct App {
    name: &'static str,
    window: u64,
    arrived: Arrived,
    /// The field's window handle, where its text can be read back.
    edit: Option<isize>,
}

fn within(patience: Duration, mut ask: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + patience;
    while !ask() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

fn differs(typed: &str, held: Option<&str>) {
    let Some(held) = held else {
        return println!("  the field could not be read");
    };
    let (want, got): (Vec<char>, Vec<char>) = (typed.chars().collect(), held.chars().collect());
    let at = want.iter().zip(&got).take_while(|(a, b)| a == b).count();
    let part = |all: &[char]| -> String { all[at.min(all.len())..].iter().take(24).collect() };
    println!(
        "  {} characters typed, {} held; from {at}: typed {:?}, held {:?}",
        want.len(),
        got.len(),
        part(&want),
        part(&got)
    );
}

async fn measure(
    injector: &mut Injector,
    app: &mut App,
    pause: Duration,
    grouped: bool,
    runs: usize,
) -> usize {
    let mut lost = 0;
    let mut spent = Duration::ZERO;
    injector.pause = pause;
    for run in 0..runs {
        if let Some(edit) = app.edit {
            clear(edit);
        } else if app.name == "Edge" {
            // A browser field has no handle to clear: select all, and the next text replaces it.
            injector.saw(app.window);
            act(injector, chord(&[29, 30])).await.unwrap();
        }
        let mut typed = mixed(run);
        // A console takes a line when Enter comes.
        if app.name.ends_with("console") {
            typed.push('\n');
        }
        injector.saw(app.window);
        if grouped {
            let edit = app.edit.unwrap();
            injector.read_back(Box::new(move || content(edit)));
        }
        let start = Instant::now();
        let sent = act(injector, text(&typed)).await;
        let arrived = sent.is_ok() && (app.arrived)(injector, typed.trim_end_matches('\n'));
        spent += start.elapsed();
        if !arrived {
            lost += 1;
            println!(
                "{}: run {run} did not arrive whole ({:?})",
                app.name,
                sent.err()
            );
            if let Some(edit) = app.edit {
                differs(&typed, content(edit).as_deref());
            } else {
                // Edge's title says how many characters came, so late and lost can be told apart.
                let now = Win32::connect().unwrap().identity(app.window);
                println!("its title now: {:?}", now.map(|w| w.title));
            }
        }
    }
    println!(
        "{}: {} {runs} runs of 500 characters, {lost} wrong, {:.0} characters/s",
        app.name,
        if grouped {
            "in groups read back,".to_owned()
        } else {
            format!("one at a time with {pause:?},")
        },
        (500 * runs) as f64 / spent.as_secs_f64()
    );
    lost
}

fn find_window(desktop: &Win32, title: &str) -> u64 {
    wait_until(title, || {
        let tops = desktop.tops().unwrap();
        tops.into_iter()
            .find(|t| t.title.contains(title))
            .map(|t| t.id)
    })
}

fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join("Highdive typing مرحبا");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn units_hash(text: &str) -> u32 {
    text.encode_utf16().fold(2_166_136_261, |v, u| {
        (v ^ u32::from(u)).wrapping_mul(16_777_619)
    })
}

fn end_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/f", "/t", "/pid", &pid.to_string()])
        .stdout(Stdio::null())
        .status();
}

#[tokio::test]
#[ignore = "takes over the screen"]
async fn mixed_text_arrives_whole_in_every_app() {
    let (mut injector, _watch, _noticed, desktop) = rig();
    let folder = folder();
    let window = TestWindow::open(&["--size", "1200", "700"]);
    let edit = edit_of(window.id()).unwrap().0 as isize;

    let file = folder.join("highdive-notepad.txt");
    std::fs::write(&file, "").unwrap();
    let mut notepad = Command::new("notepad.exe").arg(&file).spawn().unwrap();
    let notepad_window = find_window(&desktop, "highdive-notepad");
    let notepad_edit = wait_until("Notepad's text", || edit_of(notepad_window)).0 as isize;

    // A name without spaces: the browser gets it inside a URL.
    let page = std::env::temp_dir().join("highdive-typing.html");
    std::fs::write(&page, r#"<!doctype html><meta charset="utf-8"><textarea id="t" style="width:90vw;height:80vh"></textarea>
<script>const h=s=>{let v=2166136261;for(let i=0;i<s.length;i++){v^=s.charCodeAt(i);v=Math.imul(v,16777619)>>>0}return v};
t.oninput=()=>document.title='HDTYPE '+t.value.length+' '+h(t.value);t.focus();document.title='HDTYPE ready';</script>"#).unwrap();
    let url = format!(
        "--app=file:///{}",
        page.display().to_string().replace('\\', "/")
    );
    let program = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .map(|v| {
            PathBuf::from(std::env::var_os(v).unwrap())
                .join(r"Microsoft\Edge\Application\msedge.exe")
        })
        .find(|p| p.is_file())
        .expect("Edge is not installed");
    let mut edge = Command::new(program)
        .arg(format!("--user-data-dir={}", folder.join("edge").display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            &url,
        ])
        .spawn()
        .unwrap();
    let edge_window = find_window(&desktop, "HDTYPE");

    let script = folder.join("read.ps1");
    std::fs::write(
        &script,
        "$Host.UI.RawUI.WindowTitle = 'HDCONSOLE'\r\nSet-Content \"$PSScriptRoot\\shell.pid\" $PID\r\n$n = 0\r\nwhile ($true) {\r\n  $line = $Host.UI.ReadLine()\r\n  $n++\r\n  [IO.File]::WriteAllText(\"$PSScriptRoot\\line$n.tmp\", $line)\r\n  Rename-Item \"$PSScriptRoot\\line$n.tmp\" \"line$n.txt\"\r\n}\r\n",
    )
    .unwrap();
    // `start` gives it a console of its own, with that console's input rather than this test's.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("cmd.exe")
        .args([
            "/c",
            "start",
            "",
            "powershell.exe",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .unwrap();
    let console_window = find_window(&desktop, "HDCONSOLE");
    // The terminal that is the default here is Windows Terminal; the classic console is the other one.
    let classic = folder.join("classic");
    std::fs::create_dir_all(&classic).unwrap();
    std::fs::copy(&script, classic.join("read.ps1")).unwrap();
    let title = std::fs::read_to_string(classic.join("read.ps1"))
        .unwrap()
        .replace("HDCONSOLE", "HDCLASSIC");
    std::fs::write(classic.join("read.ps1"), title).unwrap();
    Command::new("cmd.exe")
        .args(["/c", "start", "", "conhost.exe", "powershell.exe"])
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(classic.join("read.ps1"))
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .unwrap();
    let classic_window = find_window(&desktop, "HDCLASSIC");
    for (name, id) in [
        ("Notepad", notepad_window),
        ("Edge", edge_window),
        ("console", console_window),
        ("classic console", classic_window),
    ] {
        println!("{name}: {}", describe(&desktop, id));
    }

    let field = |edit: isize| {
        move |_: &mut Injector, typed: &str| {
            // Notepad works off a backlog of keys slowly: lost is what is missing once nothing more comes.
            let mut last = (None, Instant::now());
            loop {
                let held = content(edit);
                if held.as_deref() == Some(typed) {
                    return true;
                }
                if held != last.0 {
                    last = (held, Instant::now());
                }
                if last.1.elapsed() > Duration::from_secs(5) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let read_lines = |folder: PathBuf| -> Arrived {
        let mut line = 0;
        Box::new(move |_, typed| {
            line += 1;
            let file = folder.join(format!("line{line}.txt"));
            within(Duration::from_secs(5), || file.is_file())
                && std::fs::read_to_string(&file).unwrap() == typed
        })
    };
    let mut apps = [
        App {
            name: "test window",
            window: window.id(),
            arrived: Box::new(field(edit)),
            edit: Some(edit),
        },
        App {
            name: "Notepad",
            window: notepad_window,
            arrived: Box::new(field(notepad_edit)),
            edit: Some(notepad_edit),
        },
        App {
            name: "Edge",
            window: edge_window,
            arrived: Box::new(move |_, typed| {
                let wanted = format!(
                    "HDTYPE {} {}",
                    typed.encode_utf16().count(),
                    units_hash(typed)
                );
                let desktop = Win32::connect().unwrap();
                within(Duration::from_secs(5), || {
                    desktop
                        .identity(edge_window)
                        .is_some_and(|w| w.title.starts_with(&wanted))
                })
            }),
            edit: None,
        },
        App {
            name: "console",
            window: console_window,
            arrived: read_lines(folder.clone()),
            edit: None,
        },
        App {
            name: "classic console",
            window: classic_window,
            arrived: read_lines(classic.clone()),
            edit: None,
        },
    ];

    let mut wrong = Vec::new();
    for app in &mut apps {
        desktop.focus(app.window).await.unwrap();
        // Edge and the console take a moment after their window is there.
        std::thread::sleep(Duration::from_secs(2));
        if app.name == "test window" {
            click_edit(&mut injector, &window).await;
        }
        // Thirty runs and two shorter pauses when measuring; a few runs on every other push.
        let runs = std::env::var("HIGHDIVE_TYPING_RUNS")
            .ok()
            .and_then(|r| r.parse().ok());
        if runs.is_some() {
            for pause in [0, 1] {
                measure(&mut injector, app, Duration::from_millis(pause), false, 5).await;
            }
        }
        let runs = runs.unwrap_or(3);
        let pause = highdive_desktop::typing::PAUSE;
        if measure(&mut injector, app, pause, false, runs).await > 0 {
            wrong.push(format!("{}: one at a time", app.name));
        }
        if app.edit.is_some() && measure(&mut injector, app, Duration::ZERO, true, runs).await > 0 {
            wrong.push(format!("{}: in groups", app.name));
        }
    }

    // Closed again, whatever the outcome.
    let pid = |window: u64| {
        let mut pid = 0;
        // SAFETY: the pointer is to a local.
        unsafe { GetWindowThreadProcessId(handle(window), Some(&mut pid)) };
        pid
    };
    // Only our own shell: the terminal's process may host other consoles too, the runner's among them.
    let shell = std::fs::read_to_string(folder.join("shell.pid")).unwrap();
    end_tree(shell.trim().parse().unwrap());
    end_tree(pid(classic_window));
    end_tree(pid(edge_window));
    let _ = edge.kill();
    let _ = edge.wait();
    let _ = notepad.kill();
    let _ = notepad.wait();
    assert!(wrong.is_empty(), "text was lost: {wrong:?}");
}
