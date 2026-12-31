//! Facts about the moment and the machine, as short data lines at the end of a request. They are not
//! rules, and each is left out when there is nothing to say.
use super::{MAX_WINDOW_INVENTORY, Tools, focus::READ, safe_app_id};
use crate::desktop::Desktop;
use highdive_core::budget;
use highdive_desktop::capture::{filter::Rect, stack};
use std::{ffi::OsStr, path::Path, path::PathBuf, time::SystemTime};
use tokio::time::timeout;

/// The user's own wall-clock time, as their system converts it.
pub(crate) struct Local {
    pub(crate) year: i32,
    pub(crate) month: u32,
    pub(crate) day: u32,
    /// Days since Sunday, as both systems count.
    pub(crate) weekday: u32,
    pub(crate) hour: u32,
    pub(crate) minute: u32,
    /// Minutes ahead of UTC.
    pub(crate) offset: i32,
}

#[cfg(target_os = "linux")]
use crate::linux::clock::local;
#[cfg(windows)]
use crate::windows::clock::local;

/// "Tonight" and "next Friday" mean nothing to a model without it.
/// An app with several windows says so: the one in the picture may not be the one that is meant.
fn apps_line(open: impl Iterator<Item = String>) -> String {
    let mut apps: Vec<(String, usize)> = vec![];
    for app in open {
        if let Some((_, windows)) = apps.iter_mut().find(|(known, _)| *known == app) {
            *windows += 1;
        } else if apps.len() < MAX_WINDOW_INVENTORY {
            apps.push((app, 1));
        }
    }
    if apps.is_empty() {
        return String::new();
    }
    let named: Vec<_> = (apps.into_iter())
        .map(|(app, windows)| match windows {
            1 => app,
            _ => format!("{app} ({windows} windows)"),
        })
        .collect();
    format!("\nApps open now: {}.", named.join(", "))
}

fn date_line(t: &Local) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let sign = if t.offset < 0 { '-' } else { '+' };
    let offset = t.offset.unsigned_abs();
    format!(
        "Now: {} {}-{:02}-{:02} {:02}:{:02}, UTC{sign}{:02}:{:02}.",
        DAYS[t.weekday as usize % 7],
        t.year,
        t.month,
        t.day,
        t.hour,
        t.minute,
        offset / 60,
        offset % 60,
    )
}

/// Which system and desktop the model is working on, for the conversation's instructions.
pub(crate) fn system() -> String {
    format!("\n\nSystem: {}", crate::system::os::name())
}

/// Windows 11 still numbers itself 10.0: only the build tells the two apart.
#[cfg(any(windows, test))]
pub(crate) fn windows_name(major: u32, build: u32, server: bool) -> &'static str {
    match (major, build) {
        _ if server => "Windows Server",
        (10, 22_000..) => "Windows 11",
        (10, _) => "Windows 10",
        _ => "Windows",
    }
}

/// Where saved files go, for the conversation's instructions: it is the same for all its requests.
/// Empty when the system names no folder.
pub(crate) fn save_folders() -> String {
    let [documents, downloads] = highdive_core::folders::save_folders();
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok();
    folder_line(
        &[("Documents", documents), ("Downloads", downloads)],
        std::env::home_dir().as_deref(),
        user.as_deref(),
    )
}

fn folder_line(
    folders: &[(&str, Option<PathBuf>)],
    home: Option<&Path>,
    user: Option<&str>,
) -> String {
    let Some(home) = home else {
        return String::new();
    };
    let account: Vec<String> = [home.file_name().and_then(OsStr::to_str), user]
        .into_iter()
        .flatten()
        .map(str::to_lowercase)
        .collect();
    let told: Vec<String> = folders
        .iter()
        .filter_map(|(name, folder)| {
            // The home folder itself is how a folder is turned off.
            let folder = folder.as_deref().filter(|f| *f != home)?;
            let (start, rest) = match folder.strip_prefix(home) {
                Ok(rest) => (format!("~{}", std::path::MAIN_SEPARATOR), rest),
                Err(_) => (String::new(), folder),
            };
            // A folder elsewhere, as on a second drive, can carry the account's name too.
            let names_account = rest
                .components()
                .any(|part| account.contains(&part.as_os_str().to_string_lossy().to_lowercase()));
            (!names_account).then(|| format!("{name} {start}{}", rest.display()))
        })
        .collect();
    if told.is_empty() {
        return String::new();
    }
    // File dialogs on Windows do not know `~`.
    let home_is = if cfg!(windows) {
        ", where ~ is %USERPROFILE%"
    } else {
        ""
    };
    format!("\nSave folders{home_is}: {}", told.join(", "))
}

