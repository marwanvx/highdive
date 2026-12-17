//! GNOME Wayland geometry from the Highdive Shell extension (`gnome-extension/`).
//! GNOME refuses `org.gnome.Shell.Introspect.GetWindows` to normal clients, so the
//! extension answers only the process that owns [`BUS_NAME`]; [`Shell::connect`] takes it.
use super::{Rect, Scene, Transform, denied};
use crate::{elements::Toplevel, windows};
use futures_util::{Stream, StreamExt};
use std::io;
use zbus::Connection;

pub const BUS_NAME: &str = "io.github.marwanvx.Highdive";
const SHELL: &str = "org.gnome.Shell";
/// The first extension version that reports Escape presses.
const ESCAPE_VERSION: u32 = 3;
const PATH: &str = "/io/github/marwanvx/Highdive/Windows";
const IFACE: &str = "io.github.marwanvx.Highdive.Windows1";

fn unknown_method(e: &zbus::Error) -> bool {
    match e {
        zbus::Error::MethodError(name, ..) => {
            name.as_str() == "org.freedesktop.DBus.Error.UnknownMethod"
        }
        zbus::Error::FDO(fdo) => matches!(**fdo, zbus::fdo::Error::UnknownMethod(_)),
        _ => false,
    }
}

fn overlay_error(e: zbus::Error) -> io::Error {
    if unknown_method(&e) {
        return io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "the Highdive Shell extension is older than version {OVERLAY_VERSION}: update it, then log out and in"
            ),
        );
    }
    io::Error::other(e)
}

/// The first extension version that draws annotations.
const OVERLAY_VERSION: u32 = 4;

type Box4 = (i32, i32, i32, i32);
/// id, pid, frame, client content, buffer, monitor, focused, opacity, window type.
type Window = (u64, u32, Box4, Box4, Box4, i32, bool, u8, u32);
/// generation, overview open, notification banners, monitors (x, y, w, h, scale), windows bottom to top.
type Reply = (
    u64,
    bool,
    Vec<Box4>,
    Vec<(i32, i32, i32, i32, f64)>,
    Vec<Window>,
);

pub struct Shell(Connection);

impl Shell {
    /// Fails if another process already owns the name: then the extension would answer it, not us.
    pub async fn connect() -> io::Result<Self> {
        let bus = zbus::connection::Builder::session()
            .name(BUS_NAME)
            .allow_name_replacements(false)
            .build()
            .await
            .map_err(io::Error::other)?;
        Ok(Self(bus))
    }

