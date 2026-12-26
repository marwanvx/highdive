use std::{collections::BTreeSet, env, ffi::CString, fs};

// Recognition hints only; the decoder's vocabulary never authorizes an action.
const COMMAND_TERMS: &str = include_str!("keyterms.txt");

/// Vocabulary for a cloud engine, at most 50 terms. Stub: agent 2 writes it.
pub fn cloud(_language: &str) -> Vec<String> {
    Vec::new()
}

fn wanted_key(key: &str, language: &str) -> bool {
    match key.strip_prefix("Name") {
        Some("") => true,
        Some(tag) => tag
            .strip_prefix('[')
            .and_then(|t| t.strip_suffix(']'))
            .and_then(|t| t.split(['_', '.', '@']).next())
            .is_some_and(|l| l == "en" || l == language),
        None => false,
    }
}

fn desktop_names<'a>(entry: &'a str, language: &str) -> Vec<&'a str> {
    let mut names = Vec::new();
    let mut main = false;
    let mut app = false;
    for line in entry.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        if !main {
            continue;
        }
        if matches!(line, "Hidden=true" | "NoDisplay=true") {
            return Vec::new();
        }
        if line == "Type=Application" {
            app = true;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let name = value.trim();
        if wanted_key(key, language) && usable(name) {
            names.push(name);
        }
    }
    if app { names } else { Vec::new() }
}

/// Whether a name can be one hint in the recognizer's comma-separated list.
fn usable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && !name.contains([',', '\\'])
        && !name.chars().any(char::is_control)
}

/// Start menu shortcuts are the app names, in the user's language.
#[cfg(any(windows, test))]
fn shortcut_names(menu: &std::path::Path, depth: u8, names: &mut BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(menu) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                shortcut_names(&path, depth - 1, names);
            }
        } else if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
            && let Some(name) = path.file_stem().and_then(|n| n.to_str())
            && usable(name)
        {
            names.insert(name.to_owned());
        }
    }
}

/// The visible app names in English or `language`, each with how close its folder is to the user:
/// 0 their own, 1 Flatpak or Snap (installed by choice), 2 the system's.
fn app_names(language: &str) -> Vec<(u8, String)> {
    let home = highdive_core::folders::data_home().ok();
    let dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut names = Vec::new();
    for dir in home
        .iter()
        .cloned()
        .chain(env::split_paths(&dirs))
        .filter(|p| p.is_absolute())
    {
        let rank = if home.as_ref() == Some(&dir) {
            0
        } else if ["flatpak", "snapd"]
            .iter()
            .any(|s| dir.to_string_lossy().contains(s))
        {
            1
        } else {
            2
        };
        let Ok(entries) = fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|x| x != "desktop")
                || !entry
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 128 * 1024)
            {
                continue;
            }
            if let Ok(text) = fs::read_to_string(path) {
                names.extend(
                    desktop_names(&text, language)
                        .into_iter()
                        .map(|n| (rank, n.to_owned())),
                );
            }
        }
    }
    #[cfg(windows)]
    {
        let mut shortcuts = BTreeSet::new();
        for menu in crate::windows::start_menus() {
            shortcut_names(&menu, 3, &mut shortcuts);
        }
        names.extend(shortcuts.into_iter().map(|n| (2, n)));
    }
    names
}

/// The English command words only for English: their spelling means nothing to another language.
fn commands(language: &str) -> &'static str {
    if language == "en" { COMMAND_TERMS } else { "" }
}

/// Hints for the local recognizer in `language`.
pub fn collect(language: &str) -> Result<CString, std::ffi::NulError> {
    let names: BTreeSet<_> = app_names(language).into_iter().map(|(_, n)| n).collect();
    let terms = commands(language)
        .lines()
        .chain(names.iter().take(256).map(String::as_str))
        .collect::<Vec<_>>();
    CString::new(terms.join(","))
}

// shortcut: the allowances go once the cloud stream asks for its hints.
#[cfg_attr(not(test), allow(dead_code))]
const CLOUD_TERMS: usize = 50;

/// At most 50 short hints for a cloud recognizer: the command phrases, then app names, the
/// user's own first and short names before long ones.
#[allow(dead_code)]
pub fn cloud(language: &str) -> Vec<String> {
    rank(commands(language), app_names(language))
}

#[cfg_attr(not(test), allow(dead_code))]
fn rank(commands: &str, mut names: Vec<(u8, String)>) -> Vec<String> {
    names.retain(|(_, n)| n.len() <= 40 && n.split_whitespace().count() <= 4);
    // shortcut: nothing says which apps the user talks about; count launches if the cap bites.
    names.sort_by_cached_key(|(rank, n)| (*rank, n.split_whitespace().count(), n.to_lowercase()));
    let mut seen = BTreeSet::new();
    commands
        .lines()
        .map(str::to_owned)
        .chain(names.into_iter().map(|(_, n)| n))
        .filter(|term| seen.insert(term.to_lowercase()))
        .take(CLOUD_TERMS)
        .collect()
}

#[test]
fn cloud_hints_are_few_short_and_the_most_useful_first() {
    let mut names = vec![
        (2, "Zed".to_owned()),
        (2, "A Very Long Settings Panel For Printers".to_owned()),
        (0, "My Tool".to_owned()),
        (1, "Signal".to_owned()),
        (2, "signal".to_owned()),
        (2, "Open".to_owned()),
    ];
    assert_eq!(
        rank("open\n", names.clone()),
        ["open", "My Tool", "Signal", "Zed"]
    );
    names.extend((0..100).map(|n| (2, format!("App{n}"))));
    assert_eq!(rank("open\n", names).len(), CLOUD_TERMS);
}

#[test]
fn reads_only_safe_visible_app_names() {
    let app =
        "[Desktop Entry]\nType=Application\nName=Editor\nName[en]=Café Editor\nName[fr]=Éditeur\n";
    assert_eq!(
        desktop_names(&format!("{app}[Desktop Action New]\nName=New"), "en"),
        ["Editor", "Café Editor"]
    );
    assert_eq!(
        desktop_names(&format!("{app}Name[fr_FR]=Éditeur de France\n"), "fr"),
        ["Editor", "Café Editor", "Éditeur", "Éditeur de France"]
    );
    assert_eq!(desktop_names(app, "ar"), ["Editor", "Café Editor"]);
    for bad in ["Hidden=true", "NoDisplay=true"] {
        assert!(desktop_names(&format!("{app}{bad}"), "en").is_empty());
    }
    for bad in ["x,y", "x\0y", ""] {
        assert!(
            desktop_names(
                &format!("[Desktop Entry]\nType=Application\nName={bad}"),
                "en"
            )
            .is_empty()
        );
    }
}

#[test]
fn start_menu_shortcuts_are_app_names() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("Tools");
    fs::create_dir(&sub).unwrap();
    for file in ["Caf\u{e9} Editor.lnk", "desktop.ini", "a, b.lnk"] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    fs::write(sub.join("Paint.LNK"), "").unwrap();
    let mut names = BTreeSet::new();
    shortcut_names(dir.path(), 1, &mut names);
    assert_eq!(Vec::from_iter(names), ["Caf\u{e9} Editor", "Paint"]);
}
