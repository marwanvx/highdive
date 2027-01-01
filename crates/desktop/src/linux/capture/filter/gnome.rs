//! GNOME Wayland geometry from the Highdive Shell extension (`gnome-extension/`).
//! GNOME refuses `org.gnome.Shell.Introspect.GetWindows` to normal clients, so the
//! extension answers only the process that owns [`BUS_NAME`]; [`Shell::connect`] takes it.
use super::{Rect, Scene, Transform, denied, reason};
use crate::{elements::Toplevel, open_windows};
use futures_util::{Stream, StreamExt};
use std::{collections::HashMap, fmt, io, time::Duration};
use tokio::{sync::watch, task::JoinHandle, time::timeout};
use zbus::{Connection, OwnedVariant, Proxy, proxy::CacheProperties};

pub const BUS_NAME: &str = "io.github.marwanvx.Highdive";
const SHELL: &str = "org.gnome.Shell";
const ESCAPE_VERSION: u32 = 3;
pub(crate) const PATH: &str = "/io/github/marwanvx/Highdive/Windows";
pub(crate) const IFACE: &str = "io.github.marwanvx.Highdive.Windows1";
const UUID: &str = "highdive@marwanvx.github.io";
const BRIDGE_BUDGET: Duration = Duration::from_millis(750);
/// Longer than the Shell's own opening and closing animations.
const FADE: Duration = Duration::from_millis(600);

/// Read-only bridge work (a snapshot, a property, a window list, an activation that can be repeated)
/// within the scaled limit, then once more within the ceiling before the bridge counts as lost: a
/// slow or busy machine must not lose its bridge to one late reply.
async fn bounded<T, F: Future<Output = T>>(work: impl FnMut() -> F) -> Option<T> {
    highdive_core::budget::retried(BRIDGE_BUDGET, work).await
}

/// How long the name may stay taken: the session before, dropped for a new one (another provider, say), closes its
/// connection a moment later.
const HANDOVER: Duration = Duration::from_secs(1);

async fn released<T>(mut claim: impl AsyncFnMut() -> zbus::Result<T>) -> zbus::Result<T> {
    let end = tokio::time::Instant::now() + HANDOVER;
    loop {
        match claim().await {
            Err(zbus::Error::NameTaken) if tokio::time::Instant::now() < end => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            claimed => return claimed,
        }
    }
}

/// The bundled bridge ABI, not the extension catalog version or GNOME Shell release.
pub const MIN_BRIDGE_VERSION: u32 = 4;
/// The version this Highdive ships, in `gnome-extension/metadata.json`.
pub const SHIPPED_VERSION: u32 = 13;
/// The first bridge that puts the user's pointer back after the agent used it and reports the
/// user's own motion during that time. Bridge 6 hid the native pointer instead; it is never used.
pub const POINTER_WATCH_VERSION: u32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError {
    Unavailable,
    Incompatible,
    Unresponsive,
    AccessDenied,
    NameInUse,
    SessionBus,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "The Highdive GNOME bridge isn't loaded. Enable Highdive window geometry in GNOME Extensions. If you just installed or updated it, sign out and back in.",
            Self::Incompatible => "The Highdive GNOME bridge is incompatible. Use the bridge included with Highdive on a supported GNOME version, then sign out and back in.",
            Self::Unresponsive => "The Highdive GNOME bridge isn't responding. Check it in GNOME Extensions before trying another task.",
            Self::AccessDenied => "GNOME denied access to the Highdive bridge. Close any other Highdive instance and check GNOME Extensions.",
            Self::NameInUse => "Another Highdive instance is using the GNOME bridge. Close it before trying another task.",
            Self::SessionBus => "Highdive couldn't reach the GNOME session bus. Start Highdive from the desktop session.",
        })
    }
}

impl std::error::Error for BridgeError {}

fn from_bus(e: &zbus::Error) -> BridgeError {
    let name = match e {
        zbus::Error::MethodError(name, ..) => Some(name.as_str()),
        zbus::Error::FDO(error) => match **error {
            zbus::fdo::Error::UnknownMethod(_)
            | zbus::fdo::Error::UnknownObject(_)
            | zbus::fdo::Error::UnknownInterface(_)
            | zbus::fdo::Error::UnknownProperty(_)
            | zbus::fdo::Error::ServiceUnknown(_)
            | zbus::fdo::Error::NameHasNoOwner(_) => return BridgeError::Unavailable,
            zbus::fdo::Error::AccessDenied(_) => return BridgeError::AccessDenied,
            _ => None,
        },
        zbus::Error::NameTaken => return BridgeError::NameInUse,
        _ => None,
    };
    match name.and_then(|name| name.strip_prefix("org.freedesktop.DBus.Error.")) {
        Some(
            "UnknownMethod" | "UnknownObject" | "UnknownInterface" | "UnknownProperty"
            | "ServiceUnknown" | "NameHasNoOwner",
        ) => BridgeError::Unavailable,
        Some("AccessDenied") => BridgeError::AccessDenied,
        Some("InvalidArgs" | "InvalidSignature") => BridgeError::Incompatible,
        _ => BridgeError::Unresponsive,
    }
}

