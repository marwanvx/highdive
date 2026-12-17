//! Text values over AT-SPI: the focused editable field and the text element under a point.
//! Password fields are never read, and any failure or a missed deadline is "no text".
use super::*;
use tokio::time::timeout;

pub(super) const EDITABLE: u32 = 1 << 7;
pub(super) const FOCUSED: u32 = 1 << 12;
const PASSWORD_TEXT: u32 = 40;
const TEXT: &str = "org.a11y.atspi.Text";
/// One lookup, from the first bus call to the answer.
const READ_BUDGET: Duration = Duration::from_millis(250);
/// Longer texts are read around the caret, which is where typing lands.
pub(super) const WHOLE: i32 = 16384;

/// Which origin the point is relative to: the screen, or the window (GTK4 and Wayland clients).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coords {
    Screen = 0,
    Window = 1,
}

/// A bus connection kept between lookups: typing read-back asks several times per action.
#[derive(Default)]
pub struct Values {
    bus: Option<Connection>,
}

impl Values {
    /// Role and label only. Never fetch the value to classify an action.
    pub async fn target(
        &mut self,
        top: &Toplevel,
        at: Option<(f64, f64)>,
    ) -> Option<highdive_core::action::Element> {
        timeout(READ_BUDGET, async {
            let bus = self.bus().await.ok()?;
            let windows = windows(&bus).await.ok()?;
            let win = locate(&windows, top).filter(|w| w.active)?;
            let (dx, dy) = origin(top, win.size)?;
            let point = at.map(|(x, y)| ((x - f64::from(dx)) as i32, (y - f64::from(dy)) as i32));
            target_in(&bus, &win.app, &win.path, point).await.ok()?
        })
        .await
        .ok()?
    }

    /// Only a matched active window and a non-password editable node can supply OCR bounds.
    pub async fn field_bounds(&mut self, top: &Toplevel) -> Option<Rect> {
        timeout(READ_BUDGET, async {
            let bus = self.bus().await.ok()?;
            let windows = windows(&bus).await.ok()?;
            let win = locate(&windows, top).filter(|w| w.active)?;
            let (dx, dy) = origin(top, win.size)?;
            let path = focused_path(&bus, &win.app, &win.path).await?;
            let mut r = public_bounds(&bus, &win.app, &path).await.ok()??;
            r.x = r.x.checked_add(dx)?;
            r.y = r.y.checked_add(dy)?;
            Some(r)
        })
        .await
        .ok()?
    }

    async fn bus(&mut self) -> io::Result<Connection> {
        if self.bus.is_none() {
            self.bus = Some(connect().await.map_err(io::Error::other)?);
        }
        Ok(self.bus.clone().expect("just set"))
    }

    /// The text of the focused editable field of the active window. None when there is none, it
    /// exposes no text or it is a password field.
    pub async fn focused(&mut self) -> io::Result<Option<String>> {
        let bus = self.bus().await?;
        let found = timeout(READ_BUDGET, async {
            for win in windows(&bus).await?.iter().filter(|w| w.active) {
                if let Some(text) = focused_in(&bus, &win.app, &win.path).await? {
                    return Ok(Some(text));
                }
            }
            Ok(None)
        })
        .await;
        self.settle(found.unwrap_or(Ok(None)))
    }

    /// The text of the smallest text element of the active window that contains the point.
    pub async fn at(&mut self, coords: Coords, x: i32, y: i32) -> io::Result<Option<String>> {
        let bus = self.bus().await?;
        let found = timeout(READ_BUDGET, async {
            for win in windows(&bus).await?.iter().filter(|w| w.active) {
                if let Some(text) = text_in(&bus, &win.app, &win.path, coords, (x, y)).await? {
                    return Ok(Some(text));
                }
            }
            Ok(None)
        })
        .await;
        self.settle(found.unwrap_or(Ok(None)))
    }

    /// A failed lookup may mean the accessibility bus restarted: reconnect next time.
    fn settle<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if result.is_err() {
            self.bus = None;
        }
        result
    }
}

/// Showing nodes of a window, level by level, with their state word.
async fn showing(
    bus: &Connection,
    app: &str,
    window: &str,
    mut visit: impl FnMut(&str, u32) -> bool,
) {
    let (mut level, mut seen) = (vec![window.to_owned()], 0);
    while !level.is_empty() && seen < MAX_NODES {
        seen += level.len();
        let nodes = join_all(level.iter().map(|path| async move {
            let (states, children) = tokio::join!(
                async {
                    zbus::Result::Ok(call!(
                        bus,
                        app,
                        path.as_str(),
                        "Accessible",
                        "GetState",
                        &()
                    ))
                },
                async {
                    zbus::Result::Ok(call!(
                        bus,
                        app,
                        path.as_str(),
                        "Accessible",
                        "GetChildren",
                        &()
                    ))
                },
            );
            let (states, children): (Vec<u32>, Objects) = (states?, children?);
            zbus::Result::Ok((path.clone(), states.first().copied().unwrap_or(0), children))
        }))
        .await;
        let mut next = vec![];
        for (path, states, children) in nodes.into_iter().flatten() {
            if states & SHOWING_AND_VISIBLE != SHOWING_AND_VISIBLE {
                continue;
            }
            if visit(&path, states) {
                return;
            }
            next.extend(
                children
                    .into_iter()
                    .filter(|(a, _)| a == app)
                    .map(|(_, p)| p.to_string()),
            );
        }
        level = next;
    }
}

