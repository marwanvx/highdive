//! Open windows by name, for switching. Titles and app names come from applications: untrusted data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The window system's id: the X11 window or the GNOME Shell window id.
    pub id: u64,
    /// Window class or application id, e.g. `firefox` or `org.gnome.Nautilus`.
    pub app: String,
    pub title: String,
    /// The package family name of a packaged Windows app; empty otherwise.
    pub package: String,
}

/// What a system that lists every surface says about one, to tell which the user can switch to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub titled: bool,
    /// A palette, menu, tooltip or bar: the system leaves it off its own switcher.
    pub tool: bool,
    /// Asks to be on the switcher although it is a tool.
    pub listed: bool,
    pub desktop: bool,
}

/// Of the surfaces that are on screen at all.
pub fn switchable(s: Surface) -> bool {
    s.titled && !s.desktop && (s.listed || !s.tool)
}

const MAX_SHOWN: usize = 12;

/// Only select an unambiguous match. Inventory order is not a target identity.
pub fn pick<'a>(
    windows: &'a [Window],
    app: Option<&str>,
    title: Option<&str>,
) -> Result<&'a Window, String> {
    // "Text Editor" is how people write gnome-text-editor.
    let plain = |s: &str| s.trim().to_lowercase().replace(['-', '_', '.'], " ");
    let has =
        |hay: &str, needle: Option<&str>| needle.is_none_or(|n| plain(hay).contains(&plain(n)));
    if app.is_none() && title.is_none() {
        return Err("give an app or a title".into());
    }
    if [app, title]
        .into_iter()
        .flatten()
        .any(|s| s.trim().is_empty())
    {
        return Err("give a nonblank app or title".into());
    }
    let mut matches = windows
        .iter()
        .filter(|w| has(&w.app, app) && has(&w.title, title));
    let first = matches.next();
    if matches.next().is_some() {
        return Err("several windows match; focus one by its handle".into());
    }
    first.ok_or_else(|| {
        // App names only: titles of windows the user is not working in stay on the device.
        let mut apps: Vec<&str> = vec![];
        for w in windows {
            if !apps.contains(&w.app.as_str()) {
                apps.push(&w.app);
            }
        }
        let apps: Vec<_> = apps
            .iter()
            .take(MAX_SHOWN)
            .map(|a| format!("{a:?}"))
            .collect();
        format!("no window matches; open apps: {}", apps.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(id: u64, app: &str, title: &str) -> Window {
        Window {
            id,
            app: app.into(),
            title: title.into(),
            package: String::new(),
        }
    }

    fn open() -> Vec<Window> {
        vec![
            win(3, "org.gnome.Nautilus", "Downloads"),
            win(1, "firefox", "YouTube - Mozilla Firefox"),
            win(2, "firefox", "Inbox - Mozilla Firefox"),
        ]
    }

    #[test]
    fn tools_untitled_surfaces_and_the_desktop_are_not_switched_to() {
        let window = Surface {
            titled: true,
            ..Default::default()
        };
        assert!(switchable(window));
        assert!(!switchable(Surface {
            titled: false,
            ..window
        }));
        assert!(!switchable(Surface {
            desktop: true,
            ..window
        }));
        assert!(!switchable(Surface {
            tool: true,
            ..window
        }));
        assert!(switchable(Surface {
            tool: true,
            listed: true,
            ..window
        }));
    }

    #[test]
    fn only_unique_nonblank_selectors_choose_windows() {
        let w = open();
        assert!(pick(&w, Some("Firefox"), None).is_err());
        assert!(pick(&w, None, Some("  ")).is_err());
        let mut reversed = open();
        reversed.reverse();
        assert!(pick(&reversed, Some("Firefox"), None).is_err());
        assert_eq!(pick(&w, None, Some("inbox")).unwrap().id, 2);
        assert_eq!(pick(&w, Some("firefox"), Some("inbox")).unwrap().id, 2);
        assert_eq!(pick(&w, Some("nautilus"), None).unwrap().id, 3);
        let editor = [win(4, "gnome-text-editor", "notes.txt")];
        assert_eq!(pick(&editor, Some("Text Editor"), None).unwrap().id, 4);
    }

    #[test]
    fn nothing_to_match_or_no_match_lists_the_open_windows() {
        let w = open();
        assert!(pick(&w, None, None).is_err());
        let why = pick(&w, Some("terminal"), None).unwrap_err();
        assert!(
            why.contains("org.gnome.Nautilus") && why.contains("firefox"),
            "{why}"
        );
        assert!(!why.contains("Inbox"), "titles are not shared: {why}");
        assert!(pick(&[], Some("x"), None).is_err());
    }
}
