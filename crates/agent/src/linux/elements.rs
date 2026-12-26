//! What both Linux adapters do with elements: the accessibility interfaces, and the window they belong to.
use highdive_core::action::{Action, Authorized, Effect, InputEvent, Target};
use highdive_desktop::elements::{Element, Outcome, Toplevel, atspi::Values};
use std::io;

pub(crate) fn field_toplevel(toplevels: Vec<Toplevel>) -> Option<Toplevel> {
    let mut focused = toplevels.into_iter().filter(|top| top.focused);
    let top = focused.next()?;
    (top.pid.is_some() && focused.next().is_none()).then_some(top)
}

/// The focused window when it is the user's to be read: what is in Highdive's own text box never is.
pub(crate) fn users_toplevel(
    toplevels: Vec<Toplevel>,
    ours: impl Fn(u32) -> bool,
) -> Option<Toplevel> {
    field_toplevel(toplevels).filter(|top| !top.pid.is_some_and(ours))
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
