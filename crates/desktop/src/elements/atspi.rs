//! AT-SPI walker over raw zbus: the `atspi` crate pins zbus 5 on async-io, a second D-Bus stack beside ours.
//!
//! Two paths to the candidates: `Collection.GetMatches` (Chrome, Electron, ATK toolkits) answers in one
//! round trip; toolkits without it (GTK4, Qt) get a breadth-first walk. Both stop at [`BUDGET`] and
//! keep what arrived. Positions are always asked in window coordinates: GTK4 and Wayland clients cannot
//! know screen positions, so the window-system origin is added once, after checking window sizes agree.
use super::{Element, Toplevel};
use crate::capture::filter::Rect;
use futures_util::{StreamExt, future::join_all, stream::FuturesUnordered};
use std::{collections::HashMap, io, time::Duration};
use tokio::time::{Instant, timeout_at};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, connection::Builder};

pub const BUDGET: Duration = Duration::from_millis(80);
pub const MAX_ELEMENTS: usize = 150;
const MAX_NODES: usize = 2000;
/// Chrome scans its whole tree when fewer objects match than asked for (~100 ms on a 5000-control page),
/// and stops early at the count: a count below what a screen shows keeps big pages inside the time box.
const MATCH_COUNT: i32 = 60;
const NAME_CHARS: usize = 100;
const WINDOW_COORDS: u32 = 1;
const SIZE_SLACK: i32 = 3;

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const REGISTRY: &str = "org.a11y.atspi.Registry";
const FRAME: u32 = 23;
const DIALOG: u32 = 16;
const WINDOW: u32 = 69;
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
const ACTIVE: u32 = 1 << 1;
pub(crate) const SHOWING_AND_VISIBLE: u32 = 1 << 25 | 1 << 30;

type Objects = Vec<(String, OwnedObjectPath)>;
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

/// A top-level accessible window of one application.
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
}

pub async fn windows(bus: &Connection) -> io::Result<Vec<Win>> {
    let apps: zbus::Result<Objects> =
        async { Ok(call!(bus, REGISTRY, ROOT, "Accessible", "GetChildren", &())) }.await;
    let apps = apps.map_err(io::Error::other)?;
    let per_app = join_all(apps.iter().map(|(app, _)| app_windows(bus, app))).await;
    // One app that answers badly must not hide the others.
    Ok(per_app
        .into_iter()
        .filter_map(Result::ok)
        .flatten()
        .collect())
}

async fn app_windows(bus: &Connection, app: &str) -> zbus::Result<Vec<Win>> {
    let pid: u32 = bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &(app,),
        )
        .await?
        .body()
        .deserialize()?;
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
                let local: Extents =
                    call!(bus, app, path, "Component", "GetExtents", &(WINDOW_COORDS,));
                let screen: Extents = call!(bus, app, path, "Component", "GetExtents", &(0u32,));
                let states: Vec<u32> = call!(bus, app, path, "Accessible", "GetState", &());
                Ok(Some(Win {
                    app: app.to_owned(),
                    path: path.to_owned(),
                    pid,
                    size: (local.2, local.3),
                    screen: (screen.0, screen.1),
                    active: states.first().is_some_and(|s| s & ACTIVE != 0),
                }))
            }),
    )
    .await;
    Ok(found.into_iter().filter_map(|w| w.ok().flatten()).collect())
}