/// With more than one screen, the picture of a window does not say which of them it is on.
fn screen_line(mut screens: Vec<Rect>, window: Rect) -> Option<String> {
    screens.sort_by_key(|s| (s.x, s.y));
    // Mirrored screens show the same thing.
    screens.dedup();
    if screens.len() < 2 {
        return None;
    }
    let on = stack::monitor(window, &screens)? + 1;
    let order = if screens.windows(2).all(|p| p[0].x < p[1].x) {
        ", left to right"
    } else if screens.windows(2).all(|p| p[0].x == p[1].x) {
        ", top to bottom"
    } else {
        ""
    };
    let sizes: Vec<String> = screens
        .iter()
        .map(|s| format!("{}x{}", s.width, s.height))
        .collect();
    Some(format!(
        "Screens{order}: {}. The window in the picture is on screen {on}.",
        sizes.join(", ")
    ))
}

impl<D: Desktop> Tools<D> {
    /// What Highdive adds to the user's words, one fact a line and under a heading of its own, so
    /// that neither is taken for the other. `seen`: a picture of the window goes with the request.
    pub(crate) async fn add_context(&mut self, request: &mut String, seen: bool, now: SystemTime) {
        request.push_str("\n\n[Added by Highdive, not the user's words]");
        let apps = self.open_apps().await;
        request.push_str(&apps);
        if seen {
            let mut controls = String::new();
            self.name_controls(&mut controls);
            if !controls.is_empty() {
                request.push('\n');
                request.push_str(controls.trim_start());
            }
            self.name_focus(request).await;
        }
        self.add_facts(request, now);
    }

    /// What is open behind the window in the picture, so that it is switched to and not opened
    /// again. Names of apps only: a title may be private.
    async fn open_apps(&mut self) -> String {
        let Ok(Ok(windows)) = timeout(budget::scaled(READ), self.current_windows()).await else {
            return String::new();
        };
        apps_line((windows.iter().filter(|w| !w.app.is_empty())).map(|w| safe_app_id(&w.app)))
    }

    /// For a live model's pictures.
    pub(crate) async fn name_apps(&mut self) {
        let apps = self.open_apps().await;
        self.supervisor.name_apps(apps);
    }

    /// For a live model's typed request: the controls of the view just taken, which read them already.
    pub(crate) fn name_view_controls(&mut self) {
        let mut controls = String::new();
        self.name_controls(&mut controls);
        self.supervisor
            .name_controls(controls.trim_start().to_owned());
    }

