//! Reading the element map over AT-SPI, and the window system's account of where windows are.
use crate::capture::filter::Rect;

pub mod atspi;
pub mod survey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toplevel {
    pub pid: Option<u32>,
    pub frame: Rect,
    /// The content area; AT-SPI window coordinates start at its top-left corner.
    pub client: Rect,
    pub focused: bool,
}
