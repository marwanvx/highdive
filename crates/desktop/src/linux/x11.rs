//! Local X11 root pixels and Linux evdev keycodes. Dispatch only through the executor.
use crate::{
    adapters::{Button, Capture, Input, InputEvent, Loan, TAKEN, released},
    coords::{Layout, Rect, Stream},
    keymap::{Active, Keymap, Step},
    text::type_text,
};
use std::{
    fs::File,
    io::{self, Error, ErrorKind},
    os::unix::fs::FileExt,
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr,
        shape::{self, ConnectionExt as _},
        shm, xkb,
        xproto::*,
        xtest,
    },
    rust_connection::RustConnection,
};

pub struct X11 {
    conn: std::sync::Arc<RustConnection>,
    root: Window,
    layout: Layout,
    loan: Option<Loan>,
}

pub struct Frame {
    pub width: u16,
    pub height: u16,
    /// Top-down rows, four bytes per pixel, unused fourth byte.
    pub bgrx: Vec<u8>,
}

/// Query once at the beginning of a glide, without changing focus.
pub fn pointer_position() -> Option<(f64, f64)> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let pos = conn
        .query_pointer(conn.setup().roots[screen].root)
        .ok()?
        .reply()
        .ok()?;
    pos.same_screen
        .then_some((pos.root_x.into(), pos.root_y.into()))
}

