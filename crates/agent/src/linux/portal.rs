//! The Wayland desktop: PipeWire frames cropped to the focused window, and EIS input. Needs the
//! one granted portal session; nothing here opens a session of its own.
use crate::{
    desktop::{Desktop, View, covered, drawing, focus_id, focused_elements, operation, set_value},
    image::Image,
};
use highdive_core::{
    action::{Authorized, Context, Effect, InputEvent},
    overlay::{self, Shape},
};
use highdive_desktop::{
    adapters::Input,
    capture::{
        ScreenStream,
        filter::{
            Rect as Bounds, Rotation, Scene, Transform, accessibility, denied,
            gnome::{BridgeError, Shell},
        },
    },
    coords::{Layout, Limit, ModelPoint, Rect, Stream},
    eis::EisInput,
    elements::{
        Element, Operability, Outcome, Toplevel,
        atspi::{self, Coords, Values},
    },
    keys,
    open_windows::Window,
    portal::{Authorization, PortalSession},
};
use std::{
    fmt, io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// Where the focused window is right now, from the GNOME Shell extension.
pub trait SceneSource: Send + Sync + 'static {
    fn ready(&self) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
    fn check_available(&self) -> io::Result<()> {
        Ok(())
    }
    fn pointer_position(&self) -> impl Future<Output = io::Result<Option<(f64, f64)>>> + Send {
        async { Ok(None) }
    }
    fn scene(&self) -> impl Future<Output = io::Result<Scene>> + Send;
    fn focused_id(&self) -> impl Future<Output = io::Result<u64>> + Send;
    /// Repaint a still screen, so that it sends a frame.
    fn redraw(&self) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Like `scene`, plus the masks a model frame needs: password fields, and accessible
    /// notifications appended after the compositor's banners, whose count is returned too.
    /// The default has none to add.
    fn protected(&self) -> impl Future<Output = io::Result<(Scene, usize)>> + Send {
        async {
            let scene = self.scene().await?;
            let banners = scene.notifications.len();
            Ok((scene, banners))
        }
    }
    /// Every visible window, for the element map.
    fn toplevels(&self) -> impl Future<Output = io::Result<Vec<Toplevel>>> + Send;
    /// Switchable windows, most recently used first.
    fn windows(&self) -> impl Future<Output = io::Result<Vec<Window>>> + Send;
    fn activate(&self, id: u64) -> impl Future<Output = io::Result<()>> + Send;
    /// Draw or take down the agent's annotations; a source with no overlay refuses.
    fn annotate(
        &self,
        _shapes: Vec<Shape>,
        _seconds: u32,
    ) -> impl Future<Output = io::Result<()>> + Send {
        async {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this desktop has no overlay",
            ))
        }
    }
    fn clear_annotations(&self) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
    /// The agent's input is about to move the pointer to this point. A source that can put the
    /// owner's pointer back notes where it was and watches for the owner's own motion.
    fn pointer_at(&self, _x: f64, _y: f64) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
    /// The agent is done with the pointer.
    fn release_pointer(&self) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
}

/// One granted monitor stream. It is bound to PipeWire when a window on that monitor is first
/// framed, so a monitor nobody works on costs no capture; `logical` is its place on the desktop
/// (none for a source that has a single stream and says nothing of monitors).
struct Output {
    logical: Option<Bounds>,
    stream: Option<ScreenStream>,
}

pub struct PortalDesktop<S> {
    outputs: Vec<Output>,
    scenes: Arc<S>,
    input: EisInput,
    layout: Layout,
    /// What the last frame showed, so points and input are refused for any other window.
    shown: Option<Shown>,
    /// Only a window ID, never old model coordinates, for returning our own text box's focus.
    refocus_window: Option<u64>,
    focus_handoff: bool,
    values: Values,
    /// The largest picture the model in use sees; larger captures are shrunk to it.
    pub(crate) limit: Option<Limit>,
    /// The granted session must outlive the streams and the input device.
    _session: Option<PortalSession>,
    /// The double Escape watcher: it holds the Shell connection, so it ends with the desktop.
    escape: Option<AbortOnDrop>,
    health: Option<DesktopHealth>,
    _watch: Option<AbortOnDrop>,
}

#[derive(Clone, Copy, Debug)]
enum DesktopLoss {
    Bridge(BridgeError),
    Portal,
}

impl fmt::Display for DesktopLoss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::Portal => f.write_str("GNOME ended Highdive's screen and input access. Check the desktop sharing permission, then try a new task."),
        }
    }
}

impl std::error::Error for DesktopLoss {}

#[derive(Clone)]
pub(crate) struct DesktopHealth(watch::Receiver<Option<DesktopLoss>>);

impl DesktopHealth {
    pub(crate) fn check(&self) -> io::Result<()> {
        match *self.0.borrow() {
            Some(reason) => Err(io::Error::other(reason)),
            None => Ok(()),
        }
    }

