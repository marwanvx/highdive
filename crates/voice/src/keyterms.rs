use std::{collections::BTreeSet, env, ffi::CString, fs, path::PathBuf};

// Recognition hints only; the decoder's vocabulary never authorizes an action.
const COMMAND_TERMS: &str = include_str!("keyterms.txt");

fn desktop_names(entry: &str) -> Vec<&str> {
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
        if matches!(key, "Name" | "Name[en]")
            && !name.is_empty()
            && name.len() <= 96
            && !name.contains([',', '\\'])
            && !name.chars().any(char::is_control)
        {
            names.push(name);
        }
    }
    if app { names } else { Vec::new() }
}

pub fn collect() -> Result<CString, std::ffi::NulError> {
    let home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
    let dirs = env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut names = BTreeSet::new();
    for dir in home
        .into_iter()
        .chain(env::split_paths(&dirs))
        .filter(|p| p.is_absolute())
    {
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
                names.extend(desktop_names(&text).into_iter().map(str::to_owned));
            }
        }
    }
    let terms = COMMAND_TERMS
        .lines()
        .chain(names.iter().take(256).map(String::as_str))
        .collect::<Vec<_>>();
    CString::new(terms.join(","))
}

#[test]
fn reads_only_safe_visible_app_names() {
    let app =
        "[Desktop Entry]\nType=Application\nName=Editor\nName[en]=Café Editor\nName[fr]=Éditeur\n";
    assert_eq!(
        desktop_names(&format!("{app}[Desktop Action New]\nName=New")),
        ["Editor", "Café Editor"]
    );
    for bad in ["Hidden=true", "NoDisplay=true"] {
        assert!(desktop_names(&format!("{app}{bad}")).is_empty());
    }
    for bad in ["x,y", "x\0y", ""] {
        assert!(
            desktop_names(&format!("[Desktop Entry]\nType=Application\nName={bad}")).is_empty()
        );
    }
}
