//! The commands as a Windows user runs them, against a daemon with folders of its own.
#![cfg(windows)]

use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Child, Command, Output, Stdio},
};
use tempfile::TempDir;

fn cli(home: &TempDir, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_highdive"));
    cmd.args(args);
    for var in [
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        let dir = home.path().join(var);
        std::fs::create_dir_all(&dir).unwrap();
        cmd.env(var, dir);
    }
    cmd.stdin(Stdio::null());
    cmd
}

fn run(home: &TempDir, args: &[&str]) -> (Option<i32>, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = cli(home, args).output().unwrap();
    let text = String::from_utf8(stdout).unwrap() + &String::from_utf8(stderr).unwrap();
    eprintln!("highdive {args:?} -> {:?}\n{text}", status.code());
    (status.code(), text)
}

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(home: &TempDir) -> Daemon {
    let mut daemon = Daemon(
        cli(home, &["daemon"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
    // Shown when a test fails, and read so that the daemon never blocks on a full pipe.
    std::thread::spawn(move || {
        lines
            .map_while(Result::ok)
            .for_each(|line| eprintln!("daemon: {line}"))
    });
    daemon
}

/// A folder name with a space and two scripts, as a user's own may have.
fn home() -> TempDir {
    tempfile::Builder::new()
        .prefix("Zoë خلدون ")
        .tempdir()
        .unwrap()
}

#[test]
fn the_commands_reach_the_daemon_and_say_plainly_when_they_cannot() {
    let home = home();
    for args in [
        &["stop"][..],
        &["settings"],
        &["type"],
        &["timing"],
        &["ask", "open Notepad"],
    ] {
        let (code, text) = run(&home, args);
        assert_ne!(code, Some(0), "{args:?}");
        assert!(
            text.contains("the daemon is not running"),
            "{args:?}: {text}"
        );
    }
    let daemon = start(&home);
    let (code, text) = run(&home, &["daemon"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("already running"), "{text}");
    assert_eq!(run(&home, &["stop"]), (Some(1), "idle\n".into()));
    let (code, text) = run(&home, &["settings"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("the bar is not running"), "{text}");
    assert_eq!(run(&home, &["timing"]).0, Some(0));
    // Nothing is configured, so no model is asked: the reason comes back.
    let (code, text) = run(&home, &["ask", "افتح المفكرة"]);
    assert_eq!(code, Some(1));
    assert!(text.contains("provider"), "{text}");
    drop(daemon);
    // Ended by force, it leaves nothing that keeps the next one from starting.
    drop(start(&home));
}

#[test]
fn doctor_reports_without_names() {
    let home = home();
    let (_, text) = run(&home, &["doctor"]);
    for expected in [
        "Config valid",
        "Daemon running",
        "Windows 10.0 build",
        "Runs with normal rights",
        "Audio output",
        "Windows voice",
        "OCR",
        "INFO  Session",
        "INFO  Screen capture",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let user = std::env::var("USERNAME").unwrap();
    assert!(!text.contains(&user), "{text}");
}

/// A console of its own, set to an old code page: what is typed and what is shown stay Unicode.
#[test]
fn arguments_and_output_are_unicode_in_an_old_console() {
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let home = home();
    let shown = home.path().join("screen.txt");
    // Written to CON, the console itself: otherwise this test's own pipes are inherited.
    let script = format!(
        "chcp 437 > $null; cmd /d /c '{} setup ocr download خلدون >CON 2>CON'; \\
         $ui = $Host.UI.RawUI; \\
         $area = New-Object Management.Automation.Host.Rectangle 0, 0, ($ui.BufferSize.Width - 1), $ui.CursorPosition.Y; \\
         $text = -join ($ui.GetBufferContents($area) | ForEach-Object Character); \\
         [IO.File]::WriteAllText('{}', $text)",
        env!("CARGO_BIN_EXE_highdive"),
        shown.display()
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .env("XDG_CONFIG_HOME", home.path())
        .creation_flags(CREATE_NEW_CONSOLE)
        .status()
        .unwrap();
    assert!(status.success());
    let text = std::fs::read_to_string(shown).unwrap();
    assert!(text.contains("unknown language 'خلدون'"), "{text}");
}
