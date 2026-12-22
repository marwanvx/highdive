//! Whether a person could operate the element right now. An accessibility action reaches what is
//! under a modal dialog, popover or overlay, and toolkits run some changes on a disabled control.
//! Anything unsure answers no, and the pointer, which lands on whatever is on top, is used.
use super::*;
use zbus::OwnedObjectPath;

/// Roles of a web page's root. A browser answers hit tests from a copy of the page that lags while
/// the page is busy, and a guess cannot be told from a real answer, so covers are not looked for.
const WEB_DOCUMENT: [u32; 2] = [82, 95];
const APPLICATION: u32 = 75;
const MODAL: u32 = 1 << 16;
const NULL: &str = "/org/a11y/atspi/null";
/// Web pages nest deeply.
const MAX_DEPTH: usize = 200;
const MAX_SIBLINGS: usize = 500;

type Object = (String, OwnedObjectPath);

async fn role(bus: &Connection, app: &str, path: &str) -> zbus::Result<u32> {
    Ok(call!(bus, app, path, "Accessible", "GetRole", &()))
}

async fn states(bus: &Connection, app: &str, path: &str) -> zbus::Result<u32> {
    let states: Vec<u32> = call!(bus, app, path, "Accessible", "GetState", &());
    Ok(states.first().copied().unwrap_or(0))
}

async fn extents(bus: &Connection, app: &str, path: &str) -> zbus::Result<Extents> {
    Ok(call!(
        bus,
        app,
        path,
        "Component",
        "GetExtents",
        &(WINDOW_COORDS,)
    ))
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

/// How far accessibility may be used on an element.
pub(super) enum Reach {
    /// Disabled, covered or unsure: the pointer's job.
    No,
    /// Enabled, in a web page: values yes, anything that runs like a click no.
    Web,
    Yes,
}

/// The element and everything around it up to its window, and whether that includes a web page.
/// None when any of them is disabled.
async fn chain(
    bus: &Connection,
    app: &str,
    path: &str,
) -> zbus::Result<Option<(Vec<String>, bool)>> {
    let mut chain: Vec<String> = vec![];
    let mut web = false;
    let mut at = Some(path.to_owned());
    while let Some(here) = at {
        if chain.len() == MAX_DEPTH {
            return Ok(None);
        }
        // One round of calls per level: a busy application answers each round late.
        let (role, states, up) = tokio::join!(
            role(bus, app, &here),
            states(bus, app, &here),
            parent(bus, app, &here)
        );
        let role = role?;
        if role == APPLICATION {
            break;
        }
        if states? & (ENABLED | SENSITIVE) == 0 {
            return Ok(None);
        }
        web |= WEB_DOCUMENT.contains(&role);
        at = up?;
        chain.push(here);
    }
    Ok((!chain.is_empty()).then_some((chain, web)))
}

/// The deepest object the window reports at the point is the element or something inside it.
async fn hit(
    bus: &Connection,
    app: &str,
    path: &str,
    window: &str,
    (x, y): (i32, i32),
) -> zbus::Result<bool> {
    let mut at = window.to_owned();
    for _ in 0..MAX_DEPTH {
        let (owner, next): Object = call!(
            bus,
            app,
            at.as_str(),
            "Component",
            "GetAccessibleAtPoint",
            &(x, y, WINDOW_COORDS)
        );
        if owner != app || next.as_str() == NULL || next.as_str() == at {
            break;
        }
        at = next.to_string();
    }
    for _ in 0..MAX_DEPTH {
        if at == path {
            return Ok(true);
        }
        match parent(bus, app, &at).await? {
            Some(up) if at != window => at = up,
            _ => break,
        }
    }
    Ok(false)
}

/// Something showing that is drawn after the element's branch and is modal or lies over the point.
/// GTK3's hit test does not see an overlay or a popover; its place among the siblings does.
async fn under_a_sibling(
    bus: &Connection,
    app: &str,
    chain: &[String],
    (x, y): (i32, i32),
) -> zbus::Result<bool> {
    let levels = join_all(chain.windows(2).map(|pair| async move {
        let (child, around) = (&pair[0], pair[1].as_str());
        let children: Vec<Object> = call!(bus, app, around, "Accessible", "GetChildren", &());
        let after = children
            .iter()
            .skip_while(|(_, p)| p.as_str() != child)
            .skip(1)
            .take(MAX_SIBLINGS);
        let over = join_all(after.map(|(_, sibling)| async move {
            let sibling = sibling.as_str();
            let states = states(bus, app, sibling).await?;
            if states & SHOWING_AND_VISIBLE != SHOWING_AND_VISIBLE {
                return zbus::Result::Ok(false);
            }
            // A modal popover takes a click anywhere outside it, to close itself.
            if states & MODAL != 0 {
                return Ok(true);
            }
            let (left, top, width, height) = extents(bus, app, sibling).await?;
            Ok(x >= left
                && y >= top
                && x < left.saturating_add(width)
                && y < top.saturating_add(height))
        }))
        .await;
        // A sibling that does not answer may be on top too.
        zbus::Result::Ok(over.into_iter().any(|o| o.unwrap_or(true)))
    }))
    .await;
    levels
        .into_iter()
        .try_fold(false, |any, level| Ok(any | level?))
}

pub(super) async fn reach(bus: &Connection, app: &str, path: &str) -> Reach {
    let found: zbus::Result<Reach> = async {
        let Some((chain, web)) = chain(bus, app, path).await? else {
            return Ok(Reach::No);
        };
        if web {
            return Ok(Reach::Web);
        }
        let (left, top, width, height) = extents(bus, app, path).await?;
        let centre = (
            left.saturating_add(width / 2),
            top.saturating_add(height / 2),
        );
        let window = chain.last().map_or(path, String::as_str);
        let (hit, under) = tokio::join!(
            hit(bus, app, path, window, centre),
            under_a_sibling(bus, app, &chain, centre)
        );
        Ok(if hit? && !under? {
            Reach::Yes
        } else {
            Reach::No
        })
    }
    .await;
    found.unwrap_or(Reach::No)
}