/// Suppress all future work on this bridge instance after a detected loss, even if it reappears.
struct Monitor {
    lost: watch::Sender<Option<BridgeError>>,
    task: JoinHandle<()>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn latch(sender: &watch::Sender<Option<BridgeError>>, reason: BridgeError) {
    sender.send_if_modified(|slot| {
        if slot.is_some() {
            false
        } else {
            *slot = Some(reason);
            true
        }
    });
}

fn extension_loss(state: f64) -> Option<BridgeError> {
    match state {
        1.0 => None, // ACTIVE, not just enabled in settings.
        3.0 => Some(BridgeError::Unresponsive),
        4.0 => Some(BridgeError::Incompatible),
        _ => Some(BridgeError::Unavailable),
    }
}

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

const REDRAW_VERSION: u32 = 8;
/// The first bridge that types text the keyboard layout lacks.
const COMMIT_VERSION: u32 = 9;
/// Wayland's text input takes 4000 bytes at once, and a character has up to 4.
const COMMIT_CHARS: usize = 1000;

const OVERLAY_VERSION: u32 = 4;
/// The first bridge that draws Highdive's own pointer.
const POINTER_CUE_VERSION: u32 = 11;

/// `Meta.WindowType` of the pop-ups an XWayland application opens: menu, drop-down menu, pop-up menu,
/// tooltip and combo box list. A Wayland application's are part of its window.
const MENUS: [u32; 5] = [6, 9, 10, 11, 13];
/// `Meta.WindowType` of the desktop and of a dock or panel.
const SHELL_SURFACES: [u32; 2] = [1, 2];

type Box4 = (i32, i32, i32, i32);
/// id, pid, frame, client content, buffer, monitor, focused, opacity, window type.
type Window = (u64, u32, Box4, Box4, Box4, i32, bool, u8, u32);
/// generation, overview, Shell popup or modal dialog open, notification banners, monitors (x, y, w, h, scale), windows bottom to top.
type Reply = (
    u64,
    bool,
    Vec<Box4>,
    Vec<(i32, i32, i32, i32, f64)>,
    Vec<Window>,
);

pub struct Shell(Connection, Option<Monitor>, u32);

impl Shell {
    /// Fails if another process already owns the name: then the extension would answer it, not us.
    pub async fn connect() -> io::Result<Self> {
        Self::claim().await.map_err(io::Error::other)
    }

    async fn claim() -> zbus::Result<Self> {
        let bus = zbus::connection::Builder::session()
            .name(BUS_NAME)
            .allow_name_replacements(false)
            .build()
            .await?;
        Ok(Self(bus, None, 0))
    }

    /// Acquire the actual daemon's connection and prove the bridge works before restoring any grant.
    /// Subscribe first, so disable or Shell replacement during startup also invalidates it.
    pub async fn connect_ready() -> Result<Self, BridgeError> {
        // Outside the inner check's scaled limit and its retry.
        let outer = highdive_core::budget::ceiling(BRIDGE_BUDGET)
            + highdive_core::budget::scaled(BRIDGE_BUDGET)
            + HANDOVER;
        timeout(outer, async {
            let mut shell = released(Self::claim).await.map_err(|e| match e {
                zbus::Error::NameTaken => BridgeError::NameInUse,
                _ => BridgeError::SessionBus,
            })?;
            shell.1 = Some(shell.monitor().await.map_err(|e| from_bus(&e))?);
            shell.2 = shell.checked_version().await?;
            Ok(shell)
        })
        .await
        .map_err(|_| BridgeError::Unresponsive)?
    }

    async fn monitor(&self) -> zbus::Result<Monitor> {
        // The Shell itself publishes this interface at /org/gnome/Shell, so no other
        // process can impersonate its signals. This is a loss hint, not a substitute
        // for testing the live authenticated method.
        let registry = zbus::proxy::Builder::<Proxy<'_>>::new(&self.0)
            .destination(SHELL)
            .path("/org/gnome/Shell")
            .interface("org.gnome.Shell.Extensions")
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let mut owners = registry.receive_owner_changed().await?;
        let mut states = registry
            .receive_signal_with_args("ExtensionStateChanged", &[(0, UUID)])
            .await?;
        let (lost, _) = watch::channel(None);
        let signal = lost.clone();
        let task = tokio::spawn(async move {
            let reason = loop {
                tokio::select! {
                    biased;
                    _ = owners.next() => break BridgeError::Unavailable,
                    state = states.next() => {
                        let Some(state) = state else { break BridgeError::Unresponsive };
                        let Ok((uuid, values)) =
                            state.body().deserialize::<(String, HashMap<String, OwnedVariant>)>()
                        else { continue };
                        if uuid != UUID { continue }
                        if let Some(reason) = values.get("state")
                            .and_then(|state| f64::try_from(state).ok())
                            .and_then(extension_loss)
                        {
                            break reason;
                        }
                    }
                }
            };
            latch(&signal, reason);
        });
        Ok(Monitor { lost, task })
    }

    pub fn status(&self) -> Result<(), BridgeError> {
        if let Some(reason) = self.1.as_ref().and_then(|m| *m.lost.borrow()) {
            Err(reason)
        } else {
            Ok(())
        }
    }

    fn mark_lost(&self, reason: BridgeError) -> BridgeError {
        if let Some(monitor) = &self.1 {
            latch(&monitor.lost, reason);
        }
        self.status().err().unwrap_or(reason)
    }

    pub fn lost(&self) -> impl Future<Output = BridgeError> + Send + use<> {
        let receiver = self.1.as_ref().map(|m| m.lost.subscribe());
        async move {
            let Some(mut receiver) = receiver else {
                return std::future::pending().await;
            };
            match receiver.wait_for(Option::is_some).await {
                Ok(lost) => lost.expect("the bridge reported loss"),
                Err(_) => BridgeError::Unresponsive,
            }
        }
    }

    /// Real owner-checked method plus ABI check, independent of whether any window is in focus.
    pub async fn check(&self) -> Result<(), BridgeError> {
        self.checked_version().await.map(drop)
    }

    pub fn watches_pointer(&self) -> bool {
        self.2 >= POINTER_WATCH_VERSION
    }

