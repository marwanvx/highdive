//! A scripted desktop shared by the tool and stream tests.
use crate::{desktop::Desktop, image::Image, run::Tools};
use highdive_core::action::{Authorized, Control, Effect, InputEvent, Open};
use highdive_desktop::{
    capture::filter::Rect as Bounds,
    coords::{Layout, ModelPoint, Rect, Stream},
    elements::Element,
    windows::Window,
};
use std::{
    io,
    sync::{Arc, Mutex},
};

/// A 640x360 logical window at (100, 50) shown to the model as 1280x720.
pub(crate) fn window(x: f64) -> Stream {
    Stream::new(Rect::new(x, 50., 640., 360.), (1280, 720)).unwrap()
}

#[derive(Clone, Default)]
pub(crate) struct Shared {
    pub layout: Arc<Mutex<Layout>>,
    pub events: Arc<Mutex<Vec<InputEvent>>>,
    pub approvals: Arc<Mutex<u32>>,
    /// What every input lands on; unknown by default.
    pub context: Arc<Mutex<highdive_core::action::Context>>,
    /// What the window currently offers as controls; `None` means the map is unavailable.
    pub elements: Arc<Mutex<Option<Vec<Element>>>>,
    /// The numbers the last frame was asked to draw.
    pub marks: Arc<Mutex<Vec<u32>>>,
    /// What would have been started; nothing real is launched in tests.
    pub opened: Arc<Mutex<Vec<Open>>>,
    /// Windows the fake window system lists, and the controls it was asked for. Real audio and
    /// players are never touched by tests.
    pub windows: Arc<Mutex<Vec<Window>>>,
    pub controls: Arc<Mutex<Vec<Control>>>,
    /// Blue channel of the right part of every frame: a test changes the "screen" by setting it.
    pub tint: Arc<Mutex<u8>>,
    /// Woken after every dispatch, so a test can hold the engine until an action has started.
    pub dispatched: Arc<tokio::sync::Notify>,
}

pub(crate) struct Fake {
    shared: Shared,
    shown: Option<u64>,
}

impl Desktop for Fake {
    async fn frame(&mut self, marks: Vec<(u32, Bounds)>) -> io::Result<Image> {
        *self.shared.marks.lock().unwrap() = marks.into_iter().map(|m| m.0).collect();
        let mut layout = self.shared.layout.lock().unwrap();
        layout.replace(vec![window(100.)]);
        self.shown = Some(layout.generation());
        let tint = *self.shared.tint.lock().unwrap();
        let bgr = (0..720u32)
            .flat_map(|y| {
                (0..1280u32).flat_map(move |x| [x as u8, y as u8, if x >= 600 { tint } else { 7 }])
            })
            .collect();
        Ok(Image {
            width: 1280,
            height: 720,
            bgr,
        })
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let shown = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let layout = self.shared.layout.lock().unwrap();
        Ok(layout.to_logical(&ModelPoint::new(shown, 0, x, y))?)
    }

    async fn context(&mut self, _: Option<(f64, f64)>) -> highdive_core::action::Context {
        self.shared.context.lock().unwrap().clone()
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        // evdev: l is 38, a is 30.
        match c {
            'l' => Ok(38),
            'a' => Ok(30),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        (self.shared.elements.lock().unwrap().clone())
            .ok_or_else(|| io::Error::other("no accessibility bus"))
    }

    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        Ok(self.shared.windows.lock().unwrap().clone())
    }

    async fn activate(&mut self, authorized: Authorized) -> io::Result<()> {
        let id = crate::desktop::focus_id(authorized)?;
        self.shared.controls.lock().unwrap().push(Control::Focus {
            app: String::new(),
            id,
        });
        Ok(())
    }

    async fn volume(&mut self, authorized: Authorized) -> io::Result<String> {
        let Effect::Control(c) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.controls.lock().unwrap().push(c);
        Ok("volume 30%".into())
    }

    async fn media(&mut self, authorized: Authorized) -> io::Result<String> {
        self.volume(authorized)
            .await
            .map(|_| "Playing: \"Song\"".into())
    }

    async fn launch(&mut self, authorized: Authorized) -> io::Result<()> {
        let Effect::Open(open) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.opened.lock().unwrap().push(open);
        Ok(())
    }

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<()> {
        let Effect::Input(event) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        self.shared.events.lock().unwrap().push(event);
        self.shared.dispatched.notify_one();
        Ok(())
    }
}

pub(crate) fn tools(approve: bool) -> (Tools<Fake>, Shared) {
    let shared = Shared::default();
    let counted = shared.approvals.clone();
    let desktop = Fake {
        shared: shared.clone(),
        shown: None,
    };
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/applications");
    let tools = Tools::new(desktop, move |_| {
        *counted.lock().unwrap() += 1;
        approve
    })
    .with_app_dirs(vec![fixtures]);
    (tools, shared)
}