    pub(crate) async fn during<T>(
        &self,
        task: impl Future<Output = io::Result<T>>,
    ) -> io::Result<T> {
        let mut receiver = self.0.clone();
        let lost = async {
            match receiver.wait_for(Option::is_some).await {
                Ok(lost) => lost.expect("the desktop reported loss"),
                Err(_) => DesktopLoss::Portal,
            }
        };
        tokio::select! {
            biased;
            reason = lost => Err(io::Error::other(reason)),
            result = task => result,
        }
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl<S: SceneSource> PortalDesktop<S> {
    /// Typing to us in the text box moves focus there; the window the last screenshot showed gets
    /// it back before any input, or every input would be refused as aimed at another window. Only
    /// focus held by one of our own clients (by process, `is_client`) is taken back: a window the
    /// user or the agent switched to stays.
    async fn refocus(&mut self) {
        if self.focus_handoff {
            return;
        }
        let Some(window) = self
            .shown
            .as_ref()
            .map(|shown| shown.window)
            .or_else(|| self.refocus_window.take())
        else {
            return;
        };
        let Ok(id) = self.scenes.focused_id().await else {
            return;
        };
        if id == window {
            return;
        }
        let ours = self.scenes.toplevels().await.is_ok_and(|all| {
            all.iter()
                .any(|t| t.focused && t.pid.is_some_and(highdive_core::is_client))
        });
        if !ours || self.scenes.activate(window).await.is_err() {
            return;
        }
        for _ in 0..20 {
            if self
                .scenes
                .focused_id()
                .await
                .is_ok_and(|focused| focused == window)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn new(outputs: Vec<Output>, scenes: S, input: EisInput) -> Self {
        Self {
            outputs,
            scenes: Arc::new(scenes),
            input,
            layout: Layout::default(),
            shown: None,
            refocus_window: None,
            focus_handoff: false,
            values: Values::default(),
            limit: None,
            _session: None,
            escape: None,
            health: None,
            _watch: None,
        }
    }
}

/// GNOME: windows from the Shell extension over the granted monitor streams.
pub struct Gnome {
    shell: Shell,
    _takeover: Option<AbortOnDrop>,
    /// One per granted monitor; the focused window's monitor picks its own.
    transforms: Vec<Transform>,
    /// The accessibility bus; none when it cannot be reached.
    bus: Reconnecting<zbus::Connection>,
}

/// A connection made when first needed and forgotten after a failure, so the next use connects
/// again: the accessibility bus is restarted with the session's accessibility service.
struct Reconnecting<T>(Mutex<Option<T>>);

impl<T: Clone> Reconnecting<T> {
    async fn get<E>(&self, connect: impl AsyncFnOnce() -> Result<T, E>) -> Option<T> {
        let cached = self.0.lock().unwrap().clone();
        if cached.is_some() {
            return cached;
        }
        let made = connect().await.ok()?;
        *self.0.lock().unwrap() = Some(made.clone());
        Some(made)
    }

    fn forget(&self) {
        self.0.lock().unwrap().take();
    }
}

impl SceneSource for Gnome {
    async fn ready(&self) -> io::Result<()> {
        self.shell.probe().await.map_err(io::Error::other)
    }

    fn check_available(&self) -> io::Result<()> {
        self.shell.status().map_err(io::Error::other)
    }

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        if self.shell.restores_pointer() {
            return self.shell.pointer_position().await.map(Some);
        }
        Ok(highdive_desktop::x11::pointer_position())
    }

    async fn redraw(&self) {
        self.shell.redraw().await;
    }

    async fn scene(&self) -> io::Result<Scene> {
        // What the extension draws is never in a model frame: its rectangles are masked like the bar.
        let overlays = self.shell.overlays().await?;
        self.shell.snapshot(&self.transforms, overlays).await
    }

    async fn protected(&self) -> io::Result<(Scene, usize)> {
        let overlays = self.shell.overlays().await?;
        let (mut scene, top) = self.shell.focused(&self.transforms, overlays).await?;
        let banners = scene.notifications.len();
        let started = Instant::now();
        match self.bus.get(atspi::connect).await {
            Some(bus) => {
                let masked = accessibility::protect(&mut scene, &bus, &top).await;
                if masked.is_err() {
                    self.bus.forget();
                }
                masked?;
            }
            None => highdive_core::capture_stats::record("mask_unknown", Duration::ZERO),
        }
        highdive_core::capture_stats::record("password_scan", started.elapsed());
        Ok((scene, banners))
    }

    async fn annotate(&self, mut shapes: Vec<Shape>, seconds: u32) -> io::Result<()> {
        // The union of the granted monitors is the screen a drawing may cover.
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for m in self.transforms.iter().map(|t| t.logical) {
            (left, top) = (left.min(m.x), top.min(m.y));
            (right, bottom) = (right.max(m.x + m.width), bottom.max(m.y + m.height));
        }
        overlay::fit(&mut shapes, (left, top, right - left, bottom - top))
            .map_err(io::Error::other)?;
        self.shell.annotate(&shapes, seconds).await
    }

    async fn clear_annotations(&self) -> io::Result<()> {
        // Cleanup must not keep a stopped task waiting on an unresponsive Shell.
        tokio::time::timeout(Duration::from_millis(150), self.shell.clear_annotations())
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    async fn pointer_at(&self, x: f64, y: f64) -> io::Result<()> {
        // An older bridge cannot track the pointer: the input still goes, untracked.
        if !self.shell.restores_pointer() {
            return Ok(());
        }
        self.shell
            .pointer_at(x.round() as i32, y.round() as i32)
            .await
    }

    async fn release_pointer(&self) -> io::Result<()> {
        if !self.shell.restores_pointer() {
            return Ok(());
        }
        // Cleanup must not keep a stopped task waiting on an unresponsive Shell.
        tokio::time::timeout(Duration::from_millis(150), self.shell.release_pointer())
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }

    async fn toplevels(&self) -> io::Result<Vec<Toplevel>> {
        self.shell.toplevels().await
    }

    async fn focused_id(&self) -> io::Result<u64> {
        self.shell.focused_id(&self.transforms).await
    }

    async fn windows(&self) -> io::Result<Vec<Window>> {
        self.shell.windows().await
    }

    async fn activate(&self, id: u64) -> io::Result<()> {
        self.shell.activate(id).await
    }
}

impl PortalDesktop<Gnome> {
    /// Prove the real bridge first, then restore the previously authorized portal session.
    pub(crate) async fn start(shell: Shell, link: crate::serve::Link) -> io::Result<Self> {
        let mut session = tokio::select! {
            biased;
            reason = shell.lost() => return Err(io::Error::other(reason)),
            session = PortalSession::open(Authorization::Restore) => session?,
        };
        let closed = session.closed();
        let bridge_lost = shell.lost();
        let (signal, receiver) = watch::channel(None);
        let watching = AbortOnDrop(tokio::spawn(async move {
            let reason = tokio::select! {
                biased;
                error = bridge_lost => DesktopLoss::Bridge(error),
                () = closed => DesktopLoss::Portal,
            };
            signal.send_replace(Some(reason));
        }));
        let health = DesktopHealth(receiver);
        let (transforms, screen, input) = health
            .during(async {
                // Every granted monitor; the first is bound now to prove the grant works, the others
                // when a window on them is framed. A monitor with no grant fails the scene check.
                // Buffers are the logical monitor as the user sees it; `Scene::filter_fitting` refuses
                // any that arrive turned.
                let transforms = session
                    .streams
                    .iter()
                    .map(|s| Transform::from_portal(s, Rotation::Upright))
                    .collect::<io::Result<Vec<_>>>()?;
                if transforms.is_empty() {
                    return Err(io::Error::other("the grant has no monitor"));
                }
                let screen = ScreenStream::from_session(&session, 0).await?;
                let eis = session
                    .take_eis()
                    .ok_or_else(|| io::Error::other("the grant has no input device"))?;
                let input = EisInput::connect(eis).await?;
                Ok((transforms, screen, input))
            })
            .await?;
        shell.status().map_err(io::Error::other)?;
        health.check()?;
        let mut outputs: Vec<Output> = transforms
            .iter()
            .map(|t| Output {
                logical: Some(t.logical),
                stream: None,
            })
            .collect();
        outputs[0].stream = Some(screen);
        let mut desktop = Self::new(
            outputs,
            Gnome {
                _takeover: if shell.restores_pointer() {
                    Some(AbortOnDrop(
                        shell.watch_pointer(link.supervisor.clone()).await?,
                    ))
                } else {
                    eprintln!(
                        "highdive: the active GNOME bridge cannot put your pointer back after pointer actions or report your own mouse movement during them. Sign out and back in to load extension 7."
                    );
                    None
                },
                shell,
                transforms,
                bus: Reconnecting(Mutex::new(None)),
            },
            input,
        );
        desktop._session = Some(session);
        desktop.health = Some(health);
        desktop._watch = Some(watching);
        Ok(desktop)
    }

    pub(crate) fn health(&self) -> DesktopHealth {
        self.health
            .clone()
            .expect("started GNOME desktop watches its session")
    }
}

impl PortalDesktop<Gnome> {
    /// Calls `stop` for every double Escape the Shell extension reports, until this desktop is
    /// dropped. The error says why it cannot (an older extension, none installed).
    pub async fn watch_escape(
        &mut self,
        window: impl Fn() -> Option<std::time::Duration> + Send + 'static,
        stop: impl FnMut() + Send + 'static,
    ) -> io::Result<()> {
        let presses = self.scenes.shell.escapes().await?;
        let injected = self.input.injected();
        self.escape = Some(AbortOnDrop(tokio::spawn(keys::watch_presses(
            window, presses, injected, stop,
        ))));
        Ok(())
    }
}

/// What the accessibility scan found: password fields and notifications.
type Scanned = (Vec<Bounds>, Vec<Bounds>);

/// One of the two snapshots around a frame. Only the one before it scans (none for a `local`
/// frame); the one after takes those finds over, so the two compare what the compositor reports.
async fn view_scene(
    scenes: &impl SceneSource,
    scanned: &Mutex<Scanned>,
    local: bool,
    after: bool,
) -> io::Result<Scene> {
    if !after && !local {
        let (scene, banners) = scenes.protected().await?;
        *scanned.lock().unwrap() = (
            scene.passwords.clone(),
            scene.notifications[banners..].to_vec(),
        );
        return Ok(scene);
    }
    let mut scene = scenes.scene().await?;
    if after {
        let (passwords, notifications) = scanned.lock().unwrap().clone();
        scene.passwords.extend(passwords);
        scene.notifications.extend(notifications);
    }
    Ok(scene)
}

/// What a frame showed: the layout generation, the captured size and which window, of what size.
#[derive(Clone)]
struct Shown {
    generation: u64,
    size: (u32, u32),
    window: u64,
    extent: (f64, f64),
    /// Drawings that were already up when this frame was taken: they are masked in it, so the
    /// model never saw the pixels under them. A drawing made afterwards (the element ring) is
    /// not here, and input goes through it to the pixels the model did see.
    overlays: Vec<Bounds>,
}

impl Shown {
    /// Points of the frame are valid only for the window it showed, at the size it had.
    fn check(&self, scene: &Scene) -> io::Result<()> {
        let now = (
            f64::from(scene.focused.width),
            f64::from(scene.focused.height),
        );
        if scene.window != self.window || now != self.extent {
            return Err(io::Error::other(
                "the focused window is not the one in the screenshot: take a new one",
            ));
        }
        Ok(())
    }

    fn covered(shown: Option<&Self>, scene: &Scene, x: f64, y: f64) -> bool {
        covered(scene, shown.map_or(&[], |shown| &shown.overlays), x, y)
    }

    /// The focused window for input at `at`: none when the point lies under a pop-up, a
    /// notification or a drawing the model never saw.
    fn reachable(
        shown: Option<&Shown>,
        focused: io::Result<u64>,
        scene: io::Result<Scene>,
        at: Option<(f64, f64)>,
    ) -> io::Result<u64> {
        if let Some((x, y)) = at
            && !scene.is_ok_and(|s| !Shown::covered(shown, &s, x, y))
        {
            return Err(io::Error::other("the point is covered"));
        }
        focused
    }

    /// Input whose point came from `shown` has no identified window unless that window is still focused.
    fn context(shown: Option<&Self>, focused: io::Result<u64>) -> Context {
        match (focused, shown) {
            (Ok(id), Some(shown)) if shown.window != id => Context::default(),
            (Ok(id), _) => Context::focused(id),
            (Err(_), _) => Context::default(),
        }
    }
}

/// The focused window as a stream of its own, so model pixels map to logical points by the shared
/// transform: the part of it on the monitor (the only part the frame holds), turned the way the
/// monitor's buffer is.
fn window(transform: Transform, focused: Bounds, size: (u32, u32)) -> io::Result<Stream> {
    use highdive_desktop::coords::Rotation as Turn;
    let m = transform.logical;
    let (left, top) = (focused.x.max(m.x), focused.y.max(m.y));
    let right = focused
        .x
        .saturating_add(focused.width)
        .min(m.x.saturating_add(m.width));
    let bottom = focused
        .y
        .saturating_add(focused.height)
        .min(m.y.saturating_add(m.height));
    if right <= left || bottom <= top {
        return Err(io::Error::other(
            "the focused window is not on this monitor",
        ));
    }
    let logical = Rect::new(
        left.into(),
        top.into(),
        f64::from(right) - f64::from(left),
        f64::from(bottom) - f64::from(top),
    );
    let rotation = match transform.rotation {
        Rotation::Upright => Turn::None,
        Rotation::Clockwise => Turn::Cw90,
        Rotation::Half => Turn::Cw180,
        Rotation::CounterClockwise => Turn::Cw270,
    };
    Ok(Stream {
        rotation,
        ..Stream::new(logical, size)?
    })
}

pub struct FrameTarget {
    stream: Stream,
    /// The whole focused window, which may reach past the monitor the stream covers.
    extent: (f64, f64),
    window: u64,
    overlays: Vec<Bounds>,
}

impl<S: SceneSource> PortalDesktop<S> {
    /// A filtered frame of the focused window, numbered by `marks`, where that window is, and the
    /// drawings that were up when it was taken.
    /// `local` frames are only compared here and never shared, so they skip the slow password scan.
    async fn grab(
        &mut self,
        marks: Vec<(u32, Bounds)>,
        local: bool,
    ) -> io::Result<(View, FrameTarget)> {
        // Owned handles only: a closure borrowing self would not satisfy the Send future of the trait.
        let seen = Arc::new(Mutex::new(None));
        let (scenes, record) = (self.scenes.clone(), seen.clone());
        let scanned = Arc::new(Mutex::new(Scanned::default()));
        let painter = self.scenes.clone();
        // The monitor of the focused window decides which stream the frame comes from; the frame
        // itself checks again that the window is still on it.
        let index = if self.outputs.len() == 1 {
            0
        } else {
            let monitor = self.scenes.scene().await?.transform.logical;
            self.outputs
                .iter()
                .position(|o| o.logical.is_none_or(|l| l == monitor))
                .ok_or_else(|| denied("monitor"))?
        };
        if self.outputs[index].stream.is_none() {
            let session = self
                ._session
                .as_ref()
                .ok_or_else(|| io::Error::other("no screen stream for this monitor"))?;
            self.outputs[index].stream = Some(ScreenStream::from_session(session, index).await?);
        }
        let output = &mut self.outputs[index];
        let wanted = output.logical;
        let screen = output.stream.as_mut().expect("bound above");
        // Boxed: this is the largest future in every capture chain, and unoptimized builds copy
        // each awaited future on the stack several times.
        let model = Box::pin(screen.capture_for_model(
            move |after| {
                let (scenes, record, marks) = (scenes.clone(), record.clone(), marks.clone());
                let scanned = scanned.clone();
                async move {
                    let mut scene = view_scene(&*scenes, &scanned, local, after).await?;
                    if wanted.is_some_and(|w| w != scene.transform.logical) {
                        return Err(denied("changed_monitor"));
                    }
                    scene.marks = marks;
                    *record.lock().unwrap() = Some((
                        scene.transform,
                        scene.focused,
                        scene.window,
                        scene.overlays.clone(),
                    ));
                    Ok(scene)
                }
            },
            move || {
                let painter = painter.clone();
                async move { painter.redraw().await }
            },
        ))
        .await?;
        let size = (model.width, model.height);
        let (transform, focused, id, overlays) = seen
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| io::Error::other("no scene"))?;
        let stream = window(transform, focused, size)?.fitted(self.limit);
        let image = |bgr| Image {
            width: size.0,
            height: size.1,
            bgr,
        };
        let view = View::fitted(
            image(model.bgr),
            model.unmarked_bgr.map(image),
            stream.model,
            !local,
        )?;
        let target = FrameTarget {
            extent: (f64::from(focused.width), f64::from(focused.height)),
            stream,
            window: id,
            overlays,
        };
        Ok((view, target))
    }
}

impl<S: SceneSource> Desktop for PortalDesktop<S> {
    type FrameTarget = FrameTarget;

    async fn ready(&mut self) -> io::Result<()> {
        self.check_available()?;
        self.scenes.ready().await?;
        self.check_available()
    }

    fn check_available(&self) -> io::Result<()> {
        self.scenes.check_available()?;
        if let Some(health) = &self.health {
            health.check()?;
        }
        Ok(())
    }

    async fn ocr(&mut self, area: crate::ocr::Area) -> Option<String> {
        use crate::ocr::{self, Area};
        if !highdive_voice::models::ocr_available() {
            return None;
        }
        let top = self
            .scenes
            .toplevels()
            .await
            .ok()?
            .into_iter()
            .rev()
            .find(|t| t.focused)?;
        let area = match area {
            Area::Focused => Area::Element(self.values.field_bounds(&top).await?),
            other => other,
        };
        let (view, target) = self.grab(vec![], false).await.ok()?;
        let area = area.on_buffer(&target.stream);
        let image = view.full.unwrap_or(view.image);
        let logical = target.stream.logical;
        // Cropping a turned buffer by the window's upright rectangle would read the wrong pixels.
        if target.stream.rotation != highdive_desktop::coords::Rotation::None {
            return None;
        }
        if logical
            != Rect::new(
                top.frame.x.into(),
                top.frame.y.into(),
                top.frame.width.into(),
                top.frame.height.into(),
            )
        {
            return None;
        }
        if !self.scenes.toplevels().await.ok()?.contains(&top) {
            return None;
        }
        let field = ocr::crop(&image, area, logical, top.frame)?;
        drop(image);
        ocr::read(field).await
    }

    async fn capture(
        &mut self,
        marks: Vec<(u32, Bounds)>,
    ) -> io::Result<(View, Self::FrameTarget)> {
        self.grab(marks, false).await
    }

    async fn peek(&mut self) -> io::Result<Image> {
        self.grab(vec![], true).await.map(|(view, _)| view.image)
    }

    async fn frame(&mut self, marks: Vec<(u32, Bounds)>) -> io::Result<View> {
        self.clear_frame();
        let (view, target) = self.capture(marks).await?;
        self.show_frame(target);
        Ok(view)
    }

    fn begin_request(&mut self) {
        self.refocus_window = self.shown.take().map(|shown| shown.window);
    }

    fn frame_window(target: &Self::FrameTarget) -> Option<u64> {
        Some(target.window)
    }

    fn clear_frame(&mut self) {
        self.shown = None;
        self.refocus_window = None;
    }

    fn set_focus_handoff(&mut self, active: bool) {
        self.focus_handoff = active;
    }

    async fn focused_window(&mut self) -> Option<u64> {
        self.scenes.focused_id().await.ok()
    }

    fn show_frame(
        &mut self,
        FrameTarget {
            stream,
            extent,
            window,
            overlays,
        }: Self::FrameTarget,
    ) {
        self.layout.replace(vec![stream]);
        self.shown = Some(Shown {
            generation: self.layout.generation(),
            size: stream.buffer,
            window,
            extent,
            overlays,
        });
    }

    async fn field_text(
        &mut self,
        query: highdive_desktop::elements::atspi::FieldQuery<'_>,
    ) -> io::Result<Option<highdive_desktop::elements::atspi::FieldSample>> {
        use highdive_desktop::elements::atspi::FieldQuery;
        if matches!(query, FieldQuery::After(None)) {
            return self.values.focused(None, query).await;
        }
        let id = self.focused_window().await;
        if let FieldQuery::After(Some(target)) = query
            && id != Some(target.window())
        {
            return Ok(None);
        }
        let top = self
            .scenes
            .toplevels()
            .await
            .ok()
            .and_then(crate::desktop::field_toplevel);
        let sample = self.values.focused(id.zip(top), query).await?;
        if sample.as_ref().is_some_and(|value| value.target.is_some())
            && self.focused_window().await != id
        {
            return Ok(None);
        }
        Ok(sample)
    }

    async fn listen(&mut self) {
        self.values.listen().await;
    }

    async fn heard(&mut self, typing: bool) -> Option<String> {
        self.values.heard(typing).await
    }

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        // Wayland clients cannot know where they are on screen, so ask in window coordinates.
        let focused = self.scenes.scene().await?.focused;
        let (dx, dy) = (x - f64::from(focused.x), y - f64::from(focused.y));
        self.values.at(Coords::Window, dx as i32, dy as i32).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        if self.shown.is_some() {
            self.refocus().await;
        }
        let shown = self
            .shown
            .as_ref()
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let scene = self.scenes.scene().await?;
        shown.check(&scene)?;
        self.layout.replace(vec![
            window(scene.transform, scene.focused, shown.size)?.fitted(self.limit),
        ]);
        let (x, y) = self
            .layout
            .to_logical(&ModelPoint::new(shown.generation, 0, x, y))?;
        if Shown::covered(self.shown.as_ref(), &scene, x, y) {
            return Err(io::Error::other(
                "another window or a notification is over that point: take a new screenshot",
            ));
        }
        Ok((x, y))
    }

    async fn context(&mut self, at: Option<(f64, f64)>) -> Context {
        self.refocus().await;
        // Also for element ids, which never pass through `locate`.
        let scene = match at {
            Some(_) => self.scenes.scene().await,
            None => Err(io::ErrorKind::NotFound.into()),
        };
        let focused = match &scene {
            Ok(scene) => Ok(scene.window),
            Err(_) => self.scenes.focused_id().await,
        };
        let focused = Shown::reachable(self.shown.as_ref(), focused, scene, at);
        // Input at a point of the screenshot lands only in the window the screenshot showed.
        Shown::context(self.shown.as_ref().filter(|_| at.is_some()), focused)
    }

    async fn input_context(&mut self, at: Option<(f64, f64)>) -> Context {
        let mut ctx = self.context(at).await;
        let Some(win) = &mut ctx.window else {
            return ctx;
        };
        if let Ok(windows) = self.windows().await
            && let Some(w) = windows.into_iter().find(|w| w.id == win.id)
        {
            win.title = w.title;
            win.app = w.app;
        }
        if let Ok(tops) = self.scenes.toplevels().await
            && let Some(top) = tops.iter().rev().find(|t| t.focused)
        {
            ctx.element = self.values.target(top, at).await;
        }
        if self.context(at).await.window.map(|w| w.id) != Some(win.id) {
            return Context::default();
        }
        ctx
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        self.input.key_code(c)
    }

    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        self.scenes.windows().await
    }

    async fn activate(&mut self, authorized: Authorized) -> io::Result<()> {
        self.check_available()?;
        self.clear_frame();
        self.scenes.activate(focus_id(authorized)?).await
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        focused_elements(&mut self.values, self.scenes.toplevels().await?).await
    }

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        self.scenes.pointer_position().await
    }

