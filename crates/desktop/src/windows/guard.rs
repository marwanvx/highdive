//! Windows keeps a key or button down when the process that pressed it is killed. A second small process
//! outlives that: it is told what is held, and releases it when its input closes before "nothing".
use super::input;
use crate::adapters::Button;
use std::io::BufRead;

pub(super) fn name(button: Button) -> &'static str {
    match button {
        Button::Left => "left",
        Button::Middle => "middle",
        Button::Right => "right",
    }
}

/// The body of the guard process: reads lines naming all that is held (evdev codes and buttons) from standard
/// input, and releases the last one's when the input ends, however the writer ended.
pub fn release_guard() {
    let mut held = String::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        held = line;
    }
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
