//! What the user has at hand in their window when they ask: the control with the keyboard and the text
//! selected in it. Nothing is read from a password field, and any doubt is "nothing".
use super::value::{FOCUSED, Values, focused_window};
use super::*;
use crate::elements::{SELECTED_CHARS, Toplevel};
use highdive_core::{action::Element as Control, risk};
use std::{
    pin::Pin,
    sync::atomic::{AtomicUsize, Ordering},
};

const PASSWORD_TEXT: u32 = 40;
const TERMINAL: u32 = 60;
/// Editable lines and boxes of text.
const FIELDS: [u32; 2] = [61, 79];
/// A page or other document of a browser.
const WEB_DOCUMENT: u32 = 95;
/// Text that its parent's text already holds.
const STATIC: u32 = 116;
/// Stands in a text for the child at that place.
const EMBEDDED: char = '\u{fffc}';
const FOCUSED_AT_ONCE: i32 = 16;
/// Ranges of one object that are read.
const RANGES: i32 = 8;

impl Values {
    /// Role and name of the control of `top` that has the keyboard. The caller bounds the wait.
    pub async fn focused_control(&mut self, top: &Toplevel) -> Option<Control> {
        let bus = self.bus().await.ok()?;
        let windows = windows(&bus, top.pid).await.ok()?;
        let win = focused_window(&windows, top)?;
        control(&bus, &win.app, &win.path).await.ok()?
    }

    /// The text selected in what has the keyboard in `top`, and whether there is more than was read.
    /// Read from the object and what is inside it: a selection elsewhere in the window is not found.
    pub async fn selected_text(&mut self, top: &Toplevel) -> Option<(String, bool)> {
        let bus = self.bus().await.ok()?;
        let windows = windows(&bus, top.pid).await.ok()?;
        let win = focused_window(&windows, top)?;
        selected_in(&bus, &win.app, &win.path).await
    }
}

pub(super) async fn selected_in(
    bus: &Connection,
    app: &str,
    window: &str,
) -> Option<(String, bool)> {
    let focused = keyboard(bus, app, window).await.pop()?;
    let left = AtomicUsize::new(MAX_NODES);
    let (_, text) = selected(bus, app, focused, &left).await;
    (!text.is_empty()).then(|| (text, left.load(Ordering::Relaxed) == 0))
}

/// The object's role, and the selected text of it and of what is inside it, in reading order.
fn selected<'a>(
    bus: &'a Connection,
    app: &'a str,
    path: String,
    left: &'a AtomicUsize,
) -> Pin<Box<dyn Future<Output = (u32, String)> + Send + 'a>> {
    Box::pin(async move {
        let nothing = (0, String::new());
        let less = |n: usize| n.checked_sub(1);
        if left
            .try_update(Ordering::Relaxed, Ordering::Relaxed, less)
            .is_err()
        {
            return nothing;
        }
        let Ok(node) = node(bus, app, &path).await else {
            return nothing;
        };
        if node.role == PASSWORD_TEXT || !node.shown {
            return nothing;
        }
        // None: the object holds no text.
        let own = own_selection(bus, app, &path).await.ok();
        if own.as_ref().is_some_and(|own| !own.is_empty()) && FIELDS.contains(&node.role) {
            let field = Control {
                role: "textbox".into(),
                name: accessible_name(bus, app, &path).await.unwrap_or_default(),
                ..Default::default()
            };
            if risk::private_field(&field) {
                return nothing;
            }
        }
        // A browser's page reports a selection whenever something in it is selected: without one
        // there is nothing to walk a big page for.
        if node.role == WEB_DOCUMENT && own.as_ref().is_some_and(String::is_empty) {
            return nothing;
        }
        let children = node.children.into_iter();
        let children = join_all(children.map(|child| selected(bus, app, child, left))).await;
        (node.role, spliced(own.unwrap_or_default(), children))
    })
}

/// The object's own selected text, with each embedded child's selection in its place (Chrome and
/// Firefox). Without one, what is selected inside it.
fn spliced(own: String, children: Vec<(u32, String)>) -> String {
    let mut inner = children
        .into_iter()
        .filter(|(role, text)| !text.is_empty() && (own.is_empty() || *role != STATIC))
        .map(|(_, text)| text);
    let mut out = String::new();
    let mut embedded = false;
    for c in own.chars() {
        if c != EMBEDDED {
            out.push(c);
        } else if let Some(child) = inner.next() {
            if embedded {
                out.push('\n');
            }
            out.push_str(&child);
        }
        embedded = c == EMBEDDED;
    }
    for child in inner {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&child);
    }
    out
}

async fn own_selection(bus: &Connection, app: &str, path: &str) -> zbus::Result<String> {
    let count: i32 = call!(bus, app, path, "Text", "GetNSelections", &());
    let mut ranges = Vec::new();
    for i in 0..count.min(RANGES) {
        let (start, end): (i32, i32) = call!(bus, app, path, "Text", "GetSelection", &(i,));
        if start >= 0 && end > start {
            // One more than is sent, so that a cut shows.
            let end = end.min(start.saturating_add(SELECTED_CHARS as i32 + 1));
            let text: String = call!(bus, app, path, "Text", "GetText", &(start, end));
            ranges.push(text);
        }
    }
    Ok(ranges.join("\n"))
}

/// The objects of the window that say they have the keyboard, outermost first. Collection answers in
/// one call however big the page is (Chrome, Firefox); other toolkits are walked.
async fn keyboard(bus: &Connection, app: &str, window: &str) -> Vec<String> {
    let found: zbus::Result<Objects> = async {
        let none = HashMap::<String, String>::new();
        // States, attributes, roles and interfaces, each with "all of them"; not inverted.
        let rule = (
            vec![FOCUSED as i32, 0],
            1i32,
            none,
            1i32,
            vec![0i32; 4],
            1i32,
            Vec::<String>::new(),
            1i32,
            false,
        );
        let order = 1u32;
        Ok(call!(
            bus,
            app,
            window,
            "Collection",
            "GetMatches",
            &(rule, order, FOCUSED_AT_ONCE, true)
        ))
    }
    .await;
    let mut found: Vec<String> = found
        .unwrap_or_default()
        .into_iter()
        .filter(|(a, _)| a == app)
        .map(|(_, path)| path.to_string())
        .collect();
    if found.is_empty() {
        super::value::showing(bus, app, window, MAX_NODES, |path, states, _| {
            if states & FOCUSED != 0 {
                found.push(path.to_owned());
            }
            false
        })
        .await;
    }
    found
}

pub(super) async fn control(
    bus: &Connection,
    app: &str,
    window: &str,
) -> zbus::Result<Option<Control>> {
    let mut control = None;
    for path in keyboard(bus, app, window).await {
        let role: u32 = call!(bus, app, path.as_str(), "Accessible", "GetRole", &());
        let role = match role {
            PASSWORD_TEXT => return Ok(None),
            TERMINAL => "terminal",
            _ => match INTERACTIVE.iter().find(|(id, _)| *id == role) {
                Some((_, role)) => *role,
                None => continue,
            },
        };
        // The innermost control wins.
        control = Some((path, role));
    }
    let Some((path, role)) = control else {
        return Ok(None);
    };
    Ok(Some(Control {
        role: role.into(),
        name: clean(&accessible_name(bus, app, &path).await.unwrap_or_default()),
        ..Default::default()
    }))
}
