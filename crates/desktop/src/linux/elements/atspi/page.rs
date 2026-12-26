//! The whole text of a window, or of the document in it, in reading order. What is scrolled out of view is
//! read too; what the application marks as hidden, and password fields, are not.
use super::*;

const PASSWORD: u32 = 40;
/// Column header, row header, and table cell, column header and row header.
const TABLE_CELLS: [u32; 5] = [10, 47, 56, 57, 58];
const LINK: u32 = 88;
/// Text that its parent already contains, without a mark for it.
const STATIC: u32 = 116;
/// Document frame, spreadsheet, presentation, text, web and email.
const DOCUMENTS: [u32; 6] = [82, 92, 93, 94, 95, 96];
const VISIBLE: u32 = 1 << 30;
/// Stands in a text for each child object.
const CHILD: char = '\u{fffc}';
const NODES: usize = 6000;
const TIME: Duration = Duration::from_millis(1500);
const SETTLE: Duration = Duration::from_millis(60);

struct Part {
    role: u32,
    text: String,
    name: String,
    children: Vec<usize>,
}

/// The text of this window, and whether all of it was read.
pub(super) async fn text(bus: &Connection, app: &str, window: &str) -> (String, bool) {
    let deadline = Instant::now() + highdive_core::budget::scaled(TIME);
    let document = document(bus, app, window, deadline).await;
    // Of a document all is wanted, of an application's own window only what shows: the rest is other tabs.
    let (from, mask) = match &document {
        Some(document) => (document.as_str(), VISIBLE),
        None => (window, SHOWING_AND_VISIBLE),
    };
    let (mut parts, mut complete) = gather(bus, app, from, mask, deadline).await;
    // Firefox prepares names and text when they are first asked for, and answers empty until then.
    while blank(&parts) > 0 && Instant::now() + SETTLE < deadline {
        tokio::time::sleep(SETTLE).await;
        let (again, all) = gather(bus, app, from, mask, deadline).await;
        if (complete && !all) || blank(&again) >= blank(&parts) {
            break;
        }
        (parts, complete) = (again, all);
    }
    let mut out = String::new();
    if !parts.is_empty() {
        write(&parts, 0, &mut out);
    }
    let lines: Vec<_> = out
        .lines()
        .map(|l| l.trim().trim_end_matches(" |"))
        .filter(|l| !l.is_empty())
        .collect();
    (lines.join("\n"), complete)
}

fn blank(parts: &[Part]) -> usize {
    parts
        .iter()
        .filter(|p| p.children.is_empty() && p.text.is_empty() && p.name.is_empty())
        .count()
}

async fn document(bus: &Connection, app: &str, window: &str, deadline: Instant) -> Option<String> {
    let (mut level, mut seen) = (vec![window.to_owned()], 0);
    while !level.is_empty() && seen < MAX_NODES {
        seen += level.len();
        let nodes = join_all(level.iter().map(|p| node(bus, app, p)));
        let nodes = timeout_at(deadline, nodes).await.ok()?;
        let mut next = vec![];
        for (path, node) in level.into_iter().zip(nodes) {
            let Ok(node) = node else { continue };
            if !node.shown {
                continue;
            }
            if DOCUMENTS.contains(&node.role) {
                return Some(path);
            }
            next.extend(node.children);
        }
        level = next;
    }
    None
}

/// Level by level, so that a deadline leaves every level read so far.
async fn gather(
    bus: &Connection,
    app: &str,
    from: &str,
    mask: u32,
    deadline: Instant,
) -> (Vec<Part>, bool) {
    let mut parts: Vec<Part> = vec![];
    let mut level = vec![(None, from.to_owned())];
    while !level.is_empty() {
        if parts.len() + level.len() > NODES {
            return (parts, false);
        }
        let read = join_all(level.iter().map(|(_, path)| part(bus, app, path, mask)));
        let Ok(read) = timeout_at(deadline, read).await else {
            return (parts, false);
        };
        let mut next = vec![];
        for ((parent, _), read) in level.into_iter().zip(read) {
            // An object that went away or is hidden still has its mark in the parent's text.
            let (part, children) = read.ok().flatten().unwrap_or_else(|| {
                let nothing = Part {
                    role: 0,
                    text: String::new(),
                    name: String::new(),
                    children: vec![],
                };
                (nothing, vec![])
            });
            let index = parts.len();
            parts.push(part);
            if let Some(parent) = parent {
                let parent: &mut Part = &mut parts[parent];
                parent.children.push(index);
            }
            next.extend(children.into_iter().map(|path| (Some(index), path)));
        }
        level = next;
    }
    (parts, true)
}

async fn part(
    bus: &Connection,
    app: &str,
    path: &str,
    mask: u32,
) -> zbus::Result<Option<(Part, Vec<String>)>> {
    // The role first: the text of a password field is never asked for.
    let role: u32 = call!(bus, app, path, "Accessible", "GetRole", &());
    if role == PASSWORD {
        return Ok(None);
    }
    let (states, children, text, name) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetState", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetChildren", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Text", "GetText", &(0i32, -1i32))) },
        accessible_name(bus, app, path),
    );
    let (states, children): (Vec<u32>, Objects) = (states?, children?);
    if states.first().is_none_or(|s| s & mask != mask) {
        return Ok(None);
    }
    let part = Part {
        role,
        text: text.unwrap_or_default(),
        name: name.unwrap_or_default(),
        children: vec![],
    };
    let children = children.into_iter().filter(|(a, _)| a == app);
    Ok(Some((part, children.map(|(_, p)| p.to_string()).collect())))
}

fn write(parts: &[Part], at: usize, out: &mut String) {
    let part = &parts[at];
    let marks = part.text.matches(CHILD).count();
    let mut children = part.children.iter().copied().filter(|&c| {
        marks == part.children.len() || part.text.is_empty() || parts[c].role != STATIC
    });
    let before = out.len();
    for c in part.text.chars() {
        match c {
            CHILD => {
                if let Some(child) = children.next() {
                    set(parts, child, out);
                }
            }
            // The private use area holds icon fonts.
            '\u{e000}'..='\u{f8ff}' => {}
            c if c == '\n' || !c.is_control() => out.push(c),
            _ => out.push(' '),
        }
    }
    if part.text.is_empty() {
        for child in children {
            set(parts, child, out);
        }
    }
    if out[before..].trim().is_empty() {
        out.extend(part.name.chars().filter(|c| !c.is_control()));
    }
}

/// A child in its place: a link within the line, a cell beside the next, anything else on its own line.
fn set(parts: &[Part], child: usize, out: &mut String) {
    let role = parts[child].role;
    let inline = role == LINK || role == STATIC || TABLE_CELLS.contains(&role);
    if !inline && !out.ends_with('\n') {
        out.push('\n');
    }
    if TABLE_CELLS.contains(&role) {
        let mut cell = String::new();
        write(parts, child, &mut cell);
        out.push_str(&cell.split_whitespace().collect::<Vec<_>>().join(" "));
        out.push_str(" | ");
    } else {
        write(parts, child, out);
    }
    if !inline {
        out.push('\n');
    }
}
