//! AT-SPI walker over raw zbus: the `atspi` crate pins zbus 5 on async-io, a second D-Bus stack beside ours.
//!
//! Two paths to the candidates: `Collection.GetMatches` (Chrome, Electron, ATK toolkits) answers in one
//! round trip; toolkits without it (GTK4, Qt) get a breadth-first walk. Both stop at [`BUDGET`] and
//! keep what arrived. Positions are always asked in window coordinates: GTK4 and Wayland clients cannot
//! know screen positions, so the window-system origin is added once, after checking window sizes agree.
use crate::capture::filter::Rect;
use crate::elements::{CONTENT, Element, Handle, NAME_CHARS, Toplevel};
use futures_util::{StreamExt, future::join_all, stream::FuturesUnordered};
use std::{
    collections::{HashMap, HashSet},
    io,
    time::Duration,
};
use tokio::time::{Instant, timeout_at};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, connection::Builder};

/// Whether the desktop asks its apps to list their controls, after setting it when `set` says so. Without it
/// browsers and other toolkits that build the list on demand give none. A running app may need a restart.
/// `ScreenReaderEnabled` stays as it is: on GNOME it starts a screen reader.
pub async fn apps_list_controls(set: Option<bool>) -> zbus::Result<bool> {
    let bus = Connection::session().await?;
    let service = Some("org.a11y.Bus");
    let path = "/org/a11y/bus";
    let properties = Some("org.freedesktop.DBus.Properties");
    let name = ("org.a11y.Status", "IsEnabled");
    if let Some(on) = set {
        let value = zbus::Variant::from(on);
        bus.call_method(service, path, properties, "Set", &(name.0, name.1, value))
            .await?;
    }
    let reply = bus
        .call_method(service, path, properties, "Get", &name)
        .await?;
    reply.body().deserialize::<OwnedVariant>()?.try_into()
}

/// A cap, not a wait: a map cut short costs the model a blind reply, which takes seconds.
pub const BUDGET: Duration = Duration::from_millis(250);
pub use crate::elements::MAX_ELEMENTS;
const MAX_NODES: usize = 2000;
/// Chrome scans its whole tree when fewer objects match than asked for (~100 ms on a 5000-control page),
/// and stops early at the count: a count below what a screen shows keeps big pages inside the time box.
const MATCH_COUNT: i32 = 60;
const WINDOW_COORDS: u32 = 1;
const SIZE_SLACK: u32 = 3;

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const REGISTRY: &str = "org.a11y.atspi.Registry";
const FRAME: u32 = 23;
const DIALOG: u32 = 16;
const WINDOW: u32 = 69;
const ICON: u32 = 26;
const IMAGE: u32 = 27;
const PASSWORD_TEXT: u32 = 40;
/// Visible, interactive roles; password fields are absent on purpose.
const INTERACTIVE: [(u32, &str); 16] = [
    (7, "checkbox"),
    (8, "checkbox"),
    (11, "combobox"),
    (32, "listitem"),
    (35, "menuitem"),
    (37, "tab"),
    (43, "button"),
    (44, "radio"),
    (45, "menuitem"),
    (51, "slider"),
    (52, "spinbutton"),
    (61, "textbox"),
    (62, "button"),
    (79, "textbox"),
    (88, "link"),
    (91, "treeitem"),
];
const NULL: &str = "/org/a11y/atspi/null";
const ACTIVE: u32 = 1 << 1;
pub(crate) const SHOWING_AND_VISIBLE: u32 = 1 << 25 | 1 << 30;

type Object = (String, OwnedObjectPath);
type Objects = Vec<Object>;
type Extents = (i32, i32, i32, i32);

macro_rules! call {
    ($bus:expr, $app:expr, $path:expr, $iface:literal, $method:literal, $body:expr) => {
        $bus.call_method(
            Some($app),
            $path,
            Some(concat!("org.a11y.atspi.", $iface)),
            $method,
            $body,
        )
        .await?
        .body()
        .deserialize()?
    };
}

mod act;
mod heard;
mod names;
mod user;
mod value;
pub use value::{Coords, Values};

