//! What the user was doing when they asked, as short lines of data after the request. Read only from the
//! window the picture shows, within a bound, and left out whenever anything about it is in doubt.
use super::Tools;
use crate::desktop::Desktop;
use highdive_core::{action::Element, budget, risk};
use highdive_desktop::elements::TOLD_NAME;
use std::time::Duration;

/// How long the application may take, per fact: a request is never held longer for one.
const READ: Duration = Duration::from_millis(300);

impl<D: Desktop> Tools<D> {
    /// The control that has the keyboard, by the application's role and name for it.
    pub(crate) async fn name_focus(&mut self, text: &mut String) {
        let Some(window) = self.shown_window else {
            return;
        };
        let supervisor = self.supervisor.clone();
        let read = async {
            if self.desktop.focused_window().await != Some(window) {
                return None;
            }
            let control = self.desktop.focused_control(window).await?;
            // The answer is about another window if focus moved while it was read.
            (self.desktop.focused_window().await == Some(window)).then_some(control)
        };
        let control = tokio::select! {
            biased;
            _ = supervisor.stopped() => None,
            read = tokio::time::timeout(budget::scaled(READ), read) => read.ok().flatten(),
        };
        if let Some(line) = control.as_ref().and_then(focus_line) {
            text.push_str(&line);
        }
    }
}

/// Nothing about a field that is the user's to fill in, and nothing for a whole document: its title
/// is in the picture.
fn focus_line(control: &Element) -> Option<String> {
    if risk::private_field(control) || control.role == "document" {
        return None;
    }
    let name: String = control.name.trim().chars().take(TOLD_NAME).collect();
    let role = &control.role;
    Some(if name.is_empty() {
        format!("\nFocused: {role}.")
    } else {
        format!("\nFocused (the app's own name): {role} {name:?}.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Shared, tools};

    async fn told(role: &str, name: &str, setup: impl FnOnce(&Shared)) -> String {
        let (mut tools, shared) = tools(true);
        *shared.in_focus.lock().unwrap() = Some(Element {
            role: role.into(),
            name: name.into(),
            ..Default::default()
        });
        tools.frame().await.unwrap();
        setup(&shared);
        let mut request = String::new();
        tools.name_focus(&mut request).await;
        request
    }

    #[tokio::test(start_paused = true)]
    async fn the_field_is_named_by_role_and_shortened_name() {
        let plain = |_: &Shared| {};
        assert_eq!(
            told("textbox", "Search mail", plain).await,
            "\nFocused (the app's own name): textbox \"Search mail\"."
        );
        assert_eq!(told("textbox", " ", plain).await, "\nFocused: textbox.");
        let long = told("button", &"é\n".repeat(100), plain).await;
        assert_eq!(long.matches('é').count(), TOLD_NAME / 2, "{long}");
        assert_eq!(long.lines().count(), 2, "a name stays on its line: {long}");
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_said_about_a_field_that_is_the_users_alone() {
        for (role, name) in [
            ("password text", ""),
            ("textbox", "Password"),
            ("textbox", "Card number"),
            ("textbox", "PIN"),
            ("document", "Inbox"),
        ] {
            assert_eq!(told(role, name, |_| {}).await, "", "{role} {name}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_is_said_once_the_window_is_another_or_the_app_is_slow() {
        let moved = |s: &Shared| *s.focus_moves_during_read.lock().unwrap() = Some(2);
        assert_eq!(told("textbox", "To", moved).await, "");
        let elsewhere = |s: &Shared| {
            *s.context.lock().unwrap() = highdive_core::action::Context::focused(2);
        };
        assert_eq!(told("textbox", "To", elsewhere).await, "");
        let slow = |s: &Shared| {
            let delay = Duration::from_secs(60);
            s.focus_read_delays.lock().unwrap().push_back(delay);
        };
        let start = tokio::time::Instant::now();
        assert_eq!(told("textbox", "To", slow).await, "");
        assert!(start.elapsed() < Duration::from_secs(30), "waited on");
    }
}