    fn add_facts(&mut self, request: &mut String, now: SystemTime) {
        if let Some(now) = local(now) {
            request.push('\n');
            request.push_str(&date_line(&now));
        }
        // Only a request that carries a picture has a window to place.
        if self.last.is_some()
            && let Some((screens, window)) = self.desktop.screens()
            && let Some(line) = screen_line(screens, window)
        {
            request.push('\n');
            request.push_str(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_date_line_names_the_weekday_and_the_offset() {
        let mut now = Local {
            year: 2027,
            month: 1,
            day: 3,
            weekday: 0,
            hour: 9,
            minute: 5,
            offset: -210,
        };
        assert_eq!(date_line(&now), "Now: Sunday 2027-01-03 09:05, UTC-03:30.");
        (now.weekday, now.offset) = (6, 345);
        assert_eq!(
            date_line(&now),
            "Now: Saturday 2027-01-03 09:05, UTC+05:45."
        );
    }

    #[test]
    fn windows_11_is_told_from_10_by_its_build() {
        assert_eq!(windows_name(10, 19_045, false), "Windows 10");
        assert_eq!(windows_name(10, 22_000, false), "Windows 11");
        assert_eq!(windows_name(10, 26_100, true), "Windows Server");
        assert_eq!(windows_name(11, 30_000, false), "Windows");
    }

    fn screen(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_screens_are_told_only_when_there_are_several() {
        let (main, left) = (screen(0, 0, 2560, 1440), screen(-1920, 0, 1920, 1080));
        // Most of the window is on the left screen, which is listed first.
        let window = screen(-500, 100, 600, 400);
        assert_eq!(
            screen_line(vec![main, left], window).unwrap(),
            "Screens, left to right: 1920x1080, 2560x1440. The window in the picture is on screen 1."
        );
        let below = screen(0, 1440, 2560, 1440);
        assert_eq!(
            screen_line(vec![below, main], screen(10, 1500, 50, 50)).unwrap(),
            "Screens, top to bottom: 2560x1440, 2560x1440. The window in the picture is on screen 2."
        );
        assert_eq!(
            screen_line(vec![main, left, below], window).unwrap(),
            "Screens: 1920x1080, 2560x1440, 2560x1440. The window in the picture is on screen 1."
        );
        assert_eq!(screen_line(vec![main], window), None);
        assert_eq!(screen_line(vec![main, main], window), None, "mirrored");
        let nowhere = screen(9000, 0, 10, 10);
        assert_eq!(screen_line(vec![main, left], nowhere), None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_request_with_a_picture_says_which_screen_it_shows() {
        let (mut tools, shared) = crate::fake::tools(true);
        let screens = vec![screen(0, 0, 800, 600), screen(800, 0, 1024, 768)];
        *shared.screens.lock().unwrap() = Some((screens, screen(900, 10, 100, 100)));
        let mut request = String::new();
        tools.add_facts(&mut request, SystemTime::now());
        assert!(!request.contains("Screens"), "no picture: {request}");
        tools.frame().await.unwrap();
        tools.add_facts(&mut request, SystemTime::now());
        assert!(
            request.ends_with(
                "\nScreens, left to right: 800x600, 1024x768. The window in the picture is on screen 2."
            ),
            "{request}"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn save_folders_are_told_without_the_account_name() {
        let line = |documents: &str, downloads: &str| {
            let folders = [
                ("Documents", Some(PathBuf::from(documents))),
                ("Downloads", Some(PathBuf::from(downloads))),
            ];
            folder_line(&folders, Some(Path::new("/home/Alice")), Some("alice"))
        };
        assert_eq!(
            line("/home/Alice/Dokumente", "/mnt/disk/مستندات"),
            "\nSave folders: Documents ~/Dokumente, Downloads /mnt/disk/مستندات"
        );
        // Turned off, or naming the account outside the home folder.
        assert_eq!(line("/home/Alice/", "/run/media/alice/usb/Downloads"), "");
        assert_eq!(folder_line(&[("Documents", None)], None, None), "");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_clock_is_read_in_the_users_time_zone() {
        const TEST: &str = "run::facts::tests::the_clock_is_read_in_the_users_time_zone";
        const WANT: &str = "HIGHDIVE_TEST_CLOCK";
        /// 2026-12-26 15:00:00 UTC.
        const AT: std::time::Duration = std::time::Duration::from_secs(1_798_297_200);
        // The zone belongs to the process, so each one gets a process of its own.
        if let Ok(want) = std::env::var(WANT) {
            let now = local(SystemTime::UNIX_EPOCH + AT).unwrap();
            assert_eq!(date_line(&now), want);
            return;
        }
        // POSIX zone strings, whose sign is the other way round, need no time zone database.
        for (zone, want) in [
            ("UTC0", "Now: Saturday 2026-12-26 15:00, UTC+00:00."),
            ("XXX-12:45", "Now: Sunday 2026-12-27 03:45, UTC+12:45."),
            ("XXX+03:30", "Now: Saturday 2026-12-26 11:30, UTC-03:30."),
        ] {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST])
                .env("TZ", zone)
                .env(WANT, want)
                .output()
                .unwrap();
            assert!(out.status.success(), "{zone}: {out:?}");
            assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        }
    }
}
