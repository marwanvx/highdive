//! What the tools need from a desktop. Coordinates and frames are the backend's job, so the model
//! only ever sees points of the last image it was given.
use crate::{image::Image, tools::Region};
use highdive_core::{
    action::{Action, Authorized, Context, Control, Display, Effect, InputEvent, Target},
    overlay::Shape,
};
use highdive_desktop::{
    capture::filter::{Rect, Scene},
    elements::{Element, FieldQuery, FieldSample, Operability, Outcome, Toplevel, atspi::Values},
    open_windows::Window,
};
use std::io;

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

pub(crate) fn field_toplevel(toplevels: Vec<Toplevel>) -> Option<Toplevel> {
    let mut focused = toplevels.into_iter().filter(|top| top.focused);
    let top = focused.next()?;
    (top.pid.is_some() && focused.next().is_none()).then_some(top)
}

/// Whether a point hides from the model: under a notification or another window now, or under
/// a drawing that was already up (`seen`) when the last frame was taken and is still up.
pub(crate) fn covered(scene: &Scene, seen: &[Rect], x: f64, y: f64) -> bool {
    let inside = |r: &Rect| {
        (f64::from(r.x)..f64::from(r.x) + f64::from(r.width)).contains(&x)
            && (f64::from(r.y)..f64::from(r.y) + f64::from(r.height)).contains(&y)
    };
    scene
        .notifications
        .iter()
        .chain(&scene.occluders)
        .any(&inside)
        || scene.overlays.iter().any(|o| inside(o) && seen.contains(o))
}

pub trait Desktop: Send {
    type FrameTarget: Send;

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
    /// A focus read that never tries to restore an older window.
    fn focused_window(&mut self) -> impl Future<Output = Option<u64>> + Send {
        async { self.context(None).await.window.map(|window| window.id) }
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
    /// Only clicks and keyboard input need the accessibility lookup, never glide steps.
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
    /// The agent is done using the pointer: give it back to the owner where the backend can.
    fn release_pointer(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Only the executor can mint the authorization.
    fn dispatch(
        &mut self,
        authorized: Authorized,
    ) -> impl Future<Output = io::Result<Option<highdive_desktop::adapters::HeldButton>>> + Send;
    /// Switchable windows, most recently used first.
    fn windows(&mut self) -> impl Future<Output = io::Result<Vec<Window>>> + Send;
    /// Raise and focus the window an authorized `Control::Focus` names.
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

/// The drawing an authorized annotate effect carries.
pub fn drawing(authorized: Authorized) -> io::Result<(Vec<Shape>, u32)> {
    match authorized.into_action().effect {
        Effect::Display(Display::Annotate { shapes, seconds }) => Ok((shapes, seconds)),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// An authorized element input, performed through the element's accessibility interfaces.
pub async fn operation(
    values: &mut Values,
    authorized: Authorized,
    element: &Element,
) -> io::Result<()> {
    match authorized.into_action() {
        Action {
            target: Target::Element,
            effect: Effect::Input(event),
        } => values.operate(element, &event).await,
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// An authorized [`ElementOp`](highdive_core::action::ElementOp) through the same interfaces.
pub async fn set_value(values: &mut Values, authorized: Authorized, element: &Element) -> Outcome {
    match authorized.into_action() {
        Action {
            target: Target::Element,
            effect: Effect::Input(InputEvent::Element(op)),
        } => values.set(element, &op).await,
        _ => Outcome::NotSent(io::ErrorKind::InvalidInput.into()),
    }
}

/// The window an authorized focus control names.
pub fn focus_id(authorized: Authorized) -> io::Result<u64> {
    match authorized.into_action().effect {
        Effect::Control(Control::Focus { id, .. }) => Ok(id),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// The element map of the focused one of the windows the window system reports.
pub async fn focused_elements(
    values: &mut Values,
    tops: Vec<Toplevel>,
) -> io::Result<Vec<Element>> {
    let top = tops
        .iter()
        .rev()
        .find(|t| t.focused)
        .ok_or_else(|| io::Error::other("no focused window"))?;
    values.map(top).await
}
