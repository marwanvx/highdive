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
    let mut cmd = cli(home);
    cmd.arg("daemon");
    cmd
}

fn cli(home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_highdive"));
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default());
    isolate(&mut cmd, home);
    cmd
}

fn isolate(command: &mut Command, home: &TempDir) {
    let config = home.path().join("config");
    let state = home.path().join("state");
    let data = home.path().join("data");
    for dir in [&config, &state, &data] {
        std::fs::create_dir_all(dir).unwrap();
    }
    command
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_STATE_HOME", state)
        .env("XDG_DATA_HOME", data)
        .env("XDG_RUNTIME_DIR", home.path())
        .env("XDG_SESSION_TYPE", "tty")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove("DBUS_STARTER_ADDRESS")
        .env_remove("DBUS_STARTER_BUS_TYPE")
        .env_remove("DISPLAY")
        .env_remove("XAUTHORITY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("XDG_CURRENT_DESKTOP")
        .env_remove("XDG_SESSION_DESKTOP")
        .env_remove("HIGHDIVE_LIVE_PORTAL");
}

fn start_command(mut command: Command) -> Daemon {
    let mut daemon = Daemon(command.stderr(Stdio::piped()).spawn().unwrap());
    // The agent worker may say first that a stop shortcut is unavailable in this session.
    let mut lines = BufReader::new(daemon.0.stderr.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().trim() == "highdive ready"));
    daemon
}

fn start(home: &TempDir) -> Daemon {
    start_command(command(home))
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
fn daemon_starts_with_fresh_existing_xdg_dirs_and_no_session() {
    use std::ffi::OsStr;

    let home = tempfile::tempdir().unwrap();
    let command = command(&home);
    let configured = |name| {
        command
            .get_envs()
            .find_map(|(key, value)| (key == OsStr::new(name)).then_some(value))
    };

    for (name, path) in [
        ("HOME", home.path().to_path_buf()),
        ("XDG_CONFIG_HOME", home.path().join("config")),
        ("XDG_STATE_HOME", home.path().join("state")),
        ("XDG_DATA_HOME", home.path().join("data")),
        ("XDG_RUNTIME_DIR", home.path().to_path_buf()),
    ] {
        assert_eq!(configured(name), Some(Some(path.as_os_str())));
        if name.starts_with("XDG_") && name != "XDG_RUNTIME_DIR" {
            assert!(path.is_dir(), "{name} must exist before the child starts");
        }
    }
    for name in [
        "DBUS_SESSION_BUS_ADDRESS",
        "DBUS_STARTER_ADDRESS",
        "DBUS_STARTER_BUS_TYPE",
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "HIGHDIVE_LIVE_PORTAL",
    ] {
        assert_eq!(
            configured(name).flatten(),
            None,
            "{name} must not reach the child"
        );
    }
    assert_eq!(
        configured("XDG_SESSION_TYPE"),
        Some(Some(OsStr::new("tty")))
    );
    let path = std::env::var_os("PATH").unwrap_or_default();
    assert_eq!(configured("PATH").flatten(), Some(path.as_os_str()));

    let daemon = start(&home);
    assert!(home.path().join("config/highdive/config.toml").is_file());
    drop(daemon);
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

fn open_window(home: &TempDir, word: &str) -> std::process::Output {
    cli(home).arg(word).output().unwrap()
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
    client
        .write_all(&[b' '; highdive_core::task::MAX_REQUEST_FRAME])
        .unwrap();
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
    let mut cmd = cli(home);
    cmd.arg("doctor").env("XDG_SESSION_TYPE", "tty");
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
    std::fs::write(dir.join("config.toml"), "daily_spend_cap_cents = -2").unwrap();
    let output = doctor(&home)
        .env_remove("XDG_RUNTIME_DIR")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "FAIL  Config valid: daily_spend_cap_cents must be -1 (no limit) or >= 0 (integer cents)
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
fn bridge_only_doctor_does_not_initialize_highdive_or_ask_for_desktop_access() {
    let home = tempfile::tempdir().unwrap();
    let output = cli(&home)
        .args(["doctor", "--gnome-bridge"])
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/highdive-test-bus",
        )
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Could not verify the Highdive extension")
    );
    assert!(output.stderr.is_empty());
    for dir in [
        "config/highdive",
        "state/highdive",
        "data/highdive",
        "highdive",
    ] {
        assert!(!home.path().join(dir).exists(), "{dir}");
    }
}

#[test]
fn doctor_does_not_report_full_kde_wayland_support() {
    let home = tempfile::tempdir().unwrap();
    let output = doctor(&home)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "KDE")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Highdive cannot drive KDE Plasma on Wayland yet")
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
        let out = cli(&home).arg("timing").output().unwrap();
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
        let output = cli(&home)
            .arg(cmd)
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
        "gate + routing accuracy: 2/2",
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
            let frame = format!(r#"{{"event":"heard","text":"<b>Zoë 東京</b>\n","done":{done}}}"#);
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
fn doctor_explains_unsupported_compositors_even_with_xwayland() {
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
        assert!(report.contains(&format!("Highdive cannot drive {desktop} on Wayland yet")));
        assert!(!report.contains("PASS  X11"));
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
        .env("XDG_CURRENT_DESKTOP", "GNOME")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/highdive-test",
        )
        .env("PATH", "")
        .output()
        .unwrap();
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("Wayland session, GNOME"));
    assert!(report.contains("FAIL  ScreenCast or RemoteDesktop unavailable"));
    assert!(report.contains("FAIL  Screen and input access is not allowed (malformed)"));
    assert!(!report.contains("private-token"));
}

