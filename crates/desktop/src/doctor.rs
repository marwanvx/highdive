//! Passive diagnostics. Only the interactive authorization path may start a session.
mod gnome;

use crate::{
    TokenStore,
    capture::filter::gnome::{IFACE, MIN_BRIDGE_VERSION, PATH},
    x11::X11,
};
use ashpd::desktop::{
    remote_desktop::{DeviceType, RemoteDesktop},
    screencast::{Screencast, SourceType},
};
use std::{env, process::Command, time::Duration};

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

struct Session {
    x11: bool,
    wayland: bool,
    desktop: String,
}

impl Session {
    fn current() -> Self {
        let session = env::var("XDG_SESSION_TYPE")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let desktop = env::var("XDG_CURRENT_DESKTOP")
            .or_else(|_| env::var("XDG_SESSION_DESKTOP"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let wayland = session == "wayland"
            || (session.is_empty() && env::var_os("WAYLAND_DISPLAY").is_some());
        let x11 = session == "x11"
            || (session.is_empty() && !wayland && env::var_os("DISPLAY").is_some());
        Self {
            x11,
            wayland,
            desktop,
        }
    }

    fn has(&self, name: &str) -> bool {
        self.desktop.split(':').any(|s| s == name)
    }
}

/// Local GNOME setup report only: leaves the daemon, provider and portal untouched.
#[tokio::main(flavor = "current_thread")]
pub async fn gnome_bridge() -> bool {
    let session = Session::current();
    let status = if session.wayland && session.has("gnome") {
        gnome::check().await
    } else {
        gnome::Status::NotApplicable
    };
    let (ok, message) = status.report();
    println!("{message}");
    ok
}

#[tokio::main(flavor = "current_thread")]
pub async fn check() -> bool {
    let session = Session::current();
    if session.x11 {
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
    if !session.wayland {
        println!("SKIP  No graphical session detected. Run doctor inside the desktop session.");
        return true;
    }
    if !session.has("gnome") {
        let name = if session.has("kde") || session.has("plasma") {
            "KDE Plasma"
        } else if session.has("sway") {
            "Sway"
        } else if session.has("hyprland") {
            "Hyprland"
        } else {
            "unknown compositor"
        };
        println!(
            "FAIL  Wayland ({name}) has no supported Highdive desktop agent backend.\n      Use supported GNOME Wayland or native X11. Local commands are separate."
        );
        return false;
    }
    let version = version("gnome-shell");
    println!("PASS  Wayland session, GNOME {version}");
    let (bridge, message) = gnome::check().await.report();
    println!("{message}");
    let portal = tokio::time::timeout(Duration::from_secs(3), interfaces())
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
    match tokio::time::timeout(Duration::from_secs(3), saved_grant())
        .await
        .unwrap_or(Err("unverifiable"))
    {
        Err("unverifiable") => {
            println!(
                "FAIL  Cannot check the portal restore token\n      Check the desktop permission store and session bus, then run doctor again."
            );
            false
        }
        Ok(()) => {
            println!(
                "PASS  Portal restore token present in the permission store. Final access depends on restore."
            );
            bridge && portal.is_some()
        }
        Err(reason) => {
            println!(
                "FAIL  Portal restore token {reason}\n      Re-authorize screen and input access in the desktop portal."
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
