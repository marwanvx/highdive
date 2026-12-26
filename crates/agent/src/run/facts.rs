//! Facts about the moment and the machine, as short data lines at the end of a request. They are not
//! rules, and each is left out when there is nothing to say.
use super::Tools;
use crate::desktop::Desktop;
use std::{ffi::OsStr, path::Path, path::PathBuf, time::SystemTime};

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
        "[Now: {} {}-{:02}-{:02} {:02}:{:02}, UTC{sign}{:02}:{:02}]",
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
    format!("\n\n[Save folders{home_is}: {}]", told.join(", "))
}

impl<D: Desktop> Tools<D> {
    /// Adds what is true at `now` to a request that is about to be sent.
    pub(crate) fn add_facts(&mut self, request: &mut String, now: SystemTime) {
        if let Some(now) = local(now) {
            request.push('\n');
            request.push_str(&date_line(&now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// 2026-12-26 15:00:00 UTC.
    const AT: u64 = 1_798_297_200;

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
        assert_eq!(date_line(&now), "[Now: Sunday 2027-01-03 09:05, UTC-03:30]");
        (now.weekday, now.offset) = (6, 345);
        assert_eq!(
            date_line(&now),
            "[Now: Saturday 2027-01-03 09:05, UTC+05:45]"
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
            "\n\n[Save folders: Documents ~/Dokumente, Downloads /mnt/disk/مستندات]"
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
        // The zone belongs to the process, so each one gets a process of its own.
        if let Ok(want) = std::env::var(WANT) {
            let now = local(SystemTime::UNIX_EPOCH + Duration::from_secs(AT)).unwrap();
            assert_eq!(date_line(&now), want);
            return;
        }
        // POSIX zone strings, whose sign is the other way round, need no time zone database.
        for (zone, want) in [
            ("UTC0", "[Now: Saturday 2026-12-26 15:00, UTC+00:00]"),
            ("XXX-12:45", "[Now: Sunday 2026-12-27 03:45, UTC+12:45]"),
            ("XXX+03:30", "[Now: Saturday 2026-12-26 11:30, UTC-03:30]"),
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
