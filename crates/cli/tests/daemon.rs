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
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sahm"));
    cmd.arg("daemon")
        .env("XDG_RUNTIME_DIR", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"));
    cmd
}

fn start(home: &TempDir) -> Daemon {
    let mut daemon = Daemon(command(home).stderr(Stdio::piped()).spawn().unwrap());
    let mut line = String::new();
    BufReader::new(daemon.0.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "sahm ready");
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
    }
}