pub async fn connect() -> zbus::Result<Connection> {
    let address: String = Connection::session()
        .await?
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    Builder::address(address.as_str()).build().await
}

#[derive(Clone, Debug)]
pub struct Win {
    app: String,
    path: String,
    pid: u32,
    /// Window coordinates: size is what matters, the origin is expected near zero.
    size: (i32, i32),
    /// What the toolkit claims in screen coordinates; only trusted when it matches the window system.
    screen: (i32, i32),
    active: bool,
    /// It was only now asked for what is in it: see `app_windows`.
    woken: bool,
}

/// What a woken window holds arrives in parts, some 20 ms apart.
const PARTS: Duration = Duration::from_millis(40);

/// How long one application may take to list its windows, well inside every caller's budget.
pub(crate) const APP_BUDGET: Duration = Duration::from_millis(200);

/// The windows of the process `only`, or of every application.
pub async fn windows(bus: &Connection, only: Option<u32>) -> io::Result<Vec<Win>> {
    let limit = highdive_core::budget::scaled(APP_BUDGET);
    Ok(listed(bus, only, Some(limit)).await?.0)
}

/// The windows, and the processes of the applications that did not answer in `limit`. With `only`, no
/// other application is asked: a desktop has dozens, and this runs several times for every action.
pub(crate) async fn listed(
    bus: &Connection,
    only: Option<u32>,
    limit: Option<Duration>,
) -> io::Result<(Vec<Win>, Vec<u32>)> {
    let apps: zbus::Result<Objects> =
        async { Ok(call!(bus, REGISTRY, ROOT, "Accessible", "GetChildren", &())) }.await;
    let apps = apps.map_err(io::Error::other)?;
    let per_app = join_all(apps.iter().map(|(app, _)| async move {
        // The bus daemon answers this, so a hung application is still known by its process.
        let pid: u32 = bus
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetConnectionUnixProcessID",
                &(app.as_str(),),
            )
            .await?
            .body()
            .deserialize()?;
        if only.is_some_and(|only| only != pid) {
            return Ok((pid, Ok(Ok(vec![]))));
        }
        let wins = app_windows(bus, app, pid, only.is_some());
        let wins = match limit {
            Some(limit) => tokio::time::timeout(limit, wins).await,
            None => Ok(wins.await),
        };
        zbus::Result::Ok((pid, wins))
    }))
    .await;
    // One app that answers badly or not at all must not hide the others.
    let (mut windows, mut silent) = (vec![], vec![]);
    for (pid, wins) in per_app.into_iter().filter_map(Result::ok) {
        match wins {
            Ok(Ok(wins)) => windows.extend(wins),
            Ok(Err(_)) => {}
            Err(_) => silent.push(pid),
        }
    }
    Ok((windows, silent))
}

/// `wake`: the windows are about to be read. Chromium hands over what is in a window only after somebody asked for
/// an object's attributes, as every screen reader does; its other answers do not show that anything is missing.
async fn app_windows(bus: &Connection, app: &str, pid: u32, wake: bool) -> zbus::Result<Vec<Win>> {
    let children: Objects = call!(bus, app, ROOT, "Accessible", "GetChildren", &());
    let found = join_all(
        children
            .iter()
            .filter(|(a, _)| a == app)
            .map(|(_, path)| async move {
                let path = path.as_str();
                let role: u32 = call!(bus, app, path, "Accessible", "GetRole", &());
                if ![FRAME, DIALOG, WINDOW].contains(&role) {
                    return zbus::Result::Ok(None);
                }
                let extents = async |coords: u32| -> zbus::Result<Extents> {
                    Ok(call!(bus, app, path, "Component", "GetExtents", &(coords,)))
                };
                let states = async || -> zbus::Result<Vec<u32>> {
                    Ok(call!(bus, app, path, "Accessible", "GetState", &()))
                };
                let attributes = async || -> zbus::Result<HashMap<String, String>> {
                    Ok(call!(bus, app, path, "Accessible", "GetAttributes", &()))
                };
                let mut woken = false;
                if wake {
                    let inside: Objects = call!(bus, app, path, "Accessible", "GetChildren", &());
                    woken = inside.iter().any(|(_, child)| child.as_str() == NULL);
                    // Each time: a browser stops again when nobody asks for a while.
                    let _ = attributes().await;
                }
                let (local, screen, states) =
                    tokio::try_join!(extents(WINDOW_COORDS), extents(0), states())?;
                Ok(Some(Win {
                    app: app.to_owned(),
                    path: path.to_owned(),
                    pid,
                    size: (local.2, local.3),
                    screen: (screen.0, screen.1),
                    active: states.first().is_some_and(|s| s & ACTIVE != 0),
                    woken,
                }))
            }),
    )
    .await;
    Ok(found.into_iter().filter_map(|w| w.ok().flatten()).collect())
}

