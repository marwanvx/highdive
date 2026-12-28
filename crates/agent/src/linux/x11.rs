//! Native X11 keeps root coordinates, but only visible focused-window pixels leave the desktop.
use crate::serve::Link;
use crate::{
    desktop::{Desktop, Screens, Trail, View, drawing, focus_id, pixels, pointing, uncovered},
    image::Image,
    linux::elements::{
        field_toplevel, focused_elements, operation, pointed_toplevel, set_value, users_toplevel,
    },
};
use highdive_core::{
    action::{Authorized, Context},
    overlay::{self, Cue},
    task::TaskEvent,
};
use highdive_desktop::{
    adapters::{Capture, Input},
    capture::filter::{Rect, blank, denied},
    coords::{self, Limit, Stream},
    elements::{
        Element, Operability, Outcome,
        atspi::{Coords, Values},
    },
    open_windows::Window,
    x11::X11,
};
use std::io;

#[derive(Clone)]
pub struct FrameTarget {
    generation: u64,
    client: Option<u64>,
    /// Where the window was, and Highdive's own windows that were masked in the frame.
    focused: Rect,
    overlays: Vec<Rect>,
    /// The part of the window on the monitors, in root pixels: model points map back through it.
    stream: Stream,
}

pub struct X11Desktop {
    x11: X11,
    /// Where drawings go: the daemon shows them on the bar's Qt overlay.
    overlay: Option<Link>,
    pointer: Trail,
    shown: Option<FrameTarget>,
    values: Values,
    pub limit: Option<Limit>,
}

impl X11Desktop {
    pub fn new(x11: X11) -> Self {
        Self {
            x11,
            overlay: None,
            pointer: Trail::default(),
            shown: None,
            values: Values::default(),
            limit: None,
        }
    }
}

impl X11Desktop {
    pub fn with_overlay(mut self, link: Link) -> Self {
        self.overlay = Some(link);
        self
    }

    fn cue(&mut self, cue: Cue) {
        self.pointer.cue(cue);
        if let Some(link) = &self.overlay {
            link.event(TaskEvent::Pointer { cue });
        }
    }

    async fn grab(&mut self, model_target: bool) -> io::Result<(FrameTarget, Image)> {
        self.pointer.settle().await;
        let generation = self.x11.layout()?.generation();
        let mut scene = self.x11.model_scene(generation)?;
        // The focused window is the frame, so that no part of the picture is spent on black.
        let f = scene.focused;
        let area = coords::Rect::new(f.x.into(), f.y.into(), f.width.into(), f.height.into());
        let stream = self.x11.layout()?.root_region(area)?.fitted(self.limit);
        let mut retries = 2;
        let frame = loop {
            let frame = self.x11.capture().await?;
            let mut after = self.x11.model_scene(generation)?;
            // Ours may move while the frame is taken, as our pointer does: both places are masked.
            let now = std::mem::replace(&mut after.overlays, scene.overlays.clone());
            if scene == after {
                scene.overlays.extend(now);
                break frame;
            }
            if retries == 0 || scene.window != after.window || scene.focused != after.focused {
                return Err(denied("changed_occluders"));
            }
            retries -= 1;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            scene = self.x11.model_scene(generation)?;
            if scene.window != after.window || scene.focused != after.focused {
                return Err(denied("changed_window"));
            }
        };
        // The root may have been resized or a monitor moved between the layout read and the capture.
        let (origin, size) = (
            (stream.logical.x as i32, stream.logical.y as i32),
            stream.buffer,
        );
        if self.x11.layout()?.generation() != generation
            || i64::from(origin.0) + i64::from(size.0) > i64::from(frame.width)
            || i64::from(origin.1) + i64::from(size.1) > i64::from(frame.height)
        {
            return Err(denied("changed_transform"));
        }
        // Copy only the focused area, so unrelated pixels never enter the candidate model image.
        let (width, height) = (size.0 as usize, size.1 as usize);
        let mut bgr = vec![0; width * height * 3];
        let f = scene.focused;
        let clamp_x = |x: i32| (x - origin.0).clamp(0, size.0 as i32) as usize;
        let clamp_y = |y: i32| (y - origin.1).clamp(0, size.1 as i32) as usize;
        let (left, right) = (clamp_x(f.x), clamp_x(f.x.saturating_add(f.width)));
        let (top, bottom) = (clamp_y(f.y), clamp_y(f.y.saturating_add(f.height)));
        if left >= right || top >= bottom {
            return Err(denied("crop_empty"));
        }
        let stride = usize::from(frame.width);
        for y in top..bottom {
            let from = (y + origin.1 as usize) * stride + origin.0 as usize;
            let (start, end) = (y * width + left, y * width + right);
            highdive_desktop::capture::bgrx_to_bgr(
                &frame.bgrx[(from + left) * 4..(from + right) * 4],
                &mut bgr[start * 3..end * 3],
            );
        }
        // Masks are in root pixels; the canvas starts at the box.
        let moved = |masks: Vec<Rect>| -> Vec<Rect> {
            masks
                .into_iter()
                .map(|m| Rect {
                    x: m.x.saturating_sub(origin.0),
                    y: m.y.saturating_sub(origin.1),
                    ..m
                })
                .collect()
        };
        let overlays = scene.overlays.clone();
        if !model_target {
            scene.overlays.extend(self.pointer.masks());
        }
        for masks in [
            scene.overlays,
            scene.occluders,
            scene.notifications,
            scene.passwords,
        ] {
            blank(&mut bgr, width, &moved(masks));
        }
        let image = Image {
            width: size.0,
            height: size.1,
            bgr,
        };
        let client = model_target
            .then(|| self.x11.focus_client(scene.window).ok())
            .flatten();
        Ok((
            FrameTarget {
                generation,
                client,
                focused: f,
                overlays,
                stream,
            },
            image,
        ))
    }
}