    async fn checked_version(&self) -> Result<u32, BridgeError> {
        let result = bounded(|| async {
            self.probe().await?;
            let bridge = zbus::proxy::Builder::<Proxy<'_>>::new(&self.0)
                .destination(SHELL)
                .path(PATH)
                .interface(IFACE)
                .cache_properties(CacheProperties::No)
                .build()
                .await
                .map_err(|e| from_bus(&e))?;
            let version: u32 = bridge.get_property("Version").await.map_err(|e| {
                match from_bus(&e) {
                    // An authenticated snapshot replied, but this build doesn't advertise its ABI.
                    BridgeError::Unavailable => BridgeError::Incompatible,
                    error => error,
                }
            })?;
            if version < MIN_BRIDGE_VERSION {
                return Err(BridgeError::Incompatible);
            }
            // A filtered model image also depends on knowing the bridge's own overlay rectangles.
            self.overlay_reply(self.call("Overlays", None).await.map_err(|e| {
                e.get_ref()
                    .and_then(|reason| reason.downcast_ref::<BridgeError>())
                    .copied()
                    .unwrap_or(BridgeError::Unresponsive)
            })?)
            .map_err(|_| BridgeError::Incompatible)?;
            self.status()?;
            Ok(version)
        })
        .await
        .unwrap_or(Err(BridgeError::Unresponsive));
        result.map_err(|e| self.mark_lost(e))
    }

