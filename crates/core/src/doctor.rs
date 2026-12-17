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

async fn running() -> io::Result<()> {
    let path = runtime_dir()?.join("control.sock");
    timeout(Duration::from_secs(2), control::probe(&path)).await?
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
            fix: "Correct the setting in highdive/config.toml under XDG_CONFIG_HOME (default ~/.config).",
        },
        Check {
            name: "Runtime directory writable",
            result: writable(),
            fix: "Set XDG_RUNTIME_DIR to an absolute, private directory you can write to.",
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
                println!("FAIL  {}: {err}\n      {}", check.name, check.fix);
            }
        }
    }
    if daemon {
        println!("INFO  Capture {}", capture().await);
    }
    healthy
}
