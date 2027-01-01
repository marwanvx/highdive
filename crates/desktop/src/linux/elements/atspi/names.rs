//! What a control without a name of its own is called, as a screen reader finds out: the label that says it is
//! for the control, its tooltip, the words inside it, or the label a field stands beside.
use super::*;
use crate::elements::{beside, first_line, is_field, unpunctuated};

/// Objects read inside one unnamed control.
const INSIDE: usize = 12;
/// How far up from a field its label is looked for, and how many objects before it at each level.
const CLIMB: usize = 3;
const BEFORE: usize = 6;
const LABEL: u32 = 29;
const STATIC: u32 = 116;
const LABELLED_BY: u32 = 2;

pub(super) async fn borrowed(bus: &Connection, app: &str, path: &str, of: &Element) -> String {
    let linked = linked(bus, app, path).await.unwrap_or_default();
    if !linked.is_empty() {
        return linked;
    }
    // A row's tooltip says less than the row.
    if CONTENT.contains(&of.role) {
        return inside(bus, app, path).await;
    }
    let field = is_field(of.role);
    if field {
        let label = label(bus, app, path, of.rect).await.unwrap_or_default();
        if !label.is_empty() {
            return label;
        }
    }
    let tip = tip(bus, app, path).await;
    // The words inside a field are its value.
    if field || !tip.is_empty() {
        return tip;
    }
    inside(bus, app, path).await
}

pub(super) async fn tip(bus: &Connection, app: &str, path: &str) -> String {
    let tip = text(bus, app, path, "Description").await;
    clean(first_line(&tip.unwrap_or_default()))
}

/// Empty for a bullet or a separator.
fn words(label: &str) -> String {
    let words = unpunctuated(label);
    if words.chars().any(char::is_alphanumeric) {
        clean(words)
    } else {
        String::new()
    }
}

/// The labels the application says are for this control. GTK 4 keeps those of menu items out of the tree and
/// without a name: only their text says it.
pub(super) async fn linked(bus: &Connection, app: &str, path: &str) -> zbus::Result<String> {
    let relations: Vec<(u32, Objects)> = call!(bus, app, path, "Accessible", "GetRelationSet", &());
    let labels = (relations.into_iter())
        .filter(|(kind, _)| *kind == LABELLED_BY)
        .flat_map(|(_, labels)| labels)
        .filter(|(owner, _)| owner == app);
    let mut names = Vec::new();
    for (_, label) in labels.take(BEFORE) {
        // A label that is gone names nothing.
        names.push(said(bus, app, label.as_str()).await.unwrap_or_default());
    }
    Ok(words(&names.join(" ")))
}

async fn said(bus: &Connection, app: &str, label: &str) -> zbus::Result<String> {
    let name = accessible_name(bus, app, label).await?;
    if !name.trim().is_empty() {
        return Ok(name);
    }
    let role: u32 = call!(bus, app, label, "Accessible", "GetRole", &());
    // What is typed in a field is no name.
    if role == PASSWORD_TEXT || INTERACTIVE.iter().any(|(r, _)| *r == role) {
        return Ok(name);
    }
    Ok(call!(
        bus,
        app,
        label,
        "Text",
        "GetText",
        &(0, NAME_CHARS as i32)
    ))
}

/// The label just before a field in its row or group, where it also stands beside or above it.
async fn label(bus: &Connection, app: &str, path: &str, field: Rect) -> zbus::Result<String> {
    let mut at = path.to_owned();
    for _ in 0..CLIMB {
        let Some(up) = parent(bus, app, &at).await? else {
            break;
        };
        let children = node(bus, app, &up).await?.children;
        let here = children.iter().position(|c| *c == at).unwrap_or(0);
        for path in children[..here]
            .iter()
            .rev()
            .take(BEFORE)
            .map(String::as_str)
        {
            let found = node(bus, app, path).await?;
            // What stands before another control is that one's.
            if found.interactive {
                return Ok(String::new());
            }
            if !found.shown || ![LABEL, STATIC].contains(&found.role) {
                continue;
            }
            let (x, y, width, height): Extents =
                call!(bus, app, path, "Component", "GetExtents", &(WINDOW_COORDS,));
            let place = Rect {
                x,
                y,
                width,
                height,
            };
            let name = words(&accessible_name(bus, app, path).await?);
            return Ok(if beside(place, field) {
                name
            } else {
                String::new()
            });
        }
        at = up;
    }
    Ok(String::new())
}

/// Rows and links often have their words only on labels inside them. Left unnamed, such a row cannot be aimed at,
/// and its name lands on another control that holds it, "Archive" on "Archive all". Each line is one label.
async fn inside(bus: &Connection, app: &str, path: &str) -> String {
    let Ok(row) = node(bus, app, path).await else {
        return String::new();
    };
    let mut next: Vec<String> = row.children.into_iter().rev().collect();
    let mut lines = Vec::new();
    for _ in 0..INSIDE {
        let Some(path) = next.pop() else { break };
        let Ok(node) = node(bus, app, &path).await else {
            continue;
        };
        // A control inside is named on its own, and an icon's name is not the row's.
        if !node.shown || node.interactive || [ICON, IMAGE, PASSWORD_TEXT].contains(&node.role) {
            continue;
        }
        let name = accessible_name(bus, app, &path).await.unwrap_or_default();
        // Not a bullet or a separator.
        if name.chars().any(char::is_alphanumeric) {
            lines.push(name.trim().to_owned());
        } else {
            next.extend(node.children.into_iter().rev());
        }
    }
    clean(&lines.join("\n"))
}
