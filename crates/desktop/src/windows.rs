//! Open windows by name, for switching. Titles and app names come from applications: untrusted data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The window system's id: the X11 window or the GNOME Shell window id.
    pub id: u64,
    /// Window class or application id, e.g. `firefox` or `org.gnome.Nautilus`.
    pub app: String,
    pub title: String,
}

const MAX_SHOWN: usize = 12;

/// The first window whose app and title contain the given text, ignoring case. Windows come most
/// recently used (or topmost) first, so the first match is the one the user last had in front.
pub fn pick<'a>(
    windows: &'a [Window],
    app: Option<&str>,
    title: Option<&str>,
) -> Result<&'a Window, String> {
    let has = |hay: &str, needle: Option<&str>| {
        needle.is_none_or(|n| hay.to_lowercase().contains(&n.trim().to_lowercase()))
    };
    if app.is_none() && title.is_none() {
        return Err("give an app or a title".into());
    }
    windows
        .iter()
        .find(|w| has(&w.app, app) && has(&w.title, title))
        .ok_or_else(|| {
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
    fn the_most_recent_match_by_app_or_title_wins() {
        let w = open();
        assert_eq!(pick(&w, Some("Firefox"), None).unwrap().id, 1);
        assert_eq!(pick(&w, None, Some("inbox")).unwrap().id, 2);
        assert_eq!(pick(&w, Some("firefox"), Some("inbox")).unwrap().id, 2);
        assert_eq!(pick(&w, Some("nautilus"), None).unwrap().id, 3);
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
