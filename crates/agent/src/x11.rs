//! Native X11 keeps root coordinates, but only visible focused-window pixels leave the desktop.
use crate::serve::Link;
use crate::{
    desktop::{Desktop, View, drawing, focus_id, focused_elements, operation},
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
        Element, Operability,
        atspi::{Coords, Values},
    },
    windows::Window,
    x11::X11,
};
use std::io;

pub struct FrameTarget {
    generation: u64,
    client: Option<u64>,
}

pub struct X11Desktop {
    x11: X11,
    /// Where drawings go: the daemon shows them on the bar's Qt overlay.
    overlay: Option<Link>,
    /// Layout generation and native client of the last frame.
    shown: Option<FrameTarget>,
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

    async fn grab(&mut self, model_target: bool) -> io::Result<(FrameTarget, Image)> {
        let layout = self.x11.layout()?;
        if layout.streams().len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "X11 frames need exactly one monitor",
            ));
        }
        let (generation, buffer) = (layout.generation(), layout.streams()[0].buffer);
        let mut scene = self.x11.model_scene(generation)?;
        let mut retries = 2;
        let frame = loop {
            let frame = self.x11.capture().await?;
            let after = self.x11.model_scene(generation)?;
            if scene == after {
                break frame;
            }
            if retries == 0 || scene.window != after.window || scene.focused != after.focused {
                return Err(io::Error::other(
                    "the focused window or its coverage changed during capture",
                ));
            }
            retries -= 1;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            scene = self.x11.model_scene(generation)?;
            if scene.window != after.window || scene.focused != after.focused {
                return Err(io::Error::other("focus changed while retrying the frame"));
            }
        };
        // The root may have been resized between the layout read and the capture.
        if self.x11.layout()?.generation() != generation
            || (u32::from(frame.width), u32::from(frame.height)) != buffer
        {
            return Err(io::Error::other(
                "the screen layout changed while capturing",
            ));
        }
        // A black canvas preserves root coordinates for input. Copy only the focused
        // area, so unrelated pixels never enter the candidate model image.
        let width = usize::from(frame.width);
        let height = usize::from(frame.height);
        let mut bgr = vec![0; width * height * 3];
        let f = scene.focused;
        let clamp_x = |x: i32| x.clamp(0, i32::from(frame.width)) as usize;
        let clamp_y = |y: i32| y.clamp(0, i32::from(frame.height)) as usize;
        let (left, right) = (clamp_x(f.x), clamp_x(f.x.saturating_add(f.width)));
        let (top, bottom) = (clamp_y(f.y), clamp_y(f.y.saturating_add(f.height)));
        if left >= right || top >= bottom {
            return Err(io::Error::other("empty focused window"));
        }
        for y in top..bottom {
            let (start, end) = (y * width + left, y * width + right);
            let pixels = frame.bgrx[start * 4..end * 4].as_chunks::<4>().0;
            for (dst, src) in bgr[start * 3..end * 3]
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(pixels)
            {
                dst.copy_from_slice(&src[..3]);
            }
        }
        for masks in [
            scene.overlays,
            scene.occluders,
            scene.notifications,
            scene.passwords,
        ] {
            blank(&mut bgr, width, &masks);
        }
        let image = Image {
            width: frame.width.into(),
            height: frame.height.into(),
            bgr,
        };
        let client = model_target
            .then(|| self.x11.focus_client(scene.window).ok())
            .flatten();
        Ok((FrameTarget { generation, client }, image))
    }
}

impl Desktop for X11Desktop {
    type FrameTarget = FrameTarget;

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

    async fn capture(&mut self, _marks: Vec<(u32, Rect)>) -> io::Result<(View, Self::FrameTarget)> {
        let (target, image) = self.grab(true).await?;
        Ok((image.into(), target))
    }

    async fn frame(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<View> {
        self.shown = None;
        let (view, target) = self.capture(marks).await?;
        self.show_frame(target);
        Ok(view)
    }

    async fn peek(&mut self) -> io::Result<Image> {
        Ok(self.grab(false).await?.1)
    }

    fn frame_window(target: &Self::FrameTarget) -> Option<u64> {
        target.client
    }

    fn clear_frame(&mut self) {
        self.shown = None;
    }

    async fn focused_window(&mut self) -> Option<u64> {
        self.x11.focused_id().ok()
    }

    fn show_frame(&mut self, target: Self::FrameTarget) {
        self.shown = Some(target);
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
            .x11
            .toplevels()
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

    async fn text_at(&mut self, (x, y): (f64, f64)) -> io::Result<Option<String>> {
        // The root is the screen: global logical points are AT-SPI screen coordinates.
        self.values.at(Coords::Screen, x as i32, y as i32).await
    }

    async fn locate(&mut self, x: f64, y: f64) -> io::Result<(f64, f64)> {
        let shown = self
            .shown
            .as_ref()
            .ok_or_else(|| io::Error::other("take a screenshot first"))?;
        if shown.client.is_some() && self.x11.focused_id().ok() != shown.client {
            return Err(io::Error::other(
                "the focused window is not the one in the screenshot: take a new one",
            ));
        }
        self.x11
            .root_point(&ModelPoint::new(shown.generation, 0, x, y))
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
        self.clear_frame();
        self.x11.activate(focus_id(authorized)?)
    }

    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        focused_elements(self.x11.toplevels()?).await
    }

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        Ok(highdive_desktop::x11::pointer_position())
    }

    async fn operability(&mut self, element: &Element) -> Operability {
        self.values.operability(element).await
    }

    async fn operate(&mut self, authorized: Authorized, element: &Element) -> io::Result<()> {
        operation(&mut self.values, authorized, element).await
    }

    async fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> io::Result<Option<highdive_desktop::adapters::HeldButton>> {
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
