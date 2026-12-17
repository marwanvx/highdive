#![cfg(target_os = "linux")]

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};
use tempfile::TempDir;

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_highdive"));
    cmd.arg("daemon")
        .env("XDG_RUNTIME_DIR", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"));
    cmd
}

fn start(home: &TempDir) -> Daemon {
    let mut daemon = Daemon(command(home).stderr(Stdio::piped()).spawn().unwrap());
    // The agent worker may say first that a stop shortcut is unavailable in this session.
    let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
    daemon
}

#[test]
fn rejects_second_start_and_releases_lock_on_shutdown() {
    let home = tempfile::tempdir().unwrap();
    for signal in ["-TERM", "-INT"] {
        let mut daemon = start(&home);
        let second = command(&home).output().unwrap();
        assert!(!second.status.success());
        assert!(String::from_utf8_lossy(&second.stderr).contains("already running"));
        assert!(
            Command::new("kill")
                .arg(signal)
                .arg(daemon.0.id().to_string())
                .status()
                .unwrap()
                .success()
        );
        assert!(daemon.0.wait().unwrap().success());
        assert!(!home.path().join("highdive/control.sock").exists());
    }
}

#[test]
fn same_user_can_query_status_after_stale_socket() {
    use std::{
        fs,
        io::Write,
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        time::Duration,
    };
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("highdive");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let path = dir.join("control.sock");
    drop(UnixListener::bind(&path).unwrap());
    let _daemon = start(&home);
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    let mut client = UnixStream::connect(path).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    client
        .write_all(
            b"{\"command\":\"shutdown\"}\n{\"command\":\"stop\"}\n{\"command\":\"status\"}\n",
        )
        .unwrap();
    let mut replies = BufReader::new(client).lines();
    assert_eq!(
        replies.next().unwrap().unwrap(),
        r#"{"error":"invalid request"}"#
    );
    // With no task running there is nothing to stop, and it says so.
    assert_eq!(replies.next().unwrap().unwrap(), r#"{"acting":false}"#);
    assert_eq!(replies.next().unwrap().unwrap(), r#"{"status":"running"}"#);
}

/// `highdive <word>` against a daemon: exit code and what a subscribed bar hears.
fn open_window(home: &TempDir, word: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_highdive"))
        .arg(word)
        .env("XDG_RUNTIME_DIR", home.path())
        .output()
        .unwrap()
}

#[test]
fn the_cli_opens_the_bars_windows_and_says_when_no_bar_runs() {
    use std::{io::Write, os::unix::net::UnixStream, time::Duration};
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let none = open_window(&home, "settings");
    assert_eq!(none.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&none.stderr).contains("bar is not running"));

    let mut bar = UnixStream::connect(home.path().join("highdive/control.sock")).unwrap();
    bar.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    bar.write_all(b"{\"command\":\"subscribe\"}\n").unwrap();
    let mut heard = BufReader::new(bar);
    let mut line = String::new();
    heard.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), r#"{"status":"running"}"#);
    assert!(open_window(&home, "settings").status.success());
    line.clear();
    heard.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), r#"{"event":"open","page":"settings"}"#);
    // `highdive type` is the fallback for the shortcut: the same request, the text box.
    assert!(open_window(&home, "type").status.success());
    line.clear();
    heard.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), r#"{"event":"open","page":"text"}"#);
}

#[test]
fn preserves_non_socket_at_control_path() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("highdive")).unwrap();
    let path = home.path().join("highdive/control.sock");
    std::fs::write(&path, "keep").unwrap();
    assert!(!command(&home).output().unwrap().status.success());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "keep");
}

#[test]
fn rejects_oversized_frame_without_dispatch() {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
        time::Duration,
    };
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let mut client = UnixStream::connect(home.path().join("highdive/control.sock")).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    client.write_all(&[b' '; 4096]).unwrap();
    assert_eq!(client.read(&mut [0]).unwrap(), 0);
}

#[test]
fn rejects_relative_runtime_and_symlinked_directory() {
    let home = tempfile::tempdir().unwrap();
    let output = command(&home)
        .current_dir(home.path())
        .env("XDG_RUNTIME_DIR", "relative")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("XDG_RUNTIME_DIR"));
    std::os::unix::fs::symlink(home.path(), home.path().join("highdive")).unwrap();
    assert!(!command(&home).output().unwrap().status.success());
}

fn doctor(home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_highdive"));
    cmd.arg("doctor")
        .env("XDG_SESSION_TYPE", "tty")
        .env("XDG_STATE_HOME", home.path().join("state"))
        .env("XDG_RUNTIME_DIR", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"));
    cmd
}

#[test]
fn doctor_passes_with_live_daemon() {
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let output = doctor(&home).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "PASS  Config valid\nPASS  Runtime directory writable\nPASS  Daemon running\nINFO  Capture no samples\nSKIP  No graphical session detected. Run doctor inside the desktop session.\n"
    );
}

#[test]
fn doctor_reports_all_failures() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config/highdive");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "daily_spend_cap_usd = -1").unwrap();
    let output = doctor(&home)
        .env_remove("XDG_RUNTIME_DIR")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "FAIL  Config valid: daily_spend_cap_usd must be >= 0 (integer cents)
      Correct the setting in highdive/config.toml under XDG_CONFIG_HOME (default ~/.config).
FAIL  Runtime directory writable: XDG_RUNTIME_DIR must be an absolute path
      Set XDG_RUNTIME_DIR to an absolute, private directory you can write to.
FAIL  Daemon running: XDG_RUNTIME_DIR must be an absolute path
      Fix any errors above, then run `highdive daemon`.
SKIP  No graphical session detected. Run doctor inside the desktop session.
"
    );
}

