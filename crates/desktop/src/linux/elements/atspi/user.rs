//! What the user has at hand in their window when they ask: the control with the keyboard. Nothing is
//! read from a password field, and any doubt is "nothing".
use super::value::{FOCUSED, Values, focused_window};
use super::*;
use crate::elements::Toplevel;
use highdive_core::action::Element as Control;

const PASSWORD_TEXT: u32 = 40;
const TERMINAL: u32 = 60;
const FOCUSED_AT_ONCE: i32 = 16;

impl Values {
    /// Role and name of the control of `top` that has the keyboard. The caller bounds the wait.
    pub async fn focused_control(&mut self, top: &Toplevel) -> Option<Control> {
        let bus = self.bus().await.ok()?;
        let windows = windows(&bus, top.pid).await.ok()?;
        let win = focused_window(&windows, top)?;
        control(&bus, &win.app, &win.path).await.ok()?
    }
}

/// The objects of the window that say they have the keyboard, outermost first. Collection answers in
/// one call however big the page is (Chrome, Firefox); other toolkits are walked.
async fn keyboard(bus: &Connection, app: &str, window: &str) -> Vec<String> {
    let found: zbus::Result<Objects> = async {
        let none = HashMap::<String, String>::new();
        // States, attributes, roles and interfaces, each with "all of them"; not inverted.
        let rule = (
            vec![FOCUSED as i32, 0],
            1i32,
            none,
            1i32,
            vec![0i32; 4],
            1i32,
            Vec::<String>::new(),
            1i32,
            false,
        );
        let order = 1u32;
        Ok(call!(
            bus,
            app,
            window,
            "Collection",
            "GetMatches",
            &(rule, order, FOCUSED_AT_ONCE, true)
        ))
    }
    .await;
    let mut found: Vec<String> = found
        .unwrap_or_default()
        .into_iter()
        .filter(|(a, _)| a == app)
        .map(|(_, path)| path.to_string())
        .collect();
    if found.is_empty() {
        super::value::showing(bus, app, window, MAX_NODES, |path, states, _| {
            if states & FOCUSED != 0 {
                found.push(path.to_owned());
            }
            false
        })
        .await;
    }
    found
}

pub(super) async fn control(
    bus: &Connection,
    app: &str,
    window: &str,
) -> zbus::Result<Option<Control>> {
    let mut control = None;
    for path in keyboard(bus, app, window).await {
        let role: u32 = call!(bus, app, path.as_str(), "Accessible", "GetRole", &());
        let role = match role {
            PASSWORD_TEXT => return Ok(None),
            TERMINAL => "terminal",
            _ => match INTERACTIVE.iter().find(|(id, _)| *id == role) {
                Some((_, role)) => *role,
                None => continue,
            },
        };
        // The innermost control wins.
        control = Some((path, role));
    }
    let Some((path, role)) = control else {
        return Ok(None);
    };
    Ok(Some(Control {
        role: role.into(),
        name: clean(&accessible_name(bus, app, &path).await.unwrap_or_default()),
        ..Default::default()
    }))
}
