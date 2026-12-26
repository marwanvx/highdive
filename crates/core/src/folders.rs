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

pub fn cache_home() -> io::Result<PathBuf> {
    base("XDG_CACHE_HOME", ".cache", false)
}

/// The user's Documents and Downloads as the system has them now: the names are translated, and the
/// user can move them. None where the system names no folder.
pub fn save_folders() -> [Option<PathBuf>; 2] {
    #[cfg(windows)]
    {
        crate::windows::save_folders()
    }
    #[cfg(not(windows))]
    {
        let dirs = config_home()
            .ok()
            .and_then(|config| std::fs::read_to_string(config.join("user-dirs.dirs")).ok())
            .unwrap_or_default();
        let home = env::home_dir();
        ["XDG_DOCUMENTS_DIR", "XDG_DOWNLOAD_DIR"].map(|key| user_dir(&dirs, key, home.as_deref()?))
    }
}

/// One entry of `user-dirs.dirs`, which holds only `NAME="$HOME/path"` or `NAME="/path"`, shell-escaped.
#[cfg(not(windows))]
fn user_dir(dirs: &str, key: &str, home: &std::path::Path) -> Option<PathBuf> {
    let quoted = dirs.lines().rev().find_map(|line| {
        let value = line.trim_start().strip_prefix(key)?.trim_start();
        value.strip_prefix('=')?.trim_start().strip_prefix('"')
    })?;
    let mut value = String::new();
    let mut chars = quoted.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => value.push(chars.next()?),
            c => value.push(c),
        }
    }
    match value.strip_prefix("$HOME") {
        Some("") => Some(home.to_owned()),
        Some(rest) => rest.strip_prefix('/').map(|rest| home.join(rest)),
        None => Some(PathBuf::from(value)).filter(|dir| dir.is_absolute()),
    }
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
        // Without HOME, as under some service managers, the password database still says.
        env::home_dir()
            .filter(|home| home.is_absolute())
            .map(|home| home.join(under_home))
            .ok_or_else(|| io::Error::other(format!("set {var} or HOME to an absolute path")))
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_save_folder_is_read_as_the_user_has_set_it() {
        let dirs = concat!(
            "# written by xdg-user-dirs-update\n",
            "XDG_DOCUMENTS_DIR=\"$HOME/Old\"\n",
            "  XDG_DOCUMENTS_DIR = \"$HOME/المستندات/My \\\"own\\\"\"\n",
            "XDG_DOWNLOAD_DIR=\"/mnt/Téléchargements\"\n",
            "XDG_MUSIC_DIR=\"$HOME/\"\n",
            "XDG_VIDEOS_DIR=\"relative\"\n",
            "XDG_PICTURES_DIR=\"unfinished\n",
        );
        let home = std::path::Path::new("/home/u");
        let read = |key| user_dir(dirs, key, home);
        assert_eq!(
            read("XDG_DOCUMENTS_DIR"),
            Some(home.join("المستندات/My \"own\""))
        );
        assert_eq!(
            read("XDG_DOWNLOAD_DIR"),
            Some("/mnt/Téléchargements".into())
        );
        // How a folder is turned off.
        assert_eq!(read("XDG_MUSIC_DIR"), Some(home.into()));
        for key in ["XDG_VIDEOS_DIR", "XDG_PICTURES_DIR", "XDG_DESKTOP_DIR"] {
            assert_eq!(read(key), None, "{key}");
        }
    }

    #[test]
    fn a_missing_home_is_looked_up() {
        const TEST: &str = "folders::tests::a_missing_home_is_looked_up";
        // Only a process of its own can do without the variable.
        if env::var_os("HOME").is_none() {
            assert!(state_home().unwrap().ends_with(".local/state"));
            return;
        }
        let out = Command::new(env::current_exe().unwrap())
            .args(["--exact", TEST])
            .env_remove("HOME")
            // A relative path counts as unset.
            .env("XDG_STATE_HOME", "relative")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
    }
}