fn near(a: i32, b: i32) -> bool {
    a.abs_diff(b) <= SIZE_SLACK
}

/// The window origin the toolkit's window coordinates start from, for a window of this size.
fn origin(top: &Toplevel, size: (i32, i32)) -> Option<(i32, i32)> {
    [top.client, top.frame]
        .into_iter()
        .find(|r| near(r.width, size.0) && near(r.height, size.1))
        .map(|r| (r.x, r.y))
}

/// The accessible window that is this top-level, or none when the match is not unique.
pub fn locate<'a>(windows: &'a [Win], top: &Toplevel) -> Option<&'a Win> {
    let same: Vec<&Win> = windows
        .iter()
        .filter(|w| top.pid.is_none_or(|p| p == w.pid) && origin(top, w.size).is_some())
        .collect();
    let unique = |list: Vec<&'a Win>| match list.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    if same.len() == 1 {
        return same.first().copied();
    }
    let at_origin: Vec<&Win> = same
        .iter()
        .copied()
        .filter(|w| {
            [top.client, top.frame]
                .iter()
                .any(|r| near(r.x, w.screen.0) && near(r.y, w.screen.1))
        })
        .collect();
    unique(at_origin).or_else(|| {
        unique(
            same.into_iter()
                .filter(|w| top.focused && w.active)
                .collect(),
        )
    })
}

/// The application, window path and window-coordinate origin of the accessible window that is `top`.
pub fn find<'a>(windows: &'a [Win], top: &Toplevel) -> Option<(&'a str, &'a str, (i32, i32))> {
    let win = locate(windows, top)?;
    Some((&win.app, &win.path, origin(top, win.size)?))
}

pub async fn map(
    bus: &Connection,
    windows: &[Win],
    top: &Toplevel,
) -> io::Result<(Vec<Element>, bool)> {
    let win =
        locate(windows, top).ok_or_else(|| io::Error::other("no accessible window matches"))?;
    let (dx, dy) = origin(top, win.size).ok_or_else(|| io::Error::other("window size differs"))?;
    let deadline = Instant::now() + highdive_core::budget::scaled(BUDGET);
    let (mut elements, mut complete) = walk(bus, &win.app, &win.path, deadline).await?;
    if win.woken {
        loop {
            tokio::time::sleep(PARTS).await;
            let more = walk(bus, &win.app, &win.path, deadline).await?;
            if more.0.len() <= elements.len() {
                break;
            }
            (elements, complete) = more;
        }
    }
    for e in &mut elements {
        e.rect.x = e
            .rect
            .x
            .checked_add(dx)
            .ok_or_else(|| io::Error::other("extent overflow"))?;
        e.rect.y = e
            .rect
            .y
            .checked_add(dy)
            .ok_or_else(|| io::Error::other("extent overflow"))?;
    }
    Ok((elements, complete))
}

