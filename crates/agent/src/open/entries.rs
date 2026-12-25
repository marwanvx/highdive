//! Desktop entry files, which is how Linux lists its apps. Tests read the same fixtures everywhere.
use super::Entry;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn parse(id: &str, path: &Path, text: &str) -> Option<Entry> {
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
pub(crate) fn program(exec: &str) -> Option<String> {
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
