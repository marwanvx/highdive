// A window program on Windows: no console appears beside the bar.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(target_os = "linux", windows))]
mod settings;
#[cfg(any(target_os = "linux", windows))]
// Without the control channel nothing on Windows raises the daemon's signals.
mod status;
#[cfg(windows)]
mod windows;

/// The `highdive` program beside this one.
#[cfg(any(target_os = "linux", windows))]
fn highdive() -> std::io::Result<std::process::Command> {
    let name = format!("highdive{}", std::env::consts::EXE_SUFFIX);
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(std::env::current_exe()?.with_file_name(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a console program started from here would flash a console.
        command.creation_flags(0x0800_0000);
        if windows::logging_to_file() {
            command.stderr(std::process::Stdio::null());
        }
    }
    Ok(command)
}

#[cfg(any(target_os = "linux", windows))]
fn main() -> std::io::Result<()> {
    use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
    use std::env;

    // GNOME's native Wayland toplevels can take focus even with Qt's no-focus hint.
    #[cfg(target_os = "linux")]
    if env::var_os("QT_QPA_PLATFORM").as_deref() != Some("xcb".as_ref()) {
        use std::{os::unix::process::CommandExt, process::Command};
        return Err(Command::new(env::current_exe()?)
            .args(env::args_os().skip(1))
            .env("QT_QPA_PLATFORM", "xcb")
            .exec());
    }
    #[cfg(windows)]
    {
        if windows::another_bar() {
            return Ok(());
        }
        windows::keep_errors();
        // Qt would otherwise keep its warnings for a debugger.
        windows::set_env("QT_FORCE_STDERR_LOGGING", "1");
    }
    // No graphics card: shaders would run on the processor and take it from the task. Qt then draws the plain bar.
    #[cfg(target_os = "linux")]
    let gpu = ["/dev/dri", "/dev/nvidia0"]
        .iter()
        .any(|path| std::path::Path::new(path).exists());
    #[cfg(windows)]
    let gpu = windows::has_gpu();
    if !gpu && env::var_os("QT_QUICK_BACKEND").is_none() {
        // SAFETY: nothing else runs yet; Qt starts its threads below.
        #[cfg(target_os = "linux")]
        unsafe {
            env::set_var("QT_QUICK_BACKEND", "software")
        };
        #[cfg(windows)]
        windows::set_env("QT_QUICK_BACKEND", "software");
    }
    let mut app = QGuiApplication::new();
    #[cfg(windows)]
    windows::watch_windows();
    let mut engine = QQmlApplicationEngine::new();
    engine
        .pin_mut()
        .on_object_created(|_, object, _| {
            if object.is_null() {
                #[cfg(windows)]
                windows::alert(&match windows::log_path().filter(|_| windows::logging_to_file()) {
                    Some(log) => format!(
                        "Highdive could not show its bar. Download Highdive again, or send this file with your report:\n{}",
                        log.display()
                    ),
                    None => "Highdive could not show its bar. Download Highdive again.".to_owned(),
                });
                std::process::exit(1);
            }
        })
        .release();
    #[allow(unused_mut)]
    let mut root = QUrl::from("qrc:/qt/qml/Highdive/Bar.qml");
    // The screen tests put their own QML around the bar, in place of a daemon.
    #[cfg(feature = "test-driver")]
    if let Ok(driver) = env::var("HIGHDIVE_UI_DRIVER") {
        engine
            .pin_mut()
            .add_import_path(&cxx_qt_lib::QString::from("qrc:/qt/qml"));
        root = QUrl::from(driver.as_str());
    }
    engine.pin_mut().load(&root);
    app.pin_mut().exec();
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("The status bar requires Linux or Windows.");
}
