use super::*;
use highdive_core::action::{Action, Blocked, Executor, Source, Target};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/applications")
}

fn apps() -> Vec<Entry> {
    scan(&[dir()])
}

fn name(query: &str) -> Result<String, String> {
    find(&apps(), query).map(|e| e.name.clone())
}

#[test]
fn desktop_entries_are_read_and_unlaunchable_ones_skipped() {
    let ids: Vec<_> = apps().into_iter().map(|e| e.id).collect();
    assert_eq!(
        ids,
        [
            "firefox",
            "flatpak-firefox",
            "libreoffice-calc",
            "libreoffice-writer",
            "org.gnome.Calculator",
            "org.gnome.TextEditor",
            "snap-firefox",
            "vscode"
        ],
        "NoDisplay, no Exec and non-entries never appear"
    );
}

#[test]
fn names_ids_keywords_and_other_languages_find_the_app() {
    assert_eq!(
        name("firefox").unwrap(),
        "Firefox Web Browser",
        "the same exact id twice: the earlier file wins"
    );
    assert_eq!(name("  Firefox  ").unwrap(), "Firefox Web Browser");
    assert_eq!(name("browser").unwrap(), "Firefox Web Browser");
    assert_eq!(name("calculator").unwrap(), "Calculator");
    assert_eq!(name("الآلة الحاسبة").unwrap(), "Calculator");
    assert_eq!(name("notepad").unwrap(), "Text Editor");
    assert_eq!(
        name("text editor").unwrap(),
        "Text Editor",
        "a name beats another app's generic name"
    );
    assert!(name("editor").is_ok());
    assert_eq!(name("org.gnome.TextEditor").unwrap(), "Text Editor");
    assert_eq!(name("libreoffice calc").unwrap(), "LibreOffice Calc");
    assert_eq!(name("writer").unwrap(), "LibreOffice Writer");
}

#[test]
fn a_hidden_app_a_missing_app_and_an_ambiguous_name_are_refused() {
    assert!(name("secret").is_err());
    assert!(name("broken").is_err());
    assert!(name("").is_err());
    let why = name("libreoffice").unwrap_err();
    assert!(
        why.contains("LibreOffice Calc") && why.contains("LibreOffice Writer"),
        "{why}"
    );
}

#[test]
fn the_first_directory_defining_an_id_wins() {
    let other = dir().join("../override");
    let all = scan(&[other, dir()]);
    assert_eq!(
        all.iter().find(|e| e.id == "firefox").unwrap().name,
        "Firefox Nightly"
    );
    assert_eq!(all.iter().filter(|e| e.id == "firefox").count(), 1);
}

#[test]
fn a_site_name_with_no_app_opens_as_a_website() {
    let youtube = app("youtube", &apps()).unwrap();
    assert_eq!(youtube, Open::Url("https://youtube.com".into()));
    assert_eq!(
        app("News.YCombinator.com", &apps()).unwrap(),
        Open::Url("https://news.ycombinator.com".into())
    );
    // An installed app wins over a site of the same name.
    assert!(
        matches!(app("firefox", &apps()).unwrap(), Open::App { name, .. } if name == "Firefox Web Browser")
    );
    for junk in [
        "two words",
        "a;rm -rf ~",
        "--help",
        "-x.com",
        "a..com",
        "x.1",
        "$(id)",
        "../x",
    ] {
        assert!(app(junk, &apps()).is_err(), "{junk}");
    }
}

#[test]
fn only_browser_addresses_open() {
    assert_eq!(
        url("https://example.com/a?b=c").unwrap(),
        Open::Url("https://example.com/a?b=c".into())
    );
    assert!(url("mailto:a@example.com").is_ok());
    for bad in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "--help",
        "-o /tmp/x https://a.b",
        "https://",
        "https:///etc",
        "https://a.b c",
        "https://a.b\nx",
        "ftp://a.b",
        "/etc/passwd",
        "",
    ] {
        assert!(url(bad).is_err(), "{bad:?}");
    }
    assert!(url(&format!("https://a.b/{}", "x".repeat(MAX_URL))).is_err());
}

#[test]
fn files_and_folders_must_exist_be_absolute_and_not_programs() {
    let sample = dir().join("../sample.txt");
    let Ok(Open::File(real)) = file(sample.to_str().unwrap()) else {
        panic!("a plain file opens")
    };
    assert!(real.ends_with("tests/fixtures/sample.txt"), "{real}");
    assert!(matches!(
        folder(dir().to_str().unwrap()),
        Ok(Open::Folder(_))
    ));
    assert!(
        file(dir().to_str().unwrap()).is_err(),
        "a folder is not a file"
    );
    assert!(
        folder(sample.to_str().unwrap()).is_err(),
        "a file is not a folder"
    );
    assert!(file("sample.txt").is_err(), "relative");
    assert!(file("/no/such/file").is_err());
    assert!(file("/bin/sh").is_err(), "programs are not opened");
    assert!(file(dir().join("firefox.desktop").to_str().unwrap()).is_err());
}

#[tokio::test]
async fn the_authorized_entry_really_starts_through_gio() {
    if !Path::new("/usr/bin/gio").exists() {
        return;
    }
    let entry = dir().join("../noop/noop.desktop").canonicalize().unwrap();
    let apps = scan(&[entry.parent().unwrap().to_owned()]);
    let open = app("noop", &apps).unwrap();
    let effect = Effect::Open(open);
    let action = Action {
        source: Source::Planner,
        target: Target::Focused,
        effect: effect.clone(),
    };
    let mut executor = Executor::new(Target::Focused, effect);
    let Err(Blocked::Confirm(ask)) = executor.execute(action.clone(), |a| a) else {
        panic!("a launch is confirmed first")
    };
    executor.approve(ask);
    let Ok(authorized) = executor.execute(action, |a| a) else {
        panic!("approved")
    };
    launch(authorized).await.unwrap();
}
