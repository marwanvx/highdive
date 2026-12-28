//! The Windows desktop: pictures of the focused window on a thread of their own, controls through UI
//! Automation, and input that goes only where the model saw it going.
use crate::{
    desktop::{
        Desktop, FrameTarget, Screens, Shown, Trail, View, drawing, focus_id, pixels, pointing,
        uncovered, window,
    },
    image::Image,
    serve::Link,
};
use highdive_core::{
    action::{Action, Authorized, Context, Effect, InputEvent, Target},
    capture_stats,
    overlay::{self, Cue},
    task::TaskEvent,
};
use highdive_desktop::{
    Injector, KeyWatch, Notice, Screen, Win32,
    adapters::{HeldButton, Input},
    blocked::Block,
    capture::{
        filter::{ModelFrame, Rect, Scene},
        stack::Unseen,
    },
    coords::{Layout, Limit, ModelPoint},
    elements::{Element, FieldQuery, FieldSample, Operability, Outcome, Values},
    open_windows::Window,
};
use std::{
    io,
    process::Command,
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce(&mut Screen) + Send>;

/// Pictures and the window walk behind them block, and their graphics objects stay on one thread.
struct Camera(mpsc::Sender<Job>);

impl Camera {
    fn start(win32: Win32) -> io::Result<Self> {
        let (jobs, next) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                let mut screen = Screen::new(win32);
                for job in next {
                    job(&mut screen);
                }
            })?;
        Ok(Self(jobs))
    }

    async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Screen) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let gone = || io::Error::other("screen capture stopped working");
        let (answer, answered) = oneshot::channel();
        self.0
            .send(Box::new(move |screen| {
                let _ = answer.send(job(screen));
            }))
            .map_err(|_| gone())?;
        answered.await.map_err(|_| gone())?
    }
}

/// Where the password fields are, as far as they were found in time. A slow or failed search never
/// costs the picture: a password field shows dots anyway.
async fn passwords(values: &mut Values, window: u64) -> Vec<Rect> {
    let started = Instant::now();
    let found = values.passwords(window).await.unwrap_or_else(|why| {
        capture_stats::record("mask_unknown", Duration::ZERO);
        // Unsupported: UI Automation cannot be had at all, and a task works from the picture.
        if why.kind() != io::ErrorKind::Unsupported {
            capture_stats::unverified("the password-field scan");
        }
        Vec::new()
    });
    capture_stats::record("password_scan", started.elapsed());
    found
}

pub(crate) struct WindowsDesktop {
    pointer: Trail,
    win32: Win32,
    camera: Camera,
    values: Values,
    injector: Injector,
    layout: Layout,
    /// What the last frame showed, so points and input are refused for any other window.
    shown: Option<Shown>,
    /// Only a window ID, never old model coordinates, for returning our own text box's focus.
    refocus_window: Option<u64>,
    focus_handoff: bool,
    link: Link,
    /// The largest picture the model in use sees; larger captures are shrunk to it.
    pub(crate) limit: Option<Limit>,
}

/// What to say while `block` lasts, and whether restarting as administrator would end it.
fn waiting(block: Block, can_elevate: bool) -> (&'static str, bool) {
    let text = match block {
        Block::HigherRights if can_elevate => {
            return (
                "Waiting: the app in front runs as administrator, and Windows does not let Highdive control it. Do that step yourself, or press Restart as administrator on the bar, which ends this task. The task goes on when you switch to another window.",
                true,
            );
        }
        Block::HigherRights => {
            "Waiting: the app in front runs as administrator, and Windows does not let Highdive control it. Do that step yourself, or close the app and start it again without administrator rights. The task goes on when you switch to another window."
        }
        Block::SecureScreen => {
            "Waiting: Windows is showing a permission prompt or another protected screen. Answer it and the task goes on."
        }
        Block::LockScreen => "Waiting: the screen is locked. Unlock it and the task goes on.",
    };
    (text, false)
}

