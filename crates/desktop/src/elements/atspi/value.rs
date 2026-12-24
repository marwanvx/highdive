//! Text values over AT-SPI: the focused editable field and the text element under a point.
//! Password fields are never read, and any failure or a missed deadline is "no text".
use super::*;
use std::ops::Range;
use tokio::time::timeout;

pub(super) const EDITABLE: u32 = 1 << 7;
pub(super) const FOCUSED: u32 = 1 << 12;
const PASSWORD_TEXT: u32 = 40;
const ALERT: u32 = 2;
const FILE_CHOOSER: u32 = 19;
/// Second state word: ATSPI_STATE_IS_DEFAULT (39).
const IS_DEFAULT: u32 = 1 << 7;
const PLAIN_TEXT: [u32; 2] = [61, 79];
const DEFUNCT_OR_STALE: u32 = (1 << 6) | (1 << 27);
pub(super) const TEXT: &str = "org.a11y.atspi.Text";
/// One lookup, from the first bus call to the answer.
const READ_BUDGET: Duration = Duration::from_millis(250);
/// An ambiguity scan is only useful if it can finish within the existing read budget.
const SCOPED_NODES: usize = 128;
/// Longer texts are read around the caret, which is where typing lands.
pub(super) const WHOLE: i32 = 16384;

/// Which origin the point is relative to: the screen, or the window (GTK4 and Wayland clients).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coords {
    Screen = 0,
    Window = 1,
}

/// Private, in-memory identity of one focused editable object. Never a tool result or log field.
#[derive(Clone, PartialEq, Eq)]
pub struct FieldTarget {
    window: u64,
    bus_epoch: u64,
    app: String,
    accessible_window: String,
    object: String,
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

