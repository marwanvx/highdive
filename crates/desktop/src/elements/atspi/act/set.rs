//! Setting a result in one step: a whole value, a number, a selection, a scroll into view. A
//! toolkit's "done" is never taken as proof; the outcome comes from reading the element back.
use super::super::value::{Read, read};
use super::*;
use crate::elements::Outcome;
use highdive_core::action::ElementOp;
use tokio::time::{Instant, sleep};
use zbus::OwnedObjectPath;

const SELECTED: u32 = 1 << 23;
/// How long a sent change may take to show in what the element reports.
const SETTLE: Duration = Duration::from_millis(200);
const POLL: Duration = Duration::from_millis(20);
/// Component.ScrollTo "anywhere": the least movement that shows the element.
const SCROLL_ANYWHERE: u32 = 6;
const MAX_CHOICES: usize = 500;
const MAX_DEPTH: usize = 40;
const SELECTABLE_ROLES: [&str; 3] = ["listitem", "tab", "treeitem"];

type Object = (String, OwnedObjectPath);

#[derive(Default)]
struct Progress {
    sent: bool,
    seen: Option<String>,
}

/// One element, already checked against what the map showed.
struct At<'a> {
    bus: &'a Connection,
    app: &'a str,
    path: &'a str,
}

fn unsupported() -> io::Error {
    io::ErrorKind::Unsupported.into()
}

fn refused() -> io::Error {
    io::Error::other("the element refused")
}

async fn property(at: &At<'_>, path: &str, iface: &str, name: &str) -> io::Result<OwnedVariant> {
    let reply = at
        .bus
        .call_method(
            Some(at.app),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(iface, name),
        )
        .await
        .map_err(io::Error::other)?;
    reply.body().deserialize().map_err(io::Error::other)
}

async fn states(at: &At<'_>, path: &str) -> io::Result<u32> {
    let states: Vec<u32> =
        async { zbus::Result::Ok(call!(at.bus, at.app, path, "Accessible", "GetState", &())) }
            .await
            .map_err(io::Error::other)?;
    Ok(states.first().copied().unwrap_or(0))
}

async fn interfaces(at: &At<'_>, path: &str) -> io::Result<Vec<String>> {
    async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            path,
            "Accessible",
            "GetInterfaces",
            &()
        ))
    }
    .await
    .map_err(io::Error::other)
}

async fn name(at: &At<'_>, path: &str) -> io::Result<String> {
    accessible_name(at.bus, at.app, path)
        .await
        .map_err(io::Error::other)
}

async fn parent(at: &At<'_>, path: &str) -> io::Result<String> {
    let value = property(at, path, "org.a11y.atspi.Accessible", "Parent").await?;
    let (app, parent) = Object::try_from(value).map_err(io::Error::other)?;
    // Another application's object is never operated.
    if app != at.app {
        return Err(unsupported());
    }
    Ok(parent.to_string())
}

/// One look at the element: whether the result shows, and what it reads.
type Look = io::Result<(bool, Option<String>)>;

/// Look until the result shows or the toolkit has had its time; `true` means it showed. A macro:
/// an async closure here would make the future `!Send`.
macro_rules! settled {
    ($progress:expr, $look:expr) => {{
        let deadline = Instant::now() + SETTLE;
        loop {
            let (shown, seen) = $look.await?;
            $progress.seen = seen;
            if shown || Instant::now() >= deadline {
                break shown;
            }
            sleep(POLL).await;
        }
    }};
}

/// The whole text; a password field is never read.
async fn text_of(at: &At<'_>) -> io::Result<String> {
    match read(at.bus, at.app, at.path)
        .await
        .map_err(io::Error::other)?
    {
        Read::Text { text, .. } => Ok(text),
        Read::Secret => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "password field",
        )),
        Read::NoText => Err(unsupported()),
    }
}

async fn replace(at: &At<'_>, wanted: &str, progress: &mut Progress) -> io::Result<bool> {
    let before = text_of(at).await?;
    progress.sent = true;
    let done: bool = async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            at.path,
            "EditableText",
            "SetTextContents",
            &(wanted,)
        ))
    }
    .await
    .map_err(io::Error::other)?;
    let shown = settled!(progress, async {
        let now = text_of(at).await?;
        io::Result::Ok((now == wanted, Some(now)))
    });
    if !shown && !done && progress.seen.as_deref() == Some(before.as_str()) {
        progress.sent = false;
        return Err(refused());
    }
    Ok(shown)
}

