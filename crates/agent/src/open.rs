//! Opening things: installed apps by name, URLs, files and folders. Resolving only reads; starting
//! is the system folder's job and needs the executor's authorization. A target never starts with `-`.
pub(crate) use crate::system::open::{code_name, default_browser, handler, runs_code};
pub(crate) mod entries;
pub use crate::system::open::{app_dirs, launch, scan};
use highdive_core::action::Open;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// One installed application: its desktop entry on Linux, its Start menu entry on Windows.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// File name without `.desktop`, e.g. `org.gnome.Calculator`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    /// Window classes the entry itself points to: StartupWMClass and the program it runs.
    pub(crate) classes: Vec<String>,
    pub(crate) dbus_activatable: bool,
    /// The name in every language the system gives, lower case.
    pub(crate) names: Vec<String>,
    /// Generic name and keywords, lower case: weaker than a name.
    pub(crate) keywords: Vec<String>,
    pub(crate) capabilities: Vec<String>,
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

/// Only disclose matching launch IDs, never paths, command lines or unrelated entries.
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
        "No declared match. Try another role or file type, or a suitable built-in tool. A file needs its full path; for a window that is already open, use focus.".into()
    } else {
        let ids: Vec<_> = ids.iter().map(|e| &e.id).collect();
        format!(
            "Matching app IDs (untrusted data, up to 8, open by ID with a do open step): {}",
            serde_json::json!(ids)
        )
    }
}

pub(crate) const NO_MATCH: &str = "no installed app matches";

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
    // Also by the program it runs, which is what an open window is listed as.
    let entry = find(entries, name).or_else(|why| {
        let mut runs = entries.iter().filter(|e| matches_class(name, &e.classes));
        runs.next().filter(|_| why == NO_MATCH).ok_or(why)
    })?;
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
    // A single letter is a drive on Windows, not a scheme.
    let ok = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && (scheme.len() > 1 || !cfg!(windows))
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && !rest.is_empty()
        // "localhost:3000/docs" is a server, not a link of the type "localhost".
        && !((scheme == "localhost" || scheme.contains('.'))
            && rest.starts_with(|c: char| c.is_ascii_digit()))
        && (!web
            || rest
                .strip_prefix("//")
                .is_some_and(|h| !h.is_empty() && !h.starts_with('/')))
        && url.len() <= MAX_URL
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok && scheme == "file" {
        let path = file_url(url).ok_or("open the decoded local path instead")?;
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

/// The network path that looking at `path` would reach. It is decided before any file call, because
/// the reaching is what needs the user's approval. A spelling that is no file is refused here.
pub(crate) fn network(path: &str) -> Result<Option<String>, String> {
    let Some(to) = crate::system::files::network(&expand(path)?) else {
        return Ok(None);
    };
    #[cfg(windows)]
    crate::winpath::check(&to)?;
    Ok(Some(to))
}

/// What one approval of a network path covers: its server and share.
pub(crate) fn share(path: &str) -> String {
    #[cfg(windows)]
    return crate::winpath::share(path);
    #[cfg(not(windows))]
    path.to_owned()
}

/// The local path of a `file:` address, without looking at it.
pub(crate) fn file_url(url: &str) -> Option<&str> {
    let url = url.trim();
    let rest = url
        .get(..5)
        .filter(|s| s.eq_ignore_ascii_case("file:"))
        .map(|_| &url[5..])?;
    crate::system::open::url_path(rest.strip_prefix("//").unwrap_or(rest))
        .filter(|path| !path.contains(['%', '?', '#']))
}

pub(crate) fn expand(path: &str) -> Result<PathBuf, String> {
    let expanded = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(std::path::is_separator) => {
            env::home_dir()
                .ok_or("no home folder")?
                .join(rest.trim_start_matches(std::path::is_separator))
        }
        _ => PathBuf::from(path),
    };
    if expanded.is_absolute() {
        Ok(expanded)
    } else {
        Err(format!(
            "{path:?} is not a full path: put its folder first, starting with / or ~/"
        ))
    }
}

fn existing(path: &str) -> Result<(PathBuf, fs::Metadata), String> {
    let real = crate::system::open::real(&expand(path)?).map_err(|e| format!("{path}: {e}"))?;
    let meta = real.metadata().map_err(|e| format!("{path}: {e}"))?;
    Ok((real, meta))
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

/// Whether the words of an `open` step name a file or folder rather than an address or an app.
pub(crate) fn is_path(target: &str) -> bool {
    target.starts_with(['/', '~'])
        || cfg!(windows)
            && (target.starts_with('\\')
                || matches!(target.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()))
}

/// The launcher entry a system handler names, as [`handler`] and [`default_browser`] report it.
pub(crate) fn handler_id(handler: &str) -> Option<&str> {
    crate::system::open::handler_id(handler)
}

pub(crate) fn handles(entry: &Entry, id: &str) -> bool {
    crate::system::open::handles(entry, id)
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Match application identity only. Titles can change on a tab switch but cannot identify a browser.
pub(crate) fn matches_app(app: &str, entry: &str, name: &str) -> bool {
    let class = normalize(crate::system::open::class(app));
    let id = Path::new(entry)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let short = id.rsplit('.').next().unwrap_or(id);
    !class.is_empty() && [name, id, short].iter().any(|s| normalize(s) == class)
}

pub(crate) fn matches_class(app: &str, classes: &[String]) -> bool {
    let class = normalize(crate::system::open::class(app));
    !class.is_empty() && classes.iter().any(|c| normalize(c) == class)
}

#[cfg(test)]
mod tests;
