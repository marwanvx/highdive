include!("../../packaging/windows/resources.rs");

fn main() {
    // Nothing here depends on the sources, so they need not run this again.
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows_resources(None);
}
