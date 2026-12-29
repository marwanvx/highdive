include!("../../packaging/windows/resources.rs");

#[cfg(any(target_os = "linux", windows))]
fn main() {
    #[cfg(windows)]
    windows_resources(Some("highdive-ui"));
    use cxx_qt_build::{CxxQtBuilder, QmlModule};
    // cxx-qt-build compiles the QML before it renews this list of the Rust types' methods, by number. With the
    // last build's list a new method makes the bar call the wrong one and crash.
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let _ = std::fs::remove_file(out.join("qt-build-utils/qml_modules/Highdive/plugin.qmltypes"));
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Highdive").qml_files([
        "Bar.qml",
        "Pill.qml",
        "Tray.qml",
        "Line.qml",
        "Reply.qml",
        "Bidi.qml",
        "Glyph.qml",
        "Mind.qml",
        "Welcome.qml",
        "OptionRow.qml",
        "Mark.qml",
        "BarButton.qml",
        "BarInput.qml",
        "Overlay.qml",
        "SettingsPage.qml",
        "SettingRow.qml",
        "NavRow.qml",
        "KeyRow.qml",
        "ShortcutRow.qml",
        "HoldToTalk.qml",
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
        "LiveSettings.qml",
        "ControlsSettings.qml",
        "AppearanceSettings.qml",
        "TextBox.qml",
        "ConfirmRow.qml",
        "InstructionsSettings.qml",
        "MemorySettings.qml",
        "UpdateSection.qml",
    ]))
    .qrc_resources([
        "shaders/mind.vert.qsb",
        "shaders/mind.frag.qsb",
        "shaders/skin.frag.qsb",
        "shaders/sweep.frag.qsb",
        "shaders/welcome.frag.qsb",
        "tray.png",
        "wordmark.png",
        "gemini.png",
    ])
    .qt_module("Quick")
    .files(["src/status.rs", "src/settings.rs"]);
    // The generated QML code holds the interface's words in UTF-8; MSVC would read its own code page.
    #[cfg(windows)]
    // SAFETY: the flag changes only how source text is read.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.flag("/utf-8");
        })
    };
    builder.build();
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}
