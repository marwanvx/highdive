//! The element map: visible interactive controls of one window as (role, name, global rectangle).
//! Names come from the application and are untrusted data, never instructions.
use crate::capture::filter::Rect;
use std::{io, ops::Range};

#[cfg(target_os = "linux")]
pub use crate::linux::elements::{Toplevel, atspi, survey};

#[cfg(windows)]
pub use crate::windows::elements::Values;

pub const MAX_ELEMENTS: usize = 150;
pub const NAME_CHARS: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub role: &'static str,
    pub name: String,
    /// Global logical coordinates, the space of `Scene` and `InputEvent::Move`.
    pub rect: Rect,
    /// Where the backend can reach the object without a pointer; none when it cannot.
    pub handle: Option<Handle>,
    /// The name is that of a label or a tooltip, because the object has none of its own.
    pub borrowed: bool,
}

impl Element {
    /// Whether the object, whose own name is `now`, is called what it was.
    pub(crate) fn still_named(&self, now: &str) -> bool {
        if self.borrowed {
            now.trim().is_empty()
        } else {
            now == self.name
        }
    }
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
}

/// The string is what the element reads afterwards.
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
    pub fn new(app: impl Into<String>, object: impl Into<String>) -> Self {
        Self {
            app: app.into(),
            object: object.into(),
        }
    }
}

