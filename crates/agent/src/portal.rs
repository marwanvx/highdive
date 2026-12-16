//! The Wayland desktop: PipeWire frames cropped to the focused window, and EIS input. Needs the
//! one granted portal session; nothing here opens a session of its own.
use crate::{
    desktop::{Desktop, focus_id, focused_elements},
    image::Image,
};
use highdive_core::action::{Authorized, Context};
use highdive_desktop::{
    adapters::Input,
    capture::{
        ScreenStream,
        filter::{Rect as Bounds, Rotation, Scene},
    },
    coords::{Layout, ModelPoint, Rect, Stream},
    eis::EisInput,
    elements::{Element, Toplevel},
    windows::Window,
};
use std::{
    io,
    sync::{Arc, Mutex},
};

/// Where the focused window is right now, from the Shell extension, KWin or AT-SPI.
pub trait SceneSource: Send + Sync + 'static {
    fn scene(&self) -> impl Future<Output = io::Result<Scene>> + Send;
    /// Every visible window, for the element map.
    fn toplevels(&self) -> impl Future<Output = io::Result<Vec<Toplevel>>> + Send;
    /// Switchable windows, most recently used first.
    fn windows(&self) -> impl Future<Output = io::Result<Vec<Window>>> + Send;
    fn activate(&self, id: u64) -> impl Future<Output = io::Result<()>> + Send;
}

pub struct PortalDesktop<S> {
    screen: ScreenStream,
    scenes: Arc<S>,
    input: EisInput,
    layout: Layout,
    /// Layout generation and image size of the last frame.
    shown: Option<(u64, (u32, u32))>,
}

impl<S: SceneSource> PortalDesktop<S> {
    pub fn new(screen: ScreenStream, scenes: S, input: EisInput) -> Self {
        Self {
            screen,
            scenes: Arc::new(scenes),
            input,
            layout: Layout::default(),
            shown: None,
        }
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

impl<S: SceneSource> Desktop for PortalDesktop<S> {
    async fn frame(&mut self, marks: Vec<(u32, Bounds)>) -> io::Result<Image> {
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
        self.layout.replace(vec![Stream::new(logical, size)?]);
        self.shown = Some((self.layout.generation(), size));
        Ok(Image {
            width: size.0,
            height: size.1,
            bgr: model.bgr,
        })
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

    // shortcut: the AT-SPI element lookup arrives with screen-understanding, so every target is unknown.
    async fn context(&mut self, _at: Option<(f64, f64)>) -> Context {
        Context::default()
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
}