/// Elements in window coordinates, in tree order, and whether the walk finished inside the deadline.
pub async fn walk(
    bus: &Connection,
    app: &str,
    window: &str,
    deadline: Instant,
) -> io::Result<(Vec<Element>, bool)> {
    // A timeout still takes a reply that is already there, so a spent budget is checked first.
    if Instant::now() >= deadline {
        return Ok((Vec::new(), false));
    }
    // A search that spent everything would leave nothing to describe what it found with.
    let search = Instant::now() + (deadline - Instant::now()) * 2 / 3;
    let mut complete = true;
    let (mut candidates, cap) = match matches(bus, app, window, search, &[]).await {
        Ok(found) => (found, MATCH_COUNT as usize),
        Err(_) => (
            breadth_first(bus, app, window, search, &mut complete).await,
            MAX_ELEMENTS,
        ),
    };
    complete &= candidates.len() < cap;
    // Full of links, it may lack the button the user means: look once more, for controls alone.
    if cap == MATCH_COUNT as usize
        && !complete
        && let Ok(controls) = matches(bus, app, window, search, &CONTENT).await
    {
        let known: HashSet<String> = candidates.iter().cloned().collect();
        candidates.extend(controls.into_iter().filter(|c| !known.contains(c)));
    }
    let bounds = async {
        zbus::Result::<Extents>::Ok(call!(
            bus,
            app,
            window,
            "Component",
            "GetExtents",
            &(WINDOW_COORDS,)
        ))
    };
    let Ok(bounds) = timeout_at(deadline, bounds).await else {
        return Ok((Vec::new(), false));
    };
    let bounds = bounds.map_err(io::Error::other)?;
    let mut pending: FuturesUnordered<_> = candidates
        .iter()
        .take(MAX_ELEMENTS)
        .enumerate()
        .map(|(i, path)| async move { (i, describe(bus, app, path, bounds).await) })
        .collect();
    let mut found = Vec::new();
    loop {
        match timeout_at(deadline, pending.next()).await {
            Ok(Some((i, Ok(Some(e))))) => found.push((i, e)),
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => {
                complete = false;
                break;
            }
        }
    }
    found.sort_by_key(|(i, _)| *i);
    let mut found: Vec<Element> = found.into_iter().map(|(_, e)| e).collect();
    let unnamed = found.iter_mut().filter(|e| e.name.trim().is_empty());
    join_all(unnamed.map(|e| async move {
        // Out of time, it stays listed without a name.
        let Some(path) = e.handle.as_ref().map(|h| h.object.clone()) else {
            return;
        };
        if let Ok(name) = timeout_at(deadline, names::borrowed(bus, app, &path, e)).await {
            e.borrowed = !name.is_empty();
            e.name = name;
        }
    }))
    .await;
    Ok((found, complete))
}

async fn matches(
    bus: &Connection,
    app: &str,
    window: &str,
    deadline: Instant,
    without: &[&str],
) -> zbus::Result<Vec<String>> {
    const ALL: i32 = 1;
    const ANY: i32 = 2;
    let mut roles = vec![0i32; 4];
    for (role, _) in INTERACTIVE.iter().filter(|(_, r)| !without.contains(r)) {
        roles[(role / 32) as usize] |= 1 << (role % 32);
    }
    let rule = (
        vec![SHOWING_AND_VISIBLE as i32, 0],
        ALL,
        HashMap::<String, String>::new(),
        ALL,
        roles,
        ANY,
        Vec::<String>::new(),
        ALL,
        false,
    );
    let found: zbus::Result<Objects> = timeout_at(deadline, async {
        Ok(call!(
            bus,
            app,
            window,
            "Collection",
            "GetMatches",
            &(rule, 1u32, MATCH_COUNT, true)
        ))
    })
    .await
    .map_err(|_| zbus::Error::Failure("deadline".into()))?;
    Ok(found?
        .into_iter()
        .filter(|(a, _)| a == app)
        .map(|(_, p)| p.to_string())
        .collect())
}

pub(crate) struct Node {
    pub role: u32,
    pub shown: bool,
    interactive: bool,
    pub children: Vec<String>,
}

/// The standard D-Bus error, whichever way zbus carries it.
pub(crate) fn fdo(e: zbus::Error) -> zbus::fdo::Error {
    match e {
        zbus::Error::FDO(e) => *e,
        e => e.into(),
    }
}

