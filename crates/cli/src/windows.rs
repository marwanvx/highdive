//! Bare `highdive` opened by a double click, not from a terminal: Windows gives it a console of its
//! own, which would stay on screen for as long as Highdive runs.
use highdive_core::action::Authorized;
use highdive_desktop::{KeyWatch, Notice, Win32, adapters::Input};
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

/// Reserves `shortcut` with Windows for as long as this process lives, and reports its presses (true) and
/// releases (false), None when Windows stops telling us about them.
pub fn hold_key(
    shortcut: &str,
    mut on: impl FnMut(Option<bool>) + Send + 'static,
) -> io::Result<()> {
    let watch = KeyWatch::start(
        || None,
        move |notice| match notice {
            Notice::Talk(down) => on(Some(down)),
            Notice::Lost => on(None),
            Notice::Stop | Notice::TookOver => {}
        },
    )?;
    watch.talk_key(shortcut)?;
    // Held until the process ends, which lets Windows have the key back.
    std::mem::forget(watch);
    Ok(())
}

/// A spoken or debug scroll, where the pointer is.
pub async fn scroll(action: Authorized) -> io::Result<()> {
    Win32::connect()?.dispatch(action).await.map(drop)
}
