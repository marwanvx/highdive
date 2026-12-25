//! The base folders Highdive's files go under. The XDG variable wins when it holds an absolute path,
//! on Windows too, so one isolated setup covers both systems.
use std::{env, io, path::PathBuf};

/// Settings. Roams with the user's profile on Windows.
pub fn config_home() -> io::Result<PathBuf> {
    base("XDG_CONFIG_HOME", ".config", true)
}

/// What this computer remembers, such as today's spending.
pub fn state_home() -> io::Result<PathBuf> {
    base("XDG_STATE_HOME", ".local/state", false)
}

/// Downloaded and created files that stay on this computer.
pub fn data_home() -> io::Result<PathBuf> {
    base("XDG_DATA_HOME", ".local/share", false)
}

fn absolute(var: &str) -> Option<PathBuf> {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub(crate) fn base(var: &str, under_home: &str, roams: bool) -> io::Result<PathBuf> {
    if let Some(dir) = absolute(var) {
        return Ok(dir);
    }
    #[cfg(windows)]
    {
        let _ = under_home;
        crate::windows::known_folder(roams)
    }
    #[cfg(not(windows))]
    {
        let _ = roams;
        absolute("HOME")
            .map(|home| home.join(under_home))
            .ok_or_else(|| io::Error::other(format!("set {var} or HOME to an absolute path")))
    }
}
