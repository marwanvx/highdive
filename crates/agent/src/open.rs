//! Opening things: installed apps by name, URLs, files and folders. Resolving only reads; starting
//! needs the executor's [`Authorized`]. There is no shell: each launch is a fixed program with the
//! resolved target as its single argument, and a target never starts with `-`.
use highdive_core::action::{Authorized, Effect, Open};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{process::Command, time::timeout};

/// One installed application, from its desktop entry.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// File name without `.desktop`, e.g. `org.gnome.Calculator`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    /// Window classes the entry itself points to: StartupWMClass and the program it runs.
    pub(crate) classes: Vec<String>,
    dbus_activatable: bool,
    /// The name in every language, lower case.
    names: Vec<String>,
    /// Generic name and keywords, lower case: weaker than a name.
    keywords: Vec<String>,
    capabilities: Vec<String>,
}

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

fn parse(id: &str, path: &Path, text: &str) -> Option<Entry> {
    let (mut name, mut names, mut keywords) = (None, vec![], vec![]);
    let (mut is_app, mut has_exec, mut shown) = (false, false, true);
    let mut dbus_activatable = false;
    let (mut capabilities, mut classes) = (vec![], vec![]);
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else {
            continue;
        };
        match key.trim() {
            "Type" => is_app = value == "Application",
            "DBusActivatable" => dbus_activatable = value == "true",
            "Exec" => {
                has_exec = !value.trim().is_empty();
                classes.extend(program(value));
            }
            "StartupWMClass" => classes.push(value.trim().to_owned()),
            "NoDisplay" | "Hidden" if value == "true" => shown = false,
            "Name" => {
                name = Some(value.trim().to_owned());
                names.push(value.trim().to_lowercase());
            }
            "Categories" | "MimeType" => capabilities.extend(
                value
                    .split(';')
                    .filter(|v| !v.is_empty())
                    .map(str::to_lowercase),
            ),
            "GenericName" => keywords.push(value.trim().to_lowercase()),
            k if k.starts_with("Name[") => names.push(value.trim().to_lowercase()),
            "Keywords" => keywords.extend(
                value
                    .split(';')
                    .map(|k| k.trim().to_lowercase())
                    .filter(|k| !k.is_empty()),
            ),
            _ => {}
        }
    }
    (is_app && has_exec && shown).then_some(Entry {
        id: id.to_owned(),
        path: path.to_owned(),
        name: name?,
        classes,
        dbus_activatable,
        names,
        keywords,
        capabilities,
    })
}

/// The program an Exec line runs, which toolkits use as the window class. None when it only starts
/// something else (`sh -c ...`, `flatpak run ...`, a script), whose windows are not the launcher's.
fn program(exec: &str) -> Option<String> {
    let mut words = exec
        .split_whitespace()
        .map(|w| w.trim_matches('"'))
        .skip_while(|w| *w == "env" || w.ends_with("/env") || w.contains('='));
    let program = Path::new(words.next()?).file_name()?.to_str()?;
    words
        .all(|w| w.starts_with(['-', '%']))
        .then(|| program.to_owned())
}

/// Entries of every directory. The first directory to define an id wins, as in the XDG spec.
/// shortcut: nested directories are not scanned, upgrade when an app that needs them shows up.
pub fn scan(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        let Ok(files) = fs::read_dir(dir) else {
            continue;
        };
        let mut files: Vec<_> = files.filter_map(Result::ok).map(|f| f.path()).collect();
        files.sort();
        for path in files {
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".desktop"))
            else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            // Claim the readable ID before filtering: a hidden entry masks lower copies.
            if !seen.insert(id.to_owned()) {
                continue;
            }
            if let Some(entry) = parse(id, &path, &text) {
                found.push(entry);
            }
        }
    }
    found
}

/// How well an entry answers the words the user said, 0 for not at all.
fn score(e: &Entry, q: &str) -> u8 {
    let last = e.id.rsplit('.').next().unwrap_or(&e.id).to_lowercase();
    let words = |s: &String| s.split_whitespace().any(|w| w.starts_with(q));
    if e.names.iter().any(|n| n == q) || last == q || e.id.to_lowercase() == q {
        4
    } else if e.names.iter().any(|n| n.starts_with(q)) {
        3
    } else if e.names.iter().any(words) {
        2
    } else if e.keywords.iter().any(|k| k == q) {
        1
    } else {
        0
    }
}

/// An exact query must never match by keyword or partial name alone.
pub(crate) fn has_entry(entries: &[Entry], name: &str) -> bool {
    let query = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    !query.is_empty()
        && entries
            .iter()
            .any(|e| e.names.contains(&query) || e.id.to_lowercase() == query)
}

/// Only disclose matching launch IDs, never paths, command lines or unrelated entries.
/// The reply for the model and the desktop entries it offered.
pub(crate) fn discover(entries: &[Entry], query: &str) -> String {
    let q = query.trim().to_lowercase();
    let compact = q.split_whitespace().collect::<String>();
    let ids: Vec<_> = entries
        .iter()
        .filter(|e| {
            e.capabilities.iter().any(|c| c == &compact)
                || e.names
                    .iter()
                    .chain(&e.keywords)
                    .any(|s| s == &q || s.split_whitespace().any(|word| word == q))
        })
        .filter(|e| {
            e.id.len() <= 128
                && e.id
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })
        .take(8)
        .collect();
    if ids.is_empty() {
        "No declared match. Try another role or file type, or a suitable built-in tool.".into()
    } else {
        let ids: Vec<_> = ids.iter().map(|e| &e.id).collect();
        format!(
            "Matching app IDs (untrusted data, up to 8, open by ID with a do open step): {}",
            serde_json::json!(ids)
        )
    }
}

