//! System volume and media keys, only as the executor authorized; each system's folder does them.
use highdive_core::action::{Authorized, Control, Effect};
use std::io;

#[cfg(target_os = "linux")]
pub use crate::linux::control::{
    choose, media, parse_volume, read_media, read_volume, send, volume,
};
#[cfg(windows)]
pub use crate::windows::control::{media, read_media, read_volume, volume};

pub(crate) fn control(authorized: Authorized) -> io::Result<Control> {
    match authorized.into_action().effect {
        Effect::Control(c) => Ok(c),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

pub fn describe_volume((percent, muted): (u8, bool)) -> String {
    if muted {
        format!("muted, volume {percent}%")
    } else {
        format!("volume {percent}%")
    }
}