    async fn operability(&mut self, element: &Element) -> Operability {
        self.values.operability(element).await
    }

    async fn set(&mut self, authorized: Authorized, element: &Element) -> Outcome {
        if let Err(why) = self.check_available() {
            return Outcome::NotSent(why);
        }
        set_value(&mut self.values, authorized, element).await
    }

    async fn operate(&mut self, authorized: Authorized, element: &Element) -> io::Result<()> {
        self.check_available()?;
        operation(&mut self.values, authorized, element).await
    }

    async fn release_pointer(&mut self) {
        // Nothing the owner needs back if the bridge is gone.
        let _ = self.scenes.release_pointer().await;
    }

    async fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> io::Result<Option<highdive_desktop::adapters::HeldButton>> {
        self.check_available()?;
        // The seat has one pointer, the owner's: tell the bridge first, so it knows where he left it.
        if let Effect::Input(InputEvent::Move { x, y }) = authorized.action().effect {
            self.scenes.pointer_at(x, y).await?;
        }
        self.input.dispatch(authorized).await
    }

    async fn annotate(&mut self, authorized: Authorized) -> io::Result<()> {
        let (shapes, seconds) = drawing(authorized)?;
        self.scenes.annotate(shapes, seconds).await
    }

    async fn clear_annotations(&mut self) -> io::Result<()> {
        self.scenes.clear_annotations().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_desktop::capture::filter::Rect as R;

    fn scene(window: u64, width: i32) -> Scene {
        let r = R {
            x: 0,
            y: 0,
            width,
            height: 50,
        };
        Scene {
            generation: 1,
            window,
            transform: Transform {
                logical: R {
                    x: 0,
                    y: 0,
                    width: 100,
                    height: 100,
                },
                rotation: Rotation::Upright,
            },
            focused: r,
            overlays: vec![],
            notifications: vec![],
            passwords: vec![],
            occluders: vec![],
            marks: vec![],
        }
    }

    fn shown() -> Shown {
        Shown {
            generation: 1,
            size: (10, 5),
            window: 7,
            extent: (40., 50.),
            overlays: vec![],
        }
    }

    #[tokio::test]
    async fn only_the_snapshot_before_the_frame_scans_for_passwords() {
        struct Fake(std::sync::atomic::AtomicUsize);
        impl SceneSource for Fake {
            async fn scene(&self) -> io::Result<Scene> {
                let mut scene = scene(1, 50);
                scene.notifications = vec![scene.focused];
                Ok(scene)
            }
            async fn protected(&self) -> io::Result<(Scene, usize)> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut scene = self.scene().await?;
                scene.passwords = vec![scene.focused];
                scene.notifications.push(scene.transform.logical);
                Ok((scene, 1))
            }
            async fn focused_id(&self) -> io::Result<u64> {
                unreachable!()
            }
            async fn toplevels(&self) -> io::Result<Vec<Toplevel>> {
                unreachable!()
            }
            async fn windows(&self) -> io::Result<Vec<Window>> {
                unreachable!()
            }
            async fn activate(&self, _: u64) -> io::Result<()> {
                unreachable!()
            }
            async fn annotate(&self, _: Vec<Shape>, _: u32) -> io::Result<()> {
                unreachable!()
            }
        }
        let (fake, scanned) = (Fake(Default::default()), Mutex::new(Scanned::default()));
        let before = view_scene(&fake, &scanned, false, false).await.unwrap();
        let after = view_scene(&fake, &scanned, false, true).await.unwrap();
        assert!(before == after);
        assert_eq!(fake.0.into_inner(), 1);
    }

