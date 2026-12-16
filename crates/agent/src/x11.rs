//! The X11 desktop: root pixels and XTEST input. A single monitor only, because the model image
//! is the whole root.
use crate::{
    desktop::{Desktop, focus_id, focused_elements},
    image::Image,
};
use highdive_core::action::{Authorized, Context};
use highdive_desktop::{
    adapters::{Capture, Input},
    capture::filter::Rect,
    coords::ModelPoint,
    elements::{
        Element,
        atspi::{Coords, Values},
    },
    windows::Window,
    x11::X11,
};
use std::io;

pub struct X11Desktop {
    x11: X11,
    /// Layout generation of the last frame.
    shown: Option<u64>,
    values: Values,
}

impl X11Desktop {
    pub fn new(x11: X11) -> Self {
        Self {
            x11,
            shown: None,
            values: Values::default(),
        }
    }
}

impl X11Desktop {
    // shortcut: no numbers on X11 frames (the whole root is sent unfiltered), upgrade with the X11 scene filter.
    async fn grab(&mut self) -> io::Result<(u64, Image)> {
        let layout = self.x11.layout()?;
        if layout.streams().len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "X11 frames need exactly one monitor",
            ));
        }
        let (generation, buffer) = (layout.generation(), layout.streams()[0].buffer);
        let frame = self.x11.capture().await?;
        // The root may have been resized between the layout read and the capture.
        if self.x11.layout()?.generation() != generation
            || (u32::from(frame.width), u32::from(frame.height)) != buffer
        {
            return Err(io::Error::other(
                "the screen layout changed while capturing",
            ));
        }
        let bgr = frame
            .bgrx
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let image = Image {
            width: frame.width.into(),
            height: frame.height.into(),
            bgr,
        };
        Ok((generation, image))
    }
}

impl Desktop for X11Desktop {
    async fn frame(&mut self, _marks: Vec<(u32, Rect)>) -> io::Result<Image> {
        let (generation, image) = self.grab().await?;
        self.shown = Some(generation);
        Ok(image)
    }

    async fn peek(&mut self) -> io::Result<Image> {
        Ok(self.grab().await?.1)
    }

    async fn field_text(&mut self) -> io::Result<Option<String>> {
        self.values.focused().await
    }

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        // The root is the screen: global logical points are AT-SPI screen coordinates.
        self.values.at(Coords::Screen, x as i32, y as i32).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let generation = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        self.x11.root_point(&ModelPoint::new(generation, 0, x, y))
    }

    // shortcut: no accessibility source on bare X11 yet, so every target is unknown.
    async fn context(&mut self, _at: Option<(f64, f64)>) -> Context {
        Context::default()
    }

    fn key_code(&mut self, c: char) -> io::Result<u32> {
        self.x11.key_code(c)
    }

    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        self.x11.windows()
    }

    async fn activate(&mut self, authorized: Authorized) -> io::Result<()> {
        self.x11.activate(focus_id(authorized)?)
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        focused_elements(self.x11.toplevels()?).await
    }

    async fn dispatch(&mut self, authorized: Authorized) -> io::Result<()> {
        self.x11.dispatch(authorized).await
    }
}
