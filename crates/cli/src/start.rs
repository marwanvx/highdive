//! What a person double-clicks in the Windows zip, as "Start Highdive.exe". highdive.exe is a
//! console program, so Explorer flashes a console before it can leave it; this one never has one.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
#[allow(dead_code)]
mod windows;

#[cfg(windows)]
fn main() {
    let started = std::env::current_exe()
        .and_then(|me| windows::start_in_background(&me.with_file_name("highdive.exe")));
    if let Err(error) = started {
        windows::alert(&if error.kind() == std::io::ErrorKind::NotFound {
            "Highdive's other files are not here. Unzip the whole download first (right-click \
             it, then Extract All), and start Highdive from the new folder."
                .to_owned()
        } else {
            format!("Highdive could not start: {error}")
        });
    }
}

#[cfg(not(windows))]
fn main() {}
