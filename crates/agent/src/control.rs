//! System volume through WirePlumber and media keys through MPRIS. Fixed arguments, no shell, and
//! only what the executor authorized.
use highdive_core::action::{Authorized, Control, Effect};
use std::{io, time::Duration};
use tokio::{process::Command, time::timeout};
use zbus::{
    Connection, Proxy,
    proxy::{self, CacheProperties},
};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const STEP: &str = "10%";
const TIMEOUT: Duration = Duration::from_secs(3);

fn control(authorized: Authorized) -> io::Result<Control> {
    match authorized.into_action().effect {
        Effect::Control(c) => Ok(c),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// The wpctl arguments for a volume control; None for anything else.
fn wpctl_args(c: &Control) -> Option<Vec<String>> {
    let s = |v: &[&str]| v.iter().map(ToString::to_string).collect();
    Some(match c {
        // Never past 100%: -l caps the level, so "louder" cannot amplify.
        Control::VolumeUp => s(&["set-volume", "-l", "1.0", SINK, &format!("{STEP}+")]),
        Control::VolumeDown => s(&["set-volume", SINK, &format!("{STEP}-")]),
        Control::VolumeSet(p) => s(&["set-volume", SINK, &format!("{}%", (*p).min(100))]),
        Control::ToggleMute => s(&["set-mute", SINK, "toggle"]),
        _ => return None,
    })
}

/// "Volume: 0.40" or "Volume: 0.40 [MUTED]" as (percent, muted).
pub fn parse_volume(out: &str) -> Option<(u8, bool)> {
    let level: f64 = out
        .trim()
        .strip_prefix("Volume:")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let percent = (level * 100.).round();
    (0. ..=255.)
        .contains(&percent)
        .then_some((percent as u8, out.contains("[MUTED]")))
}

pub fn describe_volume((percent, muted): (u8, bool)) -> String {
    if muted {
        format!("muted, volume {percent}%")
    } else {
        format!("volume {percent}%")
    }
}

async fn wpctl(args: &[String]) -> io::Result<String> {
    let run = Command::new("wpctl").args(args).kill_on_drop(true).output();
    let out = timeout(TIMEOUT, run)
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
    if !out.status.success() {
        return Err(io::Error::other(format!("wpctl failed: {}", out.status)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The default output's level and mute state; changes nothing.
pub async fn read_volume() -> io::Result<(u8, bool)> {
    let out = wpctl(&["get-volume".into(), SINK.into()]).await?;
    parse_volume(&out).ok_or_else(|| io::Error::other("unexpected wpctl output"))
}

pub async fn volume(authorized: Authorized) -> io::Result<String> {
    let args = wpctl_args(&control(authorized)?).ok_or(io::ErrorKind::InvalidInput)?;
    wpctl(&args).await?;
    Ok(describe_volume(read_volume().await?))
}

const MPRIS: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const MAX_TITLE: usize = 80;

/// The player to control: one that is playing, else a paused one, else the first.
pub fn choose(players: &[(String, String)]) -> Option<&str> {
    ["Playing", "Paused"]
        .iter()
        .find_map(|want| players.iter().find(|(_, status)| status == want))
        .or(players.first())
        .map(|(name, _)| name.as_str())
}

async fn player<'a>(bus: &'a Connection, name: &'a str) -> zbus::Result<Proxy<'a>> {
    // Uncached: every read asks the player, so the state reported after a command is current.
    proxy::Builder::<Proxy>::new(bus)
        .destination(name)
        .path(PATH)
        .interface(PLAYER)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// What a player is doing: its status and the title of the current track.
async fn state(bus: &Connection, name: &str) -> io::Result<String> {
    let p = player(bus, name).await.map_err(io::Error::other)?;
    let status: String = p
        .get_property("PlaybackStatus")
        .await
        .map_err(io::Error::other)?;
    let meta: std::collections::HashMap<String, zbus::OwnedVariant> =
        p.get_property("Metadata").await.unwrap_or_default();
    let title = meta
        .get("xesam:title")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(|t| t.chars().take(MAX_TITLE).collect::<String>());
    // The title is the player's own text: quoted data.
    Ok(title.map_or(status.clone(), |t| format!("{status}: {t:?}")))
}

/// Send one media control to a named player and report what it is doing afterwards.
pub async fn send(bus: &Connection, name: &str, c: &Control) -> io::Result<String> {
    let method = match c {
        Control::PlayPause => "PlayPause",
        Control::Next => "Next",
        Control::Previous => "Previous",
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let p = player(bus, name).await.map_err(io::Error::other)?;
    p.call_method(method, &()).await.map_err(io::Error::other)?;
    state(bus, name).await
}

/// MPRIS players on the session bus with their status.
async fn players(bus: &Connection) -> io::Result<Vec<(String, String)>> {
    let names = zbus::fdo::DBusProxy::new(bus)
        .await
        .map_err(io::Error::other)?
        .list_names()
        .await
        .map_err(io::Error::other)?;
    let mut found = vec![];
    for name in names.iter().filter(|n| n.starts_with(MPRIS)) {
        if let Ok(p) = player(bus, name).await
            && let Ok(status) = p.get_property::<String>("PlaybackStatus").await
        {
            found.push((name.to_string(), status));
        }
    }
    Ok(found)
}

/// Every player's state, for a read-only check; changes nothing.
pub async fn read_media() -> io::Result<Vec<(String, String)>> {
    let bus = Connection::session().await.map_err(io::Error::other)?;
    let mut rows = vec![];
    for (name, _) in players(&bus).await? {
        rows.push((name.clone(), state(&bus, &name).await?));
    }
    Ok(rows)
}

pub async fn media(authorized: Authorized) -> io::Result<String> {
    let c = control(authorized)?;
    let bus = Connection::session().await.map_err(io::Error::other)?;
    let all = players(&bus).await?;
    let name = choose(&all).ok_or_else(|| io::Error::other("no media player is running"))?;
    send(&bus, name, &c).await
}

#[cfg(test)]
mod tests;
