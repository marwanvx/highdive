use std::{collections::BTreeSet, env, ffi::CString, fs, path::PathBuf};

const EN: &[&str] = &[
    "scroll",
    "scroll down",
    "scroll up",
    "go up",
    "go down",
    "open",
    "close this tab",
    "turn the volume up",
    "turn the volume down",
    "search for",
    "click",
    "send button",
];
const AR: &[&str] = &[
    "انزل لتحت",
    "لتحت",
    "الطقس",
    "اقفل التاب ده",
    "التاب ده",
    "افتح",
    "اضغط على",
    "علي الصوت",
    "وطي الصوت",
    "اطلع لفوق",
    "مرر لأسفل",
    "مرر لأعلى",
    "أغلق علامة التبويب",
    "ارفع الصوت",
    "اخفض الصوت",
    "ابحث عن",
    "زر الإرسال",
];

fn desktop_names(entry: &str, arabic: bool) -> Vec<&str> {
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
        if (key == "Name" || (arabic && key == "Name[ar]") || (!arabic && key == "Name[en]"))
            // Arabic Tiny has no byte fallback. One foreign character can fail model load.
            && (!arabic || name.chars().all(|c| matches!(c,'ء'..='غ'|'ف'..='ي'|' ')))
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

pub fn collect(arabic: bool) -> Result<CString, std::ffi::NulError> {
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
                names.extend(desktop_names(&text, arabic).into_iter().map(str::to_owned));
            }
        }
    }
    let builtins = if arabic { AR } else { EN };
    let terms = builtins
        .iter()
        .copied()
        .chain(names.iter().take(256).map(String::as_str))
        .collect::<Vec<_>>();
    CString::new(terms.join(","))
}

#[test]
fn reads_only_safe_visible_app_names() {
    let app = "[Desktop Entry]\nType=Application\nName=Editor\nName[ar]=محرر\n";
    assert_eq!(desktop_names(app, true), ["محرر"]);
    assert_eq!(
        desktop_names(&format!("{app}[Desktop Action New]\nName=New"), false),
        ["Editor"]
    );
    for bad in ["Hidden=true", "NoDisplay=true"] {
        assert!(desktop_names(&format!("{app}{bad}"), true).is_empty());
    }
    for bad in ["x,y", "x\0y", ""] {
        assert!(
            desktop_names(
                &format!("[Desktop Entry]\nType=Application\nName={bad}"),
                false
            )
            .is_empty()
        );
    }
}
