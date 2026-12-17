//! Native X11 root captures only. XWayland cannot enumerate Wayland surfaces.
use super::{Rect, Rotation, Scene, Transform, uncertain};
use crate::elements::Toplevel;
use std::io;
use x11rb::{
    connection::Connection,
    protocol::{
        shape::ConnectionExt as _,
        xproto::{AtomEnum, ConnectionExt as _, MapState, WindowClass},
    },
};

fn atom(conn: &impl Connection, name: &[u8]) -> io::Result<u32> {
    Ok(conn
        .intern_atom(false, name)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .atom)
}

fn property(
    conn: &impl Connection,
    id: u32,
    name: &[u8],
    kind: AtomEnum,
) -> io::Result<Option<Vec<u32>>> {
    let reply = conn
        .get_property(false, id, atom(conn, name)?, kind, 0, 16384)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    if reply.type_ == 0 {
        return Ok(None);
    }
    if reply.bytes_after != 0 || reply.type_ != u32::from(kind) {
        return Err(uncertain());
    }
    Ok(Some(reply.value32().ok_or_else(uncertain)?.collect()))
}

fn frame_bounds(conn: &impl Connection, id: u32, client: Rect) -> io::Result<Rect> {
    let Some(extents) = property(conn, id, b"_NET_FRAME_EXTENTS", AtomEnum::CARDINAL)? else {
        return Ok(client);
    };
    let [l, r, t, b] = extents.as_slice() else {
        return Err(uncertain());
    };
    let extent = |v: &u32| u16::try_from(*v).map(i32::from).map_err(|_| uncertain());
    let (l, r, t, b) = (extent(l)?, extent(r)?, extent(t)?, extent(b)?);
    Ok(Rect {
        x: client.x - l,
        y: client.y - t,
        width: client.width + l + r,
        height: client.height + t + b,
    })
}

fn bounds(conn: &impl Connection, root: u32, id: u32) -> io::Result<Rect> {
    let geo = conn
        .get_geometry(id)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    let pos = conn
        .translate_coordinates(id, root, 0, 0)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?;
    Ok(Rect {
        x: pos.dst_x.into(),
        y: pos.dst_y.into(),
        width: geo.width.into(),
        height: geo.height.into(),
    })
}

