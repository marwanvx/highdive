//! Starting through gio, gtk-launch and xdg-open, and asking xdg-mime which app handles what. There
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
    let home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|h| h.join(".local/share")));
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
        || real
            .extension()
            .is_some_and(|e| CODE_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        || fs::File::open(real)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok_and(|()| &head == b"#!")
}

/// What a path the user may open leads to.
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

async fn query(kind: &str, value: &str) -> Option<String> {
    let output = Command::new("xdg-mime")
        .args(["query", kind, value])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

pub(crate) async fn default_browser() -> Option<String> {
    timeout(
        Duration::from_millis(500),
        query("default", "x-scheme-handler/https"),
    )
    .await
    .ok()
    .flatten()
}

pub(crate) async fn handler(target: &Open) -> Option<String> {
    // Two shell scripts; a cold run on a slow machine passes half a second.
    timeout(Duration::from_millis(1500), async {
        let mime = match target {
            Open::Url(url) => format!(
                "x-scheme-handler/{}",
                url.split_once(':')?.0.to_ascii_lowercase()
            ),
            Open::File(path) => query("filetype", path).await?,
            Open::Folder(_) => "inode/directory".into(),
            _ => return None,
        };
        query("default", &mime).await
    })
    .await
    .ok()
    .flatten()
}