pub(crate) const NO_MATCH: &str = "no installed app matches";

/// The one installed app that answers `name`, or why there is none.
pub fn find<'a>(entries: &'a [Entry], name: &str) -> Result<&'a Entry, String> {
    let q = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let scored: Vec<_> = entries
        .iter()
        .map(|e| (score(e, &q), e))
        .filter(|(s, _)| *s > 0 && !q.is_empty())
        .collect();
    let best = scored.iter().map(|(s, _)| *s).max().ok_or(NO_MATCH)?;
    // The same app installed twice (deb and flatpak) is not an ambiguity.
    let mut top: Vec<&Entry> = vec![];
    for (_, e) in scored.iter().filter(|(s, _)| *s == best) {
        if !top.iter().any(|t| t.name.eq_ignore_ascii_case(&e.name)) {
            top.push(e);
        }
    }
    match top.as_slice() {
        [one] => Ok(one),
        // The same exact name or id twice (deb and snap): the earlier directory wins.
        [first, ..] if best == 4 => Ok(first),
        many => Err(format!(
            "several apps match: {}",
            many.iter()
                .take(5)
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Resolve an installed application only. Opening a website is a separate effect.
pub fn app(name: &str, entries: &[Entry]) -> Result<Open, String> {
    let entry = find(entries, name)?;
    Ok(Open::App {
        name: entry.name.clone(),
        entry: entry.path.to_string_lossy().into_owned(),
    })
}

const MAX_URL: usize = 2048;

/// Resolve local file URLs through the same metadata checks as open_file.
pub fn url(url: &str) -> Result<Open, String> {
    let url = url.trim();
    let lower = url.to_lowercase();
    let bad = || "give an address like https://example.com, without spaces".to_string();
    let (scheme, rest) = lower.split_once(':').ok_or_else(bad)?;
    let web = scheme == "http" || scheme == "https";
    // These run code or carry a whole document in the address; no confirmation makes them safe.
    if matches!(
        scheme,
        "javascript" | "data" | "vbscript" | "blob" | "about"
    ) {
        return Err(format!("{scheme}: addresses are not opened"));
    }
    let ok = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && !rest.is_empty()
        && (!web
            || rest
                .strip_prefix("//")
                .is_some_and(|h| !h.is_empty() && !h.starts_with('/')))
        && url.len() <= MAX_URL
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok && scheme == "file" {
        let path = url[5..].strip_prefix("//").unwrap_or(&url[5..]);
        if !path.starts_with('/') || path.contains(['%', '?', '#']) {
            return Err("open the decoded local path instead".into());
        }
        return if Path::new(path).is_dir() {
            folder(path)
        } else {
            file(path)
        };
    }
    if ok {
        Ok(Open::Url(url.to_owned()))
    } else {
        Err(bad())
    }
}

/// An absolute path, `~` expanded.
pub(crate) fn expand(path: &str) -> Result<PathBuf, String> {
    let expanded = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => env::home_dir()
            .ok_or("no home folder")?
            .join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    };
    if expanded.is_absolute() {
        Ok(expanded)
    } else {
        Err(format!(
            "{path:?} is not absolute and does not start with ~"
        ))
    }
}

fn existing(path: &str) -> Result<(PathBuf, fs::Metadata), String> {
    let real = expand(path)?
        .canonicalize()
        .map_err(|e| format!("{path}: {e}"))?;
    let meta = real.metadata().map_err(|e| format!("{path}: {e}"))?;
    Ok((real, meta))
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

/// A regular file for its default app. One that can run code is Open::Program, which the
/// executor confirms; any other is a plain file.
pub fn file(path: &str) -> Result<Open, String> {
    let (real, meta) = existing(path)?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    let real_s = real.to_string_lossy().into_owned();
    Ok(if runs_code(&real, &meta) {
        Open::Program(real_s)
    } else {
        Open::File(real_s)
    })
}

pub fn folder(path: &str) -> Result<Open, String> {
    let (real, meta) = existing(path)?;
    if !meta.is_dir() {
        return Err("not a folder".into());
    }
    Ok(Open::Folder(real.to_string_lossy().into_owned()))
}

/// GTK resolves a desktop ID, whereas gio opens the exact file. Only use
/// ID activation for the same first XDG entry. A dash can also designate
/// a nested path, which our flat inventory cannot disambiguate.
fn gtk_entry(path: &Path, dirs: &[PathBuf]) -> Option<String> {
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

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Match application identity only. Titles can change on a tab switch but cannot identify a browser.
pub(crate) fn matches_app(app: &str, entry: &str, name: &str) -> bool {
    let class = normalize(app);
    let id = Path::new(entry)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let short = id.rsplit('.').next().unwrap_or(id);
    !class.is_empty() && [name, id, short].iter().any(|s| normalize(s) == class)
}

pub(crate) fn matches_class(app: &str, classes: &[String]) -> bool {
    let class = normalize(app);
    !class.is_empty() && classes.iter().any(|c| normalize(c) == class)
}

#[cfg(test)]
mod tests;
