//! Input through `SendInput`. Windows does not say when it drops input, so what it would drop is refused first.
use super::{Win32, id};
use crate::{
    adapters::{Button, HeldButton, Input, InputEvent},
    coords,
    keys::{self, Stroke},
};
use ::windows::Win32::{
    Foundation::POINT,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use highdive_core::action::{Authorized, Effect};
use std::{
    hash::{BuildHasher, RandomState},
    io::{self, Error, ErrorKind},
    sync::OnceLock,
};

/// Every event Highdive sends carries this in `dwExtraInfo`, so that its own key watch knows it from the
/// user's. Random per process: another program cannot know it in advance. It fits 32 bits, which is all the mouse
/// hook reports of it.
pub(super) fn marker() -> usize {
    static MARKER: OnceLock<usize> = OnceLock::new();
    // Never zero, which is what other input carries.
    *MARKER.get_or_init(|| (RandomState::new().hash_one(std::process::id()) as u32 | 1) as usize)
}

/// Windows reports how many events it took.
pub(super) fn send(events: &[INPUT]) -> io::Result<()> {
    // SAFETY: a slice of initialized events and the size of one.
    let taken = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    if taken as usize == events.len() {
        Ok(())
    } else {
        Err(Error::other("Windows refused the input"))
    }
}

pub(super) fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                dwExtraInfo: marker(),
                ..Default::default()
            },
        },
    }
}

fn keyboard(scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: scan,
                dwFlags: flags,
                dwExtraInfo: marker(),
                ..Default::default()
            },
        },
    }
}

/// A movement of the pointer to a point of the virtual screen.
pub(super) fn absolute(x: f64, y: f64) -> io::Result<INPUT> {
    // SAFETY: takes no pointer.
    let [left, top, width, height] = [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    .map(|metric| unsafe { GetSystemMetrics(metric) });
    Ok(mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        coords::absolute(x, left, width)?,
        coords::absolute(y, top, height)?,
        0,
    ))
}

/// Input that does nothing. A movement by nothing would not do: Windows drops it before it counts as input.
pub(super) fn nudge() -> io::Result<()> {
    send(&[unused_key_up()])
}

/// The release of a key that no keyboard has: applications ignore it, the key watch sees it.
pub(super) fn unused_key_up() -> INPUT {
    let mut event = keyboard(0, KEYEVENTF_KEYUP);
    event.Anonymous.ki.wVk = VIRTUAL_KEY(0xe8);
    event
}

/// The press and the release of a button. `SendInput` names the physical buttons, which a left-handed user swaps.
pub(super) fn edges(button: Button) -> [INPUT; 2] {
    // SAFETY: takes no pointer.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let button = match button {
        Button::Left if swapped => Button::Right,
        Button::Right if swapped => Button::Left,
        other => other,
    };
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    };
    [mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]
}

/// The press and the release of an evdev key, by scan code so that the layout decides what it types.
pub(super) fn key(code: u32) -> io::Result<[INPUT; 2]> {
    let (scan, extended) = keys::scan_code(code).ok_or(ErrorKind::InvalidInput)?;
    let mut flags = KEYEVENTF_SCANCODE;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    Ok([
        keyboard(scan, flags),
        keyboard(scan, flags | KEYEVENTF_KEYUP),
    ])
}

/// Presses in order and releases in reverse.
pub(super) fn chord(codes: &[u32]) -> io::Result<(Vec<INPUT>, Vec<INPUT>)> {
    let mut down = Vec::new();
    let mut up = Vec::new();
    for (i, &code) in codes.iter().enumerate() {
        if codes[..i].contains(&code) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let [press, release] = key(code)?;
        down.push(press);
        up.insert(0, release);
    }
    Ok((down, up))
}

/// Text goes in as characters, so the keyboard layout does not matter.
pub(super) fn typed(text: &str) -> io::Result<Vec<INPUT>> {
    let mut events = Vec::new();
    for stroke in keys::strokes(text).ok_or(ErrorKind::InvalidInput)? {
        match stroke {
            Stroke::Key(code) => events.extend(key(code)?),
            Stroke::Unit(unit) => events.extend([
                keyboard(unit, KEYEVENTF_UNICODE),
                keyboard(unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]),
        }
    }
    Ok(events)
}

impl Win32 {
    /// Refuses when Windows would swallow the event at the window it goes to.
    pub(super) fn reachable(&self, event: &InputEvent) -> io::Result<()> {
        // SAFETY: the pointer is to a local, and the calls accept any point and a null window.
        let window = unsafe {
            match event {
                InputEvent::Text(_) | InputEvent::Chord(_) | InputEvent::Hold(_) => {
                    Some(GetForegroundWindow())
                }
                InputEvent::Move { .. } => None,
                _ => {
                    let mut at = POINT::default();
                    GetCursorPos(&mut at)
                        .ok()
                        .map(|()| GetAncestor(WindowFromPoint(at), GA_ROOT))
                }
            }
        };
        let target = window.filter(|w| !w.is_invalid()).map(id);
        if let Some(block) = self.blocked(target) {
            return Err(block.into());
        }
        match window {
            Some(_) if target.is_none() => {
                Err(Error::other("no window is there to take the input"))
            }
            _ => Ok(()),
        }
    }
}

/// Only refuses what Windows would swallow. Tasks go through [`Injector`](super::Injector), which checks the
/// frame and the user too and paces text.
impl Input for Win32 {
    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<Option<HeldButton>> {
        let Effect::Input(event) = authorized.into_action().effect else {
            return Err(ErrorKind::InvalidInput.into());
        };
        self.reachable(&event)?;
        self.inject(event)
    }
}

impl Win32 {
    /// The events of one input, unchecked.
    pub(super) fn inject(&self, event: InputEvent) -> io::Result<Option<HeldButton>> {
        match event {
            InputEvent::Move { x, y } => send(&[absolute(x, y)?])?,
            InputEvent::Click(button) => send(&edges(button))?,
            InputEvent::DoubleClick(button) => send(&[edges(button), edges(button)].concat())?,
            InputEvent::Drag { x, y, button } => {
                // Refused before the press when the end is off the screen.
                absolute(x, y)?;
                let [down, up] = edges(button);
                let held = HeldButton::new(move || send(&[up]));
                send(&[down])?;
                return Ok(Some(held));
            }
            InputEvent::Scroll { dx, dy } => {
                if dx.unsigned_abs().max(dy.unsigned_abs()) > 120 {
                    return Err(ErrorKind::InvalidInput.into());
                }
                // Windows counts up as positive, Highdive down. One event carries all the notches: of several sent in
                // the same instant Windows loses some.
                for (notches, wheel) in [(-dy, MOUSEEVENTF_WHEEL), (dx, MOUSEEVENTF_HWHEEL)] {
                    if notches != 0 {
                        send(&[mouse(wheel, 0, 0, WHEEL_DELTA as i32 * notches)])?;
                    }
                }
            }
            InputEvent::Text(text) => send(&typed(&text.text)?)?,
            // Accessibility's job, never injected input.
            InputEvent::Element(_) => return Err(ErrorKind::Unsupported.into()),
            InputEvent::Chord(codes) => {
                let (down, up) = chord(&codes)?;
                // In one call, so that no key can stay down if this process ends here. Released again when
                // only part went in.
                if let Err(refused) = send(&[down, up.clone()].concat()) {
                    let _ = send(&up);
                    return Err(refused);
                }
            }
            InputEvent::Hold(codes) => {
                let (down, up) = chord(&codes)?;
                let held = HeldButton::new(move || send(&up));
                send(&down)?;
                return Ok(Some(held));
            }
        }
        Ok(None)
    }
}
