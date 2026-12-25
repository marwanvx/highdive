//! What both Linux adapters do with elements: the accessibility interfaces, and the window they belong to.
use highdive_core::action::{Action, Authorized, Effect, InputEvent, Target};
use highdive_desktop::elements::{Element, Outcome, Toplevel, atspi::Values};
use std::io;

pub(crate) fn field_toplevel(toplevels: Vec<Toplevel>) -> Option<Toplevel> {
    let mut focused = toplevels.into_iter().filter(|top| top.focused);
    let top = focused.next()?;
    (top.pid.is_some() && focused.next().is_none()).then_some(top)
}

/// An authorized element input, performed through the element's accessibility interfaces.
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

/// An authorized [`ElementOp`](highdive_core::action::ElementOp) through the same interfaces.
pub async fn set_value(values: &mut Values, authorized: Authorized, element: &Element) -> Outcome {
    match authorized.into_action() {
        Action {
            target: Target::Element,
            effect: Effect::Input(InputEvent::Element(op)),
        } => values.set(element, &op).await,
        _ => Outcome::NotSent(io::ErrorKind::InvalidInput.into()),
    }
}

/// The element map of the focused one of the windows the window system reports.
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