impl X11 {
    pub fn connect() -> io::Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(Error::other)?;
        let setup = conn.setup();
        let s = &setup.roots[screen];
        let root = s.root;
        let version = shm::query_version(&conn)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        // Without RandR 1.5 the whole root is one monitor.
        let _ = randr::query_version(&conn, 1, 5).map(|c| c.reply());
        xkb::use_extension(&conn, 1, 0)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        xtest::get_version(&conn, 2, 2)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        if (version.major_version, version.minor_version) < (1, 2)
            || setup.image_byte_order != ImageOrder::LSB_FIRST
            || s.root_depth != 24
            || !setup
                .pixmap_formats
                .iter()
                .any(|f| f.depth == 24 && f.bits_per_pixel == 32)
            || !s.allowed_depths.iter().flat_map(|d| &d.visuals).any(|v| {
                v.visual_id == s.root_visual
                    && (v.red_mask, v.green_mask, v.blue_mask) == (0xff0000, 0xff00, 0xff)
            })
        {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "requires MIT-SHM 1.2 and a 24-bit BGRX root",
            ));
        }
        Ok(Self {
            conn: conn.into(),
            root,
            layout: Layout::default(),
            loan: None,
        })
    }

    /// Where the pointer is, and whether a mouse button is down.
    fn pointer(&self) -> io::Result<((i32, i32), bool)> {
        let at = self
            .conn
            .query_pointer(self.root)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        let buttons = KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3;
        let held = u16::from(at.mask) & u16::from(buttons) != 0;
        Ok(((at.root_x.into(), at.root_y.into()), held))
    }

    fn motion(&self, (x, y): (i32, i32)) -> io::Result<()> {
        let within = |v: i32| v.clamp(0, i16::MAX.into()) as i16;
        self.send(MOTION_NOTIFY_EVENT, 0, within(x), within(y))
    }

    /// Put the pointer back where the user had it, as the last thing done with it. What cannot be
    /// put back stays where it is: the input it was borrowed for is done either way.
    pub fn release_pointer(&mut self) {
        if let Some(loan) = self.loan.take()
            && let Ok((now, _)) = self.pointer()
            && let Some(back) = loan.back(now)
        {
            let _ = self.motion(back);
        }
    }

    fn geometry(&self) -> io::Result<GetGeometryReply> {
        self.conn
            .get_geometry(self.root)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)
    }

    /// One stream per RandR 1.5 monitor, or the whole root when there are none. X11 logical units
    /// are root pixels.
    fn streams(&self) -> io::Result<Vec<Stream>> {
        let monitors = randr::get_monitors(self.conn.as_ref(), self.root, true)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|r| r.monitors)
            .unwrap_or_default();
        let mut rects: Vec<_> = monitors
            .iter()
            .map(|m| (m.x, m.y, m.width, m.height))
            .collect();
        if rects.is_empty() {
            let g = self.geometry()?;
            rects.push((0, 0, g.width, g.height));
        }
        rects
            .into_iter()
            .map(|(x, y, w, h)| {
                let logical = Rect::new(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
                Ok(Stream::new(logical, (w.into(), h.into()))?)
            })
            .collect()
    }

    /// Re-read the monitors. A hotplug bumps the generation and invalidates earlier points.
    pub fn layout(&mut self) -> io::Result<&Layout> {
        let streams = self.streams()?;
        self.layout.replace(streams);
        Ok(&self.layout)
    }

    /// Highdive's own windows (bar, buttons, text box, overlay), which are all titled "Highdive ...",
    /// as root pixels: they never belong in a model frame. Another app's window with that title is
    /// masked too, which only hides more. A reparenting window manager wraps each managed window in
    /// a frame under the root: the title is the client's (`_NET_CLIENT_LIST`), the pixels the frame's.
    /// Of a window that marks a part of itself as the one in use (its input shape), only that part.
    pub fn own_windows(&self) -> io::Result<Vec<crate::capture::filter::Rect>> {
        Ok(self.own()?.into_iter().map(|[_, used]| used).collect())
    }

    /// Whether see-through windows are blended with what is behind them. Any doubt counts as yes.
    pub fn composited(&self) -> bool {
        crate::capture::filter::x11::compositor_runs(self.conn.as_ref(), self.root).unwrap_or(true)
    }

    /// The whole and the used part of each.
    pub(crate) fn own(&self) -> io::Result<Vec<[crate::capture::filter::Rect; 2]>> {
        use crate::capture::filter::Rect;
        let (name, utf8) = (self.atom(b"_NET_WM_NAME")?, self.atom(b"UTF8_STRING")?);
        let children = self
            .conn
            .query_tree(self.root)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?
            .children;
        let listed = self
            .conn
            .get_property(
                false,
                self.root,
                self.atom(b"_NET_CLIENT_LIST")?,
                AtomEnum::WINDOW,
                0,
                4096,
            )
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        let mut windows: Vec<_> = children.iter().map(|&w| (w, w)).collect();
        for client in listed.value32().into_iter().flatten() {
            if !children.contains(&client) {
                windows.push((client, self.frame(client)?));
            }
        }
        // All requests go out before the first reply is read: one round trip for the whole list.
        let asked: Vec<_> = windows
            .iter()
            .filter_map(|&(w, frame)| {
                Some((
                    w,
                    self.conn.get_window_attributes(w).ok()?,
                    self.conn.get_property(false, w, name, utf8, 0, 16).ok()?,
                    self.conn.get_geometry(frame).ok()?,
                ))
            })
            .collect();
        Ok(asked
            .into_iter()
            .filter_map(|(w, attrs, title, geometry)| {
                let (attrs, title, g) = (
                    attrs.reply().ok()?,
                    title.reply().ok()?,
                    geometry.reply().ok()?,
                );
                if attrs.map_state != MapState::VIEWABLE || !title.value.starts_with(b"Highdive") {
                    return None;
                }
                let whole = Rect {
                    x: g.x.into(),
                    y: g.y.into(),
                    width: g.width.into(),
                    height: g.height.into(),
                };
                Some([whole, self.used(w).unwrap_or(whole)])
            })
            .collect())
    }

    /// The part of our window that takes clicks, or `None` when that is all of it or nothing.
    fn used(&self, w: Window) -> Option<crate::capture::filter::Rect> {
        let size = self.conn.get_geometry(w).ok()?;
        let at = self.conn.translate_coordinates(w, self.root, 0, 0).ok()?;
        let input = self.conn.shape_get_rectangles(w, shape::SK::INPUT).ok()?;
        let (size, at) = (size.reply().ok()?, at.reply().ok()?);
        let input = input.reply().ok()?.rectangles;
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, 0, 0);
        for r in &input {
            x0 = x0.min(r.x.into());
            y0 = y0.min(r.y.into());
            x1 = x1.max(i32::from(r.x) + i32::from(r.width));
            y1 = y1.max(i32::from(r.y) + i32::from(r.height));
        }
        let (x0, y0) = (x0.max(0), y0.max(0));
        let (x1, y1) = (x1.min(size.width.into()), y1.min(size.height.into()));
        let all = (x1 - x0, y1 - y0) == (size.width.into(), size.height.into());
        (x1 > x0 && y1 > y0 && !all).then(|| crate::capture::filter::Rect {
            x: i32::from(at.dst_x) + x0,
            y: i32::from(at.dst_y) + y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }

    /// The child of the root that holds `window`: itself when nothing wraps it.
    fn frame(&self, mut window: Window) -> io::Result<Window> {
        for _ in 0..16 {
            let parent = self
                .conn
                .query_tree(window)
                .map_err(Error::other)?
                .reply()
                .map_err(Error::other)?
                .parent;
            if parent == self.root || parent == 0 {
                return Ok(window);
            }
            window = parent;
        }
        Err(Error::other("window nested too deep"))
    }

    pub fn model_scene(&self, generation: u64) -> io::Result<crate::capture::filter::Scene> {
        use crate::capture::filter::x11::{clip_masks, snapshot};
        let mut scene = snapshot(self.conn.as_ref(), generation, self.own_windows()?)?;
        clip_masks(scene.focused, &mut scene.overlays);
        clip_masks(scene.focused, &mut scene.occluders);
        Ok(scene)
    }

    /// Mapped windows, bottom to top, for the element map.
    pub fn toplevels(&self) -> io::Result<Vec<crate::elements::Toplevel>> {
        crate::capture::filter::x11::toplevels(self.conn.as_ref(), self.root)
    }

    fn atom(&self, name: &[u8]) -> io::Result<Atom> {
        Ok(self
            .conn
            .intern_atom(false, name)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?
            .atom)
    }

    fn text_property(&self, id: Window, property: Atom, kind: Atom) -> Option<Vec<u8>> {
        let reply = self
            .conn
            .get_property(false, id, property, kind, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value)
    }

    /// Input focus can be a child of the managed client, or an unmanaged Xvfb window.
    pub fn focused_id(&self) -> io::Result<u64> {
        let focus = self
            .conn
            .get_input_focus()
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?
            .focus;
        self.focus_client(focus.into())
    }

    /// Resolve the actual focus leaf to the same client identity used by the window inventory.
    /// A protected capture already has a leaf; looking up a new focus could attach the wrong
    /// client identity to that capture.
    pub fn focus_client(&self, leaf: u64) -> io::Result<u64> {
        let focus: Window = leaf.try_into().map_err(|_| ErrorKind::InvalidInput)?;
        if focus <= 1 || focus == self.root {
            return Err(Error::other("no focused window"));
        }
        let mut id = focus;
        for _ in 0..64 {
            let attrs = self
                .conn
                .get_window_attributes(id)
                .map_err(Error::other)?
                .reply()
                .map_err(Error::other)?;
            if attrs.map_state != MapState::VIEWABLE {
                return Err(Error::other("focused window is hidden"));
            }
            let parent = self
                .conn
                .query_tree(id)
                .map_err(Error::other)?
                .reply()
                .map_err(Error::other)?
                .parent;
            if parent == self.root
                || self
                    .text_property(id, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())
                    .is_some_and(|v| !v.is_empty())
            {
                return Ok(id.into());
            }
            id = parent;
        }
        Err(Error::other("cannot resolve focused window"))
    }

    /// Managed windows, topmost first, for switching. Needs a window manager that sets
    /// `_NET_CLIENT_LIST_STACKING`; without one the list is empty.
    pub fn windows(&self) -> io::Result<Vec<crate::open_windows::Window>> {
        let list = self
            .conn
            .get_property(
                false,
                self.root,
                self.atom(b"_NET_CLIENT_LIST_STACKING")?,
                AtomEnum::WINDOW,
                0,
                4096,
            )
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        let (name, utf8) = (self.atom(b"_NET_WM_NAME")?, self.atom(b"UTF8_STRING")?);
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        Ok(list
            .value32()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|id| {
                let title = self
                    .text_property(id, name, utf8)
                    .filter(|t| !t.is_empty())
                    .or_else(|| {
                        self.text_property(id, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into())
                    })
                    .map(text)
                    .unwrap_or_default();
                // WM_CLASS is "instance\0Class\0"; the class is what people call the app.
                let class = self
                    .text_property(id, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())
                    .unwrap_or_default();
                let app = class
                    .split(|&b| b == 0)
                    .nth(1)
                    .map(<[u8]>::to_vec)
                    .map(text);
                crate::open_windows::Window {
                    id: id.into(),
                    app: app.unwrap_or_default(),
                    title,
                    package: String::new(),
                }
            })
            .collect())
    }

    /// Ask the window manager to raise and focus a window, the way a pager does.
    pub fn activate(&self, id: u64) -> io::Result<()> {
        let window = u32::try_from(id).map_err(|_| ErrorKind::InvalidInput)?;
        let event = ClientMessageEvent::new(
            32,
            window,
            self.atom(b"_NET_ACTIVE_WINDOW")?,
            // Source indication 2 (a pager) is honoured by window managers that refuse applications.
            [2, 0, 0, 0, 0],
        );
        self.conn
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )
            .map_err(Error::other)?;
        self.conn.flush().map_err(Error::other)
    }

    fn send(&self, kind: u8, detail: u8, x: i16, y: i16) -> io::Result<()> {
        fake(self.conn.as_ref(), self.root, kind, detail, x, y)
    }

    /// The server's keymap, re-read on every call so layout switches are seen, and the layout
    /// group and locked modifiers in effect now.
    fn keyboard(&self) -> io::Result<(Keymap, Active)> {
        let atom = self
            .conn
            .intern_atom(false, b"_XKB_RULES_NAMES")
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?
            .atom;
        let names = self
            .conn
            .get_property(false, self.root, atom, AtomEnum::STRING, 0, 1024)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?
            .value;
        // rules, model, layout, variant, options; a server nobody ran setxkbmap on has none.
        let mut parts = names
            .split(|&b| b == 0)
            .map(|p| std::str::from_utf8(p).unwrap_or(""));
        let mut next = || parts.next().unwrap_or("");
        let keymap = Keymap::from_names(next(), next(), next(), next(), next())?;
        let state = xkb::get_state(self.conn.as_ref(), xkb::ID::USE_CORE_KBD.into())
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        let active = Active {
            group: u8::from(state.locked_group).into(),
            locked: u16::from(state.locked_mods).into(),
            ime: false,
            switch_group: true,
        };
        Ok((keymap, active))
    }

    pub fn key_code(&self, c: char, alone: bool) -> io::Result<u32> {
        let (keymap, active) = self.keyboard()?;
        let codes = keymap.shortcut(&[], c, active, alone)?;
        codes.last().copied().ok_or(ErrorKind::InvalidInput.into())
    }

    fn click(&self, button: u8) -> io::Result<()> {
        self.send(BUTTON_PRESS_EVENT, button, 0, 0)?;
        self.send(BUTTON_RELEASE_EVENT, button, 0, 0)
    }
}

