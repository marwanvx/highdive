#[cfg(target_os = "linux")]
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlModule};
    CxxQtBuilder::new_qml_module(QmlModule::new("Highdive").qml_files([
        "Bar.qml",
        "Pill.qml",
        "Orb.qml",
        "Waveform.qml",
        "Glyph.qml",
        "BarButton.qml",
        "BarInput.qml",
        "Overlay.qml",
        "SettingsPage.qml",
        "Group.qml",
        "SettingRow.qml",
        "Choice.qml",
        "Field.qml",
    ]))
    .qt_module("Quick")
    .files(["src/status.rs", "src/settings.rs"])
    .build();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
