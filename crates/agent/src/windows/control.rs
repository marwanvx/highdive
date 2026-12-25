//! System volume through Core Audio and media keys through the system's media session, the one the
//! volume flyout shows. Only what the executor authorized.
use super::on_sta;
use crate::control::{control, describe_volume};
use ::windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Sessions,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
            eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
};
use highdive_core::action::{Authorized, Control};
use std::io;

const STEP: f32 = 0.1;
const MAX_TITLE: usize = 80;

/// The default output's level and mute state after `change`.
pub(super) fn endpoint(change: Option<Control>) -> io::Result<(u8, bool)> {
    on_sta(move || {
        let none = || io::Error::other("there is no audio output device");
        let failed = |e: ::windows::core::Error| {
            io::Error::other(format!(
                "Windows could not change the volume: {}",
                e.message()
            ))
        };
        // SAFETY: the interfaces are used on the thread that made them; no event context is passed.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(failed)?;
            let device = devices
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|_| none())?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).map_err(failed)?;
            let level = volume.GetMasterVolumeLevelScalar().map_err(failed)?;
            let set = |level: f32| {
                volume.SetMasterVolumeLevelScalar(level.clamp(0., 1.), std::ptr::null())
            };
            match change {
                None => Ok(()),
                Some(Control::VolumeUp) => set(level + STEP),
                Some(Control::VolumeDown) => set(level - STEP),
                Some(Control::VolumeSet(p)) => set(f32::from(p) / 100.),
                Some(Control::ToggleMute) => {
                    let muted = volume.GetMute().map_err(failed)?.as_bool();
                    volume.SetMute(!muted, std::ptr::null())
                }
                Some(_) => return Err(io::ErrorKind::InvalidInput.into()),
            }
            .map_err(failed)?;
            let level = volume.GetMasterVolumeLevelScalar().map_err(failed)?;
            let muted = volume.GetMute().map_err(failed)?.as_bool();
            Ok(((level * 100.).round() as u8, muted))
        }
    })?
}

/// The default output's level and mute state; changes nothing.
pub async fn read_volume() -> io::Result<(u8, bool)> {
    tokio::task::spawn_blocking(|| endpoint(None)).await?
}

pub async fn volume(authorized: Authorized) -> io::Result<String> {
    let change = control(authorized)?;
    let now = tokio::task::spawn_blocking(move || endpoint(Some(change))).await??;
    Ok(describe_volume(now))
}

fn failed(e: ::windows::core::Error) -> io::Error {
    io::Error::other(format!("the media player did not answer: {}", e.message()))
}

fn sessions() -> io::Result<Sessions> {
    Sessions::RequestAsync()
        .and_then(|request| request.join())
        .map_err(failed)
}

/// What a player is doing: its status and the title of the current track.
fn state(session: &Session) -> io::Result<String> {
    let status = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map_err(failed)?;
    let status = match status {
        Status::Playing => "Playing",
        Status::Paused => "Paused",
        _ => "Stopped",
    };
    let title = session
        .TryGetMediaPropertiesAsync()
        .and_then(|request| request.join())
        .and_then(|media| media.Title())
        .ok()
        .map(|t| {
            t.to_string_lossy()
                .chars()
                .take(MAX_TITLE)
                .collect::<String>()
        })
        .filter(|t| !t.is_empty());
    // The title is the player's own text: quoted data.
    Ok(title.map_or_else(|| status.into(), |t| format!("{status}: {t:?}")))
}

/// Every player's state, for a read-only check; changes nothing.
pub async fn read_media() -> io::Result<Vec<(String, String)>> {
    tokio::task::spawn_blocking(|| {
        sessions()?
            .GetSessions()
            .map_err(failed)?
            .into_iter()
            .map(|session| {
                let app = session.SourceAppUserModelId().map_err(failed)?;
                Ok((app.to_string_lossy(), state(&session)?))
            })
            .collect()
    })
    .await?
}

pub async fn media(authorized: Authorized) -> io::Result<String> {
    let command = control(authorized)?;
    tokio::task::spawn_blocking(move || {
        let session = sessions()?
            .GetCurrentSession()
            .map_err(|_| io::Error::other("no media player is running"))?;
        let done = match command {
            Control::PlayPause => session.TryTogglePlayPauseAsync(),
            Control::Next => session.TrySkipNextAsync(),
            Control::Previous => session.TrySkipPreviousAsync(),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        .and_then(|request| request.join())
        .map_err(failed)?;
        if !done {
            return Err(io::Error::other("the media player refused that"));
        }
        state(&session)
    })
    .await?
}

#[cfg(test)]
mod tests;
