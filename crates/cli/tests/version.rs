use std::process::Command;

#[test]
fn prints_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_highdive"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("highdive ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
}

#[test]
fn rejects_extra_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_highdive"))
        .args(["--version", "extra"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn task_options_preserve_native_paths_but_reject_invalid_text() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let native = OsStr::from_bytes(b"report-\xff.json");
    let list = |option| {
        Command::new(env!("CARGO_BIN_EXE_highdive"))
            .args(["bench", "--tasks", "--list", option])
            .arg(native)
            .output()
            .unwrap()
    };
    let paths = list("--json");
    assert!(paths.status.success(), "{:?}", paths.stderr);
    assert!(!paths.stdout.is_empty());

    let text = list("--lang");
    assert_eq!(text.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&text.stderr).contains("--lang needs UTF-8 text"));
}
