//! The commands as a Windows user runs them, against a daemon with folders of its own.
#![cfg(windows)]

use std::{
    io::{BufRead, BufReader, Write},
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
    // Past the test harness's capture, so that a passing run still shows the report.
    writeln!(std::io::stderr(), "{text}").unwrap();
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
    let home = home();
    let shown = home.path().join("screen.txt");
    // A script file, started in a console of its own: nothing of this test's pipes is inherited.
    let script = home.path().join("run.ps1");
    let body = format!(
        "chcp 437 > $null
& '{}' setup ocr download 'خلدون'
$ui = $Host.UI.RawUI
$area = New-Object Management.Automation.Host.Rectangle 0, 0, ($ui.BufferSize.Width - 1), $ui.CursorPosition.Y
[IO.File]::WriteAllText('{}', -join ($ui.GetBufferContents($area) | ForEach-Object Character))
",
        env!("CARGO_BIN_EXE_highdive"),
        shown.display()
    );
    // The mark tells Windows PowerShell that the file is UTF-8.
    std::fs::write(&script, format!("\u{feff}{body}")).unwrap();
    let start = format!(
        "Start-Process powershell -Wait -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','\"{}\"'",
        script.display()
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &start])
        .env("XDG_CONFIG_HOME", home.path())
        .status()
        .unwrap();
    assert!(status.success());
    let text = std::fs::read_to_string(shown).unwrap();
    assert!(text.contains("unknown language 'خلدون'"), "{text}");
}

/// The speech engine is fetched by the command a user runs, the saved settings choose it, and a
/// failure to listen reaches the bar. The runner has no microphone. Downloads, so it runs where the
/// voice engines are tested.
#[test]
#[ignore = "downloads the speech engine"]
fn listening_uses_the_voice_settings_and_tells_the_bar_why_it_cannot() {
    let home = home();
    let runtime = home.path().join("XDG_RUNTIME_DIR");
    // SAFETY: the one test of its run, so nothing else reads the environment.
    unsafe { std::env::set_var("XDG_RUNTIME_DIR", &runtime) };
    let config = home.path().join("XDG_CONFIG_HOME").join("highdive");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("config.toml"), "voice_model = 'tiny'\n").unwrap();
    let (code, text) = run(&home, &["setup", "voice", "download", "tiny"]);
    assert_eq!(code, Some(0), "{text}");
    let clip = concat!(
        env!("CARGO_MANIFEST_DIR"),
        r"\..\voice\tests\fixtures\en0.wav"
    );
    let (code, text) = run(&home, &["debug", "transcribe", clip]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.to_lowercase().contains("scroll"), "{text}");

    let _daemon = start(&home);
    let (seen, events) = std::sync::mpsc::channel();
    std::thread::spawn(move || highdive_core::subscribe(|event| seen.send(event).is_ok()));
    // The subscription is in place before the client that reports to it starts.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let (code, text) = run(&home, &["listen"]);
    assert_eq!(code, Some(1), "{text}");
    let said = std::iter::from_fn(|| events.recv_timeout(std::time::Duration::from_secs(10)).ok())
        .find_map(|event| match event {
            highdive_core::VoiceEvent::SpeechError { message } => Some(message),
            _ => None,
        });
    // None at all, or one that Windows' privacy settings refuse: the runner's settings decide.
    assert!(
        said.as_deref().is_some_and(|m| m.contains("microphone")),
        "{said:?}: {text}"
    );
}