    /// A fresh Escape press, each time the extension sees one (see `gnome-extension/`): the one
    /// thing it reports of the keyboard, to us alone. Needs extension version 3; an older one
    /// answers with how to update it. Signals count only from the Shell itself, so another process
    /// cannot send us a stop.
    pub async fn escapes(&self) -> io::Result<impl Stream<Item = ()> + use<>> {
        let shell = zbus::Proxy::new(&self.0, SHELL, PATH, IFACE)
            .await
            .map_err(io::Error::other)?;
        let version: u32 = shell
            .get_property("Version")
            .await
            .map_err(io::Error::other)?;
        if version < ESCAPE_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "the Highdive Shell extension is version {version}, this needs {ESCAPE_VERSION}: log out and in after updating it"
                ),
            ));
        }
        let signals = shell
            .receive_signal("EscapePressed")
            .await
            .map_err(io::Error::other)?;
        Ok(signals.map(drop))
    }

    async fn reply(&self) -> io::Result<Reply> {
        self.0
            .call_method(Some("org.gnome.Shell"), PATH, Some(IFACE), "Snapshot", &())
            .await
            .map_err(|e| match &e {
                _ if unknown_method(&e) => denied("snapshot_method"),
                zbus::Error::MethodError(name, ..)
                    if name.as_str() == "org.freedesktop.DBus.Error.AccessDenied" =>
                {
                    denied("snapshot_denied")
                }
                zbus::Error::MethodError(name, ..)
                    if matches!(
                        name.as_str(),
                        "org.freedesktop.DBus.Error.ServiceUnknown"
                            | "org.freedesktop.DBus.Error.UnknownObject"
                    ) =>
                {
                    denied("snapshot_unavailable")
                }
                _ => denied("snapshot"),
            })?
            .body()
            .deserialize()
            .map_err(|_| denied("decode"))
    }

    /// `transform` comes from the portal stream; `overlays` are Highdive's own rectangles.
    pub async fn snapshot(&self, transform: Transform, overlays: Vec<Rect>) -> io::Result<Scene> {
        self.focused(transform, overlays)
            .await
            .map(|(scene, _)| scene)
    }

    /// The scene and the window system's record of its focused window, for the accessibility masks.
    pub async fn focused(
        &self,
        transform: Transform,
        overlays: Vec<Rect>,
    ) -> io::Result<(Scene, Toplevel)> {
        scene(self.reply().await?, transform, overlays)
    }

    /// Apply the same isolation checks to input as to a frame.
    pub async fn focused_id(&self, transform: Transform) -> io::Result<u64> {
        scene(self.reply().await?, transform, vec![]).map(|(scene, _)| scene.window)
    }

    /// Draw the shapes above all windows for `seconds`, replacing an earlier drawing. Needs extension version 4.
    pub async fn annotate(
        &self,
        shapes: &[highdive_core::overlay::Shape],
        seconds: u32,
    ) -> io::Result<()> {
        let json = serde_json::to_string(shapes)?;
        let body = (json, seconds.saturating_mul(1000));
        let sent = self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "Annotate", &body);
        sent.await.map(drop).map_err(overlay_error)
    }

    pub async fn clear_annotations(&self) -> io::Result<()> {
        let sent = self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "ClearAnnotations", &());
        sent.await.map(drop).map_err(overlay_error)
    }

    /// Where the extension draws right now, as one rectangle per drawing: masked in every frame. An
    /// extension older than version 4 draws nothing; any other failure is doubt, which blocks sharing.
    pub async fn overlays(&self) -> io::Result<Vec<Rect>> {
        match self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "Overlays", &())
            .await
        {
            Ok(reply) => Ok(reply
                .body()
                .deserialize::<Vec<Box4>>()
                .map_err(|_| denied("overlay_decode"))?
                .into_iter()
                .map(rect)
                .collect()),
            Err(e) if unknown_method(&e) => Ok(vec![]),
            Err(_) => Err(denied("overlay_snapshot")),
        }
    }

    /// Every window of every workspace, most recently used first, for switching.
    pub async fn windows(&self) -> io::Result<Vec<windows::Window>> {
        let rows: Vec<(u64, String, String)> = self
            .0
            .call_method(Some("org.gnome.Shell"), PATH, Some(IFACE), "Windows", &())
            .await
            .map_err(io::Error::other)?
            .body()
            .deserialize()
            .map_err(io::Error::other)?;
        Ok(rows
            .into_iter()
            .map(|(id, app, title)| windows::Window { id, app, title })
            .collect())
    }

    /// Raise and focus a window the extension listed; the Shell does the workspace switch.
    pub async fn activate(&self, id: u64) -> io::Result<()> {
        self.0
            .call_method(
                Some("org.gnome.Shell"),
                PATH,
                Some(IFACE),
                "Activate",
                &(id,),
            )
            .await
            .map(drop)
            .map_err(io::Error::other)
    }

    /// Every visible window, bottom to top, for the element map.
    pub async fn toplevels(&self) -> io::Result<Vec<Toplevel>> {
        Ok(self
            .reply()
            .await?
            .4
            .iter()
            .map(|w| Toplevel {
                pid: Some(w.1),
                frame: rect(w.2),
                client: rect(w.3),
                focused: w.6,
            })
            .collect())
    }
}

