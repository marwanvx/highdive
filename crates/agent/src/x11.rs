//! Focused X11 window pixels and XTEST input.
use crate::serve::Link;
use crate::{
    desktop::{Desktop, drawing, focus_id, focused_elements},
    image::Image,
};
use highdive_core::{
    action::{Authorized, Context},
    task::TaskEvent,
};
use highdive_desktop::{
    adapters::Input,
    capture::filter::Rect,
    coords::{self, Stream},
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
    /// Where drawings go: the daemon shows them on the bar's Qt overlay.
    overlay: Option<Link>,
    /// Layout generation of the last frame.
    shown: Option<(u64, Rect)>,
    values: Values,
}

impl X11Desktop {
    pub fn new(x11: X11) -> Self {
        Self {
            x11,
            overlay: None,
            shown: None,
            values: Values::default(),
        }
    }
}

impl X11Desktop {
    /// Draw annotations on the Qt overlay through this task link.
    pub fn with_overlay(mut self, link: Link) -> Self {
        self.overlay = Some(link);
        self
    }

    async fn grab(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<((u64, Rect), Image)> {
        let (scene, model) = self.x11.capture_for_model(marks).await?;
        Ok((
            (scene.generation, scene.focused),
            Image {
                width: model.width,
                height: model.height,
                bgr: model.bgr,
            },
        ))
    }
}

impl Desktop for X11Desktop {
    async fn ocr(&mut self, area: crate::ocr::Area) -> Option<String> {
        use crate::ocr::{self, Area};
        if !highdive_voice::models::ocr_available() {
            return None;
        }
        let top = self
            .x11
            .toplevels()
            .ok()?
            .into_iter()
            .rev()
            .find(|t| t.focused)?;
        let area = match area {
            Area::Focused => Area::Element(self.values.field_bounds(&top).await?),
            other => other,
        };
        let ((_, crop), image) = self.grab(vec![]).await.ok()?;
        let logical = coords::Rect::new(
            crop.x.into(),
            crop.y.into(),
            image.width.into(),
            image.height.into(),
        );
        if !self.x11.toplevels().ok()?.contains(&top) {
            return None;
        }
        let field = ocr::crop(&image, area, logical, top.frame)?;
        drop(image);
        ocr::read(field).await
    }

    async fn frame(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<Image> {
        let (generation, image) = self.grab(marks).await?;
        self.shown = Some(generation);
        Ok(image)
    }

    async fn peek(&mut self) -> io::Result<Image> {
        Ok(self.grab(vec![]).await?.1)
    }

    async fn field_text(&mut self) -> io::Result<Option<String>> {
        self.values.focused().await
    }

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        // The root is the screen: global logical points are AT-SPI screen coordinates.
        self.values.at(Coords::Screen, x as i32, y as i32).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let (generation, crop) = self
            .shown
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        let current = self.x11.scene()?;
        if (generation, crop) != (current.generation, current.focused) {
            return Err(io::Error::other("focused window changed"));
        }
        let logical = coords::Rect::new(
            crop.x.into(),
            crop.y.into(),
            crop.width.into(),
            crop.height.into(),
        );
        Ok(Stream::new(logical, (crop.width as u32, crop.height as u32))?.to_logical(x, y)?)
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

    async fn annotate(&mut self, authorized: Authorized) -> io::Result<()> {
        let (shapes, seconds) = drawing(authorized)?;
        let link = (self.overlay.as_ref()).ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, "no overlay on this desktop")
        })?;
        link.event(TaskEvent::Annotate { shapes, seconds });
        Ok(())
    }

    async fn clear_annotations(&mut self) -> io::Result<()> {
        if let Some(link) = &self.overlay {
            link.event(TaskEvent::Annotate {
                shapes: vec![],
                seconds: 0,
            });
        }
        Ok(())
    }
}