async fn focused_path(bus: &Connection, app: &str, window: &str) -> Option<String> {
    let mut field = None;
    showing(bus, app, window, |path, states| {
        let hit = states & FOCUSED != 0 && states & EDITABLE != 0;
        if hit {
            field = Some(path.to_owned());
        }
        hit
    })
    .await;
    field
}

pub(super) async fn focused_in(
    bus: &Connection,
    app: &str,
    window: &str,
) -> io::Result<Option<String>> {
    match focused_path(bus, app, window).await {
        Some(path) => match read(bus, app, &path).await.map_err(io::Error::other)? {
            Read::Text(text) => Ok(Some(text)),
            Read::Secret | Read::NoText => Ok(None),
        },
        None => Ok(None),
    }
}

pub(super) async fn text_in(
    bus: &Connection,
    app: &str,
    window: &str,
    coords: Coords,
    (x, y): (i32, i32),
) -> io::Result<Option<String>> {
    let hits = hits(bus, app, window, coords, (x, y)).await;
    // The smallest box without text (an icon over a label) falls through to the next one out.
    for path in &hits {
        match read(bus, app, path).await.map_err(io::Error::other)? {
            Read::Text(text) => return Ok(Some(text)),
            Read::Secret => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "password field",
                ));
            }
            Read::NoText => {}
        }
    }
    Ok(None)
}

enum Read {
    Text(String),
    /// A password field: nothing behind it may stand in for it.
    Secret,
    NoText,
}

/// The element's text; a password field and an element without the Text interface give none.
async fn read(bus: &Connection, app: &str, path: &str) -> zbus::Result<Read> {
    let role: u32 = call!(bus, app, path, "Accessible", "GetRole", &());
    if role == PASSWORD_TEXT {
        return Ok(Read::Secret);
    }
    let property = async |name: &str| -> zbus::Result<i32> {
        let value: OwnedVariant = bus
            .call_method(
                Some(app),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(TEXT, name),
            )
            .await?
            .body()
            .deserialize()?;
        i32::try_from(value)
    };
    let Ok(count) = property("CharacterCount").await else {
        return Ok(Read::NoText);
    };
    let (start, end) = if count <= WHOLE {
        (0, count)
    } else {
        let caret = property("CaretOffset").await.unwrap_or(count);
        ((caret - WHOLE / 2).max(0), (caret + WHOLE / 2).min(count))
    };
    Ok(Read::Text(call!(
        bus,
        app,
        path,
        "Text",
        "GetText",
        &(start, end)
    )))
}

pub(super) async fn public_bounds(
    bus: &Connection,
    app: &str,
    path: &str,
) -> zbus::Result<Option<Rect>> {
    let role: u32 = call!(bus, app, path, "Accessible", "GetRole", &());
    if role == PASSWORD_TEXT {
        return Ok(None);
    }
    let (x, y, width, height): Extents =
        call!(bus, app, path, "Component", "GetExtents", &(WINDOW_COORDS,));
    Ok(Some(Rect {
        x,
        y,
        width,
        height,
    }))
}

async fn hits(
    bus: &Connection,
    app: &str,
    window: &str,
    coords: Coords,
    (x, y): (i32, i32),
) -> Vec<String> {
    let mut paths = vec![];
    showing(bus, app, window, |path, _| {
        paths.push(path.to_owned());
        false
    })
    .await;
    let boxes = join_all(paths.iter().map(|path| async move {
        let e: Extents = call!(
            bus,
            app,
            path.as_str(),
            "Component",
            "GetExtents",
            &(coords as u32,)
        );
        zbus::Result::Ok((path, e))
    }))
    .await;
    let mut hits: Vec<_> = boxes
        .into_iter()
        .flatten()
        .filter(|(_, (ex, ey, w, h))| {
            *w > 0
                && *h > 0
                && (*ex..ex.saturating_add(*w)).contains(&x)
                && (*ey..ey.saturating_add(*h)).contains(&y)
        })
        .collect();
    hits.sort_by_key(|(_, (_, _, w, h))| i64::from(*w) * i64::from(*h));
    hits.into_iter().map(|(path, _)| path.clone()).collect()
}

pub(super) async fn target_in(
    bus: &Connection,
    app: &str,
    window: &str,
    at: Option<(i32, i32)>,
) -> zbus::Result<Option<highdive_core::action::Element>> {
    let paths = if let Some(point) = at {
        hits(bus, app, window, Coords::Window, point).await
    } else {
        let mut paths = Vec::new();
        showing(bus, app, window, |path, states| {
            if states & FOCUSED != 0 {
                paths.push(path.to_owned());
            }
            false
        })
        .await;
        paths.reverse();
        paths
    };
    for path in paths {
        let role: u32 = call!(bus, app, path.as_str(), "Accessible", "GetRole", &());
        let role = match role {
            PASSWORD_TEXT => "password text",
            60 => "terminal",
            _ => match INTERACTIVE.iter().find(|(id, _)| *id == role) {
                Some((_, role)) => *role,
                None => continue,
            },
        };
        let name = if role == "password text" {
            String::new()
        } else {
            super::accessible_name(bus, app, &path)
                .await
                .unwrap_or_default()
        };
        return Ok(Some(highdive_core::action::Element {
            role: role.into(),
            name,
        }));
    }
    Ok(None)
}
