//! The X server draws the user's pointer above every window, so it would cover Highdive's own.
use super::keys::injected;
use std::{io, sync::Arc, thread};
use x11rb::{
    connection::Connection,
    protocol::{
        Event, xfixes,
        xinput::{self, XIEventMask},
    },
    rust_connection::RustConnection,
};

/// While this lives, our own movement hides the user's pointer, and the user's movement, click or scroll shows it.
/// The server shows it when the connection ends, however that happens.
pub struct Cursor(Arc<RustConnection>);

impl Cursor {
    pub fn start() -> io::Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(io::Error::other)?;
        let root = conn.setup().roots[screen].root;
        let ask = || -> Result<(), x11rb::errors::ReplyError> {
            xfixes::query_version(&conn, 4, 0)?.reply()?;
            // From 2.1 on raw events also come while an app holds the pointer, as in a drag.
            xinput::xi_query_version(&conn, 2, 1)?.reply()?;
            let mask = xinput::EventMask {
                deviceid: 1, // XIAllMasterDevices
                mask: vec![XIEventMask::RAW_MOTION | XIEventMask::RAW_BUTTON_PRESS],
            };
            xinput::xi_select_events(&conn, root, &[mask])?.check()
        };
        ask().map_err(io::Error::other)?;
        let ours = injected(&conn, xinput::DeviceType::SLAVE_POINTER)?;
        let conn = Arc::new(conn);
        let events = conn.clone();
        thread::spawn(move || {
            let mut hidden = false;
            while let Ok(event) = events.wait_for_event() {
                let hide = match event {
                    Event::XinputRawMotion(e) => Some(e.sourceid) == ours,
                    Event::XinputRawButtonPress(e) => hidden && Some(e.sourceid) == ours,
                    _ => continue,
                };
                if hide == hidden {
                    continue;
                }
                let _ = if hide {
                    xfixes::hide_cursor(&*events, root)
                } else {
                    xfixes::show_cursor(&*events, root)
                };
                let _ = events.flush();
                hidden = hide;
            }
        });
        Ok(Self(conn))
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        // Ends the wait of the thread too.
        let _ = rustix::net::shutdown(self.0.stream(), rustix::net::Shutdown::Both);
    }
}
