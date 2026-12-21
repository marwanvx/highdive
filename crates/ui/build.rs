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
        "ChoiceCard.qml",
        "Field.qml",
        "Toggle.qml",
        "SwitchRow.qml",
        "StatusChip.qml",
        "Notice.qml",
        "SettingsSection.qml",
        "SettingsButton.qml",
        "SettingsScrollBar.qml",
        "SwatchGrid.qml",
        "NavItem.qml",
        "InfoRow.qml",
        "DownloadRow.qml",
        "ProviderSettings.qml",
        "VoiceSettings.qml",
        "ControlsSettings.qml",
        "AppearanceSettings.qml",
        "AdvancedSettings.qml",
    ]))
    .qt_module("Quick")
    .files(["src/status.rs", "src/settings.rs"])
    .build();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