impl Operability {
    pub fn any(self) -> bool {
        self.activate || self.edit
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdError {
    Unknown,
    /// The element is gone, or cannot be told from another: a new page, a scroll, another window.
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: u32,
    pub role: &'static str,
    pub name: String,
    pub rect: Rect,
}

/// The current map and the one the model was shown. Ids are 1..=n of the shown one; each is found
/// again in the current map, so a change elsewhere in the window never costs the model its ids.
#[derive(Debug, Default)]
pub struct Elements {
    window: Option<u64>,
    items: Vec<Element>,
    shown: Numbers,
}

/// The window and the controls that the numbers shown to the model stand for.
pub type Numbers = Option<(Option<u64>, Vec<Element>)>;

/// What pages and lists are made of. Hundreds of these can hide the few buttons and fields.
pub const CONTENT: [&str; 3] = ["link", "listitem", "treeitem"];

/// Longest element name shown to the model, and the length of one named with a view.
pub const MAX_NAME: usize = 80;
pub const TOLD_NAME: usize = 40;
/// Most controls named with a view.
const TOLD: usize = 40;

/// The controls of a view by role and name, and their window.
pub type Controls = (Option<u64>, Vec<String>);

/// What a model is told of `now` when it was last told `told`: the names that are new to it, or
/// nothing. A new window names all of its own.
pub fn new_names(told: &mut Controls, now: Controls) -> String {
    let (of, before) = std::mem::take(told);
    let window = now.0;
    let mut fresh: Vec<&str> = Vec::new();
    for control in &now.1 {
        let known = of == window && before.contains(control);
        if !known && !fresh.contains(&control.as_str()) {
            fresh.push(control);
        }
    }
    let mut text = String::new();
    if !fresh.is_empty() {
        let more = fresh.len().saturating_sub(TOLD);
        if more > 0 {
            // Buttons and fields first: a page of links would leave no room for them.
            fresh.sort_by_key(|c| CONTENT.iter().any(|role| c.starts_with(role)));
        }
        fresh.truncate(TOLD);
        let new = if of == window {
            "New controls"
        } else {
            "Controls"
        };
        text = format!(" {new} (the app's own names): {}", fresh.join(", "));
        if more > 0 {
            text.push_str(&format!(" and {more} more"));
        }
        text.push('.');
    }
    *told = now;
    text
}
/// The class of the hidden field xterm.js takes its keys through: the terminal of VS Code and other
/// editors, which accessibility otherwise reports as any text field.
pub(crate) const XTERM: &str = "xterm-helper-textarea";
/// How many characters of the user's selection go with a request.
pub const SELECTED_CHARS: usize = 1000;

/// How the answer about typed text starts when the keyboard was not in a text field.
pub const NOT_RECEIVED: &str = "but no text field reported receiving it";

/// How many controls of one name are listed when the name does not tell which is meant.
const MAX_ALIKE: usize = 10;

pub const TEXT: [&str; 2] = ["textbox", "combobox"];

/// What holds a value: the words inside are that, never its name.
pub(crate) fn is_field(role: &str) -> bool {
    TEXT.contains(&role) || ["slider", "spinbutton"].contains(&role)
}

/// The words of a label: "Name:" is for the field "Name", and a button ":" stays that.
pub(crate) fn unpunctuated(label: &str) -> &str {
    let words = label.trim().trim_end_matches([':', '：']).trim_end();
    if words.is_empty() {
        label.trim()
    } else {
        words
    }
}

/// Whether a label is in the same row as a field, or right above it.
pub(crate) fn beside(label: Rect, field: Rect) -> bool {
    let middle = label.y + label.height / 2;
    let row = middle >= field.y && middle < field.y + field.height;
    let gap = field.y - (label.y + label.height);
    let above = (0..=label.height).contains(&gap)
        && label.x < field.x + field.width
        && field.x < label.x + label.width;
    // A row has the height of a field: beside a whole page of text, a label is something else.
    row && field.height <= 3 * label.height || above
}

impl Elements {
    /// The window the items were read from: ids shown for another window are stale, however alike the two look.
    pub fn bind(&mut self, window: Option<u64>) {
        self.window = window;
    }

    pub fn window(&self) -> Option<u64> {
        self.window
    }

    /// Call after every rebuild.
    pub fn replace(&mut self, items: Vec<Element>) {
        self.items = items;
    }

    /// The `elements` tool.
    pub fn list(&mut self) -> Vec<Listed> {
        self.shown = Some((self.window, self.items.clone()));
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

    pub fn numbers(&self) -> Numbers {
        self.shown.clone()
    }

    /// Back to the numbers the model has, after a look it was not shown.
    pub fn renumber(&mut self, numbers: Numbers) {
        self.shown = numbers;
    }

    /// The numbers to draw on the model's frame (`Scene::marks`). Drawing them counts as showing them.
    pub fn marks(&mut self) -> Vec<(u32, Rect)> {
        self.list().into_iter().map(|e| (e.id, e.rect)).collect()
    }

    /// The element shown under this number, where it is now.
    pub fn resolve(&self, id: u32) -> Result<&Element, IdError> {
        let (window, shown) = self.shown.as_ref().ok_or(IdError::Unknown)?;
        let want = usize::try_from(id)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| shown.get(n))
            .ok_or(IdError::Unknown)?;
        if *window != self.window {
            return Err(IdError::Stale);
        }
        let alike = |e: &&Element| e.role == want.role && e.name == want.name;
        if let Some(same) = self
            .items
            .iter()
            .filter(alike)
            .find(|e| *e == want || e.handle.is_some() && e.handle == want.handle)
        {
            return Ok(same);
        }
        // The app rebuilt the object: only a name there was and is one of can be nothing else.
        let mut now = self.items.iter().filter(alike);
        match (now.next(), now.next()) {
            (Some(only), None)
                if !want.name.is_empty() && shown.iter().filter(alike).count() == 1 =>
            {
                Ok(only)
            }
            _ => Err(IdError::Stale),
        }
    }

    /// The number of the control with this name now, whether or not the model was shown it. Several
    /// alike are listed with theirs, from the top. A control the app lets nobody tell apart is not guessed at.
    ///
    /// `typing` says the name is for text, so a text box is meant rather than a button named alike.
    /// A name is exact as it is or as the model was shown it, cut short. `partial` also takes one
    /// that is only whole words of a longer name.
    pub fn named(&mut self, name: &str, typing: bool, partial: bool) -> Result<u32, Vec<String>> {
        let want = name.trim().to_lowercase();
        let bare = unpunctuated(&want);
        // Also as the list writes it: button "Save".
        // A control without a name is only found that way: textbox "".
        let is = |e: &Element, cut: usize| {
            let shown: String = e.name.trim().chars().take(cut).collect();
            let shown = shown.to_lowercase();
            !bare.is_empty()
                && [shown.as_str(), first_line(&shown)]
                    .map(unpunctuated)
                    .contains(&bare)
                || format!("{} {shown:?}", e.role) == want
                || format!("{} {:?}", e.role, first_line(&shown)) == want
        };
        let pick = |fits: &dyn Fn(&Element) -> bool| -> Vec<Element> {
            self.items.iter().filter(|e| fits(e)).cloned().collect()
        };
        let mut found = pick(&|e| is(e, usize::MAX));
        if found.is_empty() {
            // `elements` with a query shows four times MAX_NAME.
            let cuts = [TOLD_NAME, MAX_NAME, MAX_NAME * 4];
            found = pick(&|e| cuts.iter().any(|&cut| is(e, cut)));
        }
        if found.is_empty() && partial && !want.is_empty() {
            found = pick(&|e| has_words(&e.name.to_lowercase(), &want));
        }
        // An app may repeat a button's name in a list, such as one of the last actions.
        if found.iter().any(|e| !e.borrowed) {
            found.retain(|e| !e.borrowed);
        }
        if typing && found.iter().any(|e| TEXT.contains(&e.role)) {
            found.retain(|e| TEXT.contains(&e.role));
        }
        // Some toolkits list a control and the part of it that is pressed: the innermost is meant.
        found.sort_by_key(|e| i64::from(e.rect.width) * i64::from(e.rect.height));
        let Some(only) = found.first() else {
            return Err(vec![]);
        };
        let (x, y) = (
            only.rect.x + only.rect.width / 2,
            only.rect.y + only.rect.height / 2,
        );
        let around = |r: Rect| x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height;
        if !found.iter().all(|e| around(e.rect)) {
            found.sort_by_key(|e| (e.rect.y, e.rect.x));
            let forms = found.iter().take(MAX_ALIKE);
            return Err(forms
                .map(|e| format!("{} {} {:?}", self.number(e), e.role, e.name.trim()))
                .collect());
        }
        let only = only.clone();
        Ok(self.number(&only))
    }

    /// The number the model can call this control by from now on.
    fn number(&mut self, control: &Element) -> u32 {
        // Numbers of another window are stale already.
        if self.shown.as_ref().is_none_or(|(of, _)| *of != self.window) {
            self.shown = Some((self.window, vec![]));
        }
        let shown = &mut self.shown.as_mut().expect("just set").1;
        let at = shown.iter().position(|e| e == control).unwrap_or_else(|| {
            shown.push(control.clone());
            shown.len() - 1
        });
        at as u32 + 1
    }

    /// The controls now, without showing their numbers.
    pub fn items(&self) -> &[Element] {
        &self.items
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

/// Some apps put a whole tooltip in a control's name: "Rectangle", its shortcut and how to use it.
pub fn first_line(name: &str) -> &str {
    name.trim().lines().next().unwrap_or_default().trim()
}

/// A control's name as the model is told it.
pub fn told_name(name: &str) -> String {
    first_line(name).chars().take(TOLD_NAME).collect()
}

/// Whether `want` is in `name` without cutting a word. Scripts without letter case often write no
/// spaces, so as in the risk policy their letters match anywhere.
fn has_words(name: &str, want: &str) -> bool {
    let joins = |a: Option<char>, b: Option<char>| {
        let cased = |c: char| c.is_numeric() || c.is_lowercase() || c.is_uppercase();
        a.is_some_and(cased) && b.is_some_and(cased)
    };
    name.match_indices(want).any(|(at, _)| {
        let (before, after) = (&name[..at], &name[at + want.len()..]);
        !joins(before.chars().next_back(), want.chars().next())
            && !joins(want.chars().next_back(), after.chars().next())
    })
}

/// Private, in-memory identity of one focused editable object. Never a tool result or log field.
#[derive(Clone, PartialEq, Eq)]
pub struct FieldTarget {
    pub(crate) window: u64,
    pub(crate) bus_epoch: u64,
    pub(crate) app: String,
    pub(crate) accessible_window: String,
    pub(crate) object: String,
}

impl FieldTarget {
    pub fn new(
        window: u64,
        bus_epoch: u64,
        app: String,
        accessible_window: String,
        object: String,
    ) -> Self {
        Self {
            window,
            bus_epoch,
            app,
            accessible_window,
            object,
        }
    }

    pub fn window(&self) -> u64 {
        self.window
    }

    pub fn is(&self, handle: &Handle) -> bool {
        self.app == handle.app && self.object == handle.object
    }
}

#[derive(Clone, Copy)]
pub enum FieldQuery<'a> {
    Before,
    After(Option<&'a FieldTarget>),
}

/// The focused value. A target is present only for a complete, scoped native sample; a
/// validated caret or selection is a byte range only when preparing an edit.
pub struct FieldSample {
    pub text: String,
    pub target: Option<FieldTarget>,
    pub edit: Option<Range<usize>>,
}

impl FieldSample {
    pub fn unscoped(text: String) -> Self {
        Self {
            text,
            target: None,
            edit: None,
        }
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
            borrowed: false,
        }
    }

    fn map() -> Elements {
        let mut m = Elements::default();
        m.replace((0..8).map(|i| el(&format!("b{i}"), i * 50)).collect());
        m
    }

    #[test]
    fn a_name_finds_the_one_control_it_can_mean() {
        let mut m = map();
        assert_eq!(m.list().len(), 8);
        m.replace(vec![
            el("Save", 0),
            el("Save as…", 50),
            el("7", 100),
            el("x", 150),
            el("x", 200),
        ]);
        for (name, at) in [("save", 20.), ("button \"7\"", 120.), ("save as", 70.)] {
            let id = m.named(name, false, true).unwrap();
            assert_eq!(m.centre(id).unwrap().0, at, "{name}");
        }
        assert_eq!(m.named("x", true, true).unwrap_err().len(), 2);
        assert!(m.named("Open", false, true).unwrap_err().is_empty());
        // A field and a button named alike: typing can only mean the field.
        let mut field = el("Replace", 0);
        field.role = "textbox";
        m.replace(vec![field, el("Replace", 100)]);
        let id = m.named("Replace", true, true).unwrap();
        assert_eq!(m.centre(id).unwrap().0, 20.);
        let forms = [r#"14 textbox "Replace""#, r#"15 button "Replace""#];
        assert_eq!(m.named("Replace", false, true).unwrap_err(), forms);
        assert_eq!(m.centre(15).unwrap().0, 120., "the numbers can be used");
        // A menu button and the button inside it.
        let mut outer = el("Menu", 0);
        outer.rect.width = 60;
        m.replace(vec![outer, el("Menu", 10)]);
        let id = m.named("Menu", false, true).unwrap();
        assert_eq!(m.centre(id).unwrap().0, 30.);
        // A dialog in a window the model has no numbers for yet.
        m.bind(Some(9));
        m.replace(vec![el("Create", 300)]);
        let id = m.named("Create", false, true).unwrap();
        assert_eq!(m.centre(id).unwrap().0, 320.);
    }

    #[test]
    fn a_name_of_its_own_beats_one_borrowed_from_a_label() {
        let row = |name: &str, x| Element {
            role: "listitem",
            borrowed: true,
            ..el(name, x)
        };
        let mut m = Elements::default();
        m.replace(vec![row("Fill", 0), el("Fill\nShortcut key: F", 50)]);
        for (name, at) in [("Fill", 70.), ("listitem \"Fill\"", 20.)] {
            let id = m.named(name, false, true).expect(name);
            assert_eq!(m.centre(id).unwrap().0, at, "{name}");
        }
        // The whole name of a row still beats a part of a button's.
        m.replace(vec![row("Archive", 0), el("Archive all", 50)]);
        let id = m.named("Archive", false, true).unwrap();
        assert_eq!(m.centre(id).unwrap().0, 20.);
    }

    #[test]
    fn a_name_with_a_whole_tooltip_is_found_by_its_first_line() {
        let mut m = Elements::default();
        m.replace(vec![
            el("Rounded Rectangle\nShortcut key: O", 0),
            el("Rectangle\nShortcut key: O", 50),
        ]);
        for name in ["rectangle", "button \"Rectangle\""] {
            let id = m.named(name, false, true).expect(name);
            assert_eq!(m.centre(id).unwrap().0, 70.);
        }
    }

    #[test]
    fn a_partial_name_is_whole_words_and_only_when_asked_for() {
        let mut m = Elements::default();
        m.replace(vec![el("Bookmarks", 0), el("Save as…", 50)]);
        assert!(m.named("ok", false, true).unwrap_err().is_empty());
        assert!(m.named("save", false, false).unwrap_err().is_empty());
        let id = m.named("save as", false, true).unwrap();
        assert_eq!(m.centre(id).unwrap().0, 70.);
        // Scripts that write no spaces have no words to cut.
        m.replace(vec![
            el("另存为文件", 0),
            el("บันทึกเป็น", 50),
            el("OKボタン", 100),
        ]);
        for (name, at) in [("存为", 20.), ("บันทึก", 70.), ("ok", 120.)] {
            let id = m.named(name, false, true).unwrap();
            assert_eq!(m.centre(id).unwrap().0, at, "{name}");
        }
    }

    #[test]
    fn a_tooltip_in_a_name_is_not_told_and_the_short_name_still_finds_it() {
        let long = "Paintbrush\nShortcut key: B\n\nLeft click to draw";
        assert_eq!(told_name(long), "Paintbrush");
        let mut m = Elements::default();
        m.replace(vec![el(long, 0)]);
        assert!(m.named("button \"Paintbrush\"", false, false).is_ok());
    }

    #[test]
    fn the_colon_of_a_label_is_no_part_of_the_name() {
        let mut m = Elements::default();
        m.replace(vec![el("Search for a team:", 0), el(":", 100)]);
        for (name, x) in [
            ("search for a team", 0.),
            ("Search for a team:", 0.),
            (":", 100.),
        ] {
            let id = m.named(name, false, false).expect(name);
            assert_eq!(m.centre(id).unwrap().0, x + 20.);
        }
    }

    #[test]
    fn a_name_as_the_model_was_shown_it_is_exact() {
        let long = "Open the quarterly report ".repeat(5);
        let mut m = Elements::default();
        m.replace(vec![el(&long, 0)]);
        for cut in [TOLD_NAME, MAX_NAME] {
            let shown: String = long.chars().take(cut).collect();
            for name in [shown.clone(), format!("button {shown:?}")] {
                let id = m.named(&name, false, false).expect(&name);
                assert_eq!(m.centre(id).unwrap().0, 20.);
            }
        }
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
    fn an_id_follows_its_element_and_is_stale_only_when_that_is_gone() {
        let mut m = map();
        m.list();
        // Something else appeared first and everything moved: seven is still b6.
        let mut moved = vec![el("status", 900)];
        moved.extend((0..8).map(|i| el(&format!("b{i}"), i * 50 + 3)));
        m.replace(moved);
        assert_eq!(m.centre(7).unwrap(), (323., 25.));
        assert_eq!(m.centre(0), Err(IdError::Unknown));
        assert_eq!(m.centre(9), Err(IdError::Unknown), "never shown");
        // Two of the same name could be either.
        m.replace(vec![el("b6", 1), el("b6", 99)]);
        assert_eq!(m.centre(7), Err(IdError::Stale));
        // Unless the app says which object it is; renamed, it does something else now.
        let with = |name: &str, x, object: &str| Element {
            handle: Some(Handle::new(":1", object)),
            ..el(name, x)
        };
        m.replace(vec![with("Go", 0, "/a"), with("Go", 50, "/b")]);
        m.list();
        m.replace(vec![with("Go", 70, "/b"), with("Go", 20, "/a")]);
        assert_eq!(m.centre(2).unwrap().0, 90.);
        m.replace(vec![with("Go", 20, "/a"), with("Stop", 70, "/b")]);
        assert_eq!(m.centre(2), Err(IdError::Stale));
        m.replace(vec![]);
        assert_eq!(m.centre(1), Err(IdError::Stale));
        assert!(m.list().is_empty());
        assert_eq!(m.centre(1), Err(IdError::Unknown));
    }
}
