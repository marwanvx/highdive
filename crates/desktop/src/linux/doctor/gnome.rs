//! GNOME Shell's public extension registry and advertised protocol version are hints, not a
//! protected scene probe. This connection never claims the daemon's name or opens a portal.
use std::{collections::HashMap, env};
use zbus::{Connection, OwnedVariant, fdo::DBusProxy, names::UniqueName};

const UUID: &str = "highdive@marwanvx.github.io";
const EXTENSIONS: &str = "org.gnome.Shell.Extensions";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Status {
    NotApplicable,
    Missing,
    Unregistered,
    Disabled,
    Unsupported,
    Failed,
    Changing,
    Unavailable,
    Advertised(u32),
    /// Older than this Highdive, and so is the copy on disk: a login would load the same one.
    OldCopy(u32),
}

impl Status {
    pub(super) fn report(&self) -> (bool, String) {
        let (label, title, fix) = match self {
            Self::NotApplicable => ("SKIP", "GNOME Wayland not detected.", ""),
            Self::Missing => (
                "FAIL",
                "Highdive's GNOME Shell extension was not found.",
                "Install the included extension as docs/DEVELOPMENT.md describes, then sign out and back in.",
            ),
            Self::Unregistered => (
                "FAIL",
                "GNOME loads the new Highdive extension only when you log in.",
                "Press Log out under Permissions in Settings, or run highdive setup extension.",
            ),
            Self::Disabled => (
                "FAIL",
                "Highdive's GNOME Shell extension is disabled.",
                "Press Turn on under Permissions in Settings, or run highdive setup extension.",
            ),
            Self::Unsupported => (
                "FAIL",
                "GNOME reports an incompatible Highdive extension or bridge version.",
                "Install the extension that came with this Highdive version, use a GNOME version it supports, then sign out and back in.",
            ),
            Self::Failed => (
                "FAIL",
                "GNOME could not load the Highdive extension.",
                "Check Highdive in the GNOME Extensions app. Update the extension if needed, then sign out and back in.",
            ),
            Self::Changing => (
                "FAIL",
                "The Highdive GNOME extension is changing state.",
                "Wait a moment and check again.",
            ),
            Self::Unavailable => (
                "FAIL",
                "Could not verify the Highdive extension's registration or advertised version.",
                "Run this check inside your active GNOME desktop session. If Highdive is enabled, try signing out and back in.",
            ),
            Self::OldCopy(version) => {
                return (
                    false,
                    format!(
                        "FAIL  The installed Highdive extension is version {version}, and this Highdive needs version {}, so some features are off.\n      Install the extension that came with this Highdive version, then log out and in.",
                        crate::capture::filter::gnome::SHIPPED_VERSION
                    ),
                );
            }
            Self::Advertised(version)
                if *version < crate::capture::filter::gnome::SHIPPED_VERSION =>
            {
                return (
                    false,
                    format!(
                        "FAIL  GNOME still runs an older Highdive extension (version {version}), so some features are off.\n      Press Log out under Permissions in Settings, or log out and in yourself, to load the new one."
                    ),
                );
            }
            Self::Advertised(version) => {
                let message = format!(
                    "INFO  The Highdive GNOME extension is on (version {version}).\n      No screen or input was opened for this check."
                );
                return (true, message);
            }
        };
        let mut message = format!("{label}  {title}");
        if !fix.is_empty() {
            message.push_str("\n      ");
            message.push_str(fix);
        }
        (label != "FAIL", message)
    }
}

/// The GNOME Shell majors the bundled extension declares in `metadata.json`, each checked against
/// the mutter and Shell sources of that release (docs/COMPATIBILITY.md). GNOME refuses to enable an
/// extension for any other version.
const SHELL_MAJORS: std::ops::RangeInclusive<u32> = 45..=50;

/// The failure line for a running Shell outside [`SHELL_MAJORS`]; none when it is inside or unknown.
pub(super) fn unsupported_shell(version: &str) -> Option<String> {
    let major: u32 = version.split('.').next()?.parse().ok()?;
    (!SHELL_MAJORS.contains(&major)).then(|| {
        format!(
            "FAIL  GNOME Shell {version} is outside {}-{}, the versions Highdive's extension declares.\n      GNOME will not enable it; use a supported GNOME or an X11 session.",
            SHELL_MAJORS.start(),
            SHELL_MAJORS.end()
        )
    })
}

/// What the installed extension says about itself. GNOME takes the first one in this order too.
fn installed_metadata() -> Option<String> {
    let user = highdive_core::folders::data_home();
    let system = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    user.into_iter()
        .chain(env::split_paths(&system))
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            let extension = dir.join("gnome-shell/extensions").join(UUID);
            std::fs::read_to_string(extension.join("metadata.json")).ok()
        })
}

// The public GetExtensionInfo dictionary provides an empty reply for an unknown UUID and
// reports a D-Bus double state (GNOME Shell's org.gnome.Shell.Extensions interface).
async fn registry(
    bus: &Connection,
    shell: &UniqueName<'_>,
) -> zbus::Result<HashMap<String, OwnedVariant>> {
    bus.call_method(
        Some(shell),
        "/org/gnome/Shell",
        Some(EXTENSIONS),
        "GetExtensionInfo",
        &(UUID,),
    )
    .await?
    .body()
    .deserialize()
}