fn rect((x, y, width, height): Box4) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn scene(reply: Reply, transform: Transform, overlays: Vec<Rect>) -> io::Result<(Scene, Toplevel)> {
    let (generation, overview, banners, monitors, windows) = reply;
    let on_stream = monitors
        .iter()
        .any(|&(x, y, w, h, _)| rect((x, y, w, h)) == transform.logical);
    let mut focused = windows.iter().enumerate().filter(|(_, w)| w.6);
    let (Some((top, win)), None) = (focused.next(), focused.next()) else {
        return Err(denied("focus_count"));
    };
    // Translucent windows would show what lies below them; per-pixel alpha is not reported.
    if !on_stream {
        return Err(denied("monitor"));
    }
    if win.7 != u8::MAX {
        return Err(denied("opacity"));
    }
    if overview {
        return Err(denied("overview"));
    }
    Ok((
        Scene {
            generation,
            window: win.0,
            transform,
            focused: rect(win.2),
            overlays,
            notifications: banners.into_iter().map(rect).collect(),
            passwords: vec![],
            marks: vec![],
            occluders: windows[top + 1..]
                .iter()
                .map(|w| rect(w.4))
                .filter(|r| r.width > 0 && r.height > 0)
                .collect(),
        },
        Toplevel {
            pid: Some(win.1),
            frame: rect(win.2),
            client: rect(win.3),
            focused: true,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::filter::Rotation;
    use std::os::unix::net::UnixStream;
    use zbus::{connection::Builder, interface, object_server::SignalEmitter};

    const MONITOR: Box4 = (0, 0, 1280, 800);

    struct Fake(Reply, u32);
    #[interface(name = "io.github.marwanvx.Highdive.Windows1")]
    impl Fake {
        #[zbus(property)]
        fn version(&self) -> u32 {
            self.1
        }

        #[zbus(signal)]
        async fn escape_pressed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

        fn snapshot(&self) -> Reply {
            self.0.clone()
        }

        fn windows(&self) -> Vec<(u64, String, String)> {
            vec![(5, "firefox".into(), "Inbox".into())]
        }

        fn activate(&self, id: u64) -> zbus::fdo::Result<()> {
            if id == 5 {
                Ok(())
            } else {
                Err(zbus::fdo::Error::Failed("no such window".into()))
            }
        }
    }

    fn win(id: u64, frame: Box4, focused: bool, opacity: u8) -> Window {
        let buffer = (frame.0 - 10, frame.1 - 10, frame.2 + 20, frame.3 + 20);
        (id, 1, frame, frame, buffer, 0, focused, opacity, 0)
    }

    fn reply() -> Reply {
        (
            7,
            false,
            vec![(900, 20, 300, 80)],
            vec![(0, 0, 1280, 800, 1.0)],
            vec![
                win(1, (0, 0, 50, 50), false, 255),
                win(2, (440, 266, 400, 300), true, 255),
                win(3, (500, 300, 100, 100), false, 255),
            ],
        )
    }

    fn transform() -> Transform {
        Transform {
            logical: rect(MONITOR),
            rotation: Rotation::Upright,
        }
    }

    async fn client(reply: Reply) -> Shell {
        let (shell, server) = shell_and_server(reply, 3).await;
        std::mem::forget(server);
        shell
    }

    /// The Shell handle and the fake extension's end of the connection, to emit signals from.
    async fn shell_and_server(reply: Reply, version: u32) -> (Shell, Connection) {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(PATH, Fake(reply, version));
        let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        (Shell(client.unwrap()), server.unwrap())
    }

    async fn press(server: &Connection) {
        let emitter = SignalEmitter::new(server, PATH).unwrap();
        Fake::escape_pressed(&emitter).await.unwrap();
    }

    #[tokio::test]
    async fn each_escape_the_extension_reports_arrives_and_an_old_extension_is_refused() {
        let (shell, server) = shell_and_server(reply(), 3).await;
        let mut escapes = Box::pin(shell.escapes().await.unwrap());
        press(&server).await;
        press(&server).await;
        for _ in 0..2 {
            tokio::time::timeout(std::time::Duration::from_secs(2), escapes.next())
                .await
                .expect("the press arrives")
                .expect("the stream is open");
        }
        let (old, _server) = shell_and_server(reply(), 2).await;
        let Err(err) = old.escapes().await else {
            panic!("version 2 cannot report Escape")
        };
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(err.to_string().contains("log out and in"), "{err}");
    }

    #[tokio::test]
    async fn focused_frame_banners_and_windows_above_become_the_scene() {
        let overlay = rect((1, 2, 3, 4));
        let scene = client(reply())
            .await
            .snapshot(transform(), vec![overlay])
            .await
            .unwrap();
        assert_eq!(scene.generation, 7);
        assert_eq!(scene.focused, rect((440, 266, 400, 300)));
        // Only the window above the focus, by its buffer rect; none below it.
        assert_eq!(scene.occluders, [rect((490, 290, 120, 120))]);
        assert_eq!(scene.notifications, [rect((900, 20, 300, 80))]);
        assert_eq!(scene.overlays, [overlay]);
    }

    #[tokio::test]
    async fn toplevels_carry_pid_client_rect_and_focus() {
        let tops = client(reply()).await.toplevels().await.unwrap();
        assert_eq!(tops.len(), 3);
        assert_eq!(tops[1].client, rect((440, 266, 400, 300)));
        assert_eq!(tops[1].pid, Some(1));
        assert_eq!(tops.iter().filter(|t| t.focused).count(), 1);
    }

    #[tokio::test]
    async fn missing_ambiguous_or_untrusted_geometry_blocks_sharing() {
        let mut bad = vec![];
        let mut r = reply();
        r.4[1].6 = false;
        bad.push(r);
        let mut r = reply();
        r.4[0].6 = true;
        bad.push(r);
        let mut r = reply();
        r.1 = true;
        bad.push(r);
        let mut r = reply();
        r.4[1].7 = 200;
        bad.push(r);
        let mut r = reply();
        r.3 = vec![(0, 0, 1920, 1080, 1.0)];
        bad.push(r);
        for (r, code) in bad.into_iter().zip([
            "focus_count",
            "focus_count",
            "overview",
            "opacity",
            "monitor",
        ]) {
            let shell = client(r).await;
            assert_eq!(
                shell
                    .snapshot(transform(), vec![])
                    .await
                    .err()
                    .unwrap()
                    .to_string(),
                code
            );
            assert!(shell.focused_id(transform()).await.is_err());
        }
        // The extension is not installed or denied us: nothing answers at that path.
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at("/elsewhere", Fake(reply(), 3));
        let (server, c) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        std::mem::forget(server.unwrap());
        let shell = Shell(c.unwrap());
        assert!(shell.snapshot(transform(), vec![]).await.is_err());
        assert!(shell.focused_id(transform()).await.is_err());
    }

    #[tokio::test]
    async fn windows_are_listed_and_only_a_listed_one_activates() {
        let shell = client(reply()).await;
        assert_eq!(shell.focused_id(transform()).await.unwrap(), 2);
        let listed = shell.windows().await.unwrap();
        assert_eq!(
            listed,
            [windows::Window {
                id: 5,
                app: "firefox".into(),
                title: "Inbox".into()
            }]
        );
        shell.activate(5).await.unwrap();
        assert!(shell.activate(6).await.is_err());
    }

    struct Malformed;
    #[interface(name = "io.github.marwanvx.Highdive.Windows1")]
    impl Malformed {
        fn snapshot(&self) -> String {
            "private".into()
        }
        fn overlays(&self) -> String {
            "private".into()
        }
    }

    #[tokio::test]
    async fn malformed_replies_are_classified_without_content() {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(PATH, Malformed);
        let (server, c) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        let _server = server.unwrap();
        let shell = Shell(c.unwrap());
        assert_eq!(shell.reply().await.unwrap_err().to_string(), "decode");
        assert_eq!(
            shell.overlays().await.unwrap_err().to_string(),
            "overlay_decode"
        );
    }

    struct Drawing(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
    #[interface(name = "io.github.marwanvx.Highdive.Windows1")]
    impl Drawing {
        fn annotate(&self, shapes: String, ms: u32) {
            self.0.lock().unwrap().push(format!("{ms} {shapes}"));
        }

        fn clear_annotations(&self) {
            self.0.lock().unwrap().push("clear".into());
        }

        fn overlays(&self) -> Vec<Box4> {
            vec![(5, 6, 7, 8)]
        }
    }

    #[tokio::test]
    async fn drawings_go_to_the_extension_and_its_rectangles_come_back_for_masking() {
        use highdive_core::overlay::Shape;
        let calls = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(PATH, Drawing(calls.clone()));
        let (server, c) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        let _server = server.unwrap();
        let shell = Shell(c.unwrap());
        let shape = Shape::Text {
            x: 1,
            y: 2,
            text: "Click here".into(),
        };
        shell.annotate(&[shape], 8).await.unwrap();
        shell.clear_annotations().await.unwrap();
        assert_eq!(
            *calls.lock().unwrap(),
            [
                r#"8000 [{"kind":"text","x":1,"y":2,"text":"Click here"}]"#,
                "clear"
            ]
        );
        assert_eq!(shell.overlays().await.unwrap(), [rect((5, 6, 7, 8))]);
    }

    #[tokio::test]
    async fn an_extension_without_drawing_masks_nothing_and_says_to_update() {
        let shell = client(reply()).await;
        assert!(shell.overlays().await.unwrap().is_empty());
        let err = shell.clear_annotations().await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(err.to_string().contains("log out and in"), "{err}");
    }

    /// A Shell that refuses the drawing (Shell 50 refused the chrome options we passed) leaves
    /// actors nothing takes down: three markers in a row must be one, and gone after a second.
    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_draws_replaces_and_clears() {
        use highdive_core::overlay::Shape;
        let shell = Shell::connect().await.unwrap();
        let ring = |x| {
            [
                Shape::Circle {
                    x,
                    y: 200,
                    w: 28,
                    h: 28,
                },
                Shape::Text {
                    x: x + 28,
                    y: 214,
                    text: "Click Send".into(),
                },
            ]
        };
        for x in [100, 140, 180] {
            shell.annotate(&ring(x), 1).await.unwrap();
        }
        assert_eq!(shell.overlays().await.unwrap().len(), 1);
        shell.clear_annotations().await.unwrap();
        assert!(shell.overlays().await.unwrap().is_empty());
        // A drawing bigger than the screen is cut to it (the nested Shell has one 1280x800 monitor).
        let huge = [Shape::Highlight {
            x: -500,
            y: -500,
            w: 100_000,
            h: 100_000,
        }];
        shell.annotate(&huge, 1).await.unwrap();
        let whole = Rect {
            x: 0,
            y: 0,
            width: 1280,
            height: 800,
        };
        assert_eq!(shell.overlays().await.unwrap(), [whole]);
        shell.annotate(&ring(100), 1).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
        assert!(shell.overlays().await.unwrap().is_empty(), "it expires");
    }

    /// Needs the nested Shell with the extension; see docs/ARCHITECTURE.md. Never run in the live session.
    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_reports_the_known_window() {
        let shell = Shell::connect().await.unwrap();
        let scene = shell.snapshot(transform(), vec![]).await.unwrap();
        println!("{:?} {:?}", scene.focused, scene.notifications);
        assert_eq!((scene.focused.width, scene.focused.height), (400, 300));
    }
}
