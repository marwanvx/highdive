//! Native X11 root captures only. XWayland cannot enumerate Wayland surfaces.
use super::{Rect, Rotation, Scene, Transform, denied};
use crate::{capture::stack::shared, elements::Toplevel};
use std::io;
use x11rb::{
    connection::Connection,
    protocol::{
        shape::ConnectionExt as _,
        xproto::{AtomEnum, ConnectionExt as _, MapState, WindowClass},
    },
};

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
        return Err(denied("x11_focus"));
    }
    let mut node = focus;
    let mut occluders = Vec::new();
    let mut focused = None;
    let pid_atom = pid_atom(conn)?;
    let mut pid = None;
    // Clip to every ancestor and mask siblings above us at each level, including unmanaged
    // override-redirect notifications but not the focused application's own menus: they never
    // take the input focus, and what the user opened there is part of that application.
    for _ in 0..64 {
        let tree = conn
            .query_tree(node)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        // Nobody works in the desktop or a panel: the whole screen is shown, with only ours masked.
        let shell = node != tree.root && shell_surface(conn, node)?;
        if node == tree.root || shell {
            let root = conn
                .get_geometry(tree.root)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            if shell {
                occluders.clear();
                focused = Some(Rect {
                    x: 0,
                    y: 0,
                    width: root.width.into(),
                    height: root.height.into(),
                });
            }
            return Ok(Scene {
                generation,
                window: focus.into(),
                transform: Transform {
                    logical: Rect {
                        x: 0,
                        y: 0,
                        width: root.width.into(),
                        height: root.height.into(),
                    },
                    rotation: Rotation::Upright,
                },
                focused: focused.ok_or_else(|| denied("x11_geometry"))?,
                overlays,
                occluders,
                notifications: vec![],
                passwords: vec![],
                marks: vec![],
                limit: None,
            });
        }
        pid = pid.or_else(|| pid_of(conn, pid_atom, node));
        let siblings = conn
            .query_tree(tree.parent)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?
            .children;
        let index = siblings
            .iter()
            .position(|&w| w == node)
            .ok_or_else(|| denied("x11_sibling"))?;
        for &id in &siblings[index..] {
            let attrs = conn
                .get_window_attributes(id)
                .map_err(io::Error::other)?
                .reply()
                .map_err(io::Error::other)?;
            if attrs.map_state != MapState::VIEWABLE || attrs.class != WindowClass::INPUT_OUTPUT {
                if id == node {
                    return Err(denied("x11_hidden"));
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
                if (geo.depth == 32 && compositor_runs(conn, tree.root)?)
                    || shape.bounding_shaped
                    || shape.clip_shaped
                {
                    return Err(denied("x11_opacity"));
                }
                // GTK 3 keeps the focus on a window of one pixel, just outside the one people see.
                focused = focused.and_then(|inner| shared(inner, rect)).or_else(|| {
                    occluders.clear();
                    Some(rect)
                });
            } else if !attrs.override_redirect || pid.is_none() || pid_of(conn, pid_atom, id) != pid
            {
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
    Err(denied("x11_depth"))
}

/// Whether a compositing manager owns `_NET_WM_CM_S<screen>` of `root`'s screen. Only then can the pixels of a
/// 32-bit window be blended with what is behind it; with none, the server shows its colour channels as they are
/// and nothing hidden can reach the frame. Any doubt counts as a compositor.
pub(crate) fn compositor_runs(conn: &impl Connection, root: u32) -> io::Result<bool> {
    let screen = conn
        .setup()
        .roots
        .iter()
        .position(|s| s.root == root)
        .ok_or_else(|| denied("x11_screen"))?;
    let atom = conn
        .intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes())
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .atom;
    let owner = conn
        .get_selection_owner(atom)
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .owner;
    Ok(owner != 0)
}

fn shell_surface(conn: &impl Connection, id: u32) -> io::Result<bool> {
    let atom = |name: &str| -> io::Result<u32> {
        Ok(conn
            .intern_atom(false, name.as_bytes())
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?
            .atom)
    };
    let kind = atom("_NET_WM_WINDOW_TYPE")?;
    let Ok(reply) = conn
        .get_property(false, id, kind, AtomEnum::ATOM, 0, 8)
        .map_err(io::Error::other)?
        .reply()
    else {
        return Ok(false);
    };
    let shell = [
        atom("_NET_WM_WINDOW_TYPE_DESKTOP")?,
        atom("_NET_WM_WINDOW_TYPE_DOCK")?,
    ];
    Ok(reply
        .value32()
        .is_some_and(|mut kinds| kinds.any(|k| shell.contains(&k))))
}

fn pid_atom(conn: &impl Connection) -> io::Result<u32> {
    Ok(conn
        .intern_atom(false, b"_NET_WM_PID")
        .map_err(io::Error::other)?
        .reply()
        .map_err(io::Error::other)?
        .atom)
}

fn pid_of(conn: &impl Connection, atom: u32, id: u32) -> Option<u32> {
    conn.get_property(false, id, atom, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()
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
    let pid_atom = pid_atom(conn)?;
    let rect_of = |id: u32| -> io::Result<Rect> {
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
    };
    let pid_of = |id| pid_of(conn, pid_atom, id);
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

/// Changes outside the outgoing view cannot affect its pixels. In particular,
/// resizing the task bar over a different window must not interrupt verification.
pub(crate) fn clip_masks(focused: Rect, masks: &mut Vec<Rect>) {
    *masks = masks.iter().filter_map(|r| shared(focused, *r)).collect();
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
        display: String,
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
                display: format!(":{}", display.trim()),
                conn,
                root,
            }
        }

        /// A mapped window with a 32-bit ARGB visual, as GTK4 and other toolkits create for their toplevels.
        fn argb_window(&self, r: Rect, color: u32) -> u32 {
            let screen = &self.conn.setup().roots[0];
            let visual = screen
                .allowed_depths
                .iter()
                .filter(|d| d.depth == 32)
                .flat_map(|d| &d.visuals)
                .find(|v| v.class == xproto::VisualClass::TRUE_COLOR)
                .expect("the server offers a 32-bit visual")
                .visual_id;
            let colormap = self.conn.generate_id().unwrap();
            self.conn
                .create_colormap(xproto::ColormapAlloc::NONE, colormap, self.root, visual)
                .unwrap();
            let id = self.conn.generate_id().unwrap();
            let aux = CreateWindowAux::new()
                .background_pixel(0xff00_0000 | color)
                .border_pixel(0)
                .colormap(colormap);
            self.conn
                .create_window(
                    32,
                    id,
                    self.root,
                    r.x as i16,
                    r.y as i16,
                    r.width as u16,
                    r.height as u16,
                    0,
                    xproto::WindowClass::INPUT_OUTPUT,
                    visual,
                    &aux,
                )
                .unwrap();
            self.conn.map_window(id).unwrap();
            id
        }

        fn set_compositor(&self, owner: u32) {
            let atom = self
                .conn
                .intern_atom(false, b"_NET_WM_CM_S0")
                .unwrap()
                .reply()
                .unwrap()
                .atom;
            self.conn.set_selection_owner(owner, atom, 0u32).unwrap();
            self.conn.sync().unwrap();
        }

        fn focus(&self, window: u32) {
            self.conn
                .set_input_focus(xproto::InputFocus::PARENT, window, 0u32)
                .unwrap();
            self.conn.sync().unwrap();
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

    #[test]
    fn unrelated_motion_does_not_change_the_focus_mask() {
        let mut masks = vec![rect(0, 0, 100, 30), rect(90, 90, 40, 40)];
        clip_masks(rect(100, 100, 200, 200), &mut masks);
        assert_eq!(masks, [rect(100, 100, 30, 30)]);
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
    fn the_focused_apps_own_menu_is_shown_and_another_apps_popup_is_not() {
        use x11rb::wrapper::ConnectionExt as _;
        let desktop = Desktop::start();
        let win = desktop.window(rect(100, 100, 300, 200), RED, false);
        let menu = desktop.window(rect(120, 120, 80, 60), GREEN, true);
        let foreign = desktop.window(rect(250, 120, 80, 60), YELLOW, true);
        let atom = pid_atom(&desktop.conn).unwrap();
        for (id, pid) in [(win, 41), (menu, 41), (foreign, 42)] {
            desktop
                .conn
                .change_property32(
                    xproto::PropMode::REPLACE,
                    id,
                    atom,
                    AtomEnum::CARDINAL,
                    &[pid],
                )
                .unwrap();
        }
        desktop.focus(win);
        let scene = snapshot(&desktop.conn, 1, vec![]).unwrap();
        assert_eq!(scene.occluders, [rect(250, 120, 80, 60)]);
        let model = scene.filter(&desktop.frame()).unwrap();
        assert!(has_colour(&model.bgr, GREEN));
        assert!(!has_colour(&model.bgr, YELLOW));
    }

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn a_focused_panel_or_desktop_gives_the_whole_screen_without_ours() {
        let desktop = Desktop::start();
        let _app = desktop.window(rect(100, 100, 300, 200), RED, false);
        let panel = desktop.window(rect(0, 0, 640, 30), BLUE, false);
        let atom = |name: &str| {
            let cookie = desktop.conn.intern_atom(false, name.as_bytes()).unwrap();
            cookie.reply().unwrap().atom
        };
        desktop
            .conn
            .change_property32(
                xproto::PropMode::REPLACE,
                panel,
                atom("_NET_WM_WINDOW_TYPE"),
                AtomEnum::ATOM,
                &[atom("_NET_WM_WINDOW_TYPE_DOCK")],
            )
            .unwrap();
        desktop.focus(panel);
        let ours = rect(500, 400, 100, 50);
        let scene = snapshot(&desktop.conn, 1, vec![ours]).unwrap();
        assert_eq!(scene.focused, rect(0, 0, 640, 480));
        assert_eq!(
            (scene.overlays.as_slice(), scene.occluders.len()),
            (&[ours][..], 0)
        );
        let model = scene.filter(&desktop.frame()).unwrap();
        assert!(has_colour(&model.bgr, RED) && has_colour(&model.bgr, BLUE));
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
    fn a_window_whose_focus_is_kept_on_a_pixel_beside_it_is_shown_whole() {
        let desktop = Desktop::start();
        let win = desktop.window(rect(50, 40, 200, 100), RED, false);
        // As GTK 3 does when the window manager offers it the focus.
        let focus = desktop.window(rect(0, 0, 1, 1), BLUE, false);
        let inner = desktop.window(rect(0, 0, 60, 30), BLUE, false);
        desktop.conn.reparent_window(focus, win, -1, -1).unwrap();
        desktop.conn.reparent_window(inner, win, 10, 10).unwrap();
        desktop
            .conn
            .set_input_focus(xproto::InputFocus::PARENT, focus, 0u32)
            .unwrap();
        desktop.conn.sync().unwrap();
        let scene = snapshot(&desktop.conn, 1, vec![]).unwrap();
        assert_eq!(scene.focused, rect(50, 40, 200, 100));
        assert!(
            scene.occluders.is_empty(),
            "its own parts: {:?}",
            scene.occluders
        );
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

    #[test]
    #[ignore = "requires Xvfb on PATH"]
    fn a_32_bit_window_is_captured_only_while_no_compositor_owns_the_screen() {
        let desktop = Desktop::start();
        let focused = rect(100, 100, 300, 200);
        let win = desktop.argb_window(focused, RED);
        desktop.focus(win);

        // No compositing manager: nothing blends the window with what is behind it.
        let raw = desktop.frame();
        let scene = snapshot(&desktop.conn, 1, vec![]).unwrap();
        assert_eq!(scene.focused, focused);
        let model = scene.filter(&raw).unwrap();
        assert_eq!((model.width, model.height), (300, 200));
        assert!(has_colour(&model.bgr, RED));

        let manager = desktop.window(rect(0, 0, 1, 1), BLUE, true);
        desktop.set_compositor(manager);
        let Err(err) = snapshot(&desktop.conn, 2, vec![]) else {
            panic!("a window behind a compositor was captured");
        };
        assert_eq!(crate::capture::filter::reason(&err), "x11_opacity");

        desktop.set_compositor(0);
        assert!(snapshot(&desktop.conn, 3, vec![]).is_ok());
    }

    #[test]
    #[ignore = "requires Xvfb and python3 with GTK 4 (gir1.2-gtk-4.0)"]
    fn a_gtk4_window_is_captured_when_no_compositor_runs() {
        const WINDOW: &str = "import gi\ngi.require_version('Gtk','4.0')\n\
from gi.repository import Gtk, Gdk, GLib\n\
css = Gtk.CssProvider()\ncss.load_from_string('window, .background { background: #ff0000; }')\n\
Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 800)\n\
w = Gtk.Window()\nw.set_default_size(300, 200)\nw.present()\nGLib.MainLoop().run()\n";
        let probe = Command::new("python3")
            .args(["-I", "-c", "import gi; gi.require_version('Gtk','4.0')"])
            .output();
        if !probe.is_ok_and(|o| o.status.success()) {
            assert!(
                std::env::var_os("CI").is_none(),
                "CI must install gir1.2-gtk-4.0"
            );
            eprintln!("skipped: python3 has no GTK 4");
            return;
        }
        let desktop = Desktop::start();
        let gtk = Xvfb(
            Command::new("python3")
                .args(["-I", "-c", WINDOW])
                .env("DISPLAY", &desktop.display)
                .env("GDK_BACKEND", "x11")
                .env("GSK_RENDERER", "cairo")
                .env("GTK_A11Y", "none")
                .env_remove("WAYLAND_DISPLAY")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let mut captured = Err("no window".to_owned());
        for _ in 0..200 {
            let found = desktop
                .conn
                .query_tree(desktop.root)
                .unwrap()
                .reply()
                .unwrap()
                .children
                .into_iter()
                .find(|&w| {
                    let a = desktop
                        .conn
                        .get_window_attributes(w)
                        .unwrap()
                        .reply()
                        .unwrap();
                    let g = desktop.conn.get_geometry(w).unwrap().reply().unwrap();
                    a.map_state == xproto::MapState::VIEWABLE && g.depth == 32 && g.width > 100
                });
            if let Some(win) = found {
                desktop.focus(win);
                let raw = desktop.frame();
                captured = snapshot(&desktop.conn, 1, vec![])
                    .and_then(|scene| scene.filter(&raw))
                    .map(|model| has_colour(&model.bgr, RED))
                    .map_err(|e| format!("{e}"));
                if captured == Ok(true) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(gtk);
        assert_eq!(captured, Ok(true), "the GTK 4 window reached the model");
    }
}
