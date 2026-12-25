#[cfg(any(target_os = "linux", windows))]
fn main() {
    #[cfg(windows)]
    resources();
    use cxx_qt_build::{CxxQtBuilder, QmlModule};
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Highdive").qml_files([
        "Bar.qml",
        "Pill.qml",
        "Line.qml",
        "Reply.qml",
        "Bidi.qml",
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

/// The icon and the version Explorer shows for highdive-ui.exe, compiled with the Windows SDK's rc.
#[cfg(windows)]
fn resources() {
    use std::{env, path::PathBuf, process::Command};
    let var = |name: &str| env::var(name).expect(name);
    let out = PathBuf::from(var("OUT_DIR"));
    let version = var("CARGO_PKG_VERSION");
    let numbers = format!(
        "{},{},{},0",
        var("CARGO_PKG_VERSION_MAJOR"),
        var("CARGO_PKG_VERSION_MINOR"),
        var("CARGO_PKG_VERSION_PATCH")
    );
    let icon = var("CARGO_MANIFEST_DIR").replace('\\', "/") + "/highdive.ico";
    let strings: String = [
        ("CompanyName", "Highdive"),
        ("FileDescription", "Highdive"),
        ("FileVersion", &version),
        ("InternalName", "highdive-ui"),
        ("LegalCopyright", "Apache-2.0 OR MIT"),
        ("OriginalFilename", "highdive-ui.exe"),
        ("ProductName", "Highdive"),
        ("ProductVersion", &version),
    ]
    .iter()
    .map(|(name, value)| format!("VALUE \"{name}\", \"{value}\"\n"))
    .collect();
    // Qt takes the icon named IDI_ICON1 for its windows. 0x040904b0 is US English in Unicode.
    let script = format!(
        "IDI_ICON1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\n\
         FILEOS 0x40004\nFILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\n\
         {strings}END\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n"
    );
    let (rc, res) = (out.join("highdive.rc"), out.join("highdive.res"));
    std::fs::write(&rc, script).expect("write the resource script");
    // The compiler's environment has the SDK tools on its PATH.
    let cl = cc::windows_registry::find_tool(&var("TARGET"), "cl.exe")
        .expect("Visual Studio Build Tools are needed");
    let status = Command::new("rc.exe")
        .envs(cl.get_envs())
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&rc)
        .status()
        .expect("run rc.exe from the Windows SDK");
    assert!(status.success(), "rc.exe failed: {status}");
    println!("cargo:rustc-link-arg-bins={}", res.display());
    println!("cargo:rerun-if-changed=highdive.ico");
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}
