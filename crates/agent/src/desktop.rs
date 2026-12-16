//! What the tools need from a desktop. Coordinates and frames are the backend's job, so the model
//! only ever sees points of the last image it was given.
use crate::image::Image;
use highdive_core::action::{Authorized, Context};
use std::io;

pub trait Desktop: Send {
    /// A fresh, filtered image of the focused window. Later points refer to this image.
    fn frame(&mut self) -> impl Future<Output = io::Result<Image>> + Send;
    /// The same pixels as [`Desktop::frame`] without making them the image later points refer to,
    /// so checking an action cannot re-aim a point the model chose on an older frame.
    fn peek(&mut self) -> impl Future<Output = io::Result<Image>> + Send;
    /// The accessibility value of the focused editable field, never a password field. None when
    /// the field exposes no text, so the caller falls back to comparing frames.
    fn field_text(&mut self) -> impl Future<Output = io::Result<Option<String>>> + Send {
        async { Ok(None) }
    }
    /// The accessibility text of the smallest text element at this global logical point. None when
    /// the element exposes no text or is a password field.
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
    /// accessibility tree and window manager. Unknown parts stay None, which makes commit-like keys
    /// ask for confirmation.
    fn context(&mut self, at: Option<(f64, f64)>) -> impl Future<Output = Context> + Send;
    /// The evdev key that types this character under the keymap in effect now.
    fn key_code(&mut self, c: char) -> io::Result<u32>;
    /// Only the executor can mint the authorization.
    fn dispatch(&mut self, authorized: Authorized) -> impl Future<Output = io::Result<()>> + Send;
}
