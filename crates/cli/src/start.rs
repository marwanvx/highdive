//! What the Windows shortcuts start, as "Start Highdive.exe". highdive.exe is a
//! console program, so Explorer flashes a console before it can leave it; this one never has one.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
#[allow(dead_code)]
mod windows;

#[cfg(windows)]
fn main() {
    // Started with administrator rights by a Highdive that is closing: a second one would only
    // open its text box.
    if std::env::args_os().any(|a| a == "--restart") && !the_old_one_ends() {
        windows::alert("Highdive is still running with normal rights. Quit it, then try again.");
        return;
    }
    let started = std::env::current_exe()
        .and_then(|me| windows::start_in_background(&me.with_file_name("highdive.exe")));
    if let Err(error) = started {
        windows::alert(&if error.kind() == std::io::ErrorKind::NotFound {
            "Highdive's other files are missing. Install it again.".to_owned()
        } else {
            format!("Highdive could not start: {error}")
        });
    }
}

/// Wait until no daemon answers any more.
#[cfg(windows)]
fn the_old_one_ends() -> bool {
    use std::{io::ErrorKind, time::Duration, time::Instant};
    let (Ok(path), Ok(runtime)) = (
        highdive_core::control_path(),
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build(),
    ) else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        match runtime.block_on(highdive_core::connect(&path)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return true,
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    false
}

#[cfg(not(windows))]
fn main() {}
