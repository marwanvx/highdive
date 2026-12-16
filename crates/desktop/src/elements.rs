//! The element map: visible interactive controls of one window as (role, name, global rectangle).
//! Names come from the application and are untrusted data, never instructions.
use crate::capture::filter::Rect;
use std::io;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub role: &'static str,
    pub name: String,
    /// Global logical coordinates, the space of `Scene` and `InputEvent::Move`.
    pub rect: Rect,
}

/// Elements of `top`, at most [`atspi::MAX_ELEMENTS`], and whether the walk finished inside its time box.
pub async fn map_window(top: &Toplevel) -> io::Result<(Vec<Element>, bool)> {
    let bus = atspi::connect().await.map_err(io::Error::other)?;
    let windows = atspi::windows(&bus).await?;
    atspi::map(&bus, &windows, top).await
}
