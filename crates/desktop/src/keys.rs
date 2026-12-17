//! Two quick Escape presses as a stop, read from the physical key stream and never grabbed: the
//! focused app still gets both. X11 only. The XInput2 raw events say which device a press came from,
//! so the agent's own injected Escape (the XTEST device) never counts. Wayland offers a normal client
//! no such stream; on GNOME the Highdive Shell extension reports each fresh Escape press instead
//! (`Shell::escapes`) and [`watch_presses`] applies the same rule to it.
use futures_util::{Stream, StreamExt};
use std::{
    io::{self, Error, ErrorKind},
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{self, KeyEventFlags, XIEventMask},
        xproto::ConnectionExt,
    },
    rust_connection::RustConnection,
};

const KEYSYM_ESCAPE: u32 = 0xff1b;

fn other(e: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::other(e)
}

/// Spots two Escape presses within `window`. Any other key in between breaks the pair.
pub struct EscapeTwice {
    window: Duration,
    last: Option<Instant>,
}

impl EscapeTwice {
    pub fn new(window: Duration) -> Self {
        Self { window, last: None }
    }

    /// True on the second press.
    pub fn press(&mut self, escape: bool, at: Instant) -> bool {
        if !escape {
            self.last = None;
            return false;
        }
        match self.last.take() {
            Some(first) if at.saturating_duration_since(first) <= self.window => true,
            _ => {
                self.last = Some(at);
                false
            }
        }
    }
}

/// One key press seen on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub escape: bool,
    /// False for input injected through XTEST (ours); true for a real device.
    pub physical: bool,
}

pub struct Keys {
    conn: RustConnection,
    /// The keycode the keymap gives Escape.
    pub escape: u32,
    injected: Option<u16>,
}

impl Keys {
    /// Needs XInput 2.0. Selects raw key events on the root: observing, not grabbing.
    pub fn connect() -> io::Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(other)?;
        let root = conn.setup().roots[screen].root;
        let version = xinput::xi_query_version(&conn, 2, 0)
            .map_err(other)?
            .reply()
            .map_err(|_| Error::new(ErrorKind::Unsupported, "needs the X server's XInput 2"))?;
        if version.major_version < 2 {
            return Err(Error::new(ErrorKind::Unsupported, "needs XInput 2"));
        }
        let setup = conn.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let map = conn
            .get_keyboard_mapping(first, last - first + 1)
            .map_err(other)?
            .reply()
            .map_err(other)?;
        let per = usize::from(map.keysyms_per_keycode).max(1);
        let escape = map
            .keysyms
            .chunks(per)
            .position(|syms| syms.contains(&KEYSYM_ESCAPE))
            .map(|i| u32::from(first) + i as u32)
            .ok_or_else(|| Error::new(ErrorKind::Unsupported, "the keymap has no Escape"))?;
        let injected = xinput::xi_query_device(&conn, 0u16) // XIAllDevices
            .map_err(other)?
            .reply()
            .map_err(other)?
            .infos
            .iter()
            .find(|d| {
                d.type_ == xinput::DeviceType::SLAVE_KEYBOARD
                    && String::from_utf8_lossy(&d.name).contains("XTEST")
            })
            .map(|d| d.deviceid);
        let mask = xinput::EventMask {
            deviceid: 1, // XIAllMasterDevices
            mask: vec![XIEventMask::RAW_KEY_PRESS],
        };
        xinput::xi_select_events(&conn, root, &[mask])
            .map_err(other)?
            .check()
            .map_err(other)?;
        Ok(Self {
            conn,
            escape,
            injected,
        })
    }

    /// The next key press; auto-repeat is skipped.
    pub fn next(&self) -> io::Result<Press> {
        loop {
            if let Event::XinputRawKeyPress(e) = self.conn.wait_for_event().map_err(Error::other)?
                && !e.flags.contains(KeyEventFlags::KEY_REPEAT)
            {
                return Ok(Press {
                    escape: e.detail == self.escape,
                    physical: Some(e.sourceid) != self.injected,
                });
            }
        }
    }
}

/// Calls `stop` for every double press in a stream of Escape presses that something else already
/// vetted as physical (the GNOME extension); ends with the stream.
pub async fn watch_presses(
    window: Duration,
    presses: impl Stream<Item = ()>,
    mut stop: impl FnMut(),
) {
    let mut detector = EscapeTwice::new(window);
    let mut presses = std::pin::pin!(presses);
    while presses.next().await.is_some() {
        if detector.press(true, Instant::now()) {
            stop();
        }
    }
}

/// Whether this is a Wayland session, where `watch` has no key stream (GNOME has the extension's).
pub fn unavailable() -> Option<&'static str> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland");
    wayland.then_some("a Wayland session shows an app no physical key events")
}

/// Calls `stop` for every double Escape of a real keyboard, on a thread of its own. The error says
/// why it cannot be watched; an injected Escape counts only with `count_injected` (tests).
pub fn watch(
    window: Duration,
    count_injected: bool,
    mut stop: impl FnMut() + Send + 'static,
) -> io::Result<thread::JoinHandle<()>> {
    let keys = Keys::connect()?;
    Ok(thread::spawn(move || {
        let mut detector = EscapeTwice::new(window);
        while let Ok(press) = keys.next() {
            if (press.physical || count_injected) && detector.press(press.escape, Instant::now()) {
                stop();
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stream_of_presses_stops_on_every_second_one_inside_the_window() {
        let stops = std::cell::Cell::new(0);
        let presses = futures_util::stream::iter([(), (), (), ()]);
        watch_presses(Duration::from_secs(5), presses, || {
            stops.set(stops.get() + 1)
        })
        .await;
        assert_eq!(stops.get(), 2, "pairs, not a rolling count");
        let slow = futures_util::stream::iter([(), ()]).then(|()| async {
            tokio::time::sleep(Duration::from_millis(40)).await;
        });
        let stops = std::cell::Cell::new(0);
        watch_presses(Duration::from_millis(10), slow, || stops.set(1)).await;
        assert_eq!(stops.get(), 0, "too slow");
    }

    #[test]
    fn two_presses_inside_the_window_stop_and_one_does_not() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut d = EscapeTwice::new(Duration::from_millis(600));
        assert!(!d.press(true, at(0)), "a single Escape closes a menu");
        assert!(d.press(true, at(599)));
        assert!(!d.press(true, at(700)), "the pair was used up");
        assert!(!d.press(true, at(1301)), "too slow");
        assert!(d.press(true, at(1500)));
        assert!(!d.press(true, at(2000)));
        assert!(!d.press(false, at(2100)), "another key breaks the pair");
        assert!(!d.press(true, at(2200)));
    }
}