pub(crate) async fn node(bus: &Connection, app: &str, path: &str) -> zbus::Result<Node> {
    let (role, states, children) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetRole", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetState", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetChildren", &())) },
    );
    let (role, states, children): (u32, Vec<u32>, Objects) = (role?, states?, children?);
    Ok(Node {
        role,
        shown: states
            .first()
            .is_some_and(|s| s & SHOWING_AND_VISIBLE == SHOWING_AND_VISIBLE),
        interactive: INTERACTIVE.iter().any(|(r, _)| *r == role),
        children: children
            .into_iter()
            .filter(|(a, _)| a == app)
            .map(|(_, p)| p.to_string())
            .collect(),
    })
}

/// Level by level, so a deadline keeps every level finished so far. Hidden subtrees are skipped.
async fn breadth_first(
    bus: &Connection,
    app: &str,
    window: &str,
    deadline: Instant,
    complete: &mut bool,
) -> Vec<String> {
    let (mut level, mut found, mut seen) = (vec![window.to_owned()], vec![], 0);
    while !level.is_empty() {
        seen += level.len();
        let step = join_all(level.iter().map(|p| node(bus, app, p)));
        let Ok(nodes) = timeout_at(deadline, step).await else {
            *complete = false;
            break;
        };
        let mut next = vec![];
        for (path, node) in level.into_iter().zip(nodes) {
            let Ok(node) = node else { continue };
            if !node.shown {
                continue;
            }
            if node.interactive {
                found.push(path);
            }
            next.extend(node.children);
        }
        if seen + next.len() > MAX_NODES {
            *complete = false;
            break;
        }
        level = next;
    }
    found
}

/// The parent inside the same application.
async fn parent(bus: &Connection, app: &str, path: &str) -> zbus::Result<Option<String>> {
    let value: OwnedVariant = bus
        .call_method(
            Some(app),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.a11y.atspi.Accessible", "Parent"),
        )
        .await?
        .body()
        .deserialize()?;
    let (owner, parent) = Object::try_from(value)?;
    Ok((owner == app && parent.as_str() != NULL).then(|| parent.to_string()))
}

fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(NAME_CHARS)
        .collect::<String>()
        .trim_end_matches('\n')
        .into()
}

async fn accessible_name(bus: &Connection, app: &str, path: &str) -> zbus::Result<String> {
    text(bus, app, path, "Name").await
}

async fn text(bus: &Connection, app: &str, path: &str, property: &str) -> zbus::Result<String> {
    let name: OwnedVariant = bus
        .call_method(
            Some(app),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.a11y.atspi.Accessible", property),
        )
        .await?
        .body()
        .deserialize()?;
    zbus::Result::Ok(String::try_from(name).unwrap_or_default())
}

async fn describe(
    bus: &Connection,
    app: &str,
    path: &str,
    window: Extents,
) -> zbus::Result<Option<Element>> {
    let (role, name, extents, states) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetRole", &())) },
        accessible_name(bus, app, path),
        async {
            zbus::Result::Ok(call!(
                bus,
                app,
                path,
                "Component",
                "GetExtents",
                &(WINDOW_COORDS,)
            ))
        },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetState", &())) },
    );
    let states: Vec<u32> = states?;
    if !states
        .first()
        .is_some_and(|s| s & SHOWING_AND_VISIBLE == SHOWING_AND_VISIBLE)
    {
        return Ok(None);
    }
    let (role, name, (x, y, width, height)): (u32, String, Extents) = (role?, name?, extents?);
    let Some((_, role)) = INTERACTIVE.iter().find(|(r, _)| *r == role) else {
        return Ok(None);
    };
    let (ww, wh) = (window.2, window.3);
    // Toolkits report 0x0, off-window or sentinel boxes for things they do not draw.
    let inside = x < ww && y < wh && x.saturating_add(width) > 0 && y.saturating_add(height) > 0;
    if width <= 0 || height <= 0 || x == i32::MIN || y == i32::MIN || !inside {
        return Ok(None);
    }
    Ok(Some(Element {
        role,
        name: clean(&name),
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        borrowed: false,
        handle: Some(Handle {
            app: app.to_owned(),
            object: path.to_owned(),
        }),
    }))
}

#[cfg(test)]
mod tests;