impl Capture for X11 {
    type Frame = Frame;
    async fn capture(&mut self) -> io::Result<Frame> {
        let GetGeometryReply { width, height, .. } = self.geometry()?;
        let size = (u32::from(width) * u32::from(height))
            .checked_mul(4)
            .ok_or(ErrorKind::InvalidData)?;
        let c = self.conn.as_ref();
        let seg = c.generate_id().map_err(Error::other)?;
        let region = shm::create_segment(c, seg, size, false)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)?;
        let image = shm::get_image(
            c,
            self.root,
            0,
            0,
            width,
            height,
            u32::MAX,
            ImageFormat::Z_PIXMAP.into(),
            seg,
            0,
        )
        .map(|cookie| cookie.reply());
        shm::detach(c, seg)
            .map_err(Error::other)?
            .check()
            .map_err(Error::other)?;
        if image.map_err(Error::other)?.map_err(Error::other)?.size != size {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bgrx = vec![0; size as usize];
        File::from(region.shm_fd).read_exact_at(&mut bgrx, 0)?;
        Ok(Frame {
            width,
            height,
            bgrx,
        })
    }
}

fn fake(
    conn: &RustConnection,
    root: Window,
    kind: u8,
    detail: u8,
    x: i16,
    y: i16,
) -> io::Result<()> {
    xtest::fake_input(conn, kind, detail, 0, root, x, y, 0)
        .map_err(Error::other)?
        .check()
        .map_err(Error::other)
}