    /// Check the same mandatory method used for real scenes, without sending pixels or requiring a
    /// focused window. A session that lost the bridge doesn't become valid again on a good reply.
    pub async fn probe(&self) -> Result<(), BridgeError> {
        self.read_snapshot()
            .await
            .map(drop)
            .map_err(|(error, _)| error)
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

    async fn call(&self, name: &str, target: Option<u64>) -> io::Result<zbus::Message> {
        self.status().map_err(io::Error::other)?;
        let reply = bounded(|| async {
            match target {
                Some(id) => {
                    self.0
                        .call_method(Some(SHELL), PATH, Some(IFACE), name, &(id,))
                        .await
                }
                None => {
                    self.0
                        .call_method(Some(SHELL), PATH, Some(IFACE), name, &())
                        .await
                }
            }
        })
        .await;
        match reply {
            Some(Ok(message)) => {
                self.status().map_err(io::Error::other)?;
                Ok(message)
            }
            Some(Err(error))
                if name == "Activate"
                    && matches!(&error, zbus::Error::MethodError(member, Some(detail), _) if member.as_str() == "org.freedesktop.DBus.Error.Failed" && detail == "no such window") =>
            {
                // the extension refused an ID for a window that may have just closed
                Err(io::Error::other("the window could not be activated"))
            }
            Some(Err(error)) => Err(io::Error::other(self.mark_lost(from_bus(&error)))),
            None => Err(io::Error::other(self.mark_lost(BridgeError::Unresponsive))),
        }
    }

    /// Ask for one repaint, so that a still screen sends a frame. An older bridge cannot, and a
    /// failure is not an error: the capture then waits for the screen to change by itself.
    pub async fn redraw(&self) {
        if self.2 >= REDRAW_VERSION && self.status().is_ok() {
            let _ = self
                .0
                .call_method(Some(SHELL), PATH, Some(IFACE), "Redraw", &())
                .await;
        }
    }

    async fn read_snapshot(&self) -> Result<Reply, (BridgeError, &'static str)> {
        self.status().map_err(|e| (e, "snapshot_unavailable"))?;
        let response = bounded(|| async {
            self.0
                .call_method(Some(SHELL), PATH, Some(IFACE), "Snapshot", &())
                .await
        })
        .await;
        let snapshot = match response {
            Some(Ok(reply)) => reply
                .body()
                .deserialize()
                .map_err(|_| (BridgeError::Incompatible, "decode")),
            Some(Err(e)) => {
                let reason = from_bus(&e);
                let code = match &e {
                    _ if unknown_method(&e) => "snapshot_method",
                    _ if reason == BridgeError::AccessDenied => "snapshot_denied",
                    _ if reason == BridgeError::Unavailable => "snapshot_unavailable",
                    _ => "snapshot",
                };
                Err((reason, code))
            }
            None => Err((BridgeError::Unresponsive, "snapshot_timeout")),
        }
        .map_err(|(reason, code)| (self.mark_lost(reason), code))?;
        self.status().map_err(|e| (e, "snapshot_unavailable"))?;
        Ok(snapshot)
    }

    async fn reply(&self) -> io::Result<Reply> {
        self.read_snapshot().await.map_err(|(_, code)| denied(code))
    }

    /// The windows, with each of our own (XWayland) windows cut down to the part it uses: the Shell knows only the
    /// whole. Without an X server or a match the whole window counts, which only hides more.
    async fn scenery(&self) -> io::Result<Reply> {
        let mut reply = self.reply().await?;
        if reply
            .4
            .iter()
            .any(|w| !w.6 && highdive_core::is_client(w.1))
        {
            let own = crate::x11::X11::connect()
                .and_then(|x| x.own())
                .unwrap_or_default();
            for w in &mut reply.4 {
                if highdive_core::is_client(w.1)
                    && let Some(r) = own.iter().find_map(|o| used_part(w.4, o))
                {
                    w.4 = r;
                }
            }
        }
        Ok(reply)
    }

    /// `transforms` are the granted portal streams, one per monitor; the focused window's monitor picks
    /// its own. `overlays` are Highdive's own rectangles.
    pub async fn snapshot(
        &self,
        transforms: &[Transform],
        overlays: Vec<Rect>,
    ) -> io::Result<Scene> {
        self.focused(transforms, overlays)
            .await
            .map(|(scene, _)| scene)
    }

    pub async fn focused(
        &self,
        transforms: &[Transform],
        overlays: Vec<Rect>,
    ) -> io::Result<(Scene, Toplevel)> {
        self.opaque(transforms, &overlays).await
    }

    /// A window that opens or closes is translucent while the Shell fades it: wait that out.
    async fn opaque(
        &self,
        transforms: &[Transform],
        overlays: &[Rect],
    ) -> io::Result<(Scene, Toplevel)> {
        let end = tokio::time::Instant::now() + FADE;
        loop {
            let seen = scene(self.scenery().await?, transforms, overlays.to_vec());
            match &seen {
                Err(e) if reason(e) == "opacity" && tokio::time::Instant::now() < end => {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
                _ => return seen,
            }
        }
    }

    /// Apply the same isolation checks to input as to a frame.
    pub async fn focused_id(&self, transforms: &[Transform]) -> io::Result<u64> {
        let (scene, _) = self.opaque(transforms, &[]).await?;
        // 0 is the whole screen with no window focused: where typed text would go is unknown.
        if scene.window == 0 {
            return Err(denied("focus_count"));
        }
        Ok(scene.window)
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

    /// Highdive's own pointer, which the Shell draws and reports with its overlays. An older bridge
    /// that is still loaded has none, and the task goes on without it.
    pub async fn show_pointer(&self, cue: highdive_core::overlay::Cue) -> io::Result<()> {
        use highdive_core::overlay::Cue;
        if self.2 < POINTER_CUE_VERSION {
            return Ok(());
        }
        let call = |method| (Some(SHELL), PATH, Some(IFACE), method);
        let sent = match cue {
            Cue::Point { x, y, ms, click } => {
                let (to, path, iface, method) = call("Point");
                self.0
                    .call_method(to, path, iface, method, &(x, y, ms, click))
                    .await
            }
            Cue::Hide { on } => {
                let (to, path, iface, method) = call("HidePointer");
                self.0.call_method(to, path, iface, method, &on).await
            }
            Cue::Gone => {
                let (to, path, iface, method) = call("RemovePointer");
                self.0.call_method(to, path, iface, method, &()).await
            }
        };
        sent.map(drop).map_err(overlay_error)
    }

    /// The agent's input moves the one seat pointer to (x, y). From then on the user's own
    /// motion is a takeover. Needs bridge 7.
    pub async fn pointer_at(&self, x: i32, y: i32) -> io::Result<()> {
        let body = (x, y);
        let sent = self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "PointerAt", &body);
        sent.await.map(drop).map_err(overlay_error)
    }

    /// The agent is done with the pointer: stop watching for takeover. It stays where it is (a
    /// bridge before 12 puts it back where the user had it).
    pub async fn release_pointer(&self) -> io::Result<()> {
        let sent = self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "PointerRelease", &());
        sent.await.map(drop).map_err(overlay_error)
    }

    /// A handle for `commit_text`; none with an older bridge.
    pub fn text_input(&self) -> Option<Self> {
        (self.2 >= COMMIT_VERSION).then(|| Self(self.0.clone(), None, self.2))
    }

    /// Put text into the focused field without keys, in any language. False when nothing with the
    /// focus takes text this way.
    pub async fn commit_text(&self, text: &str) -> io::Result<bool> {
        let chars: Vec<char> = text.chars().collect();
        for part in chars.chunks(COMMIT_CHARS) {
            let part: String = part.iter().collect();
            let sent = self
                .0
                .call_method(Some(SHELL), PATH, Some(IFACE), "CommitText", &part);
            let reply = sent.await.map_err(overlay_error)?;
            if !reply.body().deserialize().map_err(io::Error::other)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub async fn pointer_position(&self) -> io::Result<(f64, f64)> {
        let reply = self.call("PointerPosition", None).await?;
        let (x, y): (i32, i32) = reply.body().deserialize().map_err(io::Error::other)?;
        Ok((x.into(), y.into()))
    }

    pub async fn watch_pointer(
        &self,
        supervisor: highdive_core::supervisor::Supervisor,
    ) -> io::Result<JoinHandle<()>> {
        let shell = Proxy::new(&self.0, SHELL, PATH, IFACE)
            .await
            .map_err(io::Error::other)?;
        let mut events = shell
            .receive_signal("PointerTakeover")
            .await
            .map_err(io::Error::other)?;
        Ok(tokio::spawn(async move {
            while events.next().await.is_some() {
                supervisor.stop_current();
            }
        }))
    }

    pub async fn clear_annotations(&self) -> io::Result<()> {
        let sent = self
            .0
            .call_method(Some(SHELL), PATH, Some(IFACE), "ClearAnnotations", &());
        sent.await.map(drop).map_err(overlay_error)
    }

    /// Where the v4+ extension draws right now. Missing masks are not an empty mask list.
    pub async fn overlays(&self) -> io::Result<Vec<Rect>> {
        let message = if self.1.is_some() {
            self.call("Overlays", None)
                .await
                .map_err(|_| denied("overlay_snapshot"))?
        } else {
            // A standalone legacy compatibility check is not a live desktop session.
            match bounded(|| async {
                self.0
                    .call_method(Some(SHELL), PATH, Some(IFACE), "Overlays", &())
                    .await
            })
            .await
            {
                Some(Ok(message)) => message,
                Some(Err(e)) if unknown_method(&e) => return Ok(vec![]),
                _ => return Err(denied("overlay_snapshot")),
            }
        };
        self.overlay_reply(message)
    }

    fn overlay_reply(&self, message: zbus::Message) -> io::Result<Vec<Rect>> {
        let rows = message.body().deserialize::<Vec<Box4>>().map_err(|_| {
            self.mark_lost(BridgeError::Incompatible);
            denied("overlay_decode")
        })?;
        Ok(rows.into_iter().map(rect).collect())
    }

    /// Every window of every workspace, most recently used first, for switching.
    pub async fn windows(&self) -> io::Result<Vec<open_windows::Window>> {
        let rows: Vec<(u64, String, String)> = self
            .call("Windows", None)
            .await?
            .body()
            .deserialize()
            .map_err(|_| io::Error::other(self.mark_lost(BridgeError::Incompatible)))?;
        Ok(rows
            .into_iter()
            .map(|(id, app, title)| open_windows::Window {
                id,
                app,
                title,
                package: String::new(),
            })
            .collect())
    }

    /// The Shell does the workspace switch.
    pub async fn activate(&self, id: u64) -> io::Result<()> {
        self.call("Activate", Some(id)).await.map(drop)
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

/// The used part in the Shell's units, when `whole` is this window: XWayland may work in bigger pixels.
fn used_part(shell: Box4, [whole, used]: &[Rect; 2]) -> Option<Box4> {
    let scale = f64::from(whole.width) / f64::from(shell.2.max(1));
    let same = |x: i32, s: i32| (f64::from(x) / scale - f64::from(s)).abs() <= 2.0;
    let (low, high) = (
        |v: i32| (f64::from(v) / scale).floor() as i32,
        |v: i32| (f64::from(v) / scale).ceil() as i32,
    );
    ((0.5..=4.0).contains(&scale)
        && same(whole.x, shell.0)
        && same(whole.y, shell.1)
        && same(whole.height, shell.3))
    .then(|| {
        let (x, y) = (low(used.x), low(used.y));
        let (right, bottom) = (high(used.x + used.width), high(used.y + used.height));
        (x, y, right - x, bottom - y)
    })
}

fn rect((x, y, width, height): Box4) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn scene(
    reply: Reply,
    transforms: &[Transform],
    mut overlays: Vec<Rect>,
) -> io::Result<(Scene, Toplevel)> {
    let (generation, overview, banners, monitors, windows) = reply;
    let mut focused = windows.iter().enumerate().filter(|(_, w)| w.6);
    let (found, None) = (focused.next(), focused.next()) else {
        return Err(denied("focus_count"));
    };
    // Nobody works in the desktop or a panel: with one of them focused, or no window at all, the
    // whole screen is shown, with only ours and the banners masked.
    let Some((top, win)) = found.filter(|(_, w)| !SHELL_SURFACES.contains(&w.8)) else {
        return whole(
            (generation, overview, banners, monitors, windows),
            transforms,
            overlays,
        );
    };
    // The stream of the monitor the Shell puts this window on. A monitor with no granted stream, or
    // two granted streams for one monitor, shows nothing: the frame would be another monitor's.
    let monitor = usize::try_from(win.5)
        .ok()
        .and_then(|i| monitors.get(i))
        .map(|&(x, y, w, h, _)| rect((x, y, w, h)));
    let mut on = transforms.iter().filter(|t| Some(t.logical) == monitor);
    let (Some(&transform), None) = (on.next(), on.next()) else {
        return Err(denied("monitor"));
    };
    // Translucent windows would show what lies below them; per-pixel alpha is not reported.
    if win.7 != u8::MAX {
        return Err(denied("opacity"));
    }
    if overview {
        return Err(denied("overview"));
    }
    // Dead code: masks a small square highdive-ui window, the agent's pointer image the bar no longer draws.
    let mut occluders = Vec::new();
    for w in &windows[top + 1..] {
        let r = rect(w.4);
        // An application's own menus are part of what it shows; anyone else's stay hidden.
        if r.width <= 0 || r.height <= 0 || (w.1 == win.1 && MENUS.contains(&w.8)) {
            continue;
        }
        if (26..=30).contains(&r.width)
            && r.width == r.height
            && highdive_core::is_client(w.1)
            && std::env::current_exe().is_ok_and(|exe| {
                std::fs::read_link(format!("/proc/{}/exe", w.1))
                    .is_ok_and(|ui| ui == exe.with_file_name("highdive-ui"))
            })
        {
            overlays.push(r);
        } else {
            occluders.push(r);
        }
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
            limit: None,
            occluders,
        },
        Toplevel {
            pid: Some(win.1),
            frame: rect(win.2),
            client: rect(win.3),
            focused: true,
        },
    ))
}

/// The scene of a whole monitor: the one of the focused desktop or panel, else of the top window.
/// With no window focused its id is 0, and nothing may be typed.
fn whole(
    (generation, overview, banners, monitors, windows): Reply,
    transforms: &[Transform],
    mut overlays: Vec<Rect>,
) -> io::Result<(Scene, Toplevel)> {
    let shell = windows.iter().find(|w| w.6);
    let index = shell.or(windows.last()).map_or(0, |w| w.5);
    let monitor = usize::try_from(index)
        .ok()
        .and_then(|i| monitors.get(i))
        .map(|&(x, y, w, h, _)| rect((x, y, w, h)))
        .ok_or_else(|| denied("focus_count"))?;
    let mut on = transforms.iter().filter(|t| t.logical == monitor);
    let (Some(&transform), None) = (on.next(), on.next()) else {
        return Err(denied("monitor"));
    };
    if overview {
        return Err(denied("overview"));
    }
    let ours = windows.iter().filter(|w| highdive_core::is_client(w.1));
    overlays.extend(ours.map(|w| rect(w.4)));
    Ok((
        Scene {
            generation,
            window: shell.map_or(0, |w| w.0),
            transform,
            focused: monitor,
            overlays,
            notifications: banners.into_iter().map(rect).collect(),
            passwords: vec![],
            marks: vec![],
            limit: None,
            occluders: vec![],
        },
        Toplevel {
            pid: shell.map(|w| w.1),
            frame: monitor,
            client: shell.map_or(monitor, |w| rect(w.3)),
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

        fn overlays(&self) -> Vec<Box4> {
            vec![]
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

    #[test]
    fn our_window_is_cut_down_to_the_part_it_uses() {
        let own = |s: i32| {
            [
                rect((300 * s, 43 * s, 636 * s, 300 * s)),
                rect((540 * s, 43 * s, 157 * s, 76 * s)),
            ]
        };
        let shell = (300, 43, 636, 300);
        for scale in [1, 2] {
            assert_eq!(used_part(shell, &own(scale)), Some((540, 43, 157, 76)));
        }
        // Another of our windows, and an empty row, match nothing.
        assert_eq!(used_part((300, 400, 636, 300), &own(1)), None);
        assert_eq!(used_part((0, 0, 0, 0), &own(1)), None);
    }

    async fn client(reply: Reply) -> Shell {
        let (shell, server) = shell_and_server(reply, 3).await;
        std::mem::forget(server);
        shell
    }

    async fn shell_and_server(reply: Reply, version: u32) -> (Shell, Connection) {
        peer(PATH, Fake(reply, version)).await
    }

    async fn peer(
        path: &str,
        interface: impl zbus::object_server::Interface,
    ) -> (Shell, Connection) {
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(path.to_owned(), interface);
        let (server, client) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        (Shell(client.unwrap(), None, 0), server.unwrap())
    }

    #[tokio::test]
    async fn bridge_readiness_does_not_require_focus_but_requires_the_current_abi() {
        let (empty, _server) =
            shell_and_server((1, false, vec![], vec![], vec![]), MIN_BRIDGE_VERSION).await;
        empty.check().await.unwrap();
        assert_eq!(
            empty
                .snapshot(&[transform()], vec![])
                .await
                .err()
                .unwrap()
                .to_string(),
            "focus_count"
        );
        let (old, _server) = shell_and_server(reply(), MIN_BRIDGE_VERSION - 1).await;
        assert_eq!(old.check().await, Err(BridgeError::Incompatible));
        let (absent, _server) = peer("/not/loaded", Fake(reply(), MIN_BRIDGE_VERSION)).await;
        assert_eq!(absent.check().await, Err(BridgeError::Unavailable));
    }

    #[tokio::test]
    async fn the_desktop_a_panel_or_no_window_gives_the_whole_screen() {
        let (mut desktop, mut none) = (reply(), reply());
        desktop.4[1].8 = SHELL_SURFACES[0];
        none.4[1].6 = false;
        for (reply, id) in [(desktop, 2), (none, 0)] {
            let shell = client(reply).await;
            let scene = shell.snapshot(&[transform()], vec![]).await.unwrap();
            assert_eq!((scene.window, scene.focused), (id, rect(MONITOR)));
            assert!(scene.occluders.is_empty());
            let typing = shell.focused_id(&[transform()]).await;
            assert_eq!(typing.ok(), (id != 0).then_some(id));
        }
    }
    fn two_monitors() -> (Reply, Vec<Transform>) {
        let (left, right): (Box4, Box4) = ((0, 0, 1920, 1080), (1920, 0, 540, 960));
        let mut on_right = win(2, (2000, 100, 300, 400), true, 255);
        on_right.5 = 1;
        let reply = (
            3,
            false,
            vec![],
            vec![(0, 0, 1920, 1080, 1.0), (1920, 0, 540, 960, 2.0)],
            vec![win(1, (10, 10, 200, 200), false, 255), on_right],
        );
        let transform = |logical, rotation| Transform {
            logical: rect(logical),
            rotation,
        };
        (
            reply,
            vec![
                transform(left, Rotation::Upright),
                transform(right, Rotation::Clockwise),
            ],
        )
    }

    #[tokio::test]
    async fn the_focused_windows_monitor_picks_its_own_stream_and_rotation() {
        let (reply, transforms) = two_monitors();
        let shell = client(reply.clone()).await;
        let scene = shell.snapshot(&transforms, vec![]).await.unwrap();
        assert_eq!(scene.transform, transforms[1], "the portrait monitor");
        assert_eq!(scene.focused, rect((2000, 100, 300, 400)));
        let mut moved = reply.clone();
        moved.4[0].6 = true;
        moved.4[1].6 = false;
        let shell = client(moved).await;
        let scene = shell.snapshot(&transforms, vec![]).await.unwrap();
        assert_eq!(scene.transform, transforms[0]);
        // A monitor nobody granted, or granted twice, gives no frame.
        let shell = client(reply).await;
        for streams in [&transforms[..1], &[transforms[1], transforms[1]][..], &[]] {
            let error = shell.snapshot(streams, vec![]).await.err().unwrap();
            assert_eq!(error.to_string(), "monitor");
        }
    }

    struct AuthFailure;
    #[interface(name = "io.github.marwanvx.Highdive.Windows1")]
    impl AuthFailure {
        #[zbus(property)]
        fn version(&self) -> u32 {
            MIN_BRIDGE_VERSION
        }
        fn snapshot(&self) -> zbus::fdo::Result<Reply> {
            Err(zbus::fdo::Error::AccessDenied(
                "there is no trusted owner".into(),
            ))
        }
    }

    struct NoOverlays;
    #[interface(name = "io.github.marwanvx.Highdive.Windows1")]
    impl NoOverlays {
        #[zbus(property)]
        fn version(&self) -> u32 {
            MIN_BRIDGE_VERSION
        }
        fn snapshot(&self) -> Reply {
            reply()
        }
    }

    #[tokio::test]
    async fn version_alone_and_a_v4_bridge_without_overlay_masks_are_not_ready() {
        let (restricted, _server) = peer(PATH, AuthFailure).await;
        assert_eq!(restricted.check().await, Err(BridgeError::AccessDenied));
        let (incomplete, _server) = peer(PATH, NoOverlays).await;
        assert!(incomplete.check().await.is_err());
    }

    #[tokio::test]
    async fn an_observed_method_loss_cannot_revive_the_old_bridge() {
        let (mut shell, server) = shell_and_server(reply(), MIN_BRIDGE_VERSION).await;
        let (lost, _) = watch::channel(None);
        shell.1 = Some(Monitor {
            lost,
            task: tokio::spawn(std::future::pending()),
        });
        shell.check().await.unwrap();
        server
            .object_server()
            .remove::<Fake, _>(PATH)
            .await
            .unwrap();
        let failed = shell.probe().await.unwrap_err();
        assert_eq!(failed, BridgeError::Unavailable);
        assert_eq!(shell.lost().await, failed);
        server
            .object_server()
            .at(PATH, Fake(reply(), MIN_BRIDGE_VERSION))
            .await
            .unwrap();
        assert_eq!(shell.probe().await, Err(failed));
    }

    #[test]
    fn active_update_notification_is_not_loss_but_disable_is() {
        assert_eq!(extension_loss(1.), None);
        assert_eq!(extension_loss(2.), Some(BridgeError::Unavailable));
        assert_eq!(extension_loss(4.), Some(BridgeError::Incompatible));
        assert_eq!(extension_loss(99.), Some(BridgeError::Unavailable));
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
            .snapshot(&[transform()], vec![overlay])
            .await
            .unwrap();
        assert_eq!(scene.generation, 7);
        assert_eq!(scene.focused, rect((440, 266, 400, 300)));
        // Only the window above the focus, by its buffer rect; none below it.
        assert_eq!(scene.occluders, [rect((490, 290, 120, 120))]);
        assert_eq!(scene.notifications, [rect((900, 20, 300, 80))]);
        assert_eq!(scene.overlays, [overlay]);

        // A menu of the focused application joins its picture; the same menu from another does not.
        for (pid, hidden) in [(1, 1), (99, 2)] {
            let mut open = reply();
            let menu = (460, 280, 90, 90);
            open.4
                .push((9, pid, menu, menu, menu, 0, false, u8::MAX, 10));
            let scene = client(open).await.snapshot(&[transform()], vec![]).await;
            assert_eq!(scene.unwrap().occluders.len(), hidden, "pid {pid}");
        }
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
        for (r, code) in bad
            .into_iter()
            .zip(["focus_count", "overview", "opacity", "monitor"])
        {
            let shell = client(r).await;
            assert_eq!(
                shell
                    .snapshot(&[transform()], vec![])
                    .await
                    .err()
                    .unwrap()
                    .to_string(),
                code
            );
            assert!(shell.focused_id(&[transform()]).await.is_err());
        }
        // The extension is not installed or denied us: nothing answers at that path.
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at("/elsewhere", Fake(reply(), 3));
        let (server, c) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        std::mem::forget(server.unwrap());
        let shell = Shell(c.unwrap(), None, 0);
        assert!(shell.snapshot(&[transform()], vec![]).await.is_err());
        assert!(shell.focused_id(&[transform()]).await.is_err());
    }

    #[tokio::test]
    async fn windows_are_listed_and_only_a_listed_one_activates() {
        let shell = client(reply()).await;
        assert_eq!(shell.focused_id(&[transform()]).await.unwrap(), 2);
        let listed = shell.windows().await.unwrap();
        assert_eq!(
            listed,
            [open_windows::Window {
                id: 5,
                app: "firefox".into(),
                title: "Inbox".into(),
                package: String::new(),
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
        let shell = Shell(c.unwrap(), None, 0);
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

        fn pointer_at(&self, x: i32, y: i32) {
            self.0.lock().unwrap().push(format!("at {x} {y}"));
        }

        fn pointer_release(&self) {
            self.0.lock().unwrap().push("release".into());
        }

        fn commit_text(&self, text: String) -> bool {
            self.0.lock().unwrap().push(format!("text {}", text.len()));
            text != "no field"
        }

        fn overlays(&self) -> Vec<Box4> {
            vec![(5, 6, 7, 8)]
        }

        fn point(&self, x: i32, y: i32, ms: u32, click: bool) {
            self.0
                .lock()
                .unwrap()
                .push(format!("point {x} {y} {ms} {click}"));
        }

        fn hide_pointer(&self, on: bool) {
            self.0.lock().unwrap().push(format!("hide {on}"));
        }

        fn remove_pointer(&self) {
            self.0.lock().unwrap().push("gone".into());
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
        let shell = Shell(c.unwrap(), None, 0);
        let shape = Shape::Text {
            x: 1,
            y: 2,
            text: "Click here".into(),
        };
        shell.annotate(&[shape], 8).await.unwrap();
        shell.clear_annotations().await.unwrap();
        shell.pointer_at(30, 40).await.unwrap();
        shell.release_pointer().await.unwrap();
        assert!(shell.commit_text(&"😀".repeat(1001)).await.unwrap());
        assert!(!shell.commit_text("no field").await.unwrap());
        assert_eq!(
            *calls.lock().unwrap(),
            [
                r#"8000 [{"kind":"text","x":1,"y":2,"text":"Click here"}]"#,
                "clear",
                "at 30 40",
                "release",
                "text 4000",
                "text 4",
                "text 8"
            ]
        );
        assert_eq!(shell.overlays().await.unwrap(), [rect((5, 6, 7, 8))]);
    }

    #[tokio::test]
    async fn our_pointer_goes_to_the_extension_and_an_older_one_is_never_asked() {
        use highdive_core::overlay::Cue;
        let calls = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let (a, b) = UnixStream::pair().unwrap();
        let server = Builder::unix_stream(a)
            .p2p()
            .server(zbus::Guid::generate())
            .serve_at(PATH, Drawing(calls.clone()));
        let (server, c) = tokio::join!(server.build(), Builder::unix_stream(b).p2p().build());
        let _server = server.unwrap();
        let connection = c.unwrap();
        let cues = [
            Cue::Point {
                x: -30,
                y: 40,
                ms: 180,
                click: true,
            },
            Cue::Hide { on: true },
            Cue::Gone,
        ];
        // The extension of the last release stays loaded until the next login.
        let old = Shell(connection.clone(), None, POINTER_CUE_VERSION - 1);
        let new = Shell(connection, None, SHIPPED_VERSION);
        for cue in cues {
            old.show_pointer(cue).await.unwrap();
        }
        assert!(calls.lock().unwrap().is_empty());
        for cue in cues {
            new.show_pointer(cue).await.unwrap();
        }
        assert_eq!(
            *calls.lock().unwrap(),
            ["point -30 40 180 true", "hide true", "gone"]
        );
    }

    #[tokio::test]
    async fn an_extension_without_drawing_masks_nothing_and_says_to_update() {
        let shell = client(reply()).await;
        assert!(shell.overlays().await.unwrap().is_empty());
        let err = shell.clear_annotations().await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(err.to_string().contains("log out and in"), "{err}");
        // Below bridge 7 the pointer is not tracked, and nothing may call for it.
        assert!(!shell.watches_pointer());
        let err = shell.pointer_at(1, 2).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
    }

    /// A Shell that refuses the drawing (Shell 50 refused the chrome options we passed) leaves
    /// actors nothing takes down: three markers in a row must be one, and gone after a second.
    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_draws_replaces_and_clears_without_touching_the_pointer() {
        use highdive_core::overlay::Shape;
        let shell = Shell::connect_ready().await.unwrap();
        assert!(shell.watches_pointer());
        let original = shell.pointer_position().await.unwrap();
        assert!(original.0 >= 0. && original.1 >= 0.);
        // A pointer use draws nothing.
        shell.pointer_at(80, 120).await.unwrap();
        assert!(shell.overlays().await.unwrap().is_empty());
        shell.release_pointer().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(shell.pointer_position().await.unwrap(), original);
        let marker = |x| {
            [
                Shape::Circle {
                    x,
                    y: 200,
                    w: 40,
                    h: 20,
                },
                Shape::Text {
                    x: x + 48,
                    y: 214,
                    text: "Click Send".into(),
                },
            ]
        };
        for x in [100, 140, 180] {
            shell.annotate(&marker(x), 1).await.unwrap();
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
        shell.annotate(&marker(100), 1).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
        assert!(shell.overlays().await.unwrap().is_empty(), "it expires");
    }

    /// The window writes its text to HIGHDIVE_TYPED. The layout is a US one.
    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_types_any_language() {
        use crate::adapters::{Input, InputEvent};
        use highdive_core::action::{Action, Context, Effect, Executor, Target, Text};
        let typed = std::env::var("HIGHDIVE_TYPED").unwrap();
        let shell = Shell::connect_ready().await.unwrap();
        let bus = Connection::session().await.unwrap();
        let mutter = "org.gnome.Mutter.RemoteDesktop";
        let created = bus
            .call_method(
                Some(mutter),
                "/org/gnome/Mutter/RemoteDesktop",
                Some(mutter),
                "CreateSession",
                &(),
            )
            .await
            .unwrap();
        let session: zbus::OwnedObjectPath = created.body().deserialize().unwrap();
        let interface = Some("org.gnome.Mutter.RemoteDesktop.Session");
        bus.call_method(Some(mutter), &session, interface, "Start", &())
            .await
            .unwrap();
        let options = std::collections::HashMap::<&str, zbus::Variant<'_>>::new();
        let reply = bus
            .call_method(Some(mutter), &session, interface, "ConnectToEIS", &options)
            .await
            .unwrap();
        let fd: zbus::OwnedFd = reply.body().deserialize().unwrap();
        let mut input = crate::eis::EisInput::connect(fd.into()).await.unwrap();
        input.type_any_text_with(&shell);
        // This session had no keyboard before: the window needs a moment to use the new one.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut expected = String::new();
        for text in ["Hello ", "مرحبا بك\n", "ok ثم done ", "你好 😀 é "].repeat(10) {
            let event = InputEvent::Text(Text {
                text: text.into(),
                sensitive: false,
            });
            let action = Action {
                target: Target::Focused,
                effect: Effect::Input(event),
            };
            let mut executor = Executor::new(action.target.clone(), action.effect.clone());
            let authorized = executor
                .execute_in(action, Context::focused(1), |a| a)
                .unwrap_or_else(|_| panic!("blocked test input"));
            let start = std::time::Instant::now();
            input.dispatch(authorized).await.unwrap();
            println!("{:>6.1} ms {text}", start.elapsed().as_secs_f64() * 1000.);
            expected.push_str(text);
            // The agent's steps are at least this far apart.
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        assert_eq!(std::fs::read_to_string(typed).unwrap(), expected);
    }

    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_serves_a_session_right_after_the_one_before() {
        for _ in 0..20 {
            drop(Shell::connect_ready().await.unwrap());
        }
    }

    #[tokio::test]
    async fn a_name_still_taken_is_waited_for_but_not_for_long() {
        let mut left = 3;
        let freed = released(async || {
            left -= 1;
            if left > 0 {
                Err(zbus::Error::NameTaken)
            } else {
                Ok(())
            }
        });
        freed.await.unwrap();
        let begun = tokio::time::Instant::now();
        let kept = released(async || Err::<(), _>(zbus::Error::NameTaken)).await;
        assert!(matches!(kept, Err(zbus::Error::NameTaken)));
        assert!(begun.elapsed() < 2 * HANDOVER);
    }

    /// Needs the nested Shell with the extension; see docs/DEVELOPMENT.md. Never run in the live session.
    #[tokio::test]
    #[ignore = "requires a nested GNOME Shell with the extension"]
    async fn nested_shell_reports_the_known_window() {
        let shell = Shell::connect().await.unwrap();
        let scene = shell.snapshot(&[transform()], vec![]).await.unwrap();
        println!("{:?} {:?}", scene.focused, scene.notifications);
        assert_eq!((scene.focused.width, scene.focused.height), (400, 300));
    }
}
