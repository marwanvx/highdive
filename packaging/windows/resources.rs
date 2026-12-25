// Included by the build scripts of the crates that make programs for Windows.

/// Gives every program of this crate its manifest (UTF-8, long paths, per-monitor DPI, never
/// elevated) and the icon and version Explorer shows, compiled with the Windows SDK's rc.
/// `program` names the file, for a crate with one program.
#[cfg(windows)]
fn windows_resources(program: Option<&str>) {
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
    let root = var("CARGO_MANIFEST_DIR").replace('\\', "/") + "/../..";
    let icon = format!("{root}/crates/ui/highdive.ico");
    let manifest = format!("{root}/packaging/windows/highdive.manifest");
    let file = program.map(|name| format!("{name}.exe"));
    let strings: String = [
        ("CompanyName", Some("Highdive")),
        ("FileDescription", Some("Highdive")),
        ("FileVersion", Some(version.as_str())),
        ("InternalName", program),
        ("LegalCopyright", Some("Apache-2.0 OR MIT")),
        ("OriginalFilename", file.as_deref()),
        ("ProductName", Some("Highdive")),
        ("ProductVersion", Some(version.as_str())),
    ]
    .iter()
    .filter_map(|(name, value)| Some(format!("VALUE \"{name}\", \"{}\"\n", (*value)?)))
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
    // The linker embeds the manifest. Its own default for the requested rights would clash with ours.
    for arg in ["/MANIFEST:EMBED", "/MANIFESTUAC:NO"] {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{manifest}");
    for input in [
        icon,
        manifest,
        format!("{root}/packaging/windows/resources.rs"),
    ] {
        println!("cargo:rerun-if-changed={input}");
    }
}