fn lock_group(conn: &RustConnection, group: u32) -> io::Result<()> {
    let group = u8::try_from(group).map_err(|_| ErrorKind::InvalidInput)?;
    xkb::latch_lock_state(
        conn,
        xkb::ID::USE_CORE_KBD.into(),
        0u8.into(),
        0u8.into(),
        true,
        group.into(),
        0u8.into(),
        false,
        0,
    )
    .map_err(Error::other)?
    .check()
    .map_err(Error::other)
}

/// Replay key steps. Whatever happens, release held keys and give the user's layout group back.
fn inject(conn: &RustConnection, root: Window, steps: &[Step], restore: u32) -> io::Result<()> {
    let mut held = Vec::new();
    let mut result = Ok(());
    for step in steps {
        result = match *step {
            Step::Group(g) => lock_group(conn, g),
            Step::Key { code, down } => {
                let key = u8::try_from(code + 8).map_err(|_| ErrorKind::InvalidInput.into());
                key.and_then(|k| {
                    let kind = if down {
                        KEY_PRESS_EVENT
                    } else {
                        KEY_RELEASE_EVENT
                    };
                    fake(conn, root, kind, k, 0, 0)?;
                    if down {
                        held.push(k)
                    } else {
                        held.retain(|&h| h != k)
                    }
                    Ok(())
                })
            }
        };
        if result.is_err() {
            break;
        }
    }
    for k in held.into_iter().rev() {
        let _ = fake(conn, root, KEY_RELEASE_EVENT, k, 0, 0);
    }
    result.and(lock_group(conn, restore))
}

