use crate::{config, control, daemon::runtime_dir};
use std::{fs, io, process, time::Duration};
use tokio::time::timeout;

struct Check {
    name: &'static str,
    result: io::Result<()>,
    fix: &'static str,
}

fn writable() -> io::Result<()> {
    let path = runtime_dir()?.join(format!(".doctor-{}", process::id()));
    fs::File::create_new(&path)?;
    fs::remove_file(path)
}

/// An error for people to paste: no user name in it.
fn redacted(error: &io::Error) -> String {
    let text = error.to_string();
    #[cfg(windows)]
    if let Some(home) = std::env::home_dir().and_then(|h| h.to_str().map(str::to_owned)) {
        return text.replace(&home, "~");
    }
    text
}

#[cfg(windows)]
const FIXES: [&str; 2] = [
    r"Correct the setting in %APPDATA%\highdive\config.toml, or delete the file to start over.",
    "Sign out of Windows and in again, then retry.",
];
#[cfg(not(windows))]
const FIXES: [&str; 2] = [
    "Correct the setting in highdive/config.toml under XDG_CONFIG_HOME (default ~/.config).",
    "Set XDG_RUNTIME_DIR to an absolute, private directory you can write to.",
];

async fn running() -> io::Result<()> {
    let path = runtime_dir()?.join("control.sock");
    let probed = timeout(Duration::from_secs(2), control::probe(&path)).await?;
    probed.map_err(|error| {
        // A missing pipe reads as a missing file, which tells nobody anything.
        if cfg!(windows) && error.kind() == io::ErrorKind::NotFound {
            io::Error::other("it is not running")
        } else {
            error
        }
    })
}

/// Counts and total time per capture stage (fixed codes, no content) from the running daemon.
async fn capture() -> String {
    let stats = async { control::capture_stats(&runtime_dir()?.join("control.sock")).await };
    match timeout(Duration::from_secs(2), stats).await {
        Ok(Ok(s)) if s.is_empty() => "no samples".into(),
        Ok(Ok(s)) => format!("count/total time: {s}"),
        _ => "diagnostics unavailable".into(),
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn doctor() -> bool {
    let checks = [
        Check {
            name: "Config valid",
            result: config::load().map(drop),
            fix: FIXES[0],
        },
        Check {
            name: "Runtime directory writable",
            result: writable(),
            fix: FIXES[1],
        },
        Check {
            name: "Daemon running",
            result: running().await,
            fix: "Fix any errors above, then run `highdive daemon`.",
        },
    ];
    let mut healthy = true;
    let daemon = checks[2].result.is_ok();
    for check in checks {
        match check.result {
            Ok(()) => println!("PASS  {}", check.name),
            Err(err) => {
                healthy = false;
                println!(
                    "FAIL  {}: {}\n      {}",
                    check.name,
                    redacted(&err),
                    check.fix
                );
            }
        }
    }
    if daemon {
        println!("INFO  Capture {}", capture().await);
    }
    healthy
}
