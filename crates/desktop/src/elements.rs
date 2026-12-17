//! The element map: visible interactive controls of one window as (role, name, global rectangle).
//! Names come from the application and are untrusted data, never instructions.
use crate::adapters::{Button, InputEvent};
use crate::capture::filter::Rect;
use highdive_core::action::Text;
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

    fn centre(&self, id: u32) -> Result<InputEvent, IdError> {
        let r = self.resolve(id)?.rect;
        Ok(InputEvent::Move {
            x: f64::from(r.x) + f64::from(r.width) / 2.,
            y: f64::from(r.y) + f64::from(r.height) / 2.,
        })
    }

    /// Events for the executor: every one still passes action-safety before it reaches the desktop.
    pub fn click(&self, id: u32) -> Result<Vec<InputEvent>, IdError> {
        Ok(vec![self.centre(id)?, InputEvent::Click(Button::Left)])
    }

    /// Click to focus the element, then type. Password fields are not in the map, so `sensitive` is false here.
    pub fn type_text(&self, id: u32, text: &str) -> Result<Vec<InputEvent>, IdError> {
        let mut events = self.click(id)?;
        events.push(InputEvent::Text(Text {
            text: text.to_owned(),
            sensitive: false,
        }));
        Ok(events)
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
            m.click(7),
            Err(IdError::Unknown),
            "never shown to the model"
        );
        let listed = m.list();
        assert_eq!(listed[6].id, 7);
        assert_eq!(listed[6].name, "b6");
        assert_eq!(
            m.click(7).unwrap(),
            [
                InputEvent::Move { x: 320., y: 25. },
                InputEvent::Click(Button::Left)
            ]
        );
        let typed = m.type_text(7, "hi").unwrap();
        assert!(matches!(&typed[2], InputEvent::Text(t) if t.text == "hi" && !t.sensitive));
    }

    #[test]
    fn ids_shown_for_one_window_are_stale_for_an_identical_looking_other() {
        let mut m = map();
        m.bind(Some(1));
        m.list();
        m.replace(map().items);
        m.bind(Some(1));
        assert!(m.click(7).is_ok());
        m.bind(Some(2));
        assert_eq!(m.click(7), Err(IdError::Stale));
    }

    #[test]
    fn ids_are_rejected_after_the_map_changes_until_it_is_shown_again() {
        let mut m = map();
        m.list();
        m.replace(map().items);
        assert!(m.click(7).is_ok(), "an identical refresh keeps ids valid");
        // Rotation, hotplug or a moved window: same names, new rectangles.
        m.replace((0..8).map(|i| el(&format!("b{i}"), i * 50 + 3)).collect());
        assert_eq!(m.click(7), Err(IdError::Stale));
        assert_eq!(m.type_text(7, "x"), Err(IdError::Stale));
        // Marking a frame shows the new version the same way listing does.
        assert_eq!(m.marks().len(), 8);
        assert!(m.click(7).is_ok());
        assert_eq!(m.click(0), Err(IdError::Unknown));
        assert_eq!(m.click(9), Err(IdError::Unknown));
        m.replace(vec![]);
        assert_eq!(m.click(1), Err(IdError::Stale));
        assert!(m.list().is_empty());
        assert_eq!(m.click(1), Err(IdError::Unknown));
    }
}
