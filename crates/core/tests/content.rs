#![cfg(target_os = "linux")]

use highdive_core::Diagnostics;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const REQUEST: [(&str, &[u8]); 3] = [
    ("screen.png", b"fake screenshot"),
    ("voice.wav", b"fake audio"),
    ("transcript.txt", b"scroll down"),
];

fn fake_request() {
    let diagnostics = Diagnostics::load().unwrap();
    let state = PathBuf::from(env::var_os("XDG_STATE_HOME").unwrap());
    for (name, data) in REQUEST {
        diagnostics.write_content(&state.join(name), data).unwrap();
    }
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            collect_files(&entry.path(), files);
        } else {
            files.push(entry.path());
        }
    }
}

#[test]
fn request_content_requires_explicit_opt_in() {
    // Isolate process-wide environment changes from parallel tests.
    if env::var_os("HIGHDIVE_TEST_REQUEST_CHILD").is_some() {
        return fake_request();
    }
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let mut child = Command::new(env::current_exe().unwrap());
    child
        .args(["--exact", "request_content_requires_explicit_opt_in"])
        .env_clear()
        .env("HIGHDIVE_TEST_REQUEST_CHILD", "1")
        .env("HOME", root)
        .current_dir(root);
    for key in [
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "TMPDIR",
    ] {
        let path = root.join(key);
        fs::create_dir(&path).unwrap();
        child.env(key, path);
    }
    let config = root.join("XDG_CONFIG_HOME/highdive/config.toml");
    assert!(child.status().unwrap().success());
    let mut files = Vec::new();
    collect_files(root, &mut files);
    assert_eq!(files, [config.as_path()]);
    let defaults = fs::read_to_string(&config).unwrap();
    assert!(defaults.contains("diagnostics = false"));
    for (_, data) in REQUEST {
        assert!(!defaults.as_bytes().windows(data.len()).any(|w| w == data));
    }

    fs::write(config, "diagnostics = true").unwrap();
    assert!(child.status().unwrap().success());
    for (name, data) in REQUEST {
        assert_eq!(
            fs::read(root.join("XDG_STATE_HOME").join(name)).unwrap(),
            data
        );
    }
}
