#![cfg(windows)]
//! The real desktop of a throwaway Windows machine: `HIGHDIVE_TEST_DESKTOP=1 cargo test --test windows -- --ignored`.
use highdive_core::action::{Action, Blocked, Context, Effect, Executor, Target, Text};
use highdive_desktop::{
    Win32,
    adapters::{Button, Capture, Input, InputEvent},
    open_windows::pick,
};
use std::{
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

struct Closed(Child);
impl Drop for Closed {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        sleep(Duration::from_millis(50));
    }
}

/// The text the control itself holds, not what Highdive believes it typed.
fn text_of(edit: HWND) -> String {
    let mut text = [0u16; 512];
    // SAFETY: WM_GETTEXT writes at most the 512 units it is told about.
    let len = unsafe {
        SendMessageW(
            edit,
            WM_GETTEXT,
            Some(WPARAM(text.len())),
            Some(LPARAM(text.as_mut_ptr() as isize)),
        )
    };
    String::from_utf16_lossy(&text[..len.0 as usize])
}

async fn act(desktop: &mut Win32, event: InputEvent) {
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
    assert!(desktop.dispatch(authorized).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "moves the pointer and types, run only on a throwaway Windows machine"]
async fn notepad_is_seen_clicked_and_typed_into() {
    assert_eq!(std::env::var("HIGHDIVE_TEST_DESKTOP").as_deref(), Ok("1"));
    let mut desktop = Win32::connect().unwrap();
    let _notepad = Closed(Command::new("notepad.exe").spawn().unwrap());
    let window = until("Notepad in the list of windows", || {
        let all = desktop.windows().unwrap();
        pick(&all, Some("notepad"), None).ok().cloned()
    });
    let window = HWND(window.id as *mut _);
    // SAFETY: plain calls about a window that is open; the pointers are to locals.
    let (edit, area) = unsafe {
        let _ = SetForegroundWindow(window);
        let edit = until("the text area", || {
            FindWindowExW(Some(window), None, w!("Edit"), None).ok()
        });
        let mut area = RECT::default();
        GetWindowRect(edit, &mut area).unwrap();
        (edit, area)
    };
    until("Notepad in front", || {
        // SAFETY: takes no pointer.
        (unsafe { GetForegroundWindow() } == window).then_some(())
    });
    sleep(Duration::from_millis(500));

    let (x, y) = (area.left + 200, area.top + 150);
    act(
        &mut desktop,
        InputEvent::Move {
            x: x.into(),
            y: y.into(),
        },
    )
    .await;
    let mut at = POINT::default();
    // SAFETY: the pointer is to a local.
    unsafe { GetCursorPos(&mut at) }.unwrap();
    assert_eq!(
        (at.x, at.y),
        (x, y),
        "the pointer is on the pixel asked for"
    );

    let before = desktop.capture().await.unwrap();
    act(&mut desktop, InputEvent::Click(Button::Left)).await;
    let typed = "Hello, Highdive! ñ ü مرحبا 你好 🙂";
    let text = |text: &str| {
        InputEvent::Text(Text {
            text: text.into(),
            sensitive: false,
        })
    };
    act(&mut desktop, text(typed)).await;
    until("the typed text in Notepad", || {
        (text_of(edit) == typed).then_some(())
    });
    sleep(Duration::from_millis(500));
    let after = desktop.capture().await.unwrap();
    // The first line of the text area, as a user would see it.
    let line = |frame: &highdive_desktop::Frame| -> Vec<u8> {
        (area.top + 4..area.top + 24)
            .flat_map(|y| {
                let start = (y as usize * frame.width as usize + area.left as usize) * 4;
                frame.bgrx[start..start + 800].to_vec()
            })
            .collect()
    };
    assert!(line(&before).iter().any(|&b| b > 200), "the paper is white");
    assert_ne!(line(&before), line(&after), "the picture shows the text");
    if let Ok(path) = std::env::var("HIGHDIVE_SHOT") {
        let mut ppm = format!("P6 {} {} 255\n", after.width, after.height).into_bytes();
        ppm.extend(
            after
                .bgrx
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]]),
        );
        std::fs::write(path, ppm).unwrap();
    }

    // Ctrl+A, then new text: the keys and the line break arrive too.
    act(&mut desktop, InputEvent::Chord(vec![29, 30])).await;
    act(&mut desktop, text("one\ntwo")).await;
    until("the replaced text", || {
        (text_of(edit) == "one\r\ntwo").then_some(())
    });
}