    /// Whether this is the very object the element map handed out.
    pub fn is(&self, handle: &super::Handle) -> bool {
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

/// A bus connection kept between lookups: typing read-back asks several times per action.
#[derive(Default)]
pub struct Values {
    bus: Option<Connection>,
    bus_epoch: u64,
    /// Listening on the connection of this epoch.
    heard: Option<(u64, super::heard::Heard)>,
}

impl Values {
    /// Before an input: from now on, note what the applications announce.
    pub async fn listen(&mut self) {
        let Ok(bus) = self.bus().await else { return };
        if let Some((epoch, heard)) = &self.heard
            && *epoch == self.bus_epoch
        {
            return heard.reset();
        }
        let started = timeout(READ_BUDGET, super::heard::Heard::start(&bus)).await;
        let Ok(Ok(heard)) = started else { return };
        let _ = timeout(READ_BUDGET, async {
            let windows = windows(&bus).await.ok()?;
            let win = windows.iter().find(|w| w.active)?;
            let mut focus = None;
            showing(&bus, &win.app, &win.path, MAX_NODES, |path, states, _| {
                if states & FOCUSED != 0 {
                    focus = Some(path.to_owned());
                }
                focus.is_some()
            })
            .await;
            heard.begin(win.app.clone(), focus?);
            Some(())
        })
        .await;
        self.heard = Some((self.bus_epoch, heard));
    }

    /// After an input: where the keyboard went, or which field got the text. None when the
    /// application did not say.
    pub async fn heard(&mut self, typing: bool) -> Option<String> {
        let bus = self.bus.clone()?;
        let (epoch, heard) = self.heard.as_ref()?;
        if *epoch != self.bus_epoch {
            return None;
        }
        heard.answer(&bus, typing).await
    }

    /// Reads and acts over this connection instead of the session's accessibility bus.
    #[cfg(test)]
    pub(super) fn over(bus: Connection) -> Self {
        Self {
            bus: Some(bus),
            bus_epoch: 1,
            heard: None,
        }
    }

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

    /// Elements of `top`, at most [`super::MAX_ELEMENTS`].
    pub async fn map(&mut self, top: &Toplevel) -> io::Result<Vec<Element>> {
        let bus = self.bus().await?;
        let windows = windows(&bus).await;
        let windows = self.settle(windows)?;
        Ok(super::map(&bus, &windows, top).await?.0)
    }

    pub(super) async fn bus(&mut self) -> io::Result<Connection> {
        if self.bus.is_none() {
            self.bus = Some(connect().await.map_err(io::Error::other)?);
            self.bus_epoch = self.bus_epoch.wrapping_add(1);
        }
        Ok(self.bus.clone().expect("just set"))
    }

    /// Target evidence requires a compositor window bound to the active accessible window.
    /// Unscoped or partial values may still serve as best-effort readback, never as a proof.
    pub async fn focused(
        &mut self,
        top: Option<(u64, Toplevel)>,
        query: FieldQuery<'_>,
    ) -> io::Result<Option<FieldSample>> {
        let found = timeout(READ_BUDGET, async {
            let bus = self.bus().await?;
            let requested = match query {
                FieldQuery::After(Some(target)) => Some(target),
                _ => None,
            };
            if let Some(target) = requested
                && (top.map(|(id, _)| id) != Some(target.window)
                    || self.bus_epoch != target.bus_epoch)
            {
                return Ok(None);
            }
            let windows = windows(&bus).await?;
            let matched = top.and_then(|(id, top)| Some((id, focused_window(&windows, &top)?)));
            if requested.is_some() && matched.is_none() {
                return Ok(None);
            }
            for win in windows.iter().filter(|w| match matched {
                Some((_, matched)) => std::ptr::eq(*w, matched),
                None => w.active,
            }) {
                let (path, scoped) = if matched.is_some() {
                    let Some((path, unique)) = scoped_path(&bus, &win.app, &win.path).await else {
                        continue;
                    };
                    (path, unique)
                } else {
                    let Some(path) = focused_path(&bus, &win.app, &win.path).await else {
                        continue;
                    };
                    (path, false)
                };
                let target = matched.filter(|_| scoped).map(|(id, _)| {
                    FieldTarget::new(
                        id,
                        self.bus_epoch,
                        win.app.clone(),
                        win.path.clone(),
                        path.clone(),
                    )
                });
                if requested.is_some() && requested != target.as_ref() {
                    return Ok(None);
                }
                match read_field(&bus, &win.app, &path, target, query)
                    .await
                    .map_err(io::Error::other)?
                {
                    Some(sample) => return Ok(Some(sample)),
                    None => continue,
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
    pub(super) fn settle<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if result.is_err() {
            self.bus = None;
        }
        result
    }
}

/// The accessible window of the toplevel the window system says has focus. A toolkit that never
/// reports ACTIVE (Chrome under some window managers) still matches, unless another of its windows
/// claims it.
pub(super) fn focused_window<'a>(windows: &'a [Win], top: &Toplevel) -> Option<&'a Win> {
    let pid = top.pid?;
    locate(windows, top)
        .filter(|win| win.pid == pid && win.app.starts_with(':'))
        .filter(|win| win.active || !windows.iter().any(|w| w.pid == pid && w.active))
}

/// Showing nodes of a window, level by level, with their state word.
async fn showing(
    bus: &Connection,
    app: &str,
    window: &str,
    limit: usize,
    mut visit: impl FnMut(&str, u32, usize) -> bool,
) -> bool {
    let (mut level, mut seen) = (vec![window.to_owned()], 0);
    let mut complete = true;
    while !level.is_empty() && seen < limit {
        if level.len() > limit - seen {
            level.truncate(limit - seen);
            complete = false;
        }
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
        for node in nodes {
            let Ok((path, states, children)) = node else {
                complete = false;
                continue;
            };
            if states & SHOWING_AND_VISIBLE != SHOWING_AND_VISIBLE {
                continue;
            }
            if visit(&path, states, seen) {
                return false;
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
    complete && level.is_empty()
}

pub(super) async fn scoped_path(
    bus: &Connection,
    app: &str,
    window: &str,
) -> Option<(String, bool)> {
    let mut field = None;
    let complete = showing(bus, app, window, MAX_NODES, |path, states, seen| {
        if states & (FOCUSED | EDITABLE) == FOCUSED | EDITABLE {
            if field.is_some() {
                return true;
            }
            field = Some(path.to_owned());
        }
        // For a large tree, keep the ordinary first-field read rather than waiting for an
        // exhaustive ambiguity check; it will not yield a typed proof.
        seen >= SCOPED_NODES && field.is_some()
    })
    .await;
    field.map(|path| (path, complete))
}

async fn focused_path(bus: &Connection, app: &str, window: &str) -> Option<String> {
    let mut field = None;
    showing(bus, app, window, MAX_NODES, |path, states, _| {
        let hit = states & FOCUSED != 0 && states & EDITABLE != 0;
        if hit {
            field = Some(path.to_owned());
        }
        hit
    })
    .await;
    field
}

#[cfg(test)]
pub(super) async fn focused_in(
    bus: &Connection,
    app: &str,
    window: &str,
) -> io::Result<Option<String>> {
    match focused_path(bus, app, window).await {
        Some(path) => match read(bus, app, &path).await.map_err(io::Error::other)? {
            Read::Text { text, .. } => Ok(Some(text)),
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
            Read::Text { text, .. } => return Ok(Some(text)),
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

pub(super) enum Read {
    Text {
        text: String,
        complete: bool,
        role: u32,
    },
    /// A password field: nothing behind it may stand in for it.
    Secret,
    NoText,
}

pub(super) async fn text_property(
    bus: &Connection,
    app: &str,
    path: &str,
    name: &str,
) -> zbus::Result<i32> {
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
}

/// The element's text; a password field and an element without the Text interface give none.
pub(super) async fn read(bus: &Connection, app: &str, path: &str) -> zbus::Result<Read> {
    let role: u32 = call!(bus, app, path, "Accessible", "GetRole", &());
    if role == PASSWORD_TEXT {
        return Ok(Read::Secret);
    }
    let Ok(count) = text_property(bus, app, path, "CharacterCount").await else {
        return Ok(Read::NoText);
    };
    if count < 0 {
        return Ok(Read::NoText);
    }
    let (start, end) = if count <= WHOLE {
        (0, count)
    } else {
        let caret = text_property(bus, app, path, "CaretOffset")
            .await
            .unwrap_or(count)
            .clamp(0, count);
        (
            (caret - WHOLE / 2).max(0),
            caret.saturating_add(WHOLE / 2).min(count),
        )
    };
    let text: String = call!(bus, app, path, "Text", "GetText", &(start, end));
    let complete = count <= WHOLE && text.chars().count() == count as usize;
    Ok(Read::Text {
        text,
        complete,
        role,
    })
}

async fn plain_focused(bus: &Connection, app: &str, path: &str) -> zbus::Result<bool> {
    let states: Vec<u32> = call!(bus, app, path, "Accessible", "GetState", &());
    let must = FOCUSED | EDITABLE | SHOWING_AND_VISIBLE;
    Ok(states
        .first()
        .is_some_and(|state| state & must == must && state & DEFUNCT_OR_STALE == 0))
}

pub(super) async fn read_field(
    bus: &Connection,
    app: &str,
    path: &str,
    mut target: Option<FieldTarget>,
    query: FieldQuery<'_>,
) -> zbus::Result<Option<FieldSample>> {
    let Read::Text {
        text,
        complete,
        role,
    } = read(bus, app, path).await?
    else {
        return Ok(None);
    };
    if !complete || !PLAIN_TEXT.contains(&role) {
        target = None;
    }
    let edit = if target.is_some() && matches!(query, FieldQuery::Before) {
        read_edit_range(bus, app, path, &text).await.ok().flatten()
    } else {
        None
    };
    if target.is_some() {
        let (focused, count) = tokio::join!(
            plain_focused(bus, app, path),
            text_property(bus, app, path, "CharacterCount"),
        );
        if !focused.unwrap_or(false) {
            return Ok(None);
        }
        if count.ok().and_then(|n| usize::try_from(n).ok()) != Some(text.chars().count()) {
            target = None;
        }
    }
    if let FieldQuery::After(Some(want)) = query
        && target.as_ref() != Some(want)
    {
        return Ok(None);
    }
    Ok(Some(FieldSample { text, target, edit }))
}

async fn read_edit_range(
    bus: &Connection,
    app: &str,
    path: &str,
    text: &str,
) -> zbus::Result<Option<Range<usize>>> {
    let selections: i32 = call!(bus, app, path, "Text", "GetNSelections", &());
    let (start, end) = match selections {
        0 => {
            let caret = text_property(bus, app, path, "CaretOffset").await?;
            (caret, caret)
        }
        1 => call!(bus, app, path, "Text", "GetSelection", &(0i32,)),
        _ => return Ok(None),
    };
    Ok(edit_range(text, start, end))
}

fn edit_range(text: &str, start: i32, end: i32) -> Option<Range<usize>> {
    if start < 0 || end < start {
        return None;
    }
    let byte = |index| {
        text.char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .nth(index as usize)
    };
    Some(byte(start)?..byte(end)?)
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
    showing(bus, app, window, MAX_NODES, |path, _, _| {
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
        showing(bus, app, window, MAX_NODES, |path, states, _| {
            if states & FOCUSED != 0 {
                paths.push(path.to_owned());
            }
            false
        })
        .await;
        paths.reverse();
        paths
    };
    for path in &paths {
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
            super::accessible_name(bus, app, path)
                .await
                .unwrap_or_default()
        };
        let (locale, structure) = language_free(
            bus,
            app,
            path,
            window,
            if at.is_some() { &paths } else { &[] },
        )
        .await;
        return Ok(Some(highdive_core::action::Element {
            role: role.into(),
            name,
            locale,
            structure,
        }));
    }
    Ok(None)
}

/// What the policy can judge without knowing the label's language: the control's own locale, the
/// default-button state, a destructive hint, and the dialog it sits in (the window itself, or a
/// dialog under the point). Each probe is best effort: a toolkit that lacks one reads as unset.
async fn language_free(
    bus: &Connection,
    app: &str,
    path: &str,
    window: &str,
    under: &[String],
) -> (String, highdive_core::action::Structure) {
    let (locale, states, attributes) = tokio::join!(
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetLocale", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetState", &())) },
        async { zbus::Result::Ok(call!(bus, app, path, "Accessible", "GetAttributes", &())) },
    );
    let locale: String = locale.unwrap_or_default();
    let states: Vec<u32> = states.unwrap_or_default();
    let attributes: HashMap<String, String> = attributes.unwrap_or_default();
    let mut scope = vec![window.to_owned()];
    scope.extend_from_slice(under);
    let mut container = None;
    for ancestor in scope.iter().take(32) {
        let role: zbus::Result<u32> = async {
            zbus::Result::Ok(call!(
                bus,
                app,
                ancestor.as_str(),
                "Accessible",
                "GetRole",
                &()
            ))
        }
        .await;
        if let Ok(role @ (DIALOG | ALERT | FILE_CHOOSER)) = role {
            container = Some((ancestor, role == ALERT));
            break;
        }
    }
    let mut structure = highdive_core::action::Structure {
        default: states.get(1).is_some_and(|s| s & IS_DEFAULT != 0),
        destructive: attributes
            .iter()
            .any(|(k, v)| format!("{k} {v}").to_lowercase().contains("destructive")),
        ..Default::default()
    };
    if let Some((dialog, alert)) = container {
        structure.in_dialog = true;
        structure.alert = alert;
        showing(bus, app, dialog, SCOPED_NODES, |_, states, _| {
            structure.dialog_input |= states & EDITABLE != 0;
            structure.dialog_input
        })
        .await;
    }
    (locale, structure)
}

#[cfg(test)]
mod range_tests {
    use super::edit_range;

    #[test]
    fn character_offsets_select_utf8_boundaries_without_normalizing() {
        let text = "éa\u{301}🦊Ω";
        assert_eq!(edit_range(text, 0, 0), Some(0..0));
        assert_eq!(edit_range(text, 3, 3), Some(5..5));
        assert_eq!(
            edit_range(text, 1, 4).map(|range| &text[range]),
            Some("a\u{301}🦊")
        );
        assert_eq!(edit_range(text, 5, 5), Some(text.len()..text.len()));
        assert_eq!(edit_range(text, 2, 1), None);
        assert_eq!(edit_range(text, -1, 0), None);
        assert_eq!(edit_range(text, 6, 6), None);
    }
}
