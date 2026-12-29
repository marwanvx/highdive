//! `highdive setup update check|download|install`: finds, fetches and installs a newer release.
//! Only a packaged copy can be replaced; one built from source is updated with git.
use highdive_voice::{Result, models};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const LATEST: &str = "https://api.github.com/repos/marwanvx/highdive/releases/latest";
/// Where a release's files are. Nothing else is ever fetched or run.
const FILES: &str = "https://github.com/marwanvx/highdive/releases/download/";
const SOURCE: &str = "this copy was built from source: update it with `git pull`";
/// The newest release says more than this only if something is wrong.
const MAX_ANSWER: u64 = 1 << 20;

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    sha256: String,
    size: u64,
}

fn number(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

fn newer(version: &str, than: &str) -> bool {
    matches!((number(version), number(than)), (Some(a), Some(b)) if a > b)
}

/// The file of a release for a system and CPU (`std::env::consts`).
fn file_name(version: &str, os: &str, arch: &str) -> Option<String> {
    match (os, arch) {
        ("linux", "x86_64") => Some(format!("highdive_{version}_amd64.deb")),
        ("linux", "aarch64") => Some(format!("highdive_{version}_arm64.deb")),
        ("windows", "x86_64") => Some(format!("Highdive-{version}-windows-x64-setup.exe")),
        _ => None,
    }
}

fn parse(answer: &str, os: &str, arch: &str) -> Result<Release> {
    let answer: Value = serde_json::from_str(answer)?;
    let version = answer["tag_name"]
        .as_str()
        .and_then(|tag| tag.strip_prefix('v'))
        .filter(|v| number(v).is_some())
        .ok_or("the newest release has no version")?;
    let name = file_name(version, os, arch).ok_or("there are no releases for this computer")?;
    let file = answer["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"] == name.as_str())
        .ok_or_else(|| format!("release {version} has no file for this computer"))?;
    let url = format!("{FILES}v{version}/{name}");
    let sha256 = file["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()));
    match (sha256, file["size"].as_u64()) {
        (Some(sha256), Some(size)) if file["browser_download_url"] == url.as_str() => Ok(Release {
            version: version.into(),
            url,
            sha256: sha256.to_ascii_lowercase(),
            size,
        }),
        _ => Err(format!("release {version} cannot be checked, so it is not used").into()),
    }
}

fn latest() -> Result<Release> {
    let answer = models::text(LATEST, MAX_ANSWER)
        .map_err(|e| format!("could not ask GitHub for the newest release: {e}"))?;
    parse(&answer, std::env::consts::OS, std::env::consts::ARCH)
}

fn folder() -> Result<PathBuf> {
    Ok(highdive_core::folders::cache_home()?.join("highdive/update"))
}

fn stored(release: &Release) -> Result<PathBuf> {
    let name = release.url.rsplit('/').next().unwrap_or_default();
    Ok(folder()?.join(name))
}

/// Whether this copy came from a package, which is what an update replaces.
fn packaged(program: &Path) -> bool {
    if cfg!(windows) {
        // The installer puts its uninstaller beside the program.
        program.with_file_name("unins000.exe").is_file()
    } else {
        program.starts_with("/usr/lib/highdive")
    }
}

pub fn check(as_json: bool) -> Result<()> {
    let now = env!("CARGO_PKG_VERSION");
    if !packaged(&std::env::current_exe()?) {
        if as_json {
            println!("{}", json!({"current": now, "packaged": false}));
        } else {
            println!("Highdive {now}, {SOURCE}");
        }
        return Ok(());
    }
    let release = latest()?;
    let update = newer(&release.version, now);
    let ready = update && models::matches(&stored(&release)?, &release.sha256, release.size);
    if as_json {
        println!(
            "{}",
            json!({
                "current": now, "latest": release.version, "newer": update, "bytes": release.size,
                "downloaded": ready, "packaged": true,
            })
        );
    } else if update {
        println!("Highdive {} is available; this is {now}.", release.version);
    } else {
        println!("Highdive {now} is the newest version.");
    }
    Ok(())
}

fn fetch(progress: &mut models::Progress) -> Result<PathBuf> {
    if !packaged(&std::env::current_exe()?) {
        return Err(SOURCE.into());
    }
    let release = latest()?;
    if !newer(&release.version, env!("CARGO_PKG_VERSION")) {
        return Err("this is already the newest version".into());
    }
    let file = stored(&release)?;
    // An older download is of no use any more.
    for old in std::fs::read_dir(folder()?).into_iter().flatten().flatten() {
        if !old
            .path()
            .to_string_lossy()
            .starts_with(&*file.to_string_lossy())
        {
            let _ = std::fs::remove_file(old.path());
        }
    }
    models::fetch_file(&release.url, &file, &release.sha256, release.size, progress)?;
    Ok(file)
}

pub fn download(as_json: bool) -> Result<()> {
    let file = fetch(&mut crate::setup::reporter(as_json))?;
    if !as_json {
        println!("downloaded and checked {}", file.display());
    }
    Ok(())
}

/// Checks the file again, then hands it to the system's own installer.
pub fn install(as_json: bool) -> Result<()> {
    let file = fetch(&mut crate::setup::reporter(as_json))?;
    run(&file)
}

/// The system asks for the user's password; Highdive never sees it.
#[cfg(target_os = "linux")]
fn run(file: &Path) -> Result<()> {
    let done = std::process::Command::new("pkexec")
        .args([
            "/usr/bin/apt-get",
            "install",
            "-y",
            "-q",
            "-o",
            "DPkg::Lock::Timeout=60",
        ])
        .arg(file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("could not ask for permission to install: {e}"))?;
    match done.code() {
        Some(0) => Ok(()),
        // What pkexec returns when the password window is closed or refused.
        Some(126 | 127) => Err("nothing was installed: permission was not given".into()),
        _ => Err(format!(
            "the update could not be installed. To see why, run: sudo apt install {}",
            file.display()
        )
        .into()),
    }
}

/// The installer ends this copy, replaces it and starts the new one.
#[cfg(windows)]
fn run(file: &Path) -> Result<()> {
    let mut installer = std::process::Command::new(file);
    installer.args(["/SILENT", "/RELAUNCH=1"]);
    // Apart from Highdive's job, which ends with Highdive, and the installer ends that first.
    highdive_core::start_apart(&mut installer).map_err(|e| {
        format!(
            "could not start the installer ({e}). Quit Highdive, then run {}",
            file.display()
        )
    })?;
    Ok(())
}

/// Starts the installed copy once the running one has ended.
#[cfg(target_os = "linux")]
pub fn relaunch() -> std::io::Error {
    use std::{os::unix::process::CommandExt, time::Duration};
    for _ in 0..60 {
        if highdive_core::input_context().is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    // The bar asks for this, and its own Qt settings must not reach the apps the new copy opens.
    std::process::Command::new("/usr/bin/highdive")
        .env_remove("QT_QPA_PLATFORM")
        .env_remove("QML_DISABLE_DISK_CACHE")
        .exec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, name: &str, url: &str, digest: &str) -> String {
        json!({"tag_name": tag, "assets": [
            {"name": "other.txt", "size": 1, "digest": "sha256:00", "browser_download_url": "x"},
            {"name": name, "size": 7, "digest": digest, "browser_download_url": url},
        ]})
        .to_string()
    }

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0") && newer("0.2.1", "0.2.0"));
        for (a, b) in [
            ("0.2.0", "0.2.0"),
            ("0.1.9", "0.2.0"),
            ("0.3", "0.2.0"),
            ("0.3.0-rc1", "0.2.0"),
        ] {
            assert!(!newer(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_release_gives_the_file_for_this_computer() {
        let name = "highdive_0.3.0_amd64.deb";
        let url = format!("{FILES}v0.3.0/{name}");
        let digest = format!("sha256:{}", "aB".repeat(32));
        let good = answer("v0.3.0", name, &url, &digest);
        let release = parse(&good, "linux", "x86_64").unwrap();
        assert_eq!((release.version.as_str(), release.size), ("0.3.0", 7));
        assert_eq!(release.sha256, "ab".repeat(32));
        // No file for the system, another host, no checksum, a tag that is no version.
        assert!(parse(&good, "linux", "aarch64").is_err());
        assert!(parse(&good, "macos", "x86_64").is_err());
        let elsewhere = "https://example.com/highdive_0.3.0_amd64.deb";
        assert!(
            parse(
                &answer("v0.3.0", name, elsewhere, &digest),
                "linux",
                "x86_64"
            )
            .is_err()
        );
        assert!(parse(&answer("v0.3.0", name, &url, ""), "linux", "x86_64").is_err());
        assert!(parse(&answer("v../../x", name, &url, &digest), "linux", "x86_64").is_err());
        assert!(parse("{}", "linux", "x86_64").is_err());
    }

    #[test]
    fn a_copy_built_from_source_is_never_replaced() {
        assert!(!packaged(Path::new(
            "/home/someone/highdive/target/debug/highdive"
        )));
        #[cfg(not(windows))]
        assert!(packaged(Path::new("/usr/lib/highdive/highdive")));
    }
}
