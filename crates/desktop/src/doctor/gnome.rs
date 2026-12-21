//! GNOME Shell's public extension registry and advertised protocol version are hints, not a
//! protected scene probe. This connection never claims the daemon's name or opens a portal.
use std::{collections::HashMap, env, path::PathBuf};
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
}

impl Status {
    pub(super) fn report(&self) -> (bool, String) {
        let (label, title, fix) = match self {
            Self::NotApplicable => ("SKIP", "GNOME Wayland not detected.", ""),
            Self::Missing => (
                "FAIL",
                "Highdive's GNOME Shell extension was not found.",
                "Install the included extension using docs/ARCHITECTURE.md (GNOME Shell extension), then sign out and back in.",
            ),
            Self::Unregistered => (
                "FAIL",
                "GNOME has not registered the installed Highdive extension.",
                "Sign out and back in, then enable Highdive in the GNOME Extensions app.",
            ),
            Self::Disabled => (
                "FAIL",
                "Highdive's GNOME Shell extension is disabled.",
                "Open the GNOME Extensions app, turn on extensions if needed, then enable Highdive.",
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
            Self::Advertised(version) => {
                let mut message = format!(
                    "INFO  Highdive GNOME bridge advertises compatible version {version}.\n      The active bridge and desktop permission are checked separately; no screen or input was opened."
                );
                if *version < crate::capture::filter::gnome::POINTER_RESTORE_VERSION {
                    message.push_str("\n      This bridge cannot put your pointer back after the agent used it or report your own mouse movement during pointer actions. Sign out and back in to load the included extension.");
                }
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

fn metadata_installed() -> bool {
    let user = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".local/share")));
    let system = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    user.into_iter()
        .chain(env::split_paths(&system))
        .filter(|dir| dir.is_absolute())
        .any(|dir| {
            dir.join("gnome-shell/extensions")
                .join(UUID)
                .join("metadata.json")
                .is_file()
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

fn version_status(version: Option<u32>) -> Status {
    match version {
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
        if let Some(status) = registry_status(&info, metadata_installed) {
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
        Ok(version_status(version.ok()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_declared_range_is_the_one_the_extension_ships() {
        let metadata = include_str!("../../../../gnome-extension/metadata.json");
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
        assert_eq!(version_status(None), Status::Unavailable);
        assert_eq!(version_status(Some(minimum - 1)), Status::Unsupported);
        let (ok, detail) = version_status(Some(minimum)).report();
        assert!(ok && detail.starts_with("INFO"));
        assert!(detail.contains("checked separately"));
        assert!(detail.contains("no screen or input was opened"));
        assert!(!detail.contains("PASS"));
        assert!(detail.contains("cannot put your pointer back"));
        let current = crate::capture::filter::gnome::POINTER_RESTORE_VERSION;
        let (_, detail) = version_status(Some(current)).report();
        assert!(!detail.contains("cannot put your pointer back"));
    }
}