async fn value_of(at: &At<'_>, name: &str) -> io::Result<f64> {
    let value = property(at, at.path, VALUE, name).await?;
    f64::try_from(value).map_err(io::Error::other)
}

async fn number(at: &At<'_>, wanted: f64, progress: &mut Progress) -> io::Result<bool> {
    let (min, max) = (
        value_of(at, "MinimumValue").await?,
        value_of(at, "MaximumValue").await?,
    );
    if !wanted.is_finite() || wanted < min || wanted > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("outside the range {min} to {max}"),
        ));
    }
    progress.sent = true;
    at.bus
        .call_method(
            Some(at.app),
            at.path,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(VALUE, "CurrentValue", zbus::Variant::F64(wanted)),
        )
        .await
        .map_err(io::Error::other)?;
    Ok(settled!(progress, async {
        let now = value_of(at, "CurrentValue").await?;
        io::Result::Ok(((now - wanted).abs() < 1e-6, Some(now.to_string())))
    }))
}

/// Where character `n` is in the toolkit's offsets: it counts characters, or UTF-16 units.
fn offset(text: &str, count: i32, n: u32) -> io::Result<i32> {
    let n = n as usize;
    if n > text.chars().count() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "past the end of the text",
        ));
    }
    let utf16 = usize::try_from(count).is_ok_and(|c| c != text.chars().count());
    let units = if utf16 {
        text.chars().take(n).map(char::len_utf16).sum()
    } else {
        n
    };
    i32::try_from(units).map_err(io::Error::other)
}

async fn has_selection(at: &At<'_>, wanted: (i32, i32)) -> Look {
    let found: zbus::Result<bool> = async {
        let n: i32 = call!(at.bus, at.app, at.path, "Text", "GetNSelections", &());
        if n != 1 {
            return Ok(false);
        }
        let found: (i32, i32) = call!(at.bus, at.app, at.path, "Text", "GetSelection", &(0i32,));
        Ok(found == wanted)
    }
    .await;
    Ok((found.map_err(io::Error::other)?, None))
}

async fn select_text(
    at: &At<'_>,
    range: Option<(u32, u32)>,
    progress: &mut Progress,
) -> io::Result<bool> {
    let text = text_of(at).await?;
    let count = text_property(at.bus, at.app, at.path, "CharacterCount")
        .await
        .map_err(io::Error::other)?;
    let (start, end) = match range {
        None => (0, count),
        Some((start, end)) if start < end => {
            (offset(&text, count, start)?, offset(&text, count, end)?)
        }
        Some(_) => return Err(io::ErrorKind::InvalidInput.into()),
    };
    // Nothing to select in an empty text.
    if start == end {
        return Ok(true);
    }
    progress.sent = true;
    let done: zbus::Result<bool> = async {
        // One toolkit changes a selection only if there is one, another only adds the first.
        let set: bool = call!(
            at.bus,
            at.app,
            at.path,
            "Text",
            "SetSelection",
            &(0i32, start, end)
        );
        if set {
            return Ok(true);
        }
        Ok(call!(
            at.bus,
            at.app,
            at.path,
            "Text",
            "AddSelection",
            &(start, end)
        ))
    }
    .await;
    let done = done.map_err(io::Error::other)?;
    let shown = settled!(progress, has_selection(at, (start, end)));
    if !shown && !done {
        progress.sent = false;
        return Err(refused());
    }
    Ok(shown)
}