impl WindowsDesktop {
    /// Windows swallows what is sent to an administrator window, a permission prompt or a locked
    /// screen, so nothing is looked at or aimed until the user is back. Stop drops this wait.
    async fn unblocked(&self) {
        let mut wait = self.link.waiting();
        while let Some(block) = self.win32.blocked(self.win32.focused()) {
            let (text, administrator) = waiting(block, highdive_core::can_elevate());
            wait.tell(text, administrator);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    fn cue(&mut self, cue: Cue) {
        self.pointer.cue(cue);
        self.link.event(TaskEvent::Pointer { cue });
    }

    fn front(&self) -> io::Result<u64> {
        self.win32.focused().ok_or_else(|| Unseen::NoWindow.into())
    }

    async fn scene(&self) -> io::Result<Scene> {
        self.camera
            .run(|screen| {
                screen
                    .scene(highdive_core::is_client)
                    .map(|(scene, _)| scene)
            })
            .await
    }

    /// Typing to us in the text box moves focus there; the window the last screenshot showed gets it
    /// back before any input. Only focus held by one of our own clients is taken back.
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
        let ours = self.win32.focused().is_some_and(|id| {
            id != window && self.win32.owner(id).is_some_and(highdive_core::is_client)
        });
        if ours {
            // A refusal shows up as input to another window, which the checks stop.
            let _ = self.win32.focus(window).await;
        }
    }

    /// A filtered frame of the focused window, numbered by `marks`. `local` frames are only compared
    /// here and never shared, so they skip the password scan.
    async fn grab(
        &mut self,
        marks: Vec<(u32, Rect)>,
        local: bool,
    ) -> io::Result<(View, FrameTarget)> {
        // While one window hands over to the next, as after a folder is opened, none has the keyboard.
        let end = Instant::now() + Duration::from_secs(2);
        while self.win32.focused().is_none() && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        self.pointer.settle().await;
        let mut tries = 3;
        let (model, scene): (ModelFrame, Scene) = loop {
            let front = self.front()?;
            let marks = marks.clone();
            let trail = self.pointer.masks().to_vec();
            // The fields are looked for while the picture is taken, and waited for after it.
            let (found, searched) = mpsc::sync_channel(1);
            let values = &mut self.values;
            let search = async move {
                if !local {
                    let _ = found.send(passwords(values, front).await);
                }
            };
            let take = self.camera.run(move |screen| {
                let mut fields = None;
                screen.capture_for_model(highdive_core::is_client, |scene, after| {
                    // The password fields are looked for in that window only.
                    if !local && scene.window != front {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    if !local && after {
                        let found =
                            fields.get_or_insert_with(|| searched.recv().unwrap_or_default());
                        scene.passwords.extend(found.iter());
                    }
                    scene.marks.clone_from(&marks);
                    if local {
                        scene.overlays.extend(&trail);
                    }
                    Ok(())
                })
            });
            let ((), taken) = tokio::join!(search, take);
            tries -= 1;
            match taken {
                Err(e) if e.kind() == io::ErrorKind::Interrupted && tries > 0 => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    return Err(Unseen::Restless.into());
                }
                taken => break taken?,
            }
        };
        let size = (model.width, model.height);
        let stream = window(scene.transform, scene.focused, size)?.fitted(self.limit);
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
            extent: (
                f64::from(scene.focused.width),
                f64::from(scene.focused.height),
            ),
            stream,
            window: scene.window,
            overlays: scene.overlays,
        };
        Ok((view, target))
    }

    /// Why an action through accessibility must not be sent.
    fn reachable_window(&self) -> io::Result<()> {
        match self.win32.blocked(self.win32.focused()) {
            Some(block) => Err(block.into()),
            None => Ok(()),
        }
    }
}

