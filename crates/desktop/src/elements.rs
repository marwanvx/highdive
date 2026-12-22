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
    /// Where the backend can reach the object without a pointer; none when it cannot.
    pub handle: Option<Handle>,
}

/// The backend's private identity of one accessible object. Callers only pass it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle {
    pub(crate) app: String,
    pub(crate) object: String,
}

/// How an element can be operated without moving the pointer, read from what it exposes now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Operability {
    /// A click-like default action (press, activate, toggle, select, follow).
    pub activate: bool,
    /// Editable text that can take focus: a click focuses it and text is inserted at its caret.
    pub edit: bool,
    // What `Values::set` can do, from what the object offers. A toolkit may still ignore a
    // request, which the outcome then reports.
    pub replace: bool,
    pub number: bool,
    pub select_text: bool,
    pub select: bool,
    pub choose: bool,
    pub reveal: bool,
}

/// What became of a `Values::set`. The string is what the element reads afterwards.
#[derive(Debug)]
pub enum Outcome {
    /// Nothing reached the element, or it refused: another way of doing this cannot do it twice.
    NotSent(io::Error),
    /// Sent, but reading back does not show it: look before trying anything else.
    Unknown(Option<String>),
    /// Reading back shows the wanted result.
    Confirmed(Option<String>),
}

impl Handle {
    /// For a backend, or a test that stands in for one: the identity of an accessible object.
    pub fn new(app: impl Into<String>, object: impl Into<String>) -> Self {
        Self {
            app: app.into(),
            object: object.into(),
        }
    }
}

impl Operability {
    /// Whether a click or typing can operate it.
    pub fn any(self) -> bool {
        self.activate || self.edit
    }
}

/// Elements of `top`, at most [`atspi::MAX_ELEMENTS`], and whether the walk finished inside its time box.
pub async fn map_window(top: &Toplevel) -> io::Result<(Vec<Element>, bool)> {
    let bus = atspi::connect().await.map_err(io::Error::other)?;
    let windows = atspi::windows(&bus).await?;
    atspi::map(&bus, &windows, top).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdError {
    /// No such number in the list the model last saw.
    Unknown,
    /// The map changed since the model last saw it: rotation, hotplug, scroll, a new page, a move.
    Stale,
}

/// One row of the `elements` tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: u32,
    pub role: &'static str,
    pub name: String,
    pub rect: Rect,
}

/// The current map and which version of it the model has seen. Ids are 1..=n within one version;
/// any change to the elements starts a new version and every id of the old one is refused until the
/// model is shown the new one (listed, or marked on a frame).
#[derive(Debug, Default)]
pub struct Elements {
    version: u64,
    window: Option<u64>,
    shown: Option<u64>,
    items: Vec<Element>,
}

impl Elements {
    /// The window the items were read from: ids shown for another window are stale, however alike the two look.
    pub fn bind(&mut self, window: Option<u64>) {
        if window != self.window {
            self.window = window;
            self.version += 1;
        }
    }

    /// Call after every rebuild. Identical contents keep the version, so ids survive a refresh.
    pub fn replace(&mut self, items: Vec<Element>) {
        if items != self.items {
            self.items = items;
            self.version += 1;
        }
    }

    /// The `elements` tool.
    pub fn list(&mut self) -> Vec<Listed> {
        self.shown = Some(self.version);
        self.items
            .iter()
            .zip(1..)
            .map(|(e, id)| Listed {
                id,
                role: e.role,
                name: e.name.clone(),
                rect: e.rect,
            })
            .collect()
    }

    /// The numbers to draw on the model's frame (`Scene::marks`). Drawing them counts as showing them.
    pub fn marks(&mut self) -> Vec<(u32, Rect)> {
        self.list().into_iter().map(|e| (e.id, e.rect)).collect()
    }

    pub fn resolve(&self, id: u32) -> Result<&Element, IdError> {
        if self.shown != Some(self.version) {
            return Err(if self.shown.is_some() {
                IdError::Stale
            } else {
                IdError::Unknown
            });
        }
        usize::try_from(id)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| self.items.get(n))
            .ok_or(IdError::Unknown)
    }

    /// Resolve geometry only. The executor owns the click and any subsequent typing.
    pub fn centre(&self, id: u32) -> Result<(f64, f64), IdError> {
        let r = self.resolve(id)?.rect;
        Ok((
            f64::from(r.x) + f64::from(r.width) / 2.,
            f64::from(r.y) + f64::from(r.height) / 2.,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(name: &str, x: i32) -> Element {
        Element {
            role: "button",
            name: name.into(),
            rect: Rect {
                x,
                y: 20,
                width: 40,
                height: 10,
            },
            handle: None,
        }
    }

    fn map() -> Elements {
        let mut m = Elements::default();
        m.replace((0..8).map(|i| el(&format!("b{i}"), i * 50)).collect());
        m
    }

    #[test]
    fn click_seven_hits_the_centre_of_element_seven() {
        let mut m = map();
        assert_eq!(
            m.centre(7),
            Err(IdError::Unknown),
            "never shown to the model"
        );
        let listed = m.list();
        assert_eq!(listed[6].id, 7);
        assert_eq!(listed[6].name, "b6");
        assert_eq!(m.centre(7).unwrap(), (320., 25.));
    }

    #[test]
    fn ids_shown_for_one_window_are_stale_for_an_identical_looking_other() {
        let mut m = map();
        m.bind(Some(1));
        m.list();
        m.replace(map().items);
        m.bind(Some(1));
        assert!(m.centre(7).is_ok());
        m.bind(Some(2));
        assert_eq!(m.centre(7), Err(IdError::Stale));
    }

    #[test]
    fn ids_are_rejected_after_the_map_changes_until_it_is_shown_again() {
        let mut m = map();
        m.list();
        m.replace(map().items);
        assert!(m.centre(7).is_ok(), "an identical refresh keeps ids valid");
        // Rotation, hotplug or a moved window: same names, new rectangles.
        m.replace((0..8).map(|i| el(&format!("b{i}"), i * 50 + 3)).collect());
        assert_eq!(m.centre(7), Err(IdError::Stale));
        // Marking a frame shows the new version the same way listing does.
        assert_eq!(m.marks().len(), 8);
        assert!(m.centre(7).is_ok());
        assert_eq!(m.centre(0), Err(IdError::Unknown));
        assert_eq!(m.centre(9), Err(IdError::Unknown));
        m.replace(vec![]);
        assert_eq!(m.centre(1), Err(IdError::Stale));
        assert!(m.list().is_empty());
        assert_eq!(m.centre(1), Err(IdError::Unknown));
    }
}