    #[tokio::test]
    async fn loss_interrupts_an_idle_model_and_never_polls_a_later_request() {
        let (signal, receiver) = watch::channel(None);
        let guard = DesktopHealth(receiver);
        let entered = std::cell::Cell::new(false);
        let running = guard.during(async {
            entered.set(true);
            std::future::pending::<io::Result<()>>().await
        });
        let disconnect = async {
            tokio::task::yield_now().await;
            assert!(entered.get());
            signal.send_replace(Some(DesktopLoss::Bridge(BridgeError::Unavailable)));
        };
        let (error, ()) = tokio::join!(
            tokio::time::timeout(Duration::from_millis(200), running),
            disconnect
        );
        let error = error.unwrap().unwrap_err();
        assert!(error.to_string().contains("isn't loaded"));
        let next =
            guard.during::<()>(async { panic!("a lost session must not admit another request") });
        assert!(next.await.is_err());
    }

    #[tokio::test]
    async fn a_failed_bus_is_connected_again_next_time() {
        let bus = Reconnecting(Mutex::new(None));
        let connects = std::cell::Cell::new(0);
        let connect = async || {
            connects.set(connects.get() + 1);
            Ok::<_, io::Error>(connects.get())
        };
        assert_eq!(bus.get(&connect).await, Some(1));
        assert_eq!(bus.get(&connect).await, Some(1), "kept while it works");
        bus.forget();
        assert_eq!(
            bus.get(&connect).await,
            Some(2),
            "connected again after a failure"
        );
        bus.forget();
        let refused = bus
            .get(async || Err::<u32, _>(io::Error::other("no bus")))
            .await;
        assert_eq!(refused, None);
    }

