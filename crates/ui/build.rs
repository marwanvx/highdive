#[cfg(target_os = "linux")]
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlModule};
    CxxQtBuilder::new_qml_module(QmlModule::new("Highdive").qml_files([
        "Bar.qml",
        "Pill.qml",
        "Line.qml",
        "Reply.qml",
        "Glyph.qml",
        "Mind.qml",
        "OptionRow.qml",
        "BarButton.qml",
        "BarInput.qml",
        "Overlay.qml",
        "SettingsPage.qml",
        "SettingRow.qml",
        "NavRow.qml",
        "KeyRow.qml",
        "ShortcutRow.qml",
        "PickList.qml",
        "Stepper.qml",
        "Choice.qml",
        "Field.qml",
        "Toggle.qml",
        "SwitchRow.qml",
        "Notice.qml",
        "SettingsSection.qml",
        "SettingsButton.qml",
        "SettingsScrollBar.qml",
        "DownloadRow.qml",
        "ProviderSettings.qml",
        "VoiceSettings.qml",
        "ControlsSettings.qml",
        "AppearanceSettings.qml",
    ]))
    .qrc_resources([
        "shaders/mind.vert.qsb",
        "shaders/mind.frag.qsb",
        "shaders/skin.frag.qsb",
        "shaders/haze.frag.qsb",
        "shaders/pen.frag.qsb",
    ])
    .qt_module("Quick")
    .files(["src/status.rs", "src/settings.rs"])
    .build();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
