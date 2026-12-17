//! The Wayland desktop: PipeWire frames cropped to the focused window, and EIS input. Needs the
//! one granted portal session; nothing here opens a session of its own.
use crate::{
    desktop::{Desktop, drawing, focus_id, focused_elements},
    image::Image,
};
use highdive_core::{
    action::{Authorized, Context},
    overlay::Shape,
};
use highdive_desktop::{
    adapters::Input,
    capture::{
        ScreenStream,
        filter::{Rect as Bounds, Rotation, Scene, Transform, gnome::Shell},
    },
    coords::{Layout, ModelPoint, Rect, Stream},
    eis::EisInput,
    elements::{
        Element, Toplevel,
        atspi::{Coords, Values},
    },
    keys,
    portal::{Authorization, PortalSession},
    windows::Window,
};
use std::{
    io,
    sync::{Arc, Mutex},
};

/// Where the focused window is right now, from the Shell extension, KWin or AT-SPI.
pub trait SceneSource: Send + Sync + 'static {
    fn scene(&self) -> impl Future<Output = io::Result<Scene>> + Send;
    fn focused_id(&self) -> impl Future<Output = io::Result<u64>> + Send;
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
}

pub struct PortalDesktop<S> {
    screen: ScreenStream,
    scenes: Arc<S>,
    input: EisInput,
    layout: Layout,
    /// Layout generation and image size of the last frame.
    shown: Option<(u64, (u32, u32))>,
    values: Values,
    /// The granted session must outlive the streams and the input device.
    _session: Option<PortalSession>,
    /// The double Escape watcher: it holds the Shell connection, so it ends with the desktop.
    escape: Option<AbortOnDrop>,
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl<S: SceneSource> PortalDesktop<S> {
    pub fn new(screen: ScreenStream, scenes: S, input: EisInput) -> Self {
        Self {
            screen,
            scenes: Arc::new(scenes),
            input,
            layout: Layout::default(),
            shown: None,
            values: Values::default(),
            _session: None,
            escape: None,
        }
    }
}

/// GNOME: windows from the Shell extension over the one monitor stream.
pub struct Gnome {
    shell: Shell,
    transform: Transform,
}

impl SceneSource for Gnome {
    async fn scene(&self) -> io::Result<Scene> {
        // What the extension draws is never in a model frame: its rectangles are masked like the bar.
        let overlays = self.shell.overlays().await?;
        self.shell.snapshot(self.transform, overlays).await
    }

    async fn annotate(&self, shapes: Vec<Shape>, seconds: u32) -> io::Result<()> {
        self.shell.annotate(&shapes, seconds).await
    }

    async fn clear_annotations(&self) -> io::Result<()> {
        self.shell.clear_annotations().await
    }

    async fn toplevels(&self) -> io::Result<Vec<Toplevel>> {
        self.shell.toplevels().await
    }

    async fn focused_id(&self) -> io::Result<u64> {
        self.shell.focused_id(self.transform).await
    }

    async fn windows(&self) -> io::Result<Vec<Window>> {
        self.shell.windows().await
    }

    async fn activate(&self, id: u64) -> io::Result<()> {
        self.shell.activate(id).await
    }
}

impl PortalDesktop<Gnome> {
    /// Restores the one granted session from the saved token; it never asks again.
    // shortcut: the first monitor only, a window on another monitor cannot be captured; upgrade with the multi-monitor layout.
    pub async fn start() -> io::Result<Self> {
        let mut session = PortalSession::open(Authorization::Restore).await?;
        let stream = session
            .streams
            .first()
            .ok_or_else(|| io::Error::other("the grant has no monitor"))?;
        let transform = Transform::from_portal(stream, Rotation::Upright)?;
        let screen = ScreenStream::from_session(&session, 0).await?;
        let eis = session
            .take_eis()
            .ok_or_else(|| io::Error::other("the grant has no input device"))?;
        let input = EisInput::connect(eis).await?;
        let shell = Shell::connect().await?;
        let mut desktop = Self::new(screen, Gnome { shell, transform }, input);
        desktop._session = Some(session);
        Ok(desktop)
    }
}

impl PortalDesktop<Gnome> {
    /// Calls `stop` for every double Escape the Shell extension reports, until this desktop is
    /// dropped. The error says why it cannot (an older extension, none installed).
    pub async fn watch_escape(
        &mut self,
        window: std::time::Duration,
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

/// The focused window as a stream of its own, so model pixels map to logical points by the shared transform.
fn window(scene: &Scene, size: (u32, u32)) -> io::Result<Stream> {
    // shortcut: rotated displays are refused, the transform for a rotated crop is untested.
    if scene.transform.rotation != Rotation::Upright {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "rotated displays are not supported yet",
        ));
    }
    let f = scene.focused;
    let logical = Rect::new(
        f64::from(f.x),
        f64::from(f.y),
        f64::from(f.width),
        f64::from(f.height),
    );
    Ok(Stream::new(logical, size)?)
}

impl<S: SceneSource> PortalDesktop<S> {
    /// A filtered frame of the focused window, numbered by `marks`, and where that window is.
    async fn grab(&mut self, marks: Vec<(u32, Bounds)>) -> io::Result<(Image, Stream)> {
        // Owned handles only: a closure borrowing self would not satisfy the Send future of the trait.
        let seen = Arc::new(Mutex::new(None));
        let (scenes, record) = (self.scenes.clone(), seen.clone());
        let model = self
            .screen
            .capture_for_model(move || {
                let (scenes, record, marks) = (scenes.clone(), record.clone(), marks.clone());
                async move {
                    let mut scene = scenes.scene().await?;
                    scene.marks = marks;
                    *record.lock().unwrap() = Some(window(&scene, (1, 1))?.logical);
                    Ok(scene)
                }
            })
            .await?;
        let size = (model.width, model.height);
        let logical = seen
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| io::Error::other("no scene"))?;
        let image = Image {
            width: size.0,
            height: size.1,
            bgr: model.bgr,
        };
        Ok((image, Stream::new(logical, size)?))
    }
}

impl<S: SceneSource> Desktop for PortalDesktop<S> {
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
        let (image, stream) = self.grab(vec![]).await.ok()?;
        let logical = stream.logical;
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

    async fn frame(&mut self, marks: Vec<(u32, Bounds)>) -> io::Result<Image> {
        let (image, stream) = self.grab(marks).await?;
        let size = (image.width, image.height);
        self.layout.replace(vec![stream]);
        self.shown = Some((self.layout.generation(), size));
        Ok(image)
    }

    async fn peek(&mut self) -> io::Result<Image> {
        Ok(self.grab(vec![]).await?.0)
    }

    async fn field_text(&mut self) -> io::Result<Option<String>> {
        self.values.focused().await
    }

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        // Wayland clients cannot know where they are on screen, so ask in window coordinates.
        let focused = self.scenes.scene().await?.focused;
        let (dx, dy) = (x - f64::from(focused.x), y - f64::from(focused.y));
        self.values.at(Coords::Window, dx as i32, dy as i32).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let (generation, size) = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let scene = self.scenes.scene().await?;
        self.layout.replace(vec![window(&scene, size)?]);
        Ok(self
            .layout
            .to_logical(&ModelPoint::new(generation, 0, x, y))?)
    }

    async fn context(&mut self, _at: Option<(f64, f64)>) -> Context {
        self.scenes
            .focused_id()
            .await
            .map(Context::focused)
            .unwrap_or_default()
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
        self.scenes.activate(focus_id(authorized)?).await
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        focused_elements(self.scenes.toplevels().await?).await
    }

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<()> {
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