/// The index of the action that a click would run, by each action's own name (some toolkits leave
/// the list's localized names empty).
async fn named_action(at: &At<'_>) -> io::Result<Option<i32>> {
    let value = property(at, at.path, ACTION, "NActions").await?;
    let count = i32::try_from(value).map_err(io::Error::other)?;
    for index in 0..count.min(16) {
        let action: String = async {
            zbus::Result::Ok(call!(
                at.bus,
                at.app,
                at.path,
                "Action",
                "GetName",
                &(index,)
            ))
        }
        .await
        .map_err(io::Error::other)?;
        if CLICK_LIKE.contains(&action.to_ascii_lowercase().as_str()) {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

async fn selecting_parent(at: &At<'_>) -> io::Result<Option<String>> {
    let parent = parent(at, at.path).await?;
    let has = interfaces(at, &parent)
        .await?
        .iter()
        .any(|i| i == SELECTION);
    Ok(has.then_some(parent))
}

pub(super) async fn selectable(
    bus: &Connection,
    handle: &Handle,
    element: &Element,
    exposed: &Exposed,
) -> bool {
    // In a web page selecting runs the page's click handler, covered or not.
    if !SELECTABLE_ROLES.contains(&element.role)
        || !exposed.live()
        || !exposed.reachable
        || exposed.web
    {
        return false;
    }
    let at = At {
        bus,
        app: &handle.app,
        path: &handle.object,
    };
    exposed.click.is_some() || matches!(selecting_parent(&at).await, Ok(Some(_)))
}

/// Only a combo box that selects for itself: a popup list's own selection does not change the box.
pub(super) fn choosable(element: &Element, exposed: &Exposed) -> bool {
    element.role == "combobox"
        && exposed.selection
        && exposed.live()
        && exposed.reachable
        && exposed.enabled()
}

async fn is_selected(at: &At<'_>) -> Look {
    Ok((states(at, at.path).await? & SELECTED != 0, None))
}

async fn select(at: &At<'_>, progress: &mut Progress) -> io::Result<bool> {
    // Already selected: an action may be a toggle, so nothing is sent.
    if is_selected(at).await?.0 {
        return Ok(true);
    }
    if let Some(parent) = selecting_parent(at).await? {
        let index: i32 = async {
            zbus::Result::Ok(call!(
                at.bus,
                at.app,
                at.path,
                "Accessible",
                "GetIndexInParent",
                &()
            ))
        }
        .await
        .map_err(io::Error::other)?;
        progress.sent = true;
        let done: bool = async {
            zbus::Result::Ok(call!(
                at.bus,
                at.app,
                parent.as_str(),
                "Selection",
                "SelectChild",
                &(index,)
            ))
        }
        .await
        .map_err(io::Error::other)?;
        // A refusal needs one look, not the whole settling time.
        let shown = if done {
            settled!(progress, is_selected(at))
        } else {
            is_selected(at).await?.0
        };
        if shown {
            return Ok(true);
        }
        progress.sent = done;
    }
    let has_action = interfaces(at, at.path).await?.iter().any(|i| i == ACTION);
    let action = if has_action {
        named_action(at).await?
    } else {
        None
    };
    let Some(index) = action else {
        return if progress.sent {
            Ok(false)
        } else {
            Err(unsupported())
        };
    };
    let already = progress.sent;
    progress.sent = true;
    let done: bool = async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            at.path,
            "Action",
            "DoAction",
            &(index,)
        ))
    }
    .await
    .map_err(io::Error::other)?;
    let shown = settled!(progress, is_selected(at));
    if !shown && !done && !already {
        progress.sent = false;
        return Err(refused());
    }
    Ok(shown)
}

async fn children(at: &At<'_>, path: &str) -> io::Result<Vec<String>> {
    let children: Vec<Object> = async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            path,
            "Accessible",
            "GetChildren",
            &()
        ))
    }
    .await
    .map_err(io::Error::other)?;
    Ok(children
        .into_iter()
        .filter(|(app, _)| app == at.app)
        .take(MAX_CHOICES)
        .map(|(_, p)| p.to_string())
        .collect())
}

async fn chosen(at: &At<'_>, wanted: &str) -> Look {
    let item: zbus::Result<Object> = async {
        Ok(call!(
            at.bus,
            at.app,
            at.path,
            "Selection",
            "GetSelectedChild",
            &(0i32,)
        ))
    }
    .await;
    let (app, path) = item.map_err(io::Error::other)?;
    if app != at.app {
        return Ok((false, None));
    }
    // Nothing selected answers with the null object, which has no name.
    let now = name(at, path.as_str()).await.ok().map(|n| clean(&n));
    Ok((now.as_deref() == Some(wanted), now))
}

async fn choose(at: &At<'_>, wanted: &str, progress: &mut Progress) -> io::Result<bool> {
    let mut items = children(at, at.path).await?;
    // The items usually sit in one menu or list inside the box.
    if let [only] = items.as_slice() {
        items = children(at, only).await?;
    }
    let names = join_all(items.iter().map(|path| name(at, path))).await;
    let mut matching = names
        .into_iter()
        .enumerate()
        .filter(|(_, n)| n.as_ref().is_ok_and(|n| clean(n) == wanted));
    let (Some((index, _)), None) = (matching.next(), matching.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "not exactly one item with that name",
        ));
    };
    let index = i32::try_from(index).map_err(io::Error::other)?;
    if chosen(at, wanted).await.is_ok_and(|(yes, _)| yes) {
        progress.seen = Some(wanted.to_owned());
        return Ok(true);
    }
    progress.sent = true;
    let done: bool = async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            at.path,
            "Selection",
            "SelectChild",
            &(index,)
        ))
    }
    .await
    .map_err(io::Error::other)?;
    let shown = settled!(progress, chosen(at, wanted));
    if !shown && !done {
        progress.sent = false;
        return Err(refused());
    }
    Ok(shown)
}