fn registry_status(
    info: &HashMap<String, OwnedVariant>,
    installed: impl FnOnce() -> bool,
) -> Option<Status> {
    if info.is_empty() {
        return Some(if installed() {
            Status::Unregistered
        } else {
            Status::Missing
        });
    }
    match info
        .get("state")
        .and_then(|state| f64::try_from(state).ok())
    {
        Some(1.0) => None, // Active is not proof the bridge serves any method.
        Some(2.0 | 6.0) => Some(Status::Disabled),
        Some(3.0) => Some(Status::Failed),
        Some(4.0) => Some(Status::Unsupported),
        Some(5.0 | 7.0 | 8.0) => Some(Status::Changing),
        _ => Some(Status::Unavailable),
    }
}

fn metadata_version(metadata: &str) -> Option<u32> {
    let (_, rest) = metadata.split_once("\"version\":")?;
    rest.split([',', '}']).next()?.trim().parse().ok()
}

fn version_status(version: Option<u32>, on_disk: impl FnOnce() -> Option<u32>) -> Status {
    let shipped = crate::capture::filter::gnome::SHIPPED_VERSION;
    match version {
        Some(v)
            if (super::MIN_BRIDGE_VERSION..shipped).contains(&v)
                && on_disk().is_some_and(|d| d < shipped) =>
        {
            Status::OldCopy(v)
        }
        Some(v) if v >= super::MIN_BRIDGE_VERSION => Status::Advertised(v),
        Some(_) => Status::Unsupported,
        None => Status::Unavailable,
    }
}

pub(super) async fn check() -> Status {
    let probe = async {
        let bus = Connection::session().await?;
        // Use the current Shell's unique name for both reads; do not activate or claim a service.
        let shell = DBusProxy::new(&bus)
            .await?
            .get_name_owner("org.gnome.Shell".try_into()?)
            .await?;
        let info = registry(&bus, &shell).await?;
        if let Some(status) = registry_status(&info, || installed_metadata().is_some()) {
            return Ok::<_, zbus::Error>(status);
        }
        let version = bus
            .call_method(
                Some(&shell),
                super::PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(super::IFACE, "Version"),
            )
            .await
            .and_then(|reply| reply.body().deserialize::<OwnedVariant>())
            .and_then(u32::try_from);
        Ok(version_status(version.ok(), || {
            installed_metadata().and_then(|m| metadata_version(&m))
        }))
    };
    tokio::time::timeout(
        highdive_core::budget::scaled(std::time::Duration::from_secs(2)),
        probe,
    )
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(Status::Unavailable)
}

const SHELL_SETTINGS: &str = "org.gnome.shell";

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("gsettings")
        .args(args)
        .output()
        .map_err(|e| format!("gsettings: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// A list as `gsettings get` prints it, with or without our extension; none when it is so already.
fn listed(list: &str, wanted: bool) -> Option<String> {
    let ours = format!("'{UUID}'");
    let mut items: Vec<&str> = list
        .trim_start_matches("@as ")
        .trim_matches(['[', ']'])
        .split(", ")
        .filter(|item| !item.is_empty())
        .collect();
    if items.contains(&ours.as_str()) == wanted {
        return None;
    }
    items.retain(|item| *item != ours);
    if wanted {
        items.push(&ours);
    }
    Some(format!("[{}]", items.join(", ")))
}

/// GNOME follows its settings at once for an extension it knows, and at the next login for a new one,
/// which `EnableExtension` would refuse.
pub(super) async fn turn_on() -> Result<&'static str, String> {
    let found = check().await;
    if !matches!(
        found,
        Status::Unregistered | Status::Disabled | Status::Changing | Status::Advertised(_)
    ) {
        return Err(plain(&found));
    }
    if gsettings(&["get", SHELL_SETTINGS, "disable-user-extensions"])? == "true" {
        // Turning them all on would start others too.
        return Err("All GNOME extensions are switched off. Turn them on in the Extensions app, then try again.".into());
    }
    for (key, wanted) in [("disabled-extensions", false), ("enabled-extensions", true)] {
        if let Some(list) = listed(&gsettings(&["get", SHELL_SETTINGS, key])?, wanted) {
            gsettings(&["set", SHELL_SETTINGS, key, &list])?;
        }
    }
    let mut now = found;
    for _ in 0..15 {
        if !matches!(
            now,
            Status::Disabled | Status::Changing | Status::Unavailable
        ) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        now = check().await;
    }
    if now.report().0 {
        return Ok("The Highdive GNOME extension is on.");
    }
    if !matches!(now, Status::Unregistered | Status::Advertised(_)) {
        return Err(plain(&now));
    }
    if let Err(e) = open_at_next_login(true) {
        highdive_core::note!("highdive: it will not open by itself after the login: {e}");
    }
    let asked = async {
        let bus = Connection::session().await?;
        // 0: GNOME asks the user first.
        bus.call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Logout",
            &(0u32,),
        )
        .await
    };
    asked
        .await
        .map(|_| "The Highdive GNOME extension starts at your next login.")
        .map_err(|e| format!("Log out and in yourself to load the extension ({e})."))
}

