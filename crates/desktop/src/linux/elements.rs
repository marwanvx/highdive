//! Reading the element map over AT-SPI, and the window system's account of where windows are.
use crate::capture::filter::Rect;

pub mod atspi;
pub mod survey;

/// A top-level window as the window system reports it: the GNOME extension or X11.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toplevel {
    pub pid: Option<u32>,
    pub frame: Rect,
    /// The content area; AT-SPI window coordinates start at its top-left corner.
    pub client: Rect,
    pub focused: bool,
}