async fn extents(at: &At<'_>, path: &str) -> io::Result<Extents> {
    async {
        zbus::Result::Ok(call!(
            at.bus,
            at.app,
            path,
            "Component",
            "GetExtents",
            &(WINDOW_COORDS,)
        ))
    }
    .await
    .map_err(io::Error::other)
}

/// Whether the element's centre is inside every box around it, up to its window.
async fn in_view(at: &At<'_>) -> io::Result<bool> {
    let (x, y, width, height) = extents(at, at.path).await?;
    if width <= 0 || height <= 0 || x == i32::MIN || y == i32::MIN {
        return Ok(false);
    }
    let (cx, cy) = (x.saturating_add(width / 2), y.saturating_add(height / 2));
    let mut path = at.path.to_owned();
    for _ in 0..MAX_DEPTH {
        path = parent(at, &path).await?;
        let role: u32 = async {
            zbus::Result::Ok(call!(
                at.bus,
                at.app,
                path.as_str(),
                "Accessible",
                "GetRole",
                &()
            ))
        }
        .await
        .map_err(io::Error::other)?;
        // Boxes the toolkit does not size (or does not have) clip nothing.
        if let Ok((px, py, pw, ph)) = extents(at, &path).await
            && pw > 0
            && ph > 0
            && px != i32::MIN
            && py != i32::MIN
            && (cx < px || cy < py || cx >= px.saturating_add(pw) || cy >= py.saturating_add(ph))
        {
            return Ok(false);
        }
        if [FRAME, DIALOG, WINDOW].contains(&role) {
            return Ok(true);
        }
    }
    Err(unsupported())
}

async fn reveal(at: &At<'_>, progress: &mut Progress) -> io::Result<bool> {
    if in_view(at).await? {
        return Ok(true);
    }
    progress.sent = true;
    let scrolled: zbus::Result<bool> = async {
        Ok(call!(
            at.bus,
            at.app,
            at.path,
            "Component",
            "ScrollTo",
            &(SCROLL_ANYWHERE,)
        ))
    }
    .await;
    // Toolkits without ScrollTo may still scroll to what takes focus.
    if !scrolled.unwrap_or(false) && focus(at.bus, at.app, at.path).await.is_err() {
        progress.sent = false;
        return Err(refused());
    }
    Ok(settled!(progress, async {
        io::Result::Ok((in_view(at).await?, None))
    }))
}

impl Values {
    /// Perform an authorized [`ElementOp`] on the element, and say what reading it back shows.
    pub async fn set(&mut self, element: &Element, op: &ElementOp) -> Outcome {
        let Some(handle) = &element.handle else {
            return Outcome::NotSent(unsupported());
        };
        let mut progress = Progress::default();
        let done = timeout(ACT_BUDGET, async {
            let bus = self.bus().await?;
            let away = matches!(op, ElementOp::Reveal);
            let exposed = check(&bus, handle, element, away).await?;
            let how = exposed.operability();
            let at = At {
                bus: &bus,
                app: &handle.app,
                path: &handle.object,
            };
            let p = &mut progress;
            match op {
                ElementOp::Replace(text) if how.replace => replace(&at, &text.text, p).await,
                ElementOp::Number(value) if how.number => number(&at, *value, p).await,
                ElementOp::SelectText(range) if how.select_text => {
                    select_text(&at, *range, p).await
                }
                ElementOp::Select
                    if exposed.reachable
                        && !exposed.web
                        && SELECTABLE_ROLES.contains(&element.role) =>
                {
                    select(&at, p).await
                }
                ElementOp::Choose(item) if choosable(element, &exposed) => {
                    choose(&at, &item.text, p).await
                }
                ElementOp::Reveal if how.reveal => reveal(&at, p).await,
                _ => Err(unsupported()),
            }
        })
        .await;
        match self.settle(done.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))) {
            Ok(true) => Outcome::Confirmed(progress.seen),
            Ok(false) => Outcome::Unknown(progress.seen),
            Err(_) if progress.sent => Outcome::Unknown(progress.seen),
            Err(why) => Outcome::NotSent(why),
        }
    }
}

#[cfg(test)]
mod tests;
