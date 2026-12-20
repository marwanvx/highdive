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
}

#[cfg(test)]
mod tests {
    use super::DesktopSession;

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
