//! A bare window manager for a session that has none (Xvfb): the agent's X11 backend lists, focuses and
//! raises windows through the EWMH properties a window manager keeps, so without one no app window can be
//! found or given the keyboard. This maps what asks to be mapped, focuses and raises the newest window,
//! keeps `_NET_CLIENT_LIST`, `_NET_CLIENT_LIST_STACKING` and `_NET_ACTIVE_WINDOW`, and answers a pager's
//! `_NET_ACTIVE_WINDOW` request. No frames, no decorations. It never runs on a desktop that has a window manager.
use std::io;
use x11rb::{
    CURRENT_TIME,
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

struct Wm {
    conn: RustConnection,
    root: Window,
    /// Bottom to top.
    clients: Vec<Window>,
    list: Atom,
    stacking: Atom,
    active: Atom,
}

fn other(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(e)
}

/// Become the window manager of this X server, on a thread of this process. Ok too when a window manager
/// already runs: that one does the job.
pub fn start() -> io::Result<()> {
    let (conn, screen) = x11rb::connect(None).map_err(other)?;
    let root = conn.setup().roots[screen].root;
    let events = ChangeWindowAttributesAux::new()
        .event_mask(EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY);
    if conn
        .change_window_attributes(root, &events)
        .map_err(other)?
        .check()
        .is_err()
    {
        return Ok(());
    }
    let atom = |name: &[u8]| -> io::Result<Atom> {
        Ok(conn
            .intern_atom(false, name)
            .map_err(other)?
            .reply()
            .map_err(other)?
            .atom)
    };
    let (list, stacking, active) = (
        atom(b"_NET_CLIENT_LIST")?,
        atom(b"_NET_CLIENT_LIST_STACKING")?,
        atom(b"_NET_ACTIVE_WINDOW")?,
    );
    // EWMH: a check window that names the manager, so clients know there is one.
    let (check, supporting) = (
        conn.generate_id().map_err(other)?,
        atom(b"_NET_SUPPORTING_WM_CHECK")?,
    );
    conn.create_window(
        0,
        check,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new(),
    )
    .map_err(other)?;
    for window in [root, check] {
        conn.change_property32(
            PropMode::REPLACE,
            window,
            supporting,
            AtomEnum::WINDOW,
            &[check],
        )
        .map_err(other)?;
    }
    let supported = atom(b"_NET_SUPPORTED")?;
    conn.change_property32(
        PropMode::REPLACE,
        root,
        supported,
        AtomEnum::ATOM,
        &[list, stacking, active, supporting],
    )
    .map_err(other)?;
    conn.flush().map_err(other)?;
    let mut wm = Wm {
        conn,
        root,
        clients: vec![],
        list,
        stacking,
        active,
    };
    wm.publish(None);
    std::thread::spawn(move || {
        while let Ok(event) = wm.conn.wait_for_event() {
            wm.handle(event);
        }
    });
    Ok(())
}

impl Wm {
    fn handle(&mut self, event: Event) {
        match event {
            Event::MapRequest(e) => {
                let _ = self.conn.map_window(e.window);
                self.raise(e.window);
            }
            Event::ConfigureRequest(e) => {
                let _ = self
                    .conn
                    .configure_window(e.window, &ConfigureWindowAux::from_configure_request(&e));
            }
            Event::ClientMessage(e) if e.type_ == self.active => self.raise(e.window),
            Event::UnmapNotify(e) => self.forget(e.window),
            Event::DestroyNotify(e) => self.forget(e.window),
            _ => {}
        }
        let _ = self.conn.flush();
    }

    /// Put `window` on top and give it the keyboard.
    fn raise(&mut self, window: Window) {
        let top = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        let _ = self.conn.configure_window(window, &top);
        let _ = self
            .conn
            .set_input_focus(InputFocus::PARENT, window, CURRENT_TIME);
        self.clients.retain(|&c| c != window);
        self.clients.push(window);
        self.publish(Some(window));
    }

    fn forget(&mut self, window: Window) {
        if !self.clients.contains(&window) {
            return;
        }
        self.clients.retain(|&c| c != window);
        let next = self.clients.last().copied();
        if let Some(next) = next {
            let _ = self
                .conn
                .set_input_focus(InputFocus::PARENT, next, CURRENT_TIME);
        }
        self.publish(next);
    }

    fn publish(&self, active: Option<Window>) {
        for property in [self.list, self.stacking] {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                self.root,
                property,
                AtomEnum::WINDOW,
                &self.clients,
            );
        }
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            self.root,
            self.active,
            AtomEnum::WINDOW,
            &[active.unwrap_or(0)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a dedicated xvfb-run without a window manager"]
    fn a_new_window_is_listed_focused_and_a_pager_request_raises_the_other() {
        assert_eq!(std::env::var("HIGHDIVE_TEST_XVFB").as_deref(), Ok("1"));
        start().unwrap();
        let (c, screen) = x11rb::connect(None).unwrap();
        let root = c.setup().roots[screen].root;
        let mut ids = vec![];
        for _ in 0..2 {
            let id = c.generate_id().unwrap();
            c.create_window(
                0,
                id,
                root,
                0,
                0,
                100,
                100,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new(),
            )
            .unwrap();
            c.map_window(id).unwrap();
            c.sync().unwrap();
            ids.push(id);
        }
        let stacking = c
            .intern_atom(false, b"_NET_CLIENT_LIST_STACKING")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        let read = |property| {
            let reply = c
                .get_property(false, root, property, AtomEnum::WINDOW, 0, 64)
                .unwrap()
                .reply()
                .unwrap();
            reply.value32().into_iter().flatten().collect::<Vec<_>>()
        };
        let wait = |want: &[u32]| {
            for _ in 0..100 {
                if read(stacking) == want {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            false
        };
        assert!(wait(&ids), "both windows are listed, the newest on top");
        let focus = |c: &RustConnection| c.get_input_focus().unwrap().reply().unwrap().focus;
        assert_eq!(focus(&c), ids[1]);
        let active = c
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        let message = ClientMessageEvent::new(32, ids[0], active, [2, 0, 0, 0, 0]);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        c.send_event(false, root, mask, message).unwrap();
        c.flush().unwrap();
        assert!(wait(&[ids[1], ids[0]]), "the asked window is raised");
        assert_eq!(focus(&c), ids[0]);
    }
}