fn coordinate(value: f64, limit: u16) -> io::Result<i16> {
    if value >= 0.0 && value.round() < f64::from(limit) && value.round() <= f64::from(i16::MAX) {
        Ok(value.round() as i16)
    } else {
        Err(ErrorKind::InvalidInput.into())
    }
}

fn number(button: Button) -> u8 {
    match button {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
    }
}

impl Input for X11 {
    async fn dispatch(
        &mut self,
        authorized: highdive_core::action::Authorized,
    ) -> io::Result<Option<crate::adapters::HeldButton>> {
        let highdive_core::action::Effect::Input(event) = authorized.into_action().effect else {
            return Err(ErrorKind::InvalidInput.into());
        };
        // There is one pointer and it is the user's: a click or a scroll borrows it and gives it back.
        let pressed = matches!(
            event,
            InputEvent::Click(_) | InputEvent::DoubleClick(_) | InputEvent::Scroll { .. }
        );
        let starts = matches!(event, InputEvent::Move { .. })
            && !self.loan.is_some_and(|loan| loan.is_drag());
        if pressed || starts {
            released(|| self.pointer().map(|(_, held)| held)).await?;
        }
        if pressed && let Some(mut loan) = self.loan {
            loan.used();
            self.loan = Some(loan);
            tokio::time::sleep(loan.notice(matches!(event, InputEvent::Scroll { .. }))).await;
            let (now, _) = self.pointer()?;
            if now != loan.target() {
                loan.moved_again(now);
                self.loan = Some(loan);
                self.motion(loan.target())?;
            }
        }
        if matches!(event, InputEvent::Drag { .. })
            && let Some(loan) = &mut self.loan
        {
            loan.drag();
        }
        // A hover lasts until the next step: keys end it once they are sent.
        let keys = matches!(event, InputEvent::Chord(_) | InputEvent::Text(_));
        let sent = self.inject(event);
        if (pressed || keys) && self.loan.is_some() {
            tokio::time::sleep(TAKEN).await;
            self.release_pointer();
        }
        sent
    }
}

