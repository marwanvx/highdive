#![cfg(windows)]
//! Temporary: which of our own events reach a low-level hook.
use std::sync::Mutex;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let e = &*(l.0 as *const KBDLLHOOKSTRUCT);
        SEEN.lock().unwrap().push(format!("key vk {:#x} msg {:#x} extra {:#x} flags {}", e.vkCode, w.0, e.dwExtraInfo, e.flags.0));
        CallNextHookEx(None, code, w, l)
    }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let e = &*(l.0 as *const MSLLHOOKSTRUCT);
        SEEN.lock().unwrap().push(format!("mouse msg {:#x} at {},{} extra {:#x} flags {}", w.0, e.pt.x, e.pt.y, e.dwExtraInfo, e.flags));
        CallNextHookEx(None, code, w, l)
    }
}

#[test]
#[ignore = "temporary"]
fn which_events_reach_the_hooks() {
    std::thread::spawn(|| unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0).unwrap();
        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0).unwrap();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    let m = |flags, dx, dy, data| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data, dwFlags: flags, dwExtraInfo: 0x1234_5678_9abc, ..Default::default() } },
    };
    let k = |vk, scan, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, dwExtraInfo: 0x1234_5678_9abc, ..Default::default() } },
    };
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.unwrap();
    println!("cursor {},{}", at.x, at.y);
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    for (name, event) in [
        ("relative zero move", m(MOUSEEVENTF_MOVE, 0, 0, 0)),
        ("absolute move to here", m(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, (at.x * 65536 + 32768) / w, (at.y * 65536 + 32768) / h, 0)),
        ("wheel by nothing", m(MOUSEEVENTF_WHEEL, 0, 0, 0)),
        ("key up 0xe8", k(0xe8, 0, KEYEVENTF_KEYUP)),
        ("key up 0xff", k(0xff, 0, KEYEVENTF_KEYUP)),
        ("key up with nothing", k(0, 0, KEYEVENTF_KEYUP)),
    ] {
        SEEN.lock().unwrap().clear();
        let taken = unsafe { SendInput(&[event], size_of::<INPUT>() as i32) };
        let at_once = SEEN.lock().unwrap().len();
        std::thread::sleep(std::time::Duration::from_millis(200));
        println!("{name}: taken {taken}, seen at once {at_once}, {:?}", SEEN.lock().unwrap());
    }
}
