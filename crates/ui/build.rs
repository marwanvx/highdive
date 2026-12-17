#[cfg(target_os = "linux")]
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlModule};
    CxxQtBuilder::new_qml_module(QmlModule::new("Highdive").qml_files([
        "Bar.qml",
        "BarButton.qml",
        "BarInput.qml",
        "BarControls.qml",
        "Overlay.qml",
    ]))
    .qt_module("Quick")
    .files(["src/status.rs"])
    .build();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
