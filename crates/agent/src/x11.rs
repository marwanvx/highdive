//! The X11 desktop: root pixels and XTEST input. A single monitor only, because the model image
//! is the whole root.
use crate::serve::Link;
use crate::{
    desktop::{Desktop, drawing, focus_id, focused_elements},
    image::Image,
};
use highdive_core::{
    action::{Authorized, Context},
    overlay,
    task::TaskEvent,
};
use highdive_desktop::{
    adapters::{Capture, Input},
    capture::filter::{Rect, blank},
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
    /// Where drawings go: the daemon shows them on the bar's Qt overlay.
    overlay: Option<Link>,
    /// Layout generation of the last frame.
    shown: Option<u64>,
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
        let mut bgr: Vec<u8> = frame
            .bgrx
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        // The bar, its buttons and the overlay never reach a model; failing to list them fails the frame.
        blank(&mut bgr, frame.width.into(), &self.x11.own_windows()?);
        let image = Image {
            width: frame.width.into(),
            height: frame.height.into(),
            bgr,
        };
        Ok((generation, image))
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
        let image = self.peek().await.ok()?;
        let logical =
            highdive_desktop::coords::Rect::new(0., 0., image.width.into(), image.height.into());
        if !self.x11.toplevels().ok()?.contains(&top) {
            return None;
        }
        let field = ocr::crop(&image, area, logical, top.frame)?;
        drop(image);
        ocr::read(field).await
    }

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

    async fn context(&mut self, _at: Option<(f64, f64)>) -> Context {
        self.x11
            .focused_id()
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
        if let Ok(tops) = self.x11.toplevels()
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
        let (mut shapes, seconds) = drawing(authorized)?;
        // The union of the monitors is the screen the overlay window may cover.
        let layout = self.x11.layout()?;
        let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for s in layout.streams() {
            let r = s.logical;
            (left, top) = (left.min(r.x), top.min(r.y));
            (right, bottom) = (right.max(r.x + r.w), bottom.max(r.y + r.h));
        }
        let screen = (
            left as i32,
            top as i32,
            (right - left) as i32,
            (bottom - top) as i32,
        );
        overlay::fit(&mut shapes, screen).map_err(io::Error::other)?;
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