#[test]
fn model_discovery_is_off_without_a_chosen_provider() {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = cli(&home);
    let dir = home.path().join("config/highdive");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "").unwrap();
    let result = cmd.arg("models").output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Choose a provider"));
}

#[test]
fn cloud_speech_needs_a_key_and_never_takes_file_input() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config/highdive");
    std::fs::create_dir_all(&dir).unwrap();
    let check = |config: &str, args: &[&str], expected: &str| {
        std::fs::write(dir.join("config.toml"), config).unwrap();
        let out = cli(&home)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}/missing", home.path().display()),
            )
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(expected));
    };
    check("", &["listen"], "choose a speech model");
    // An older file that never allowed speech sharing has no speech model any more.
    let flux = "voice_model='deepgram-flux'\nvoice_activation='push-to-talk'";
    check(
        &format!("{flux}\ndeepgram_consent=false"),
        &["listen"],
        "choose a speech model",
    );
    let enabled = flux.to_owned();
    check(
        &enabled,
        &["debug", "transcribe", "missing.wav"],
        "only accepts live",
    );
    check(
        &enabled,
        &["debug", "voice-commands", "missing.wav"],
        "only accepts live",
    );
    check(&enabled, &["listen"], "locked or not running");
}

type Calls = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

struct Registry(Calls);

#[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
impl Registry {
    fn register(
        &self,
        app_id: String,
        _options: std::collections::HashMap<String, zbus::OwnedVariant>,
    ) {
        self.0.lock().unwrap().push(app_id);
    }
}

struct RemoteDesktop(Calls);

#[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
impl RemoteDesktop {
    fn create_session(
        &self,
        _options: std::collections::HashMap<String, zbus::OwnedVariant>,
    ) -> zbus::fdo::Result<zbus::OwnedObjectPath> {
        self.0.lock().unwrap().push("session".into());
        Err(zbus::fdo::Error::Failed("only the order is tested".into()))
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

struct ScreenCast;

#[zbus::interface(name = "org.freedesktop.portal.ScreenCast")]
impl ScreenCast {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        5
    }
}

/// The portal keeps a grant for one app id, and each process of Highdive may ask for it.
#[test]
fn the_screen_is_asked_for_under_highdives_own_app_id() {
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut address = String::new();
    BufReader::new(bus.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let _bus = Daemon(bus);
    let address = address.trim().to_owned();
    let calls = Calls::default();
    let (ready, serving) = std::sync::mpsc::channel();
    std::thread::spawn({
        let (address, calls) = (address.clone(), calls.clone());
        move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    let path = "/org/freedesktop/portal/desktop";
                    let _portal = zbus::connection::Builder::address(address.as_str())
                        .serve_at(path, Registry(calls.clone()))
                        .serve_at(path, RemoteDesktop(calls))
                        .serve_at(path, ScreenCast)
                        .name("org.freedesktop.portal.Desktop")
                        .build()
                        .await
                        .unwrap();
                    ready.send(()).unwrap();
                    std::future::pending::<()>().await;
                })
        }
    });
    serving.recv().unwrap();
    let home = tempfile::tempdir().unwrap();
    let out = cli(&home)
        .args(["setup", "screen"])
        .env("DBUS_SESSION_BUS_ADDRESS", &address)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        *calls.lock().unwrap(),
        ["io.github.marwanvx.highdive", "session"],
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
