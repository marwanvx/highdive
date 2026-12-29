// A window program on Windows: no console appears beside the bar.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(target_os = "linux", windows))]
mod settings;
#[cfg(any(target_os = "linux", windows))]
mod status;
#[cfg(windows)]
mod windows;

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
    highdive_core::debuglog::record_panics();
    use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
    use std::env;

    // GNOME's native Wayland toplevels can take focus even with Qt's no-focus hint.
    #[cfg(target_os = "linux")]
    // SAFETY: nothing else runs yet; Qt starts its threads below.
    unsafe {
        env::set_var("QT_QPA_PLATFORM", "xcb");
        // The machine code that the package's Qt (6.4) makes of our QML fails at "Type error" where the same
        // QML run from source does not: the bar could not be dragged.
        env::set_var("QML_DISABLE_DISK_CACHE", "1");
    };
    #[cfg(windows)]
    {
        if windows::another_bar() {
            return Ok(());
        }
        windows::keep_errors();
        // Qt would otherwise keep its warnings for a debugger.
        windows::set_env("QT_FORCE_STDERR_LOGGING", "1");
        // Another program briefly holding the clipboard makes Qt retry and warn on every copy; harmless,
        // but it fills the log.
        windows::set_env("QT_LOGGING_RULES", "qt.qpa.mime.warning=false");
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
    // Closing the bar closes Highdive: nothing may keep acting on a screen that no longer shows it. No daemon
    // left to tell is the usual case after it has quit first.
    let _ = highdive_core::stop();
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("The status bar requires Linux or Windows.");
}
