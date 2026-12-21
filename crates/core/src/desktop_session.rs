//! Local session classification for Settings and Doctor. No desktop service is contacted.
use std::env;

pub struct DesktopSession {
    pub x11: bool,
    pub wayland: bool,
    desktop: String,
}

impl DesktopSession {
    pub fn current() -> Self {
        let session = env::var("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let desktop = env::var("XDG_CURRENT_DESKTOP")
            .or_else(|_| env::var("XDG_SESSION_DESKTOP"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        Self::detect(
            &session,
            desktop,
            env::var_os("WAYLAND_DISPLAY").is_some(),
            env::var_os("DISPLAY").is_some(),
        )
    }

    fn detect(session: &str, desktop: String, wayland_display: bool, x_display: bool) -> Self {
        // Login managers also report "tty", "unspecified" or "mir": only the two known values win over the variables.
        let session = if matches!(session, "wayland" | "x11") {
            session
        } else {
            ""
        };
        let wayland = session == "wayland" || (session.is_empty() && wayland_display);
        let x11 = session == "x11" || (session.is_empty() && !wayland && x_display);
        Self {
            x11,
            wayland,
            desktop,
        }
    }

    pub fn gnome_wayland(&self) -> bool {
        self.wayland && self.has("gnome")
    }

    pub fn has(&self, name: &str) -> bool {
        self.desktop.split(':').any(|s| s == name)
    }

    /// What drives this session's windows, chosen from the session type and the desktop name, never
    /// from `WAYLAND_DISPLAY` alone (XWayland and stale variables set it on X11 sessions too).
    /// A Wayland session that names no desktop is tried as GNOME: its bridge check says what is missing.
    pub fn backend(&self) -> Result<Backend, BackendUnavailable> {
        if self.x11 {
            return Ok(Backend::X11);
        }
        if !self.wayland {
            return Err(BackendUnavailable(
                "no graphical session detected (XDG_SESSION_TYPE, WAYLAND_DISPLAY and DISPLAY say none): start Highdive from the desktop session".into(),
            ));
        }
        if self.desktop.is_empty() || self.has("gnome") {
            return Ok(Backend::GnomeWayland);
        }
        let wlroots = "a wlr-foreign-toplevel source of window positions";
        let (name, missing) = [
            (
                &["kde", "plasma"][..],
                "KDE Plasma",
                "a KWin source of window positions and focus",
            ),
            (&["sway"], "Sway", wlroots),
            (&["hyprland"], "Hyprland", wlroots),
            (&["river"], "River", wlroots),
            (&["labwc"], "labwc", wlroots),
            (&["wayfire"], "Wayfire", wlroots),
            (&["niri"], "niri", wlroots),
            (
                &["cosmic"],
                "COSMIC",
                "a source of window positions and focus",
            ),
        ]
        .into_iter()
        .find(|(tokens, ..)| tokens.iter().any(|t| self.has(t)))
        .map_or(
            (
                "this Wayland compositor",
                "a source of window positions and focus",
            ),
            |(_, name, missing)| (name, missing),
        );
        Err(BackendUnavailable(format!(
            "Highdive cannot drive {name} on Wayland yet: it lacks {missing} (desktop \"{}\"). Use a GNOME Wayland or an X11 session; see docs/COMPATIBILITY.md",
            self.desktop
        )))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Window geometry from the Highdive GNOME Shell extension, frames and input from the portals.
    GnomeWayland,
    /// Root-window capture and XTEST input.
    X11,
}

/// Why no desktop backend fits this session, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendUnavailable(String);

impl std::fmt::Display for BackendUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackendUnavailable {}

#[cfg(test)]
mod tests {
    use super::{Backend, DesktopSession};

    #[test]
    fn the_backend_follows_the_session_not_the_environment_variable() {
        use Backend::{GnomeWayland as G, X11 as X};
        for (session, desktop, wayland, x_display, want) in [
            ("wayland", "ubuntu:gnome", true, true, Some(G)),
            ("wayland", "", true, true, Some(G)),
            ("x11", "gnome", true, true, Some(X)),
            ("x11", "kde", false, true, Some(X)),
            ("unspecified", "", false, true, Some(X)),
            ("", "", true, true, Some(G)),
            ("", "xfce", false, true, Some(X)),
            ("wayland", "kde:plasma", true, true, None),
            ("wayland", "sway", true, true, None),
            ("tty", "", false, false, None),
        ] {
            let found =
                DesktopSession::detect(session, desktop.into(), wayland, x_display).backend();
            assert_eq!(found.ok(), want, "{session} {desktop}");
        }
    }

    #[test]
    fn an_unsupported_compositor_is_named_with_what_is_missing() {
        let error = |d: &str| {
            DesktopSession::detect("wayland", d.into(), true, true)
                .backend()
                .unwrap_err()
                .to_string()
        };
        assert!(error("kde").contains("KDE Plasma") && error("kde").contains("KWin"));
        assert!(
            error("hyprland").contains("Hyprland")
                && error("hyprland").contains("wlr-foreign-toplevel")
        );
        assert!(error("cosmic").contains("COSMIC"));
        assert!(error("cosmic").contains("COMPATIBILITY.md"));
        assert!(!error("kde").contains("GNOME bridge"));
    }

    #[test]
    fn gnome_controls_are_specific_to_gnome_wayland() {
        for (session, desktop, wayland, x_display, show) in [
            ("wayland", "ubuntu:gnome", true, true, true),
            ("wayland", "gnome", false, true, true),
            ("", "gnome", true, true, true),
            ("wayland", "kde:plasma", true, true, false),
            ("x11", "gnome", false, true, false),
            ("x11", "gnome", true, true, false),
            ("", "gnome", false, true, false),
            ("tty", "gnome", false, false, false),
        ] {
            let session = DesktopSession::detect(session, desktop.into(), wayland, x_display);
            assert_eq!(session.gnome_wayland(), show);
        }
    }
}