impl Desktop for WindowsDesktop {
    type FrameTarget = FrameTarget;

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        let (x, y) = self.win32.cursor()?;
        Ok(Some((x.into(), y.into())))
    }

    async fn can_read(&mut self) -> bool {
        crate::ocr::has_language().await
    }

    async fn ocr(&mut self, area: crate::ocr::Area) -> Option<String> {
        use crate::ocr::{self, Area};
        if !self.can_read().await {
            return None;
        }
        let front = self.win32.focused()?;
        let area = match area {
            Area::Focused => Area::Element(self.values.field_bounds(front).await?),
            other => other,
        };
        let (view, target) = self.grab(vec![], false).await.ok()?;
        if target.window != front {
            return None;
        }
        let area = area.on_buffer(&target.stream);
        let image = view.full.unwrap_or(view.image);
        let logical = target.stream.logical;
        let frame = self
            .win32
            .tops()
            .ok()?
            .into_iter()
            .find(|t| t.id == front)?
            .rect;
        let field = ocr::crop(&image, area, logical, frame)?;
        drop(image);
        ocr::read(field).await
    }

    async fn capture(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<(View, FrameTarget)> {
        self.unblocked().await;
        self.grab(marks, false).await
    }

    async fn own_focus(&mut self) -> bool {
        self.win32
            .focused()
            .and_then(|id| self.win32.owner(id))
            .is_some_and(highdive_core::is_client)
    }

    async fn draw_pointer(&mut self, authorized: Authorized) -> io::Result<()> {
        let cue = pointing(authorized)?;
        self.cue(cue);
        Ok(())
    }

    async fn hide_pointer(&mut self, hidden: bool) {
        self.cue(Cue::Hide { on: hidden });
    }

    async fn remove_pointer(&mut self) {
        self.cue(Cue::Gone);
    }

    async fn peek(&mut self) -> io::Result<Image> {
        self.grab(vec![], true).await.map(|(view, _)| view.image)
    }

    async fn frame(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<View> {
        self.clear_frame();
        let (view, target) = self.capture(marks).await?;
        self.show_frame(target);
        Ok(view)
    }

    fn begin_request(&mut self) {
        self.refocus_window = self.shown.take().map(|shown| shown.window);
        self.injector.forget();
    }

    fn frame_window(target: &FrameTarget) -> Option<u64> {
        Some(target.window)
    }

    fn clear_frame(&mut self) {
        self.shown = None;
        self.refocus_window = None;
        self.injector.forget();
    }

    fn set_focus_handoff(&mut self, active: bool) {
        self.focus_handoff = active;
    }

    async fn focused_window(&mut self) -> Option<u64> {
        self.win32.focused()
    }

    fn screens(&mut self) -> Option<Screens> {
        self.shown.as_ref()?;
        // The frame's stream is the part of the window on its monitor.
        let window = pixels(self.layout.streams().first()?.logical);
        let monitors = self.win32.monitors().ok()?;
        Some((monitors.into_iter().map(|m| m.rect).collect(), window))
    }

    fn show_frame(&mut self, target: FrameTarget) {
        self.layout.replace(vec![target.stream]);
        self.injector.saw(target.window);
        self.shown = Some(Shown {
            generation: self.layout.generation(),
            size: target.stream.buffer,
            window: target.window,
            extent: target.extent,
            overlays: target.overlays,
        });
    }

    async fn focused_control(&mut self, window: u64) -> Option<highdive_core::action::Element> {
        // Never our own text box, nor a window whose process cannot be told.
        if self
            .win32
            .owner(window)
            .is_none_or(highdive_core::is_client)
        {
            return None;
        }
        self.values.target(window, None).await
    }

    async fn selected_text(&mut self, window: u64) -> Option<(String, bool)> {
        if self
            .win32
            .owner(window)
            .is_none_or(highdive_core::is_client)
        {
            return None;
        }
        self.values.selected_text(window).await
    }

    async fn field_text(&mut self, query: FieldQuery<'_>) -> io::Result<Option<FieldSample>> {
        if matches!(query, FieldQuery::After(None)) {
            return self.values.focused(None, query).await;
        }
        let id = self.win32.focused();
        if let FieldQuery::After(Some(target)) = query
            && id != Some(target.window())
        {
            return Ok(None);
        }
        let sample = self.values.focused(id, query).await?;
        if sample.as_ref().is_some_and(|value| value.target.is_some()) && self.win32.focused() != id
        {
            return Ok(None);
        }
        Ok(sample)
    }

    async fn listen(&mut self) {
        self.values.listen().await;
    }

    async fn heard(&mut self, typing: bool) -> Option<String> {
        let note = self.injector.take_note();
        let heard = self.values.heard(typing).await;
        match (heard, note) {
            (Some(heard), Some(note)) => Some(format!("{heard}; {note}")),
            (heard, note) => heard.or(note),
        }
    }

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        self.values.at(x, y).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        if self.shown.is_some() {
            self.refocus().await;
        }
        let scene = self.scene().await?;
        let shown = self
            .shown
            .as_ref()
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        shown.check(&scene)?;
        self.layout.replace(vec![
            window(scene.transform, scene.focused, shown.size)?.fitted(self.limit),
        ]);
        let (x, y) = self
            .layout
            .to_logical(&ModelPoint::new(shown.generation, 0, x, y))?;
        uncovered(&scene, &shown.overlays, x, y)?;
        Ok((x, y))
    }

    async fn context(&mut self, at: Option<(f64, f64)>) -> Context {
        self.refocus().await;
        let scene = match at {
            Some(_) => self.scene().await,
            None => Err(io::ErrorKind::NotFound.into()),
        };
        let focused = match &scene {
            Ok(scene) => Ok(scene.window),
            Err(_) => self.front(),
        };
        let focused = Shown::reachable(self.shown.as_ref(), focused, scene, at);
        Shown::context(self.shown.as_ref().filter(|_| at.is_some()), focused)
    }

    async fn input_context(&mut self, at: Option<(f64, f64)>) -> Context {
        self.unblocked().await;
        let mut ctx = self.context(at).await;
        let Some(id) = ctx.window.as_ref().map(|w| w.id) else {
            return ctx;
        };
        if let Some(mut identity) = self.win32.identity(id) {
            identity.dialog = self.values.dialog(id).await;
            ctx.window = Some(identity);
        }
        // On the whole screen, as from the taskbar, the point can be on another program's window.
        let under = at
            .and_then(|(x, y)| self.win32.window_at(x as i32, y as i32))
            .filter(|&under| self.win32.owner(under) != self.win32.owner(id));
        ctx.element = self.values.target(under.unwrap_or(id), at).await;
        if self.context(at).await.window.map(|w| w.id) != Some(id) {
            return Context::default();
        }
        ctx
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        let front = self.front()?;
        self.win32.key_code(c, front)
    }

    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        self.win32.windows()
    }

    async fn activate(&mut self, authorized: Authorized) -> io::Result<()> {
        self.clear_frame();
        self.win32.focus(focus_id(authorized)?).await
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        self.refocus().await;
        let front = self.front()?;
        self.values.map(front).await
    }

    async fn operability(&mut self, element: &Element) -> Operability {
        self.values.operability(element).await
    }

    async fn operate(&mut self, authorized: Authorized, element: &Element) -> io::Result<()> {
        self.reachable_window()?;
        match authorized.into_action() {
            Action {
                target: Target::Element,
                effect: Effect::Input(event),
            } => self.values.operate(element, &event).await,
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }

    async fn set(&mut self, authorized: Authorized, element: &Element) -> Outcome {
        if let Err(why) = self.reachable_window() {
            return Outcome::NotSent(why);
        }
        match authorized.into_action() {
            Action {
                target: Target::Element,
                effect: Effect::Input(InputEvent::Element(op)),
            } => self.values.set(element, &op).await,
            _ => Outcome::NotSent(io::ErrorKind::InvalidInput.into()),
        }
    }

    async fn release_pointer(&mut self) {
        self.injector.release_pointer();
    }

    fn acknowledge(&mut self) {
        self.injector.acknowledge();
    }

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<Option<HeldButton>> {
        if matches!(authorized.action().effect, Effect::Input(InputEvent::Text(_)))
            && let Some(front) = self.win32.focused()
            // Without it the text is paced by time instead.
            && let Ok(read) = self.values.reader(front)
        {
            self.injector.read_back(read);
        }
        // A long text ends at the next character, not when the task is given up on.
        let supervisor = self.link.supervisor.clone();
        tokio::select! {
            biased;
            () = supervisor.stopped() => Err(io::Error::other("stopped by the user")),
            sent = self.injector.dispatch(authorized) => sent,
        }
    }

    async fn annotate(&mut self, authorized: Authorized) -> io::Result<()> {
        let (mut shapes, seconds) = drawing(authorized)?;
        // The union of the monitors is the screen the overlay window may cover.
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for m in self.win32.monitors()?.into_iter().map(|m| m.rect) {
            (left, top) = (left.min(m.x), top.min(m.y));
            (right, bottom) = (right.max(m.x + m.width), bottom.max(m.y + m.height));
        }
        overlay::fit(&mut shapes, (left, top, right - left, bottom - top))
            .map_err(io::Error::other)?;
        self.link.event(TaskEvent::Annotate { shapes, seconds });
        Ok(())
    }

    async fn clear_annotations(&mut self) -> io::Result<()> {
        self.link.event(TaskEvent::Annotate {
            shapes: vec![],
            seconds: 0,
        });
        Ok(())
    }
}

