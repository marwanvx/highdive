//! Windows keeps a key or button down when the process that pressed it is killed. A second small process
//! outlives that: it is told what is held, and releases it when its input closes. The user's pointer, which Windows
//! would leave hidden just the same, is hidden by that process and shown again by it.
use super::input;
use crate::adapters::Button;
use ::windows::Win32::UI::Magnification::{MagInitialize, MagShowSystemCursor};
use std::io::BufRead;

/// Named among what is held while the user's pointer is hidden.
pub(super) const POINTER: &str = "pointer";

pub(super) fn show_pointer(shown: bool) {
    // SAFETY: take no pointer. Windows draws the pointer above every window, and this is its only call that hides it
    // from all programs.
    unsafe {
        let _ = MagInitialize();
        let _ = MagShowSystemCursor(shown);
    }
}

pub(super) fn name(button: Button) -> &'static str {
    match button {
        Button::Left => "left",
        Button::Middle => "middle",
        Button::Right => "right",
    }
}

/// The body of the guard process: reads lines naming all that is held (evdev codes, buttons and [`POINTER`]) from
/// standard input, and releases the last one's when the input ends, however the writer ended.
pub fn release_guard() {
    let mut held = String::new();
    let mut hidden = false;
    let mut hide = |hide| {
        if hide != std::mem::replace(&mut hidden, hide) {
            show_pointer(!hide);
        }
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        hide(line.split_whitespace().any(|word| word == POINTER));
        held = line;
    }
    hide(false);
    for word in held.split_whitespace().rev() {
        let button = [Button::Left, Button::Middle, Button::Right]
            .into_iter()
            .find(|&b| name(b) == word);
        let release = match button {
            Some(button) => Some(input::edges(button)[1]),
            None => word
                .parse()
                .ok()
                .and_then(|code| input::key(code).ok())
                .map(|edges| edges[1]),
        };
        if let Some(release) = release {
            let _ = input::send(&[release]);
        }
    }
}