impl X11Desktop {
    /// Refuse a point once the window moved, or something that is not its own has come over it.
    fn reachable(&mut self, x: f64, y: f64) -> io::Result<()> {
        let generation = self.x11.layout()?.generation();
        let mut scene = self.x11.model_scene(generation)?;
        if self
            .shown
            .as_ref()
            .is_some_and(|s| s.focused != scene.focused)
        {
            return Err(io::Error::other(
                "the window moved since the screenshot: take a new one",
            ));
        }
        // Our windows are among the siblings above too; only those the frame showed count.
        scene.occluders.retain(|r| !scene.overlays.contains(r));
        let seen = self.shown.as_ref().map_or(&[][..], |s| &s.overlays);
        uncovered(&scene, seen, x, y)
    }
}

impl Desktop for X11Desktop {
    type FrameTarget = FrameTarget;

    async fn can_read(&mut self) -> bool {
        crate::ocr::has_language().await
    }

    async fn ocr(&mut self, area: crate::ocr::Area) -> Option<String> {
        use crate::ocr::{self, Area};
        if !self.can_read().await {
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
        let (target, image) = self.grab(true).await.ok()?;
        let area = area.on_buffer(&target.stream);
        let logical = target.stream.logical;
        if !self.x11.toplevels().ok()?.contains(&top) {
            return None;
        }
        let field = ocr::crop(&image, area, logical, top.frame)?;
        drop(image);
        ocr::read(field).await
    }

    async fn capture(&mut self, _marks: Vec<(u32, Rect)>) -> io::Result<(View, Self::FrameTarget)> {
        let (target, image) = self.grab(true).await?;
        let view = View::fitted(image, None, target.stream.model, true)?;
        Ok((view, target))
    }

    async fn frame(&mut self, marks: Vec<(u32, Rect)>) -> io::Result<View> {
        self.shown = None;
        let (view, target) = self.capture(marks).await?;
        self.show_frame(target);
        Ok(view)
    }

    async fn draw_pointer(&mut self, authorized: Authorized) -> io::Result<()> {
        let cue = pointing(authorized)?;
        // Without a compositor the pointer's window would be a black box over what it points at.
        if self.x11.composited() {
            self.cue(cue);
        }
        Ok(())
    }

    async fn hide_pointer(&mut self, hidden: bool) {
        self.cue(Cue::Hide { on: hidden });
    }

    async fn remove_pointer(&mut self) {
        self.cue(Cue::Gone);
    }

    async fn peek(&mut self) -> io::Result<Image> {
        let (target, image) = self.grab(false).await?;
        Ok(View::fitted(image, None, target.stream.model, false)?.image)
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

    async fn own_focus(&mut self) -> bool {
        self.x11.toplevels().ok().is_some_and(|all| {
            all.iter()
                .any(|t| t.focused && t.pid.is_some_and(highdive_core::is_client))
        })
    }

    fn screens(&mut self) -> Option<Screens> {
        let window = self.shown.as_ref()?.focused;
        let monitors = self.x11.layout().ok()?.streams();
        Some((monitors.iter().map(|m| pixels(m.logical)).collect(), window))
    }

    fn show_frame(&mut self, target: Self::FrameTarget) {
        self.shown = Some(target);
    }

    async fn focused_control(&mut self, _window: u64) -> Option<highdive_core::action::Element> {
        let top = users_toplevel(self.x11.toplevels().ok()?, highdive_core::is_client)?;
        self.values.focused_control(&top).await
    }

    async fn selected_text(&mut self, _window: u64) -> Option<(String, bool)> {
        let top = users_toplevel(self.x11.toplevels().ok()?, highdive_core::is_client)?;
        self.values.selected_text(&top).await
    }

    async fn field_text(
        &mut self,
        query: highdive_desktop::elements::FieldQuery<'_>,
    ) -> io::Result<Option<highdive_desktop::elements::FieldSample>> {
        use highdive_desktop::elements::FieldQuery;
        if matches!(query, FieldQuery::After(None)) {
            return self.values.focused(None, query).await;
        }
        let id = self.focused_window().await;
        if let FieldQuery::After(Some(target)) = query
            && id != Some(target.window())
        {
            return Ok(None);
        }
        let top = self.x11.toplevels().ok().and_then(field_toplevel);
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
        // A moved or unplugged monitor invalidates the point; root pixels are the logical unit.
        if self.x11.layout()?.generation() != shown.generation {
            return Err(io::Error::other(
                "the screen layout changed: take a new screenshot",
            ));
        }
        let (x, y) = shown.stream.to_logical(x, y)?;
        self.reachable(x, y)?;
        Ok((x, y))
    }

    async fn context(&mut self, at: Option<(f64, f64)>) -> Context {
        // Also for element ids, which never pass through `locate`.
        if let Some((x, y)) = at
            && self.reachable(x, y).is_err()
        {
            return Context::default();
        }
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
            && let Some(top) = pointed_toplevel(&tops, at)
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
        focused_elements(&mut self.values, self.x11.toplevels()?).await
    }

    async fn pointer_position(&self) -> io::Result<Option<(f64, f64)>> {
        Ok(highdive_desktop::x11::pointer_position())
    }

    async fn operability(&mut self, element: &Element) -> Operability {
        self.values.operability(element).await
    }

    async fn set(&mut self, authorized: Authorized, element: &Element) -> Outcome {
        set_value(&mut self.values, authorized, element).await
    }

    async fn operate(&mut self, authorized: Authorized, element: &Element) -> io::Result<()> {
        operation(&mut self.values, authorized, element).await
    }

    async fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> io::Result<Option<highdive_desktop::adapters::HeldButton>> {
        // A wait for the user's mouse button ends with Stop.
        let supervisor = self.overlay.as_ref().map(|link| link.supervisor.clone());
        let stopped = async {
            match supervisor {
                Some(supervisor) => supervisor.stopped().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            () = stopped => Err(io::Error::other("stopped by the user")),
            sent = self.x11.dispatch(authorized) => sent,
        }
    }

    async fn release_pointer(&mut self) {
        self.x11.release_pointer();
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
