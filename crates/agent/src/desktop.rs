//! What the tools need from a desktop. Coordinates and frames are the backend's job, so the model
//! only ever sees points of the last image it was given.
use crate::{image::Image, tools::Region};
use highdive_core::{
    action::{Authorized, Context, Control, Display, Effect},
    overlay::{Cue, POINTER_BOX, Shape},
};
use highdive_desktop::{
    capture::filter::{Rect, Rotation, Scene, Transform},
    coords,
    elements::{Element, FieldQuery, FieldSample, Operability, Outcome},
    open_windows::Window,
};
use std::{io, time::Duration};

/// The monitors, and a rectangle of the focused window among them, in one coordinate space.
pub type Screens = (Vec<Rect>, Rect);

pub struct View {
    pub image: Image,
    /// Same capture and masks, without the accessibility marks drawn for the model, to compare with
    /// later frames. Its pixels are picked, not blended, when `image` was shrunk.
    pub unmarked: Option<Image>,
    /// The unmarked capture at full size, when `image` was shrunk to what the model sees.
    pub full: Option<Image>,
}

impl From<Image> for View {
    fn from(image: Image) -> Self {
        Self {
            image,
            unmarked: None,
            full: None,
        }
    }
}

impl View {
    /// The capture at the model's size, shrunk here when the frame is larger. A frame that is not
    /// `sent` is only compared with others: its pixels are picked, not blended, which is far cheaper.
    pub(crate) fn fitted(
        image: Image,
        unmarked: Option<Image>,
        model: (u32, u32),
        sent: bool,
    ) -> io::Result<Self> {
        if (image.width, image.height) == model {
            return Ok(Self {
                image,
                unmarked,
                full: None,
            });
        }
        if !sent {
            return Ok(image.sized(model, false)?.into());
        }
        let small = image.sized(model, true)?;
        let full = unmarked.unwrap_or(image);
        Ok(Self {
            image: small,
            unmarked: Some(full.sized(model, false)?),
            full: Some(full),
        })
    }

    pub(crate) fn ordinary(&self) -> &Image {
        self.unmarked.as_ref().unwrap_or(&self.image)
    }

    /// A region given in the model's picture, cut from the full capture.
    pub(crate) fn zoom(&self, region: &Region) -> Option<Image> {
        match &self.full {
            Some(full) => {
                full.crop(&region.scaled(f64::from(full.width) / f64::from(self.image.width)))
            }
            None => self.ordinary().crop(region),
        }
    }
}

fn inside(rects: &[Rect], x: f64, y: f64) -> impl Iterator<Item = &Rect> {
    rects.iter().filter(move |r| {
        (f64::from(r.x)..f64::from(r.x) + f64::from(r.width)).contains(&x)
            && (f64::from(r.y)..f64::from(r.y) + f64::from(r.height)).contains(&y)
    })
}