impl X11 {
    fn inject(&mut self, event: InputEvent) -> io::Result<Option<crate::adapters::HeldButton>> {
        let hold = matches!(event, InputEvent::Hold(_));
        match event {
            InputEvent::Move { x, y } => {
                let g = self.geometry()?;
                let (x, y) = (coordinate(x, g.width)?, coordinate(y, g.height)?);
                if let Ok((now, _)) = self.pointer() {
                    self.loan = Some(Loan::moving(self.loan, now, (x.into(), y.into())));
                }
                self.send(MOTION_NOTIFY_EVENT, 0, x, y)?;
            }
            InputEvent::Click(b) | InputEvent::DoubleClick(b) => {
                let button = number(b);
                self.click(button)?;
                if matches!(event, InputEvent::DoubleClick(_)) {
                    self.click(button)?;
                }
            }
            InputEvent::Drag { x, y, button } => {
                let g = self.geometry()?;
                coordinate(x, g.width)?;
                coordinate(y, g.height)?;
                let conn = self.conn.clone();
                let root = self.root;
                let button = number(button);
                self.send(BUTTON_PRESS_EVENT, button, 0, 0)?;
                return Ok(Some(crate::adapters::HeldButton::new(move || {
                    fake(&conn, root, BUTTON_RELEASE_EVENT, button, 0, 0)
                })));
            }
            InputEvent::Scroll { dx, dy } => {
                if dx.unsigned_abs().max(dy.unsigned_abs()) > 120 {
                    return Err(ErrorKind::InvalidInput.into());
                }
                for (delta, negative, positive) in [(dy, 4, 5), (dx, 6, 7)] {
                    for _ in 0..delta.unsigned_abs() {
                        self.click(if delta < 0 { negative } else { positive })?;
                    }
                }
            }
            InputEvent::Text(text) => {
                let (keymap, active) = self.keyboard()?;
                let (conn, root) = (self.conn.as_ref(), self.root);
                type_text(&keymap, active, &text.text, &mut |steps| {
                    inject(conn, root, steps, active.group)
                })?;
            }
            // Accessibility's job (`Values::set`), never injected input.
            InputEvent::Element(_) => return Err(ErrorKind::Unsupported.into()),
            InputEvent::Chord(keys) | InputEvent::Hold(keys) => {
                let setup = self.conn.setup();
                let mut codes = Vec::new();
                for key in keys {
                    let code = u8::try_from(key)
                        .ok()
                        .and_then(|k| k.checked_add(8))
                        .filter(|k| {
                            key != 0
                                && (setup.min_keycode..=setup.max_keycode).contains(k)
                                && !codes.contains(k)
                        })
                        .ok_or(ErrorKind::InvalidInput)?;
                    codes.push(code);
                }
                let mut result = Ok(());
                let mut pressed = 0;
                for &code in &codes {
                    result = self.send(KEY_PRESS_EVENT, code, 0, 0);
                    if result.is_err() {
                        break;
                    }
                    pressed += 1;
                }
                if hold && result.is_ok() {
                    let conn = self.conn.clone();
                    let root = self.root;
                    return Ok(Some(crate::adapters::HeldButton::new(move || {
                        codes
                            .iter()
                            .rev()
                            .try_for_each(|&code| fake(&conn, root, KEY_RELEASE_EVENT, code, 0, 0))
                    })));
                }
                for &code in codes[..pressed].iter().rev() {
                    result = result.and(self.send(KEY_RELEASE_EVENT, code, 0, 0));
                }
                result?;
            }
        }
        Ok(None)
    }
}

#[test]
fn rejects_non_finite_coordinates() {
    assert!(coordinate(f64::NAN, 1024).is_err());
    assert!(coordinate(f64::INFINITY, 1024).is_err());
}