    #[test]
    fn a_window_is_the_part_on_its_monitor_turned_like_the_monitors_buffer() {
        // The right monitor of a pair, portrait; the window sticks out 20 units over the seam.
        let monitor = R {
            x: 1920,
            y: 0,
            width: 540,
            height: 960,
        };
        let focused = R {
            x: 1900,
            y: 100,
            width: 300,
            height: 400,
        };
        for rotation in [
            Rotation::Upright,
            Rotation::Clockwise,
            Rotation::Half,
            Rotation::CounterClockwise,
        ] {
            let transform = Transform {
                logical: monitor,
                rotation,
            };
            let buffer = match rotation {
                Rotation::Clockwise | Rotation::CounterClockwise => (400, 280),
                _ => (280, 400),
            };
            let stream = window(transform, focused, buffer).unwrap();
            assert_eq!(stream.logical, Rect::new(1920., 100., 280., 400.));
            let mut layout = Layout::default();
            layout.replace(vec![stream]);
            for (x, y) in [(1920.5, 100.5), (2000., 200.), (2199., 499.)] {
                let at = layout.to_model(x, y).unwrap();
                let (rx, ry) = layout.to_logical(&at).unwrap();
                assert!(
                    (rx - x).abs() < 1e-9 && (ry - y).abs() < 1e-9,
                    "{rotation:?}"
                );
            }
            assert!(
                layout.to_model(1910., 200.).is_err(),
                "the part off the monitor was never in the frame"
            );
            let elsewhere = R {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
            };
            assert!(window(transform, elsewhere, (1, 1)).is_err());

            // Shrunk for a model that sees less: its points still come back to the same place.
            let older = Limit {
                edge: 1568,
                short: 1568,
                patch: 28,
                patches: 1568,
            };
            for (w, h) in [(3840, 2160), (2560, 1600), (1920, 1080)] {
                let buffer = match rotation {
                    Rotation::Clockwise | Rotation::CounterClockwise => (h, w),
                    _ => (w, h),
                };
                let stream = window(transform, focused, buffer)
                    .unwrap()
                    .fitted(Some(older));
                assert!(stream.model.0.max(stream.model.1) < 1568);
                let mut layout = Layout::default();
                layout.replace(vec![stream]);
                let at = layout.to_model(2000., 200.).unwrap();
                let (x, y) = layout.to_logical(&at).unwrap();
                assert!((x - 2000.).abs() < 1e-9 && (y - 200.).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn a_swapped_or_resized_window_gets_no_points() {
        shown().check(&scene(7, 40)).unwrap();
        assert!(
            shown().check(&scene(8, 40)).is_err(),
            "same size, other window"
        );
        assert!(
            shown().check(&scene(7, 41)).is_err(),
            "same window, resized"
        );
    }

    #[test]
    fn input_under_a_popup_has_no_window_and_a_failed_look_is_doubt() {
        let mut popup = scene(7, 40);
        popup.occluders = vec![R {
            x: 10,
            y: 10,
            width: 5,
            height: 5,
        }];
        let ok = || Ok(7);
        assert_eq!(
            Shown::reachable(None, ok(), Ok(popup), Some((12., 12.))).ok(),
            None
        );
        let mut popup = scene(7, 40);
        popup.notifications = vec![R {
            x: 0,
            y: 0,
            width: 5,
            height: 5,
        }];
        assert_eq!(
            Shown::reachable(None, ok(), Ok(popup), Some((20., 20.))).ok(),
            Some(7)
        );
        assert!(
            Shown::reachable(None, ok(), Err(io::Error::other("x")), Some((20., 20.))).is_err()
        );
        assert_eq!(
            Shown::reachable(None, ok(), Err(io::Error::other("x")), None).ok(),
            Some(7),
            "keys carry no point"
        );
    }

    #[test]
    fn a_drawing_made_after_the_frame_does_not_hide_its_own_target() {
        // A marker drawn on the target after the frame was taken: the input goes
        // through it to the pixels the model saw.
        let ring = R {
            x: 10,
            y: 10,
            width: 28,
            height: 28,
        };
        let mut with_ring = scene(7, 40);
        with_ring.overlays = vec![ring];
        let fresh = Shown {
            overlays: vec![],
            ..shown()
        };
        assert!(!Shown::covered(Some(&fresh), &with_ring, 20., 20.));
        assert_eq!(
            Shown::reachable(Some(&fresh), Ok(7), Ok(with_ring), Some((20., 20.))).ok(),
            Some(7)
        );
    }

    #[test]
    fn a_drawing_from_the_frame_still_hides_its_point() {
        // A drawing that was up when the frame was taken is masked in it: the model never saw
        // those pixels, so a point under it stays refused even while the drawing is up.
        let ring = R {
            x: 10,
            y: 10,
            width: 28,
            height: 28,
        };
        let mut with_ring = scene(7, 40);
        with_ring.overlays = vec![ring];
        let stale = Shown {
            overlays: vec![ring],
            ..shown()
        };
        assert!(Shown::covered(Some(&stale), &with_ring, 20., 20.));
        assert!(Shown::reachable(Some(&stale), Ok(7), Ok(with_ring), Some((20., 20.))).is_err());
        // The same drawing gone from the scene hides nothing.
        assert!(!Shown::covered(Some(&stale), &scene(7, 40), 20., 20.));
    }

    #[test]
    fn pointer_input_needs_the_observed_window_still_focused() {
        let shown = shown();
        let id = |c: Context| c.window.map(|w| w.id);
        assert_eq!(id(Shown::context(Some(&shown), Ok(7))), Some(7));
        assert_eq!(
            id(Shown::context(Some(&shown), Ok(8))),
            None,
            "decoy window: no identity, no input"
        );
        assert_eq!(
            id(Shown::context(None, Ok(8))),
            Some(8),
            "keys and element ids are not tied to a frame"
        );
        assert_eq!(
            id(Shown::context(Some(&shown), Err(io::Error::other("x")))),
            None
        );
    }
}
