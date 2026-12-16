//! Local X11 root pixels and Linux evdev keycodes. Dispatch only through the executor.
use crate::adapters::{Adapter, Button, Capabilities, Capture, Input, InputEvent};
use std::{
    fs::File,
    io::{self, Error, ErrorKind},
    os::unix::fs::FileExt,
};
use x11rb::{
    connection::Connection,
    protocol::{shm, xproto::*, xtest},
    rust_connection::RustConnection,
};

pub struct X11 {
    conn: RustConnection,
    root: Window,
}

pub struct Frame {
    pub width: u16,
    pub height: u16,
    /// Top-down rows, four bytes per pixel, unused fourth byte.
    pub bgrx: Vec<u8>,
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
        Ok(Self { conn, root })
    }

    fn geometry(&self) -> io::Result<GetGeometryReply> {
        self.conn
            .get_geometry(self.root)
            .map_err(Error::other)?
            .reply()
            .map_err(Error::other)
    }

    fn send(&self, kind: u8, detail: u8, x: i16, y: i16) -> io::Result<()> {
        xtest::fake_input(&self.conn, kind, detail, 0, self.root, x, y, 0)
            .map_err(Error::other)?
            .check()
            .map_err(Error::other)
    }

    fn click(&self, button: u8) -> io::Result<()> {
        self.send(BUTTON_PRESS_EVENT, button, 0, 0)?;
        self.send(BUTTON_RELEASE_EVENT, button, 0, 0)
    }
}

impl Adapter for X11 {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            capture: true,
            pointer: true,
            buttons: true,
            keyboard: true,
            scroll: true,
            ..Default::default()
        }
    }
}

impl Capture for X11 {
    type Frame = Frame;
    async fn capture(&mut self) -> io::Result<Frame> {
        let GetGeometryReply { width, height, .. } = self.geometry()?;
        let size = (u32::from(width) * u32::from(height))
            .checked_mul(4)
            .ok_or(ErrorKind::InvalidData)?;
        let c = &self.conn;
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

fn coordinate(value: f64, limit: u16) -> io::Result<i16> {
    if value >= 0.0 && value.round() < f64::from(limit) && value.round() <= f64::from(i16::MAX) {
        Ok(value.round() as i16)
    } else {
        Err(ErrorKind::InvalidInput.into())
    }
}

impl Input for X11 {
    async fn dispatch(&mut self, authorized: highdive_core::action::Authorized) -> io::Result<()> {
        let highdive_core::action::Effect::Input(event) = authorized.into_action().effect else {
            return Err(ErrorKind::InvalidInput.into());
        };
        match event {
            InputEvent::Move { x, y } => {
                let g = self.geometry()?;
                self.send(
                    MOTION_NOTIFY_EVENT,
                    0,
                    coordinate(x, g.width)?,
                    coordinate(y, g.height)?,
                )?;
            }
            InputEvent::Click(b) | InputEvent::DoubleClick(b) => {
                let button = match b {
                    Button::Left => 1,
                    Button::Middle => 2,
                    Button::Right => 3,
                };
                self.click(button)?;
                if matches!(event, InputEvent::DoubleClick(_)) {
                    self.click(button)?;
                }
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
            InputEvent::Chord(keys) => {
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
                for &code in codes[..pressed].iter().rev() {
                    result = result.and(self.send(KEY_RELEASE_EVENT, code, 0, 0));
                }
                result?;
            }
        }
        Ok(())
    }
}

#[test]
fn rejects_non_finite_coordinates() {
    assert!(coordinate(f64::NAN, 1024).is_err());
    assert!(coordinate(f64::INFINITY, 1024).is_err());
}
