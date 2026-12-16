//! A scripted desktop shared by the tool and stream tests.
use crate::{desktop::Desktop, image::Image, run::Tools};
use highdive_core::action::{Authorized, Effect, InputEvent};
use highdive_desktop::coords::{Layout, ModelPoint, Rect, Stream};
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
    /// Woken after every dispatch, so a test can hold the engine until an action has started.
    pub dispatched: Arc<tokio::sync::Notify>,
    /// Shown on screen: input changes it unless `inert`, so verification has something to see.
    pub screen: Arc<Mutex<u8>>,
    pub inert: Arc<Mutex<bool>>,
    /// An editable field that typing appends to; None means the field exposes no text.
    pub field: Arc<Mutex<Option<String>>>,
    /// Positions of typed characters the field loses.
    pub lose: Arc<Mutex<Vec<usize>>>,
    /// The accessibility text under any point, and the last point asked about.
    pub under: Arc<Mutex<Option<String>>>,
    pub asked: Arc<Mutex<Option<(f64, f64)>>>,
}

pub(crate) struct Fake {
    shared: Shared,
    shown: Option<u64>,
}

impl Desktop for Fake {
    async fn frame(&mut self) -> io::Result<Image> {
        {
            let mut layout = self.shared.layout.lock().unwrap();
            layout.replace(vec![window(100.)]);
            self.shown = Some(layout.generation());
        }
        self.peek().await
    }

    async fn peek(&mut self) -> io::Result<Image> {
        let blue = 7u8.wrapping_add(self.shared.screen.lock().unwrap().wrapping_mul(50));
        let bgr = (0..720u32)
            .flat_map(|y| (0..1280u32).flat_map(move |x| [x as u8, y as u8, blue]))
            .collect();
        Ok(Image {
            width: 1280,
            height: 720,
            bgr,
        })
    }

    async fn field_text(&mut self) -> io::Result<Option<String>> {
        Ok(self.shared.field.lock().unwrap().clone())
    }

    async fn text_at(&mut self, at: (f64, f64)) -> io::Result<Option<String>> {
        *self.shared.asked.lock().unwrap() = Some(at);
        Ok(self.shared.under.lock().unwrap().clone())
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

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<()> {
        let Effect::Input(event) = authorized.into_action().effect else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        if let (InputEvent::Text(t), Some(field)) =
            (&event, &mut *self.shared.field.lock().unwrap())
        {
            let lose = self.shared.lose.lock().unwrap();
            let kept = t
                .text
                .chars()
                .enumerate()
                .filter(|(i, _)| !lose.contains(i));
            field.extend(kept.map(|(_, c)| c));
        }
        if !*self.shared.inert.lock().unwrap() {
            let mut screen = self.shared.screen.lock().unwrap();
            *screen = screen.wrapping_add(1);
        }
        self.shared.events.lock().unwrap().push(event);
        self.shared.dispatched.notify_one();
        Ok(())
    }
}

pub(crate) fn desktop() -> (Fake, Shared) {
    let shared = Shared::default();
    let fake = Fake {
        shared: shared.clone(),
        shown: None,
    };
    (fake, shared)
}

pub(crate) fn tools(approve: bool) -> (Tools<Fake>, Shared) {
    let (desktop, shared) = desktop();
    let counted = shared.approvals.clone();
    let tools = Tools::new(desktop, move |_| {
        *counted.lock().unwrap() += 1;
        approve
    });
    (tools, shared)
}
