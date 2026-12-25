//! Bare `highdive` opened by a double click, not from a terminal: Windows gives it a console of its
//! own, which would stay on screen for as long as Highdive runs.
use std::{
    io,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};
use windows::{
    Win32::{
        System::{Console::GetConsoleProcessList, Threading::CREATE_NO_WINDOW},
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW},
    },
    core::{HSTRING, w},
};

/// What `highdive` is started with to run with no console of its own. It only watches the Highdive
/// it runs, so that a crash is not a silent disappearance.
pub const BACKGROUND: &str = "--background";
pub const RUN: &str = "--run-watched";
/// How the watched process ends when it has already said what went wrong.
pub const TOLD: u8 = 3;

/// Whether this process has a console only it uses.
pub fn alone_in_its_console() -> bool {
    let mut processes = [0; 2];
    // SAFETY: the call writes no more than the slice it is given.
    unsafe { GetConsoleProcessList(&mut processes) == 1 }
}

/// Starts `highdive`, the program at this path, with no console.
pub fn start_in_background(highdive: &Path) -> io::Result<()> {
    Command::new(highdive)
        .arg(BACKGROUND)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

/// Run Highdive and report a crash; whether it ended well. An error means nothing has run.
pub fn watch() -> io::Result<bool> {
    let status = Command::new(std::env::current_exe()?)
        .arg(RUN)
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()?;
    if !status.success() && status.code() != Some(TOLD.into()) {
        alert(&format!(
            "Highdive stopped unexpectedly and has closed. Open it again.\n\nIf this keeps happening, \
             run `highdive doctor` in a terminal and report this with it: {status}"
        ));
    }
    Ok(status.success())
}

/// With no console there is nowhere else to say why Highdive did not start.
pub fn alert(text: &str) {
    // SAFETY: both strings end in zero and live through the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Highdive"),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}
