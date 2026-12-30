use super::*;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/applications")
}

#[test]
fn addresses_need_a_scheme_and_no_spaces_or_options() {
    assert_eq!(
        url("https://example.com/a?b=c").unwrap(),
        Open::Url("https://example.com/a?b=c".into())
    );
    for ok in [
        "mailto:a@example.com",
        "steam://run/440",
        "apt:vim",
        "tel:911",
    ] {
        assert!(url(ok).is_ok(), "{ok}");
    }
    // Local files resolve through the same checks as `open_file`.
    #[cfg(target_os = "linux")]
    assert!(url("file:///etc/hosts").is_ok());
    for bad in [
        "--help",
        "-o /tmp/x https://a.b",
        "https://",
        "https:///etc",
        "https://a.b c",
        "https://a.b\nx",
        "1x://a.b",
        "x y:z",
        "apt:",
        "localhost:3000/docs",
        "example.com:8080",
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "data:text/html,<script>x</script>",
        "vbscript:x",
        "/etc/passwd",
        "",
    ] {
        assert!(url(bad).is_err(), "{bad:?}");
    }
    assert!(url(&format!("https://a.b/{}", "x".repeat(MAX_URL))).is_err());
}

#[test]
fn files_and_folders_must_exist_and_be_absolute() {
    let sample = dir().join("../sample.txt");
    let Ok(Open::File(real)) = file(sample.to_str().unwrap()) else {
        panic!("a plain file opens")
    };
    assert!(
        Path::new(&real).ends_with("tests/fixtures/sample.txt"),
        "{real}"
    );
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
    assert!(matches!(folder("~"), Ok(Open::Folder(_))), "home itself");
    assert!(file("sample.txt").is_err(), "relative");
    assert!(file("/no/such/file").is_err());
}

/// Desktop entries, Unix permission bits and gio: Linux's own ways. Windows has its counterparts in
/// `windows/open.rs`.
#[cfg(target_os = "linux")]
mod entries {
    use super::*;
    use crate::linux::open::gtk_entry;
    use highdive_core::action::{Action, Effect, Executor, Target};
    use std::os::unix::fs::PermissionsExt;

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
                "org.gnome.Settings",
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
        assert_eq!(name("Calculatrice").unwrap(), "Calculator");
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
    fn an_installed_app_request_never_resolves_to_a_website() {
        assert!(
            matches!(app("firefox", &apps()).unwrap(), Open::App { name, .. } if name == "Firefox Web Browser")
        );
        // An open window is listed by its program.
        assert!(
            matches!(app("gnome-text-editor", &apps()).unwrap(), Open::App { name, .. } if name == "Text Editor")
        );
        // Neither an uninstalled local name nor a bare domain is permission to open a website.
        for missing in ["missingeditor", "org.example.MissingEditor", "youtube.com"] {
            assert_eq!(
                app(missing, &apps()).unwrap_err(),
                "no installed app matches"
            );
        }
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
            target: Target::Focused,
            effect: effect.clone(),
        };
        let mut executor = Executor::new(Target::Focused, effect);
        let Ok(authorized) = executor.execute(action, |a| a) else {
            panic!("starting an app inside the task needs no prompt")
        };
        launch(authorized).await.unwrap();
    }

    #[test]
    fn files_that_can_run_code_are_programs() {
        let tmp = std::env::temp_dir().join(format!("highdive-open-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let make = |name: &str, body: &str, mode: u32| {
            let p = tmp.join(name);
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
            p.to_str().unwrap().to_owned()
        };
        for (name, body, mode) in [
            ("notes.txt", "hello", 0o644),
            ("photo.png", "x", 0o644),
            ("report.pdf", "x", 0o600),
        ] {
            assert!(
                matches!(file(&make(name, body, mode)), Ok(Open::File(_))),
                "{name}"
            );
        }
        for (name, body, mode) in [
            ("tool", "x", 0o755),
            ("archive.tar.gz", "x", 0o755),
            ("setup.sh", "echo", 0o644),
            ("run.PY", "x", 0o644),
            ("app.desktop", "[Desktop Entry]", 0o644),
            ("App.AppImage", "x", 0o644),
            ("pkg.deb", "x", 0o644),
            ("noext", "#!/bin/sh\necho", 0o644),
        ] {
            assert!(
                matches!(file(&make(name, body, mode)), Ok(Open::Program(_))),
                "{name}"
            );
        }
        assert!(matches!(file("/bin/sh"), Ok(Open::Program(_))));
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_local_hidden_entry_does_not_reveal_the_system_copy() {
        let local = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        let app = "[Desktop Entry]\nType=Application\nName=Notes\nExec=notes\n";
        fs::write(system.path().join("notes.desktop"), app).unwrap();
        let dirs = [local.path().to_owned(), system.path().to_owned()];
        let duplicate = local.path().join("notes.desktop");
        fs::create_dir(&duplicate).unwrap();
        assert_eq!(
            find(&scan(&dirs), "notes").unwrap().path,
            system.path().join("notes.desktop")
        );
        fs::remove_dir(&duplicate).unwrap();
        for hidden in [
            "[Desktop Entry]\nHidden=true\n".to_owned(),
            format!("{app}NoDisplay=true\n"),
        ] {
            fs::write(local.path().join("notes.desktop"), hidden).unwrap();
            assert!(find(&scan(&dirs), "notes").is_err());
        }
    }

    #[test]
    fn gtk_activation_respects_the_authorized_desktop_file() {
        let file = "org.gnome.Settings.desktop";
        let path = dir().join(file);
        assert_eq!(gtk_entry(&path, &[dir()]).as_deref(), Some(file));
        assert!(gtk_entry(&dir().join("org.gnome.Calculator.desktop"), &[dir()]).is_none());
        assert!(gtk_entry(&path, &[]).is_none());
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().to_owned();
        fs::write(first.join(file), "[Desktop Entry]\nHidden=true").unwrap();
        assert!(gtk_entry(&path, &[first, dir()]).is_none());
        assert!(gtk_entry(Path::new("-test.desktop"), &[]).is_none());
    }

    #[test]
    fn the_window_class_of_an_entry_is_only_the_program_it_runs_itself() {
        for (exec, class) in [
            ("gnome-text-editor %U", Some("gnome-text-editor")),
            (
                "env A=1 /usr/bin/gnome-calculator --new-window",
                Some("gnome-calculator"),
            ),
            ("flatpak run org.example.App", None),
            ("sh -c \"app\"", None),
            ("python3 /usr/share/app/main.py", None),
        ] {
            assert_eq!(
                crate::open::entries::program(exec).as_deref(),
                class,
                "{exec}"
            );
        }
    }
}
