//! Passive diagnostics. Only the interactive authorization path may start a session.
mod gnome;

use crate::{
    capture::filter::gnome::{IFACE, MIN_BRIDGE_VERSION, PATH},
    linux::TokenStore,
    x11::X11,
};
use ashpd::desktop::{
    remote_desktop::{DeviceType, RemoteDesktop},
    screencast::{Screencast, SourceType},
};
use highdive_core::{Backend, DesktopSession, budget};
use std::{process::Command, time::Duration};

fn token_status(store: &TokenStore) -> Result<String, &'static str> {
    let token = store.load().map_err(|_| "unreadable")?.ok_or("missing")?;
    if token.len() != 36
        || !token.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
    {
        return Err("malformed");
    }
    Ok(token)
}

async fn saved_grant() -> Result<(), &'static str> {
    let store = TokenStore::from_env().map_err(|_| "unavailable")?;
    let token = token_status(&store)?;
    let bus = zbus::Connection::session()
        .await
        .map_err(|_| "unverifiable")?;
    let reply = bus
        .call_method(
            Some("org.freedesktop.impl.portal.PermissionStore"),
            "/org/freedesktop/impl/portal/PermissionStore",
            Some("org.freedesktop.impl.portal.PermissionStore"),
            "Lookup",
            &("remote-desktop", token.as_str()),
        )
        .await
        .map_err(|err| match err {
            zbus::Error::MethodError(name, ..)
                if name.as_str() == "org.freedesktop.portal.Error.NotFound" =>
            {
                "expired or revoked"
            }
            _ => "unverifiable",
        })?;
    let (permissions, _): (
        std::collections::HashMap<String, Vec<String>>,
        zbus::OwnedVariant,
    ) = reply.body().deserialize().map_err(|_| "unverifiable")?;
    if permissions.is_empty() {
        return Err("expired or revoked");
    }
    Ok(())
}

async fn interfaces() -> Option<u32> {
    let remote = RemoteDesktop::new().await.ok()?;
    let cast = Screencast::new().await.ok()?;
    (remote.version() >= 2
        && remote
            .available_device_types()
            .await
            .ok()?
            .contains(DeviceType::POINTER | DeviceType::KEYBOARD)
        && cast
            .available_source_types()
            .await
            .ok()?
            .contains(SourceType::MONITOR))
    .then_some(remote.version())
}

fn version(binary: &str) -> String {
    Command::new(binary)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.split_whitespace()
                .find(|v| {
                    v.starts_with(|c: char| c.is_ascii_digit())
                        && v.chars().all(|c| c.is_ascii_digit() || c == '.')
                })
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "unknown".into())
}

/// Local GNOME setup report only, extension and saved screen grant: no daemon, provider or portal session.
#[tokio::main(flavor = "current_thread")]
pub async fn gnome_bridge() -> bool {
    let session = DesktopSession::current();
    if !session.gnome_wayland() {
        println!("{}", gnome::Status::NotApplicable.report().1);
        return true;
    }
    let (ok, message) = gnome::check().await.report();
    println!("{message}");
    grant_report().await && ok
}

/// Turn Highdive's GNOME extension on. When only a login loads it, GNOME's own log out dialog opens.
#[tokio::main(flavor = "current_thread")]
pub async fn turn_on_extension() -> Result<&'static str, String> {
    if !DesktopSession::current().gnome_wayland() {
        return Err("this is not a GNOME Wayland session".into());
    }
    gnome::turn_on().await
}

/// Highdive is open: the entry that opened it after the extension's log-out has done its work.
pub fn opened() -> std::io::Result<()> {
    gnome::open_at_next_login(false)
}

#[tokio::main(flavor = "current_thread")]
pub async fn check() -> bool {
    let session = DesktopSession::current();
    match session.backend() {
        Ok(Backend::X11) => {
            return match X11::connect() {
                Ok(_) => {
                    println!(
                        "PASS  X11 session, MIT-SHM capture and XTEST pointer, scroll and keyboard input"
                    );
                    true
                }
                Err(_) => {
                    println!(
                        "FAIL  X11 capture or input unavailable\n      Check DISPLAY and Xauthority on a local 24-bit X server with MIT-SHM 1.2 and XTEST."
                    );
                    false
                }
            };
        }
        Err(_) if !session.wayland => {
            println!("SKIP  No graphical session detected. Run doctor inside the desktop session.");
            return true;
        }
        Err(reason) => {
            println!("FAIL  {reason}\n      Local commands are separate.");
            return false;
        }
        Ok(Backend::GnomeWayland) => {}
    }
    let version = version("gnome-shell");
    if let Some(unsupported) = gnome::unsupported_shell(&version) {
        println!("{unsupported}");
        return false;
    }
    println!("PASS  Wayland session, GNOME {version}");
    let (bridge, message) = gnome::check().await.report();
    println!("{message}");
    let portal = tokio::time::timeout(budget::scaled(Duration::from_secs(3)), interfaces())
        .await
        .ok()
        .flatten();
    if let Some(v) = portal {
        println!(
            "PASS  ScreenCast monitor capture and RemoteDesktop v{v} pointer and keyboard interfaces"
        );
    } else {
        println!(
            "FAIL  ScreenCast or RemoteDesktop unavailable\n      Install the GNOME portal backend with monitor capture and RemoteDesktop v2, then sign in again."
        );
    }
    let granted = grant_report().await;
    granted && bridge && portal.is_some()
}

/// Whether the saved screen grant is there, read without opening a session.
async fn grant_report() -> bool {
    match tokio::time::timeout(budget::scaled(Duration::from_secs(3)), saved_grant())
        .await
        .unwrap_or(Err("unverifiable"))
    {
        Ok(()) => {
            println!(
                "PASS  Screen and input access is saved. The desktop confirms it when Highdive first looks."
            );
            true
        }
        Err("unverifiable") => {
            println!(
                "FAIL  Cannot check the saved screen and input access.\n      Check the desktop permission store and session bus, then check again."
            );
            false
        }
        Err(reason) => {
            println!(
                "FAIL  Screen and input access is not allowed ({reason}).\n      Press Allow under Permissions in Settings, or run highdive setup screen."
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_is_checked_without_restoring_or_replacing_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore(dir.path().into());
        assert_eq!(token_status(&store), Err("missing"));
        for bad in ["", "secret", "000000000000000000000000000000000000"] {
            store.replace(Some(bad)).unwrap();
            assert_eq!(token_status(&store), Err("malformed"));
        }
        let valid = "92ce7a68-9d4e-4154-9da2-691e552d915c";
        store.replace(Some(valid)).unwrap();
        assert_eq!(token_status(&store).as_deref(), Ok(valid));
        assert_eq!(store.load().unwrap().as_deref(), Some(valid));
    }
}