#[test]
fn doctor_rejects_stale_socket() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("highdive")).unwrap();
    drop(
        std::os::unix::net::UnixListener::bind(home.path().join("highdive/control.sock")).unwrap(),
    );
    let output = doctor(&home).output().unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("FAIL  Daemon running")
    );
}

#[test]
fn timing_reads_last_valid_request_without_recording_queries() {
    use std::{io::Write, os::unix::net::UnixStream};
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let timing = || {
        let out = Command::new(env!("CARGO_BIN_EXE_highdive"))
            .arg("timing")
            .env("XDG_RUNTIME_DIR", home.path())
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(timing(), "No requests recorded\n");
    let mut client = UnixStream::connect(home.path().join("highdive/control.sock")).unwrap();
    let mut reader = BufReader::new(client.try_clone().unwrap());
    for (ns, valid) in [(0, true), (2500000, true), (5000000, false)] {
        writeln!(client, r#"{{"command":"record","timeline":[["end_of_speech",0],["transcript_final",{ns}],["route_decision",3000000]]}}"#).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.contains("recorded"), valid);
    }
    for _ in 0..2 {
        let report = timing();
        assert!(report.contains("transcript_final 2.500000 ms"));
        assert!(report.contains("route_decision 3.000000 ms (+0.500000 ms)"));
        assert!(!report.contains("capture"));
    }
}

#[test]
fn headless_replay_publishes_last_request() {
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let run = |cmd| {
        let output = Command::new(env!("CARGO_BIN_EXE_highdive"))
            .arg(cmd)
            .env_clear()
            .env("HOME", home.path())
            .env("XDG_RUNTIME_DIR", home.path())
            .current_dir(home.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        String::from_utf8(output.stdout).unwrap()
    };
    let report = run("bench");
    for label in [
        "CPU:",
        "cores:",
        "AVX2:",
        "median ms",
        "p90 ms",
        "recorded transcripts",
        "gate + action accuracy: 6/6",
        "first_action",
    ] {
        assert!(report.contains(label), "{report}");
    }
    let timing = run("timing");
    for stage in [
        "end_of_speech",
        "transcript_final",
        "route_decision",
        "verification",
    ] {
        assert!(timing.contains(stage), "{timing}");
    }
    assert!(!timing.contains("first_action"));
}

#[test]
fn voice_stream_forwards_results_and_ends_on_disconnect_or_bad_frame() {
    use std::{io::Write, os::unix::net::UnixStream, time::Duration};
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    let path = home.path().join("highdive/control.sock");
    let mut ui = UnixStream::connect(&path).unwrap();
    ui.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(ui, r#"{{"command":"subscribe"}}"#).unwrap();
    let mut lines = BufReader::new(ui).lines();
    let mut next = || lines.next().unwrap().unwrap();
    assert_eq!(next(), r#"{"status":"running"}"#);
    for invalid in [
        None,
        Some(r#"{"event":"listening"}"#),
        Some(r#"{"event":"heard","done":true}"#),
    ] {
        let mut voice = UnixStream::connect(&path).unwrap();
        writeln!(voice, r#"{{"command":"listen"}}"#).unwrap();
        assert_eq!(next(), r#"{"event":"listening"}"#);
        for done in [true, false] {
            let frame = format!(r#"{{"event":"heard","text":"<b>مرحبًا</b>\n","done":{done}}}"#);
            writeln!(voice, "{frame}").unwrap();
            assert_eq!(next(), frame);
        }
        // A late subscriber learns the current state without any transcript history.
        let mut late = UnixStream::connect(&path).unwrap();
        late.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        writeln!(late, r#"{{"command":"subscribe"}}"#).unwrap();
        let mut late = BufReader::new(late).lines();
        assert_eq!(late.next().unwrap().unwrap(), r#"{"status":"running"}"#);
        assert_eq!(late.next().unwrap().unwrap(), r#"{"event":"listening"}"#);
        if let Some(frame) = invalid {
            writeln!(voice, "{frame}").unwrap();
        } else {
            drop(voice);
        }
        assert_eq!(next(), r#"{"event":"idle"}"#);
        assert_eq!(late.next().unwrap().unwrap(), r#"{"event":"idle"}"#);
    }
}

#[test]
fn doctor_explains_planned_compositors_even_with_xwayland() {
    let home = tempfile::tempdir().unwrap();
    let _daemon = start(&home);
    for desktop in ["Sway", "Hyprland"] {
        let output = doctor(&home)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("XDG_CURRENT_DESKTOP", desktop)
            .env("DISPLAY", ":555")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let report = String::from_utf8(output.stdout).unwrap();
        assert!(report.contains(&format!(
            "Wayland ({desktop}) capture and input unavailable"
        )));
        assert!(report.contains("support is planned"));
    }
}

#[test]
fn doctor_rejects_an_unreachable_x_server() {
    let home = tempfile::tempdir().unwrap();
    let output = doctor(&home)
        .env("XDG_SESSION_TYPE", "x11")
        .env("DISPLAY", "invalid")
        .output()
        .unwrap();
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("FAIL  X11")
    );
}

#[test]
fn doctor_reports_malformed_token_without_exposing_it() {
    let home = tempfile::tempdir().unwrap();
    let state = home.path().join("state/highdive");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("remote-desktop.token"), "private-token").unwrap();
    let output = doctor(&home)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "KDE")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/highdive-test",
        )
        .env("PATH", "")
        .output()
        .unwrap();
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("Wayland session, KDE Plasma"));
    assert!(report.contains("FAIL  ScreenCast or RemoteDesktop unavailable"));
    assert!(report.contains("FAIL  Portal restore token malformed"));
    assert!(!report.contains("private-token"));
}
