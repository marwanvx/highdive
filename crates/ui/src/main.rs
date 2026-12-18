#[cfg(target_os = "linux")]
mod settings;
#[cfg(target_os = "linux")]
mod status;

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
    use std::{env, os::unix::process::CommandExt, process::Command};

    // GNOME's native Wayland toplevels can take focus even with Qt's no-focus hint.
    if env::var_os("QT_QPA_PLATFORM").as_deref() != Some("xcb".as_ref()) {
        return Err(Command::new(env::current_exe()?)
            .args(env::args_os().skip(1))
            .env("QT_QPA_PLATFORM", "xcb")
            .exec());
    }
    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    engine
        .pin_mut()
        .on_object_created(|_, object, _| {
            if object.is_null() {
                std::process::exit(1);
            }
        })
        .release();
    for file in ["Bar", "Overlay"] {
        engine.pin_mut().load(&QUrl::from(
            format!("qrc:/qt/qml/Highdive/{file}.qml").as_str(),
        ));
    }
    app.pin_mut().exec();
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("The status bar requires Linux.");
}
