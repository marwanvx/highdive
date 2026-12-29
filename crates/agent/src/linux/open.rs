//! Starting through gio, gtk-launch and xdg-open, and asking gio which app handles what. There
//! is no shell: each launch is a fixed program with the resolved target as its single argument.
pub use crate::open::entries::scan;
use crate::open::{Entry, entries::parse};
use highdive_core::action::{Authorized, Effect, Open};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{process::Command, time::timeout};

/// Where desktop entries live, most specific first (the XDG order).
pub fn app_dirs() -> Vec<PathBuf> {
    let home = highdive_core::folders::data_home();
    let system = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(env::split_paths(&system))
        .map(|d| d.join("applications"))
        .collect()
}

/// A name alone that says the file runs code.
pub(crate) fn code_name(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| CODE_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

pub(crate) const CODE_EXTENSIONS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "py",
    "pl",
    "rb",
    "js",
    "php",
    "run",
    "bin",
    "appimage",
    "desktop",
    "jar",
    "deb",
    "rpm",
    "flatpakref",
    "snap",
    "bat",
    "exe",
    "msi",
];

/// A file that can run code when its default app or the system opens it: executable bit,
/// script or installer extension, desktop entry, or a `#!` first line.
pub(crate) fn runs_code(real: &Path, meta: &fs::Metadata) -> bool {
    let mut head = [0u8; 2];
    meta.permissions().mode() & 0o111 != 0
        || code_name(real)
        || fs::File::open(real)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok_and(|()| &head == b"#!")
}

pub(crate) fn real(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|e| e.to_string())
}

/// The path of a `file:` address after its `//`.
pub(crate) fn url_path(path: &str) -> Option<&str> {
    path.starts_with('/').then_some(path)
}

/// The window class that names a window's app.
pub(crate) fn class(app: &str) -> &str {
    app
}

pub(crate) fn handler_id(handler: &str) -> Option<&str> {
    handler
        .strip_suffix(".desktop")
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

pub(crate) fn handles(entry: &Entry, id: &str) -> bool {
    entry.id == id
}

/// GTK resolves a desktop ID, whereas gio opens the exact file. Only use
/// ID activation for the same first XDG entry. A dash can also designate
/// a nested path, which our flat inventory cannot disambiguate.
pub(crate) fn gtk_entry(path: &Path, dirs: &[PathBuf]) -> Option<String> {
    let file = path.file_name()?.to_str()?;
    let id = file.strip_suffix(".desktop")?;
    if !id.contains('.')
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
    {
        return None;
    }
    let first = dirs.iter().map(|dir| dir.join(file)).find(|p| p.exists())?;
    if first != path {
        return None;
    }
    let entry = parse(id, path, &fs::read_to_string(path).ok()?)?;
    entry.dbus_activatable.then(|| file.to_owned())
}

/// Start what the executor authorized. Hands off and returns; a start that fails at once is an error.
pub async fn launch(authorized: Authorized) -> io::Result<()> {
    let mut command;
    match &authorized.into_action().effect {
        Effect::Open(Open::App { entry, .. }) => {
            let path = PathBuf::from(entry);
            let gtk = tokio::task::spawn_blocking(move || {
                Path::new("/usr/bin/gtk-launch")
                    .is_file()
                    .then(|| gtk_entry(&path, &app_dirs()))
                    .flatten()
            })
            .await?;
            // Choose one launcher before dispatch. Lack of focus is never
            // permission to try a second launcher.
            if let Some(file) = gtk {
                command = Command::new("/usr/bin/gtk-launch");
                command.args(["--", &file]);
            } else {
                command = Command::new("gio");
                command.args(["launch", entry]);
            }
        }
        Effect::Open(Open::Url(t) | Open::File(t) | Open::Program(t) | Open::Folder(t)) => {
            command = Command::new("xdg-open");
            command.arg(t);
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    // A browser started by xdg-open keeps the command alive, so a quiet two seconds counts as started.
    match timeout(Duration::from_secs(2), child.wait()).await {
        Ok(status) => match status? {
            s if s.success() => Ok(()),
            s => Err(io::Error::other(format!("the launcher failed: {s}"))),
        },
        Err(_) => {
            tokio::spawn(async move { child.wait().await });
            Ok(())
        }
    }
}

async fn ask(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// Not from xdg-mime, which knows no app for a kind that only inherits one, as Markdown does from plain text.
async fn default_app(mime: &str) -> Option<String> {
    default_in(&ask("gio", &["mime", mime]).await?)
}

/// The first line of `gio mime` names the default; the lines after it are other apps that could.
fn default_in(text: &str) -> Option<String> {
    let (_, app) = text.lines().next()?.rsplit_once(": ")?;
    app.ends_with(".desktop").then(|| app.to_owned())
}

pub(crate) async fn default_browser() -> Option<String> {
    timeout(
        Duration::from_millis(500),
        default_app("x-scheme-handler/https"),
    )
    .await
    .ok()
    .flatten()
}

pub(crate) async fn handler(target: &Open) -> Option<String> {
    // One is a shell script; a cold run on a slow machine passes half a second.
    timeout(Duration::from_millis(1500), async {
        let mime = match target {
            Open::Url(url) => format!(
                "x-scheme-handler/{}",
                url.split_once(':')?.0.to_ascii_lowercase()
            ),
            Open::File(path) => ask("xdg-mime", &["query", "filetype", path]).await?,
            Open::Folder(_) => "inode/directory".into(),
            _ => return None,
        };
        default_app(&mime).await
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gio_names_the_default_app_and_not_another_that_could() {
        let text = "Default application for “text/markdown”: org.gnome.TextEditor.desktop\nRegistered applications:\n\tvim.desktop";
        assert_eq!(
            default_in(text).as_deref(),
            Some("org.gnome.TextEditor.desktop")
        );
        assert_eq!(default_in("No default applications for “text/x”"), None);
    }
}