/// The log-out ends Highdive in the middle of its setup, so the next login opens it, once: starting takes the entry
/// away again.
pub(super) fn open_at_next_login(on: bool) -> std::io::Result<()> {
    set_autostart(
        &highdive_core::folders::config_home()?.join("autostart"),
        on,
    )
}

fn set_autostart(dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let entry = dir.join("io.github.marwanvx.highdive.desktop");
    if on {
        std::fs::create_dir_all(dir)?;
        return std::fs::write(
            entry,
            "[Desktop Entry]\nType=Application\nName=Highdive\nExec=highdive\nIcon=io.github.marwanvx.highdive\n",
        );
    }
    match std::fs::remove_file(entry) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn plain(status: &Status) -> String {
    let text = status.report().1.replace("\n      ", " ");
    text.split_once("  ")
        .map_or(text.clone(), |(_, text)| text.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn our_extension_is_added_to_and_taken_from_a_list_and_others_stay() {
        let ours = format!("'{UUID}'");
        assert_eq!(listed("@as []", true), Some(format!("[{ours}]")));
        assert_eq!(listed("['a@b']", true), Some(format!("['a@b', {ours}]")));
        assert_eq!(listed(&format!("['a@b', {ours}]"), true), None);
        assert_eq!(
            listed(&format!("[{ours}, 'a@b']"), false),
            Some("['a@b']".into())
        );
        assert_eq!(listed(&format!("[{ours}]"), false), Some("[]".into()));
        assert_eq!(listed("@as []", false), None);
    }

    use super::*;

    #[test]
    fn it_opens_at_the_next_login_only_once() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("autostart");
        set_autostart(&dir, false).unwrap();
        set_autostart(&dir, true).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        set_autostart(&dir, false).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn the_declared_range_is_the_one_the_extension_ships() {
        let metadata = include_str!("../../../../../gnome-extension/metadata.json");
        let declared: Vec<u32> = metadata
            .split("\"shell-version\"")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .unwrap()
            .split('"')
            .filter_map(|v| v.parse().ok())
            .collect();
        assert_eq!(declared, SHELL_MAJORS.collect::<Vec<_>>());
        assert!(unsupported_shell("50.1").is_none() && unsupported_shell("45.rc").is_none());
        assert!(unsupported_shell("44.9").unwrap().contains("45-50"));
        assert!(unsupported_shell("51.0").is_some());
        assert!(unsupported_shell("unknown").is_none());
    }

    #[test]
    fn public_extension_states_do_not_certify_the_bridge() {
        let empty = HashMap::new();
        assert_eq!(registry_status(&empty, || false), Some(Status::Missing));
        assert_eq!(registry_status(&empty, || true), Some(Status::Unregistered));
        for (state, expected) in [
            (1.0, None),
            (2.0, Some(Status::Disabled)),
            (3.0, Some(Status::Failed)),
            (4.0, Some(Status::Unsupported)),
            (5.0, Some(Status::Changing)),
            (6.0, Some(Status::Disabled)),
            (7.0, Some(Status::Changing)),
            (8.0, Some(Status::Changing)),
            (99.0, Some(Status::Unavailable)),
        ] {
            let info = HashMap::from([("state".into(), OwnedVariant::from(state))]);
            assert_eq!(registry_status(&info, || panic!("known UUID")), expected);
        }
    }

    #[test]
    fn report_requires_a_compatible_advertisement_and_explains_its_limit() {
        let minimum = super::super::MIN_BRIDGE_VERSION;
        assert_eq!(version_status(None, || None), Status::Unavailable);
        assert_eq!(
            version_status(Some(minimum - 1), || None),
            Status::Unsupported
        );
        let shipped = crate::capture::filter::gnome::SHIPPED_VERSION;
        let metadata = include_str!("../../../../../gnome-extension/metadata.json");
        assert!(metadata.contains(&format!("\"version\": {shipped},")));
        assert_eq!(metadata_version(metadata), Some(shipped));
        for old in [minimum, shipped - 1] {
            // The new one is installed, or cannot be read: a login loads it.
            for on_disk in [Some(shipped), None] {
                let (ok, detail) = version_status(Some(old), || on_disk).report();
                assert!(!ok && detail.starts_with("FAIL") && detail.contains("Press Log out"));
            }
            // A login would load the old one again.
            let (ok, detail) = version_status(Some(old), || Some(old)).report();
            assert!(!ok && detail.starts_with("FAIL") && !detail.contains("Press"));
        }
        let (ok, detail) = version_status(Some(shipped), || Some(shipped)).report();
        assert!(ok && detail.starts_with("INFO"));
        assert!(detail.contains("No screen or input was opened"));
        assert!(!detail.contains("PASS"));
    }
}