/// Refuses a point that hides from the model: under a notification or another window now, or under
/// a drawing or the bar when it was already up (`seen`) in the last frame and still is. A new
/// screenshot cannot help with the second, so the two say different things.
pub(crate) fn uncovered(scene: &Scene, seen: &[Rect], x: f64, y: f64) -> io::Result<()> {
    if inside(&scene.notifications, x, y)
        .chain(inside(&scene.occluders, x, y))
        .next()
        .is_some()
    {
        return Err(io::Error::other(
            "another window or a notification is over that point: take a new screenshot",
        ));
    }
    if inside(&scene.overlays, x, y).any(|o| seen.contains(o)) {
        return Err(io::Error::other(
            "Highdive's own bar or drawing is over that point: scroll, or use the keyboard or the control's name",
        ));
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Shown {
    pub(crate) generation: u64,
    pub(crate) size: (u32, u32),
    pub(crate) window: u64,
    pub(crate) extent: (f64, f64),
    /// Drawings that were already up when this frame was taken: they are masked in it, so the
    /// model never saw the pixels under them. A drawing made afterwards (Highdive's pointer) is
    /// not here, and input goes through it to the pixels the model did see.
    pub(crate) overlays: Vec<Rect>,
}

impl Shown {
    /// Points of the frame are valid only for the window it showed, at the size it had.
    pub(crate) fn check(&self, scene: &Scene) -> io::Result<()> {
        let now = (
            f64::from(scene.focused.width),
            f64::from(scene.focused.height),
        );
        if scene.window != self.window || now != self.extent {
            return Err(io::Error::other(
                "the focused window is not the one in the screenshot: take a new one",
            ));
        }
        Ok(())
    }

    pub(crate) fn covered(shown: Option<&Self>, scene: &Scene, x: f64, y: f64) -> bool {
        uncovered(scene, shown.map_or(&[], |shown| &shown.overlays), x, y).is_err()
    }

    /// The focused window for input at `at`: none when the point lies under a pop-up, a
    /// notification or a drawing the model never saw.
    pub(crate) fn reachable(
        shown: Option<&Shown>,
        focused: io::Result<u64>,
        scene: io::Result<Scene>,
        at: Option<(f64, f64)>,
    ) -> io::Result<u64> {
        if let Some((x, y)) = at
            && !scene.is_ok_and(|s| !Shown::covered(shown, &s, x, y))
        {
            return Err(io::Error::other("the point is covered"));
        }
        focused
    }

    /// Input whose point came from `shown` has no identified window unless that window is still focused.
    pub(crate) fn context(shown: Option<&Self>, focused: io::Result<u64>) -> Context {
        match (focused, shown) {
            (Ok(id), Some(shown)) if shown.window != id => Context::default(),
            (Ok(id), _) => Context::focused(id),
            (Err(_), _) => Context::default(),
        }
    }
}

/// A stream's place on the desktop in the whole units the system gave it in.
pub(crate) fn pixels(r: coords::Rect) -> Rect {
    Rect {
        x: r.x as i32,
        y: r.y as i32,
        width: r.w as i32,
        height: r.h as i32,
    }
}

/// The focused window as a stream of its own, so model pixels map to logical points by the shared
/// transform: the part of it on the monitor (the only part the frame holds), turned the way the
/// monitor's buffer is.
pub(crate) fn window(
    transform: Transform,
    focused: Rect,
    size: (u32, u32),
) -> io::Result<coords::Stream> {
    use coords::Rotation as Turn;
    let m = transform.logical;
    let (left, top) = (focused.x.max(m.x), focused.y.max(m.y));
    let right = focused
        .x
        .saturating_add(focused.width)
        .min(m.x.saturating_add(m.width));
    let bottom = focused
        .y
        .saturating_add(focused.height)
        .min(m.y.saturating_add(m.height));
    if right <= left || bottom <= top {
        return Err(io::Error::other(
            "the focused window is not on this monitor",
        ));
    }
    let logical = coords::Rect::new(
        left.into(),
        top.into(),
        f64::from(right) - f64::from(left),
        f64::from(bottom) - f64::from(top),
    );
    let rotation = match transform.rotation {
        Rotation::Upright => Turn::None,
        Rotation::Clockwise => Turn::Cw90,
        Rotation::Half => Turn::Cw180,
        Rotation::CounterClockwise => Turn::Cw270,
    };
    Ok(coords::Stream {
        rotation,
        ..coords::Stream::new(logical, size)?
    })
}

#[derive(Clone)]
pub struct FrameTarget {
    pub(crate) stream: coords::Stream,
    /// The whole focused window, which may reach past the monitor the stream covers.
    pub(crate) extent: (f64, f64),
    pub(crate) window: u64,
    pub(crate) overlays: Vec<Rect>,
}

pub trait Desktop: Send {
    /// What maps the points of one picture; kept while a live model may still aim on it.
    type FrameTarget: Send + Clone + 'static;

    fn pointer_position(&self) -> impl Future<Output = io::Result<Option<(f64, f64)>>> + Send {
        async { Ok(None) }
    }

    /// Non-mutating readiness check before handing a task or more data to a model.
    fn ready(&mut self) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }

    /// Refuse new effects immediately after a mandatory backend reports loss.
    fn check_available(&self) -> io::Result<()> {
        Ok(())
    }

    fn clipboard(
        &mut self,
        authorized: Authorized,
    ) -> impl Future<Output = io::Result<String>> + Send {
        crate::clipboard::access(authorized)
    }
    /// Whether OCR has data for a language here: without it [`ocr`](Self::ocr) reads nothing.
    fn can_read(&mut self) -> impl Future<Output = bool> + Send {
        async { true }
    }
    /// Recognize only the requested crop, without changing the model’s coordinate reference.
    fn ocr(&mut self, _area: crate::ocr::Area) -> impl Future<Output = Option<String>> + Send {
        async { None }
    }
    /// A fresh, filtered image and its coordinate reference, without changing what points target.
    /// `marks` are element numbers to draw on the model's copy.
    fn capture(
        &mut self,
        marks: Vec<(u32, Rect)>,
    ) -> impl Future<Output = io::Result<(View, Self::FrameTarget)>> + Send;
    /// A capture that is immediately returned to the model.
    fn frame(&mut self, marks: Vec<(u32, Rect)>) -> impl Future<Output = io::Result<View>> + Send {
        async move {
            let (view, target) = self.capture(marks).await?;
            self.show_frame(target);
            Ok(view)
        }
    }
    /// Native top-level identity of the exact protected snapshot, not whichever app is active later.
    fn frame_window(_target: &Self::FrameTarget) -> Option<u64> {
        None
    }
    /// Reset request-scoped backend state, where the backend keeps its own view reference.
    fn begin_request(&mut self) {}
    /// Forget the model's old coordinates before attempting a window transition.
    fn clear_frame(&mut self) {}
    /// Don't restore our own UI's last window between a window transition and its first frame.
    fn set_focus_handoff(&mut self, _active: bool) {}
    /// The control of `window`, the one the picture shows, that has the keyboard: the application's
    /// role and name for it, never its value. None when it cannot say, and always for our own windows.
    fn focused_control(
        &mut self,
        _window: u64,
    ) -> impl Future<Output = Option<highdive_core::action::Element>> + Send {
        async { None }
    }
    /// The text selected where the keyboard is in `window`, and whether there is more than was read.
    /// Never from a password field or our own windows.
    fn selected_text(
        &mut self,
        _window: u64,
    ) -> impl Future<Output = Option<(String, bool)>> + Send {
        async { None }
    }
    /// A focus read that never tries to restore an older window.
    fn focused_window(&mut self) -> impl Future<Output = Option<u64>> + Send {
        async { self.context(None).await.window.map(|window| window.id) }
    }
    /// Whether a window of Highdive's own has the keyboard, as it can for a moment after a request
    /// typed in the bar.
    fn own_focus(&mut self) -> impl Future<Output = bool> + Send {
        async { false }
    }
    /// The window as the last shown frame had it. None before a frame, or where the system does not
    /// say.
    fn screens(&mut self) -> Option<Screens> {
        None
    }
    /// Make future points refer to the frame being returned to the model.
    fn show_frame(&mut self, target: Self::FrameTarget);
    /// Compare pixels without re-aiming points chosen on the last shown frame. Never shared: it may
    /// show password fields.
    fn peek(&mut self) -> impl Future<Output = io::Result<Image>> + Send {
        async { self.capture(vec![]).await.map(|(view, _)| view.image) }
    }
    /// The accessibility value of the focused editable field, never a password field.
    /// Unscoped or partial values cannot prove an exact text edit.
    fn field_text(
        &mut self,
        _query: FieldQuery<'_>,
    ) -> impl Future<Output = io::Result<Option<FieldSample>>> + Send {
        async { Ok(None) }
    }
    /// Before an input: start noting what the applications announce about it.
    fn listen(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// After an input: where the keyboard focus went, or which field got the text, in words for the
    /// model. None when the application did not say. Never names a password field.
    fn heard(&mut self, _typing: bool) -> impl Future<Output = Option<String>> + Send {
        async { None }
    }
    /// The accessibility text of the smallest text element at this global logical point. None when
    /// the element exposes no text. A password field must return PermissionDenied.
    fn text_at(
        &mut self,
        _at: (f64, f64),
    ) -> impl Future<Output = io::Result<Option<String>>> + Send {
        async { Ok(None) }
    }
    /// Global logical position of a point of the last frame. Fails when the layout, focus or
    /// window moved since that frame, or when the point is outside it.
    fn locate(&mut self, x: f64, y: f64) -> impl Future<Output = io::Result<(f64, f64)>> + Send;
    /// What an input at this global logical point lands on (None: the focused element), from the
    /// accessibility tree and window manager. Missing window identity blocks all input.
    /// Missing element metadata still allows ordinary keys in an identified window.
    fn context(&mut self, at: Option<(f64, f64)>) -> impl Future<Output = Context> + Send;
    /// Only clicks and keyboard input need the accessibility lookup, never the steps of a drag.
    fn input_context(&mut self, at: Option<(f64, f64)>) -> impl Future<Output = Context> + Send {
        self.context(at)
    }
    /// The evdev key that types this character under the keymap in effect now.
    fn key_code(&mut self, c: char) -> io::Result<u32>;
    /// Controls of the focused window in global logical coordinates, for element ids.
    fn elements(&mut self) -> impl Future<Output = io::Result<Vec<Element>>> + Send;
    /// How an element of the map can be operated without moving the pointer, read from what it
    /// exposes now (accessibility on Linux; another backend answers the same way). The default is
    /// nothing, so every input to the element goes through the pointer.
    fn operability(&mut self, _element: &Element) -> impl Future<Output = Operability> + Send {
        async { Operability::default() }
    }
    /// Perform an authorized left click or text insert on the element through what
    /// `operability` reported, never the pointer. Refuses an element that is no longer what the map showed.
    fn operate(
        &mut self,
        _authorized: Authorized,
        _element: &Element,
    ) -> impl Future<Output = io::Result<()>> + Send {
        async { Err(io::ErrorKind::Unsupported.into()) }
    }
    /// Perform an authorized [`ElementOp`](highdive_core::action::ElementOp) and say what reading
    /// the element back shows.
    fn set(
        &mut self,
        _authorized: Authorized,
        _element: &Element,
    ) -> impl Future<Output = Outcome> + Send {
        async { Outcome::NotSent(io::ErrorKind::Unsupported.into()) }
    }
    /// The agent is done using the pointer: give it back to the user where the backend can.
    fn release_pointer(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// The user answered a question of ours: what they did to answer is not taking over.
    fn acknowledge(&mut self) {}
    /// Show Highdive's own pointer at the authorized spot, without waiting for it to get there.
    /// A desktop with no overlay shows none.
    fn draw_pointer(
        &mut self,
        _authorized: Authorized,
    ) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
    /// Keep Highdive's pointer out of sight while a picture is taken for the model, and bring it back.
    fn hide_pointer(&mut self, _hidden: bool) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// The task ended, stopped or waits for the user: take Highdive's pointer down.
    fn remove_pointer(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Only the executor can mint the authorization.
    fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> impl Future<Output = io::Result<Option<highdive_desktop::adapters::HeldButton>>> + Send;
    /// Switchable windows, most recently used first.
    fn windows(&mut self) -> impl Future<Output = io::Result<Vec<Window>>> + Send;
    fn activate(&mut self, authorized: Authorized) -> impl Future<Output = io::Result<()>> + Send;
    /// Change the system volume as authorized; the answer says the level now. The same on every
    /// backend of a system.
    fn volume(
        &mut self,
        authorized: Authorized,
    ) -> impl Future<Output = io::Result<String>> + Send {
        crate::control::volume(authorized)
    }
    /// Send an authorized media control to the player; the answer says what it does now.
    fn media(&mut self, authorized: Authorized) -> impl Future<Output = io::Result<String>> + Send {
        crate::control::media(authorized)
    }
    /// Draw the shapes (global logical pixels) on the overlay for `seconds`, replacing an earlier
    /// drawing. The overlay is never in a model frame. A desktop with no overlay refuses.
    fn annotate(&mut self, _authorized: Authorized) -> impl Future<Output = io::Result<()>> + Send {
        async {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this desktop has no overlay",
            ))
        }
    }
    /// Take the drawing down; nothing drawn is fine.
    fn clear_annotations(&mut self) -> impl Future<Output = io::Result<()>> + Send {
        async { Ok(()) }
    }
    /// The desktop's HTTPS handler, without opening a page.
    fn default_browser(&mut self) -> impl Future<Output = Option<String>> + Send {
        crate::open::default_browser()
    }

    /// Desktop entry handling a URL scheme or file.
    fn handler(
        &mut self,
        target: &highdive_core::action::Open,
    ) -> impl Future<Output = Option<String>> + Send {
        crate::open::handler(target)
    }
    /// Start an authorized app, URL, file or folder. The same on every backend of a system, so it has
    /// a default.
    fn launch(&mut self, authorized: Authorized) -> impl Future<Output = io::Result<()>> + Send {
        crate::open::launch(authorized)
    }
}

pub fn drawing(authorized: Authorized) -> io::Result<(Vec<Shape>, u32)> {
    match authorized.into_action().effect {
        Effect::Display(Display::Annotate { shapes, seconds }) => Ok((shapes, seconds)),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// An authorized move of Highdive's own pointer, as the renderers take it.
pub fn pointing(authorized: Authorized) -> io::Result<Cue> {
    match authorized.into_action().effect {
        Effect::Display(Display::Pointer { x, y, ms, click }) => Ok(Cue::Point { x, y, ms, click }),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// How long a renderer is given to take the pointer off the screen before a picture.
pub(crate) const HIDE: Duration = Duration::from_millis(50);

/// What an adapter keeps about Highdive's own pointer. The samples that only detect change mask
/// every place of its last move, the same in each of them, so its glide is never taken for the app
/// reacting. Pictures for the model hide it instead: a mask would black out what was just operated.
#[derive(Clone, Default)]
pub struct Trail {
    at: Option<(i32, i32)>,
    boxes: Vec<Rect>,
    hidden: Option<tokio::time::Instant>,
}

impl Trail {
    pub fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Point { x, y, .. } => {
                self.hidden = None;
                if self.at == Some((x, y)) {
                    return;
                }
                let (fx, fy) = self.at.replace((x, y)).unwrap_or((x, y));
                let (left, top, width, height) = POINTER_BOX;
                // Boxes this close together leave no gap along the way.
                let steps = ((x - fx).abs().max((y - fy).abs()) / (width / 2) + 1).max(1);
                self.boxes = (0..=steps)
                    .map(|i| Rect {
                        x: fx + (x - fx) * i / steps + left,
                        y: fy + (y - fy) * i / steps + top,
                        width,
                        height,
                    })
                    .collect();
            }
            Cue::Hide { on } => self.hidden = on.then(tokio::time::Instant::now),
            Cue::Gone => *self = Self::default(),
        }
    }

    /// What a change-detection sample masks, in global logical pixels. Nothing while the pointer is
    /// hidden: that sample is clean.
    pub fn masks(&self) -> &[Rect] {
        match self.hidden {
            Some(_) => &[],
            None => &self.boxes,
        }
    }

    /// Wait out what is left of the time a hidden pointer needs to leave the screen.
    pub async fn settle(&self) {
        if let Some(since) = self.hidden {
            tokio::time::sleep_until(since + HIDE).await;
        }
    }
}

pub fn focus_id(authorized: Authorized) -> io::Result<u64> {
    match authorized.into_action().effect {
        Effect::Control(Control::Focus { id, .. }) => Ok(id),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: i32, y: i32) -> Cue {
        Cue::Point {
            x,
            y,
            ms: 180,
            click: false,
        }
    }

    #[test]
    fn samples_mask_the_whole_last_move_until_the_pointer_is_gone() {
        let mut trail = Trail::default();
        assert!(trail.masks().is_empty());
        trail.cue(point(100, 100));
        trail.cue(point(700, 400));
        let covers = |trail: &Trail, x: i32, y: i32| {
            trail
                .masks()
                .iter()
                .any(|r| (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y))
        };
        // Every place the tip passes, and what hangs below and right of it.
        for i in 0..=60 {
            let (x, y) = (100 + i * 10, 100 + i * 5);
            assert!(
                covers(&trail, x, y) && covers(&trail, x + 20, y + 24),
                "{x} {y}"
            );
        }
        assert!(!covers(&trail, 700, 100));
        // A click ring at the same spot changes nothing a later sample is compared with.
        let before = trail.masks().to_vec();
        trail.cue(point(700, 400));
        trail.cue(Cue::Hide { on: true });
        trail.cue(Cue::Hide { on: false });
        assert_eq!(trail.masks(), before);
        trail.cue(Cue::Gone);
        assert!(trail.masks().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_picture_waits_for_a_hidden_pointer_to_leave_the_screen_and_no_longer() {
        let mut trail = Trail::default();
        let began = tokio::time::Instant::now();
        trail.settle().await;
        assert_eq!(began.elapsed(), Duration::ZERO, "nothing to wait for");
        trail.cue(Cue::Hide { on: true });
        tokio::time::advance(Duration::from_millis(30)).await;
        trail.settle().await;
        assert_eq!(began.elapsed(), HIDE);
    }
}