fn near(a: i32, b: i32) -> bool {
    (a - b).abs() <= SIZE_SLACK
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

pub(crate) async fn mask_window(
    scene: &mut crate::capture::filter::Scene,
    top: &Toplevel,
) -> io::Result<()> {
    use crate::capture::filter::accessibility::{Coordinates, add_masks};
    let bus = connect().await.map_err(io::Error::other)?;
    let windows = windows(&bus).await?;
    let win =
        locate(&windows, top).ok_or_else(|| io::Error::other("no matching accessible window"))?;
    let (client_x, client_y) =
        origin(top, win.size).ok_or_else(|| io::Error::other("window size differs"))?;
    add_masks(
        scene,
        &bus,
        &win.app,
        &win.path,
        Coordinates::Window { client_x, client_y },
    )
    .await
}

pub async fn map(
    bus: &Connection,
    windows: &[Win],
    top: &Toplevel,
) -> io::Result<(Vec<Element>, bool)> {
    let win =
        locate(windows, top).ok_or_else(|| io::Error::other("no accessible window matches"))?;
    let (dx, dy) = origin(top, win.size).ok_or_else(|| io::Error::other("window size differs"))?;
    let (mut elements, complete) = walk(bus, &win.app, &win.path, Instant::now() + BUDGET).await?;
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
    let mut complete = true;
    let (candidates, cap) = match matches(bus, app, window, deadline).await {
        Ok(found) => (found, MATCH_COUNT as usize),
        Err(_) => (
            breadth_first(bus, app, window, deadline, &mut complete).await,
            MAX_ELEMENTS,
        ),
    };
    complete &= candidates.len() < cap;
    let bounds: zbus::Result<Extents> = async {
        Ok(call!(
            bus,
            app,
            window,
            "Component",
            "GetExtents",
            &(WINDOW_COORDS,)
        ))
    }
    .await;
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
    Ok((found.into_iter().map(|(_, e)| e).collect(), complete))
}

/// Showing, interactive objects under `window`, asked of the toolkit in one call.
async fn matches(
    bus: &Connection,
    app: &str,
    window: &str,
    deadline: Instant,
) -> zbus::Result<Vec<String>> {
    const ALL: i32 = 1;
    const ANY: i32 = 2;
    let mut roles = vec![0i32; 4];
    for (role, _) in INTERACTIVE {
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

struct Node {
    shown: bool,
    role: u32,
    foreign: bool,
    children: Vec<String>,
}

async fn node(bus: &Connection, app: &str, path: &str) -> zbus::Result<Node> {
    let (role, states, children) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetRole", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetState", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetChildren", &())) },
    );
    let (role, states, children): (u32, Vec<u32>, Objects) = (role?, states?, children?);
    Ok(Node {
        shown: states
            .first()
            .is_some_and(|s| s & SHOWING_AND_VISIBLE == SHOWING_AND_VISIBLE),
        role,
        foreign: children.iter().any(|(a, _)| a != app),
        children: children
            .into_iter()
            .filter(|(a, _)| a == app)
            .map(|(_, p)| p.to_string())
            .collect(),
    })
}

/// GTK4 and Qt can lack Collection. A partial element map is useful, but a partial mask is unsafe.
pub(crate) async fn mask_paths(
    bus: &Connection,
    app: &str,
    window: &str,
    roles: &[u32],
) -> io::Result<Objects> {
    let mut level = vec![window.to_owned()];
    let mut seen = 0;
    let mut found = vec![];
    while !level.is_empty() {
        seen += level.len();
        if seen > MAX_NODES {
            return Err(io::Error::other("accessibility tree too large"));
        }
        let nodes = join_all(level.iter().map(|p| node(bus, app, p))).await;
        let mut next = vec![];
        for (path, result) in level.into_iter().zip(nodes) {
            let item = result.map_err(io::Error::other)?;
            if item.foreign {
                return Err(io::Error::other("foreign accessibility child"));
            }
            if item.shown && roles.contains(&item.role) {
                found.push((
                    app.to_owned(),
                    OwnedObjectPath::try_from(path).map_err(io::Error::other)?,
                ));
            }
            next.extend(item.children);
        }
        level = next;
    }
    Ok(found)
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
            if INTERACTIVE.iter().any(|(r, _)| *r == node.role) {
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

async fn describe(
    bus: &Connection,
    app: &str,
    path: &str,
    window: Extents,
) -> zbus::Result<Option<Element>> {
    let (role, name, extents, states) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetRole", &())) },
        async {
            let name: OwnedVariant = bus
                .call_method(
                    Some(app),
                    path,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.a11y.atspi.Accessible", "Name"),
                )
                .await?
                .body()
                .deserialize()?;
            zbus::Result::Ok(String::try_from(name).unwrap_or_default())
        },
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
        name: name
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_CHARS)
            .collect(),
        rect: Rect {
            x,
            y,
            width,
            height,
        },
    }))
}

#[cfg(test)]
mod tests;