/// The watch for double Escape and for the user taking the mouse back, one for the daemon's life.
fn watch(link: &Link) -> io::Result<KeyWatch> {
    static WATCH: OnceLock<KeyWatch> = OnceLock::new();
    if let Some(watch) = WATCH.get() {
        return Ok(watch.clone());
    }
    let (link, supervisor) = (link.clone(), link.supervisor.clone());
    let started = KeyWatch::start(crate::live::double_escape, move |notice| match notice {
        Notice::Stop => supervisor.stop(),
        Notice::TookOver => supervisor.stop_current(),
        Notice::Lost => {
            supervisor.pause();
            link.event(TaskEvent::Risky {
                text: "Paused: Windows stopped Highdive's watch for Escape. It has been set up again; the Stop button works as before.".into(),
            });
        }
        // The talk key belongs to `highdive listen`.
        Notice::Talk(_) => {}
    })?;
    Ok(WATCH.get_or_init(|| started).clone())
}

pub(crate) fn connect(link: &Link) -> Result<WindowsDesktop, String> {
    if let Some(why) = too_old() {
        return Err(why);
    }
    let failed = |what: &str, error: io::Error| format!("{what}: {error}");
    let win32 = Win32::connect().map_err(|e| e.to_string())?;
    let watch = watch(link).map_err(|e| failed("Highdive cannot watch for Escape", e))?;
    let mut injector = Injector::new(win32, watch);
    // It releases what is held should the daemon be killed, so it stays outside the job of the helpers.
    std::env::current_exe()
        .and_then(|exe| {
            let mut command = Command::new(exe);
            command.arg("release-guard");
            injector.guard(command)
        })
        .map_err(|e| {
            failed(
                "Highdive cannot start the helper that releases held keys",
                e,
            )
        })?;
    Ok(WindowsDesktop {
        win32,
        camera: Camera::start(win32).map_err(|e| failed("screen capture cannot start", e))?,
        values: Values::new(win32),
        injector,
        layout: Layout::default(),
        shown: None,
        pointer: Trail::default(),
        refocus_window: None,
        focus_handoff: false,
        link: link.clone(),
        limit: None,
    })
}

/// Windows 10 version 2004 is the first that can leave Highdive's own windows out of a screenshot.
fn too_old() -> Option<String> {
    let build = super::version().2;
    (build < 19041)
        .then(|| format!("Highdive needs Windows 10 version 2004 or newer; this is build {build}"))
}
