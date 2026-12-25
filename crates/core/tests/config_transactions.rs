//! The daemon and Settings edit the same file from different processes.
#![cfg(any(target_os = "linux", windows))]

use highdive_core::{change_settings, change_subtitle_style, subtitle::StylePatch};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{env, fs, process::Command};

#[test]
fn concurrent_settings_and_subtitle_edits_preserve_both_changes() {
    const ROLE: &str = "HIGHDIVE_TEST_CONFIG_WRITER";
    if let Ok(role) = env::var(ROLE) {
        // A save that loses the short lock race reports WouldBlock ("try again"); on a loaded
        // CI host the holder can be descheduled past that window, so the caller retries.
        fn retry<T>(mut op: impl FnMut() -> std::io::Result<T>) -> T {
            loop {
                match op() {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    other => return other.unwrap(),
                }
            }
        }
        for n in 0..32 {
            if role == "settings" {
                retry(|| {
                    change_settings(&[
                        ("teach_me".into(), (n % 2 != 0).to_string()),
                        ("daily_spend_cap_cents".into(), n.to_string()),
                    ])
                });
            } else {
                retry(|| {
                    change_subtitle_style(&StylePatch {
                        size: Some(15 + n),
                        ..Default::default()
                    })
                });
            }
        }
        return;
    }

    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("highdive");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.toml");
    fs::write(
        &file,
        "# private setup\nteach_me = false # keep\ndaily_spend_cap_cents = 0\n",
    )
    .unwrap();
    #[cfg(unix)]
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let mut children = ["settings", "subtitles"].map(|role| {
        Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "concurrent_settings_and_subtitle_edits_preserve_both_changes",
            ])
            .env_clear()
            // Windows cannot start a program without knowing where it is installed itself.
            .envs(env::vars_os().filter(|(name, _)| name.eq_ignore_ascii_case("SystemRoot")))
            .env(ROLE, role)
            .env("XDG_CONFIG_HOME", home.path())
            .spawn()
            .unwrap()
    });
    // Readers must see a complete revision, not an empty file or half a two-setting update.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if std::time::Instant::now() > deadline {
            for child in &mut children {
                let _ = child.kill();
                let _ = child.wait();
            }
            panic!("settings writers did not finish");
        }
        match fs::read_to_string(&file) {
            Ok(text) => {
                let doc = text.parse::<toml::Table>().unwrap();
                assert_eq!(
                    doc["teach_me"].as_bool().unwrap(),
                    doc["daily_spend_cap_cents"].as_integer().unwrap() % 2 != 0
                );
            }
            // Windows may refuse the very instant of a replacement; Highdive's own reads retry.
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied => {}
            Err(e) => panic!("{e}"),
        }
        if children.iter_mut().all(|c| c.try_wait().unwrap().is_some()) {
            break;
        }
        std::thread::yield_now();
    }
    for child in &mut children {
        assert!(child.wait().unwrap().success());
    }
    let text = fs::read_to_string(&file).unwrap();
    let final_doc = text.parse::<toml::Table>().unwrap();
    assert_eq!(final_doc["daily_spend_cap_cents"].as_integer(), Some(31));
    assert_eq!(final_doc["subtitle_size"].as_integer(), Some(46));
    assert!(text.starts_with("# private setup\nteach_me = true # keep\n"));
    #[cfg(unix)]
    assert_eq!(
        fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