/// Run on the capture worker with an established native X11 connection.
/// The caller supplies the current UI publication and adds accessible masks.
pub fn snapshot(conn: &impl Connection, generation: u64, overlays: Vec<Rect>) -> io::Result<Scene> {
    let focus = conn
        .get_input_focus()
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .focus;
    if focus <= 1 {
        return Err(uncertain());
    }
    let root = conn
        .query_tree(focus)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .root;
    let active = property(conn, root, b"_NET_ACTIVE_WINDOW", AtomEnum::WINDOW)?;
    let stack = property(conn, root, b"_NET_CLIENT_LIST_STACKING", AtomEnum::WINDOW)?;
    let mut node = focus;
    let mut occluders = Vec::new();
    let mut focused = None;
    let mut managed = false;
    match (active.as_deref(), stack) {
        (Some([client]), Some(ids)) if *client > 1 && *client != root => {
            let index = ids.iter().position(|w| w == client).ok_or_else(uncertain)?;
            for &id in &ids[index + 1..] {
                occluders.push(frame_bounds(conn, id, bounds(conn, root, id)?)?);
            }
            // Keyboard focus may be a descendant of the active client.
            for _ in 0..64 {
                if node == *client {
                    break;
                }
                if node == root {
                    return Err(uncertain());
                }
                node = conn
                    .query_tree(node)
                    .map_err(io::Error::other)?
                    .reply()
                    .map_err(io::Error::other)?
                    .parent;
            }
            if node != *client {
                return Err(uncertain());
            }
            managed = true;
        }
        (None, None) => {}
        _ => return Err(uncertain()),
    }
    let client = node;
    let mut private = false;
    // Clip to every ancestor and mask siblings above us at each level,
    // including unmanaged override-redirect notifications.
    for _ in 0..64 {
        let tree = conn
            .query_tree(node)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        if node == tree.root {
            let root = conn
                .get_geometry(node)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            let logical = Rect {
                x: 0,
                y: 0,
                width: root.width.into(),
                height: root.height.into(),
            };
            let focused = intersect(focused.ok_or_else(uncertain)?, logical);
            let mut overlays = overlays;
            if private {
                overlays.push(focused);
            }
            return Ok(Scene {
                // Equal-sized windows can trade focus without changing the layout.
                generation: generation << 32 | u64::from(focus),
                transform: Transform {
                    logical,
                    rotation: Rotation::Upright,
                },
                focused,
                overlays,
                occluders,
                notifications: vec![],
                passwords: vec![],
                marks: vec![],
            });
        }
        let siblings = conn
            .query_tree(tree.parent)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?
            .children;
        let index = siblings
            .iter()
            .position(|&w| w == node)
            .ok_or_else(uncertain)?;
        for &id in &siblings[index..] {
            let attrs = conn
                .get_window_attributes(id)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            if attrs.map_state != MapState::VIEWABLE || attrs.class != WindowClass::INPUT_OUTPUT {
                if id == node {
                    return Err(uncertain());
                }
                continue;
            }
            let geo = conn
                .get_geometry(id)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            let pos = conn
                .translate_coordinates(id, tree.root, 0, 0)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            let rect = Rect {
                x: pos.dst_x.into(),
                y: pos.dst_y.into(),
                width: geo.width.into(),
                height: geo.height.into(),
            };
            if id == node {
                let shape = conn
                    .shape_query_extents(id)
                    .map_err(io::Error::other)?
                    .reply()
                    .map_err(io::Error::other)?;
                if geo.depth == 32 || shape.bounding_shaped || shape.clip_shaped {
                    return Err(uncertain());
                }
                let title = conn
                    .get_property(
                        false,
                        id,
                        atom(conn, b"_NET_WM_NAME")?,
                        AtomEnum::ANY,
                        0,
                        16,
                    )
                    .map_err(io::Error::other)?
                    .reply()
                    .map_err(io::Error::other)?;
                let notification = atom(conn, b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?;
                private |= title.value.starts_with(b"Highdive")
                    || property(conn, id, b"_NET_WM_WINDOW_TYPE", AtomEnum::ATOM)?
                        .is_some_and(|types| types.contains(&notification))
                    || property(conn, id, b"_NET_WM_WINDOW_OPACITY", AtomEnum::CARDINAL)?
                        .is_some_and(|opacity| opacity != [u32::MAX]);
                // Never expand beyond an actual frame ancestor into unrelated root pixels.
                let rect = if managed && id == client && tree.parent != tree.root {
                    frame_bounds(conn, id, rect)?
                } else {
                    rect
                };
                focused = Some(match focused {
                    Some(inner) => intersect(inner, rect),
                    None => rect,
                });
            } else {
                let b = i32::from(geo.border_width);
                occluders.push(Rect {
                    x: rect.x - b,
                    y: rect.y - b,
                    width: rect.width + 2 * b,
                    height: rect.height + 2 * b,
                });
            }
        }
        node = tree.parent;
    }
    Err(uncertain())
}

/// Mapped top-level windows, bottom to top, for the element map. A reparenting window manager
/// puts the client (the one with `_NET_WM_PID`) one level below the frame it manages.
pub fn toplevels(conn: &impl Connection, root: u32) -> io::Result<Vec<Toplevel>> {
    let focus = conn
        .get_input_focus()
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .focus;
    let mut up = focus;
    while focus > 1 && up != root {
        let parent = conn
            .query_tree(up)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?
            .parent;
        if parent == root || parent == 0 {
            break;
        }
        up = parent;
    }
    let pid_atom = conn
        .intern_atom(false, b"_NET_WM_PID")
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .atom;
    let rect_of = |id| bounds(conn, root, id);
    let pid_of = |id: u32| -> Option<u32> {
        conn.get_property(false, id, pid_atom, AtomEnum::CARDINAL, 0, 1)
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()
    };
    let mut found = Vec::new();
    for id in conn
        .query_tree(root)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .children
    {
        let attrs = conn
            .get_window_attributes(id)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        if attrs.map_state != MapState::VIEWABLE || attrs.class != WindowClass::INPUT_OUTPUT {
            continue;
        }
        let frame = rect_of(id)?;
        let mut client = (pid_of(id), frame);
        if client.0.is_none() {
            for child in conn
                .query_tree(id)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?
                .children
            {
                if let Some(pid) = pid_of(child) {
                    client = (Some(pid), rect_of(child)?);
                    break;
                }
            }
        }
        found.push(Toplevel {
            pid: client.0,
            frame,
            client: client.1,
            focused: id == up,
        });
    }
    Ok(found)
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect {
        x,
        y,
        width: (a.x + a.width).min(b.x + b.width) - x,
        height: (a.y + a.height).min(b.y + b.height) - y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Frame;
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        time::Duration,
    };
    use x11rb::{
        protocol::{
            shape::{SK, SO},
            xproto::{self, ClipOrdering, CreateGCAux, CreateWindowAux, ImageFormat, Rectangle},
        },
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
    };

    const RED: u32 = 0xff0000;
    const BLUE: u32 = 0x0000ff;
    const GREEN: u32 = 0x00ff00;
    const YELLOW: u32 = 0xffff00;
    const CYAN: u32 = 0x00ffff;
    const MAGENTA: u32 = 0xff00ff;

    struct Xvfb(Child);
    impl Drop for Xvfb {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Desktop {
        _server: Xvfb,
        conn: RustConnection,
        root: u32,
    }

    impl Desktop {
        fn start() -> Self {
            let mut child = Command::new("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    "640x480x24",
                    "-nolisten",
                    "tcp",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("install xvfb to run this test");
            let mut display = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut display)
                .unwrap();
            let server = Xvfb(child);
            let (conn, screen) =
                RustConnection::connect(Some(&format!(":{}", display.trim()))).unwrap();
            let root = conn.setup().roots[screen].root;
            Self {
                _server: server,
                conn,
                root,
            }
        }

        fn window(&self, r: Rect, color: u32, override_redirect: bool) -> u32 {
            let id = self.conn.generate_id().unwrap();
            let aux = CreateWindowAux::new()
                .background_pixel(color)
                .override_redirect(u32::from(override_redirect));
            self.conn
                .create_window(
                    0,
                    id,
                    self.root,
                    r.x as i16,
                    r.y as i16,
                    r.width as u16,
                    r.height as u16,
                    0,
                    xproto::WindowClass::INPUT_OUTPUT,
                    0,
                    &aux,
                )
                .unwrap();
            self.conn.map_window(id).unwrap();
            id
        }

        /// Paint inside a window, as a compositor-drawn layer would appear to X.
        fn paint(&self, window: u32, r: Rect, color: u32) {
            let gc = self.conn.generate_id().unwrap();
            self.conn
                .create_gc(gc, window, &CreateGCAux::new().foreground(color))
                .unwrap();
            self.conn
                .poly_fill_rectangle(
                    window,
                    gc,
                    &[Rectangle {
                        x: r.x as i16,
                        y: r.y as i16,
                        width: r.width as u16,
                        height: r.height as u16,
                    }],
                )
                .unwrap();
        }

        fn frame(&self) -> Frame {
            let (w, h) = (640, 480);
            let image = self
                .conn
                .get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, w, h, !0)
                .unwrap()
                .reply()
                .unwrap();
            assert_eq!(image.data.len(), usize::from(w) * usize::from(h) * 4);
            Frame {
                width: w.into(),
                height: h.into(),
                pixels: image.data.into(),
                timestamp: Duration::ZERO,
            }
        }
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn contains(r: Rect, x: i32, y: i32) -> bool {
        (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y)
    }

    fn has_colour(bgr: &[u8], color: u32) -> bool {
        let [_, r, g, b] = color.to_be_bytes();
        bgr.as_chunks::<3>().0.contains(&[b, g, r])
    }

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn managed_frame_requires_consistent_focus_and_masks_stacked_clients() {
        let d = Desktop::start();
        let c = &d.conn;
        let outer = rect(40, 50, 120, 100);
        let frame = d.window(outer, BLUE, false);
        let client = d.window(rect(0, 0, 100, 70), RED, false);
        c.reparent_window(client, frame, 10, 20).unwrap();
        c.map_window(client).unwrap();
        let above = d.window(rect(130, 100, 60, 60), GREEN, false);
        c.set_input_focus(xproto::InputFocus::PARENT, client, 0u32)
            .unwrap();
        let active = atom(c, b"_NET_ACTIVE_WINDOW").unwrap();
        c.change_property32(
            xproto::PropMode::REPLACE,
            d.root,
            active,
            AtomEnum::WINDOW,
            &[client],
        )
        .unwrap();
        assert!(snapshot(c, 1, vec![]).is_err());
        c.change_property32(
            xproto::PropMode::REPLACE,
            d.root,
            atom(c, b"_NET_CLIENT_LIST_STACKING").unwrap(),
            AtomEnum::WINDOW,
            &[client, above],
        )
        .unwrap();
        c.change_property32(
            xproto::PropMode::REPLACE,
            client,
            atom(c, b"_NET_FRAME_EXTENTS").unwrap(),
            AtomEnum::CARDINAL,
            &[10, 10, 20, 10],
        )
        .unwrap();
        let scene = snapshot(c, 1, vec![]).unwrap();
        assert_eq!(scene.focused, outer);
        let model = scene.filter(&d.frame()).unwrap();
        assert!(has_colour(&model.bgr, RED));
        assert!(has_colour(&model.bgr, BLUE));
        assert!(!has_colour(&model.bgr, GREEN));
        c.change_property8(
            xproto::PropMode::REPLACE,
            client,
            atom(c, b"_NET_WM_NAME").unwrap(),
            atom(c, b"UTF8_STRING").unwrap(),
            b"Highdive controls",
        )
        .unwrap();
        let model = snapshot(c, 1, vec![]).unwrap().filter(&d.frame()).unwrap();
        assert!(model.bgr.iter().all(|&b| b == 0));
        c.change_property32(
            xproto::PropMode::REPLACE,
            d.root,
            active,
            AtomEnum::WINDOW,
            &[above],
        )
        .unwrap();
        assert!(snapshot(c, 1, vec![]).is_err());
    }

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn overlay_notification_password_and_unrelated_window_never_reach_the_model() {
        let desktop = Desktop::start();
        let _below = desktop.window(rect(90, 90, 40, 40), MAGENTA, false);
        let focused = rect(100, 100, 300, 200);
        let win = desktop.window(focused, RED, false);
        let _unrelated_above = desktop.window(rect(60, 150, 80, 40), YELLOW, false);
        let _notification = desktop.window(rect(330, 110, 100, 60), GREEN, true);
        let _far = desktop.window(rect(500, 400, 50, 50), MAGENTA, false);
        // Highdive's own bar and a password field are not X windows here.
        let overlay = rect(200, 100, 60, 30);
        let password = rect(150, 250, 120, 20);
        desktop.paint(win, rect(100, 0, 60, 30), BLUE);
        desktop.paint(win, rect(50, 150, 120, 20), CYAN);
        desktop
            .conn
            .set_input_focus(xproto::InputFocus::PARENT, win, 0u32)
            .unwrap();
        desktop.conn.sync().unwrap();

        let raw = desktop.frame();
        let mut scene = snapshot(&desktop.conn, 1, vec![overlay]).unwrap();
        scene.passwords.push(password);
        assert_eq!(scene.focused, focused);
        let model = scene.filter(&raw).unwrap();
        assert_eq!((model.width, model.height), (300, 200));

        // The raw frame really contained every private colour inside the crop.
        let crop = raw
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, _)| contains(focused, (i % 640) as i32, (i / 640) as i32));
        let raw_crop: Vec<u8> = crop.flat_map(|(_, p)| p[..3].to_vec()).collect();
        for color in [BLUE, CYAN, GREEN, YELLOW] {
            assert!(
                has_colour(&raw_crop, color),
                "{color:06x} missing from raw crop"
            );
        }
        for color in [BLUE, CYAN, GREEN, YELLOW, MAGENTA] {
            assert!(
                !has_colour(&model.bgr, color),
                "{color:06x} reached the model"
            );
        }
        let masks = [
            overlay,
            password,
            rect(330, 110, 100, 60),
            rect(60, 150, 80, 40),
        ];
        for (i, p) in model.bgr.as_chunks::<3>().0.iter().enumerate() {
            let (x, y) = (focused.x + (i % 300) as i32, focused.y + (i / 300) as i32);
            let expected = if masks.iter().any(|m| contains(*m, x, y)) {
                [0, 0, 0]
            } else {
                [0, 0, 255]
            };
            assert_eq!(*p, expected, "pixel {x},{y}");
        }
    }

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn toplevels_report_geometry_and_focus() {
        let desktop = Desktop::start();
        let first = desktop.window(rect(10, 20, 100, 80), RED, false);
        let second = desktop.window(rect(200, 100, 150, 90), BLUE, false);
        desktop
            .conn
            .set_input_focus(xproto::InputFocus::PARENT, second, 0u32)
            .unwrap();
        desktop.conn.sync().unwrap();
        let tops = toplevels(&desktop.conn, desktop.root).unwrap();
        let rects: Vec<_> = tops.iter().map(|t| (t.client, t.focused)).collect();
        assert_eq!(
            rects,
            [
                (rect(10, 20, 100, 80), false),
                (rect(200, 100, 150, 90), true)
            ]
        );
        desktop.conn.unmap_window(first).unwrap();
        desktop.conn.sync().unwrap();
        assert_eq!(toplevels(&desktop.conn, desktop.root).unwrap().len(), 1);
    }

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn missing_unmapped_or_shaped_focus_is_refused() {
        let desktop = Desktop::start();
        let win = desktop.window(rect(10, 10, 100, 100), RED, false);
        desktop.conn.sync().unwrap();
        desktop
            .conn
            .set_input_focus(xproto::InputFocus::PARENT, win, 0u32)
            .unwrap();
        assert!(snapshot(&desktop.conn, 1, vec![]).is_ok());

        desktop
            .conn
            .shape_rectangles(
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                win,
                0,
                0,
                &[Rectangle {
                    x: 0,
                    y: 0,
                    width: 50,
                    height: 50,
                }],
            )
            .unwrap();
        assert!(snapshot(&desktop.conn, 1, vec![]).is_err(), "shaped");

        let plain = desktop.window(rect(10, 10, 100, 100), RED, false);
        desktop
            .conn
            .set_input_focus(xproto::InputFocus::PARENT, plain, 0u32)
            .unwrap();
        desktop.conn.unmap_window(plain).unwrap();
        desktop.conn.sync().unwrap();
        assert!(snapshot(&desktop.conn, 1, vec![]).is_err(), "unmapped");

        desktop
            .conn
            .set_input_focus(xproto::InputFocus::NONE, 0u32, 0u32)
            .unwrap();
        desktop.conn.sync().unwrap();
        assert!(snapshot(&desktop.conn, 1, vec![]).is_err(), "no focus");
    }
}
