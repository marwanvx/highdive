use super::*;
use std::{io::Write, process::Command, thread::sleep, time::Instant};

fn wait_for(what: &str, ready: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < until, "{what}");
        sleep(Duration::from_millis(100));
    }
}

fn running(image: &str) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .to_lowercase()
        .contains(&image.to_lowercase())
}

#[test]
fn the_start_menu_is_listed_and_an_app_in_it_opens() {
    let apps = on_sta(apps).unwrap().unwrap();
    let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
    writeln!(std::io::stderr(), "{} apps: {names:?}", apps.len()).unwrap();
    assert!(!apps.iter().any(|a| a.id.eq_ignore_ascii_case(REFUSED)));
    let notepad = apps
        .iter()
        .find(|a| a.name == "Notepad")
        .unwrap_or_else(|| panic!("no Notepad in {names:?}"));
    assert!(
        handles(notepad, "notepad") || notepad.id.contains("WindowsNotepad"),
        "{notepad:?}"
    );
    assert!(!running("notepad.exe"));
    let target = format!(r"shell:AppsFolder\{}", notepad.id);
    on_sta(move || execute(&target, None)).unwrap().unwrap();
    wait_for("Notepad did not start", || running("notepad.exe"));
    Command::new("taskkill")
        .args(["/F", "/IM", "notepad.exe"])
        .output()
        .unwrap();
}

/// Run again in a second process by the test below, which then ends at once.
#[test]
fn what_is_opened_outlives_the_process_that_opened_it() {
    const SCRIPT: &str = "HIGHDIVE_TEST_OPEN";
    if let Some(script) = std::env::var_os(SCRIPT) {
        let script = script.into_string().unwrap();
        on_sta(move || execute(&script, None)).unwrap().unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // Spaces, an ampersand and another script: nothing is split or run by a shell on the way.
    let folder = dir.path().join("Zoë & خلدون");
    fs::create_dir(&folder).unwrap();
    let (script, marker) = (folder.join("later.cmd"), folder.join("done"));
    fs::write(
        &script,
        "@ping -n 4 127.0.0.1 >nul\r\n@echo x>\"%~dp0done\"\r\n",
    )
    .unwrap();
    let test = "windows::open::tests::what_is_opened_outlives_the_process_that_opened_it";
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env(SCRIPT, &script)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!marker.exists(), "the script finished before its opener");
    wait_for("the script died with its opener", || marker.exists());
}

#[test]
fn something_that_cannot_open_says_why() {
    let why = on_sta(|| execute(r"C:\no\such\file.txt", None))
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(why.starts_with("Windows could not open it: "), "{why}");
}

#[test]
fn the_system_says_what_opens_what_and_what_runs() {
    assert_eq!(
        opener(ASSOCF_NONE, ".txt").map(|a| a.to_lowercase()),
        Some("notepad".into())
    );
    let browser = opener(ASSOCF_IS_PROTOCOL, "https");
    writeln!(std::io::stderr(), "default browser: {browser:?}").unwrap();
    assert!(browser.is_some());

    let dir = tempfile::tempdir().unwrap();
    for (name, runs) in [
        ("a.exe", true),
        ("a.BAT", true),
        ("a.cmd", true),
        ("a.ps1", true),
        ("a.lnk", true),
        ("a.msi", true),
        ("a.js", true),
        ("a.txt", false),
        ("a.png", false),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, "x").unwrap();
        assert_eq!(runs_code(&path, &path.metadata().unwrap()), runs, "{name}");
    }
}

#[test]
fn names_addresses_and_disguised_folders() {
    assert_eq!(class("notepad.EXE"), "notepad");
    assert_eq!(class("exe"), "exe");
    assert_eq!(class("مفكرة"), "مفكرة");
    assert_eq!(url_path("/C:/a b"), Some("C:/a b"));
    assert_eq!(url_path("server/share/x"), None);
    let dir = tempfile::tempdir().unwrap();
    let disguised = dir
        .path()
        .join("Notes.{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}");
    fs::create_dir(&disguised).unwrap();
    assert!(real(&disguised).unwrap_err().contains("part of Windows"));
    assert!(real(dir.path()).is_ok());
    assert!(real(&dir.path().join("none")).is_err());
}
