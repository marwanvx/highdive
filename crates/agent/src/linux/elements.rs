//! What both Linux adapters do with elements: the accessibility interfaces, and the window they belong to.
use highdive_core::action::{Action, Authorized, Effect, InputEvent, Target};
use highdive_desktop::elements::{Element, Outcome, Toplevel, atspi::Values};
use std::io;

pub(crate) fn field_toplevel(toplevels: Vec<Toplevel>) -> Option<Toplevel> {
    let mut focused = toplevels.into_iter().filter(|top| top.focused);
    let top = focused.next()?;
    (top.pid.is_some() && focused.next().is_none()).then_some(top)
}

/// `Desktop::field_text` for both adapters, which differ in how they list the windows: nothing from a
/// window that did not have the focus from beginning to end.
macro_rules! field_text {
    ($desktop:ident, $toplevels:expr, $query:ident) => {{
        use highdive_desktop::elements::FieldQuery;
        if matches!($query, FieldQuery::After(None)) {
            return $desktop.values.focused(None, $query).await;
        }
        let id = $desktop.focused_window().await;
        if let FieldQuery::After(Some(target)) = $query
            && id != Some(target.window())
        {
            return Ok(None);
        }
        let top = $toplevels.and_then($crate::linux::elements::field_toplevel);
        let sample = $desktop.values.focused(id.zip(top), $query).await?;
        if sample.as_ref().is_some_and(|value| value.target.is_some())
            && $desktop.focused_window().await != id
        {
            return Ok(None);
        }
        Ok(sample)
    }};
}
pub(crate) use field_text;

/// The focused window when it is the user's to be read: what is in Highdive's own text box never is.
pub(crate) fn users_toplevel(
    toplevels: Vec<Toplevel>,
    ours: impl Fn(u32) -> bool,
) -> Option<Toplevel> {
    field_toplevel(toplevels).filter(|top| !top.pid.is_some_and(ours))
}

/// Whose controls say what an input lands on: the focused window's, unless the point is on another
/// program's window, as it can be on the whole screen.
pub(crate) fn pointed_toplevel(tops: &[Toplevel], at: Option<(f64, f64)>) -> Option<&Toplevel> {
    let focused = tops.iter().rev().find(|t| t.focused);
    let under = at.and_then(|(x, y)| {
        tops.iter().rev().find(|t| {
            let (left, top) = (f64::from(t.frame.x), f64::from(t.frame.y));
            (left..left + f64::from(t.frame.width)).contains(&x)
                && (top..top + f64::from(t.frame.height)).contains(&y)
        })
    });
    match under {
        Some(under) if focused.is_none_or(|f| f.pid != under.pid) => Some(under),
        _ => focused,
    }
}

pub async fn operation(
    values: &mut Values,
    authorized: Authorized,
    element: &Element,
) -> io::Result<()> {
    match authorized.into_action() {
        Action {
            target: Target::Element,
            effect: Effect::Input(event),
        } => values.operate(element, &event).await,
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub async fn set_value(values: &mut Values, authorized: Authorized, element: &Element) -> Outcome {
    match authorized.into_action() {
        Action {
            target: Target::Element,
            effect: Effect::Input(InputEvent::Element(op)),
        } => values.set(element, &op).await,
        _ => Outcome::NotSent(io::ErrorKind::InvalidInput.into()),
    }
}

pub async fn focused_elements(
    values: &mut Values,
    tops: Vec<Toplevel>,
) -> io::Result<Vec<Element>> {
    let top = tops
        .iter()
        .rev()
        .find(|t| t.focused)
        .ok_or_else(|| io::Error::other("no focused window"))?;
    values.map(top).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_on_another_window_of_the_whole_screen_is_judged_by_that_window() {
        let top = |pid, x, width, focused| Toplevel {
            pid: Some(pid),
            frame: highdive_desktop::capture::filter::Rect {
                x,
                y: 0,
                width,
                height: 100,
            },
            client: Default::default(),
            focused,
        };
        let pid = |tops: &[Toplevel], at| pointed_toplevel(tops, at).and_then(|t| t.pid);
        // The desktop with the keyboard, under an app.
        let tops = [top(1, 0, 1000, true), top(2, 100, 200, false)];
        assert_eq!(pid(&tops, Some((150., 50.))), Some(2));
        assert_eq!(pid(&tops, Some((500., 50.))), Some(1));
        assert_eq!(pid(&tops, None), Some(1));
        assert_eq!(pid(&tops[1..], Some((150., 50.))), Some(2), "none focused");
    }

    #[test]
    fn what_is_in_our_own_text_box_is_never_read_back() {
        let top = |pid, focused| Toplevel {
            pid,
            frame: Default::default(),
            client: Default::default(),
            focused,
        };
        let ours = |pid| pid == 7;
        let theirs = top(Some(3), true);
        assert_eq!(
            users_toplevel(vec![top(Some(7), false), theirs], ours),
            Some(theirs)
        );
        assert_eq!(
            users_toplevel(vec![theirs, top(Some(7), true)], |_| false),
            None
        );
        assert_eq!(users_toplevel(vec![top(Some(7), true)], ours), None);
        assert_eq!(users_toplevel(vec![top(None, true)], ours), None);
    }
}
