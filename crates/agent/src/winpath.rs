//! Windows reads many spellings as one file and some as no file at all. A spelling that would be
//! read as something else than it shows is refused; what a path leads to is for the system to say.

/// `path` without the `\\?\` that `canonicalize` puts in front of a drive or a network path.
pub(crate) fn plain(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else if let Some(local) = path.strip_prefix(r"\\?\") {
        if drive(local) { local } else { path }.to_owned()
    } else {
        path.to_owned()
    }
}

/// Whether a path names another computer, by its spelling alone: nothing is looked at. Reaching one
/// makes Windows send the user's sign-in to that server, so every other form starting with two
/// separators counts (UNC, WebDAV, device and NT spellings) and only a drive or a volume does not.
pub(crate) fn network(path: &str) -> bool {
    let path = path.replace('/', r"\");
    match [r"\\?\", r"\\.\", r"\??\"]
        .iter()
        .find_map(|p| path.strip_prefix(p))
    {
        Some(rest) => {
            let local = matches!(rest.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
                || rest.starts_with("Volume{");
            !local
        }
        None => path.starts_with(r"\\"),
    }
}

/// The server and share of a network path, in one letter case: `\\server\share`.
pub(crate) fn share(path: &str) -> String {
    let path = plain(&path.replace('/', r"\"));
    let names: Vec<&str> = path.split('\\').filter(|n| !n.is_empty()).take(2).collect();
    names.join(r"\").to_lowercase()
}

/// `C:\`, the start of a path from a drive's root.
fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic())
}

/// Names that open a device in any folder and with any extension.
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || port.is_some_and(|number| {
        let mut digits = number.chars();
        matches!(digits.next(), Some('0'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
    })
}

/// Whether an absolute path, written with `\`, means what it says: a drive or a network share, with
/// no device, stream or name that Windows would quietly change.
pub(crate) fn check(path: &str) -> Result<(), String> {
    let refuse = |why: &str| Err(format!("{path:?} {why}"));
    let plain = plain(path);
    let parts = if drive(&plain) {
        &plain[3..]
    } else if let Some(share) = plain.strip_prefix(r"\\") {
        let mut names = share.splitn(3, '\\');
        let (server, share) = (
            names.next().unwrap_or_default(),
            names.next().unwrap_or_default(),
        );
        if server == "?" || server == "." {
            return refuse("names a device, not a file");
        }
        if server.is_empty()
            || ["", "pipe", "mailslot", "ipc$"]
                .iter()
                .any(|no| share.eq_ignore_ascii_case(no))
        {
            return refuse("is not a file or folder on a network share");
        }
        names.next().unwrap_or_default()
    } else {
        return refuse(
            r"does not start with a drive such as C:\ or a share such as \\server\share",
        );
    };
    for name in parts.split('\\').filter(|n| !matches!(*n, "" | "." | "..")) {
        if name.contains(':') {
            return refuse("names a hidden stream inside a file");
        }
        if name.ends_with(['.', ' ']) {
            return refuse("has a name ending in a dot or a space, which Windows drops");
        }
        if device(name) {
            return refuse("names a device, not a file");
        }
        if name.contains(['<', '>', '"', '|', '?', '*']) || name.contains(char::is_control) {
            return refuse("has a character no Windows file name can hold");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_and_shares_are_files_and_tricks_are_not() {
        for ok in [
            r"C:\",
            r"c:\Users\Zoë\Desktop\ملف.txt",
            r"C:\a\..\.\b\.config",
            r"\\server\share",
            r"\\localhost\C$\Users\x.txt",
            r"\\?\C:\very\long",
            r"\\?\UNC\server\share\x",
            r"C:\COM10\console.log\nul_\LPT",
        ] {
            assert_eq!(check(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "file.txt",
            r"C:file.txt",
            r"\rooted",
            r"\\.\C:\Users",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\x",
            r"\\?\Volume{0000}\x",
            r"\\server",
            r"\\server\pipe\name",
            r"C:\CON",
            r"C:\x\nul.txt",
            r"C:\x\Com1 .log",
            r"C:\x\COM¹",
            r"C:\x\lpt².txt\y",
            r"C:\x\CONOUT$",
            r"C:\x\aux",
            r"C:\x\config.toml.",
            r"C:\x\config.toml ",
            r"C:\highdive.\config.toml",
            r"C:\x\config.toml::$DATA",
            r"C:\x\notes.txt:hidden",
            r"C:\x:y\z",
            r"C:\x\a*b",
            r"C:\x\...",
            "C:\\x\\a\tb",
        ] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn another_computer_is_told_from_the_spelling_alone() {
        for yes in [
            r"\\server\share\x",
            "//server/share",
            r"\/server\share",
            r"/\server",
            r"\\server@SSL\DavWWWRoot\a",
            r"\\server@8080\DavWWWRoot",
            r"\\?\UNC\server\share",
            r"\\.\UNC\server\share",
            "//?/UNC/server/share",
            r"\??\UNC\server\share",
            r"\\?\GLOBALROOT\Device\Mup\server\share",
            r"\\localhost\C$\x",
            r"\\127.0.0.1\C$\x",
            r"\\[::1]\share",
        ] {
            assert!(network(yes), "{yes}");
        }
        for no in [
            r"C:\x",
            r"C:\\x",
            "C://x",
            r"\\?\C:\x",
            r"\\.\C:",
            r"\??\C:\x",
            r"\\?\Volume{0000}\x",
            "~/x",
            "/home/x",
            "",
        ] {
            assert!(!network(no), "{no}");
        }
        assert_eq!(share(r"\\?\UNC\Server\Share\a\b"), r"server\share");
        assert_eq!(share("//server/share"), r"server\share");
    }

    #[test]
    fn the_long_path_prefix_is_dropped_only_where_it_changes_nothing() {
        assert_eq!(plain(r"\\?\C:\a"), r"C:\a");
        assert_eq!(plain(r"\\?\UNC\s\h\a"), r"\\s\h\a");
        assert_eq!(plain(r"\\?\Volume{1}\a"), r"\\?\Volume{1}\a");
        assert_eq!(plain(r"D:\a"), r"D:\a");
    }
}
