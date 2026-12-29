//! Pinned model files: resumable download with a SHA-256 check, per language.
//!
//! Piper voices (`piper.sha256`) and Whisper models
//! (`whisper.sha256`) come from the data manifests next to this module (`sha256 size path`); the
//! Parakeet model is pinned here. A hash is pinned per published file; the vendors' own size and
//! CRC-32C listings were checked against each one when it was added.
//! Everything lives under the XDG cache and data directories.
use crate::Result;
use highdive_core::folders::cache_home;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

const PIPER_BASE: &str =
    "https://huggingface.co/rhasspy/piper-voices/resolve/b35e8d70c72a6e090b48d2886a80bce91d8a9593";
const PIPER: &str = include_str!("piper.sha256");
const WHISPER: &str = include_str!("whisper.sha256");
const WHISPER_BASE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";
/// Parakeet TDT 0.6B v3 by NVIDIA (CC BY 4.0), converted to GGUF by handy-computer: the file Handy
/// uses, at a fixed revision.
const PARAKEET: (&str, u64, &str) = (
    "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
    739_508_576,
    "parakeet-tdt-0.6b-v3-Q8_0.gguf",
);
const PARAKEET_BASE: &str = "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53";

struct Entry<'a> {
    sha256: &'a str,
    size: u64,
    path: &'a str,
}

/// Hears the file name, the bytes done and the bytes of everything being fetched.
pub type Progress<'a> = dyn FnMut(&str, u64, u64) + 'a;

pub(crate) struct Item {
    pub name: String,
    pub url: String,
    pub dest: PathBuf,
    pub sha256: &'static str,
    pub size: u64,
}

/// Fetch what is missing or fails its checksum, one file at a time. Returns how many.
pub(crate) fn fetch_all(mut items: Vec<Item>, progress: &mut Progress) -> Result<usize> {
    items.retain(|i| !verified(&i.dest, i.sha256, i.size));
    let total = items.iter().map(|i| i.size).sum();
    let mut done = 0;
    for i in &items {
        progress(&i.name, done, total);
        fetch(&i.url, &i.dest, i.sha256, i.size, &mut |have| {
            progress(&i.name, done + have, total)
        })?;
        done += i.size;
    }
    Ok(items.len())
}

fn manifest(text: &'static str, prefix: &str) -> Result<Vec<Entry<'static>>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|line| {
            let mut fields = line.split(' ');
            let (Some(sha256), Some(size), Some(path)) =
                (fields.next(), fields.next(), fields.next())
            else {
                return Err("malformed model manifest".into());
            };
            Ok(Entry {
                sha256,
                size: size.parse()?,
                path,
            })
        })
        .filter(|e| e.as_ref().map_or(true, |e| e.path.starts_with(prefix)))
        .collect()
}

/// Older releases downloaded screen-reading data that nothing uses now; only our own folder goes.
pub fn remove_old_ocr_data() {
    if let Ok(cache) = cache_home() {
        remove_ocr_data_in(&cache);
    }
}

fn remove_ocr_data_in(cache: &Path) {
    let _ = fs::remove_dir_all(cache.join("highdive/tessdata"));
}

// Missing components (or a non-directory in their path) mean not installed; keep real I/O errors.
pub(super) fn file_size(path: &Path) -> io::Result<u64> {
    match fs::metadata(path) {
        Ok(m) if m.is_file() => Ok(m.len()),
        Ok(_) => Ok(0),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(0)
        }
        Err(e) => Err(e),
    }
}

fn voice_entries(language: &str) -> Result<Vec<Entry<'static>>> {
    let found = manifest(PIPER, &format!("{language}/"))?;
    if found.is_empty() {
        return Err(format!("no pinned Piper voice for '{language}'").into());
    }
    Ok(found)
}

/// Fetch every file of the Piper voice for `language` that is missing or fails its checksum.
/// Returns how many were downloaded.
pub fn download_voice(language: &str, progress: &mut Progress) -> Result<usize> {
    if cfg!(windows) {
        return Err("Windows has its own voices: add one for this language in Settings → Time & language → Speech".into());
    }
    let dir = piper_dir()?;
    let items = voice_entries(language)?
        .into_iter()
        .map(|e| Item {
            name: e.path.into(),
            url: format!("{PIPER_BASE}/{}", e.path),
            dest: dir.join(e.path),
            sha256: e.sha256,
            size: e.size,
        })
        .collect();
    fetch_all(items, progress)
}

/// The bytes of one voice; 0 when none is published, and on Windows.
pub fn voice_size(language: &str) -> u64 {
    if cfg!(windows) {
        return 0;
    }
    voice_entries(language).map_or(0, |e| e.iter().map(|e| e.size).sum())
}

/// Where the Parakeet model that Highdive downloads is kept.
pub fn parakeet_path() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/gguf").join(PARAKEET.2))
}

pub const PARAKEET_SIZE: u64 = PARAKEET.1;

pub fn parakeet_installed() -> bool {
    parakeet_path().is_ok_and(|path| len(&path) == PARAKEET.1)
}

pub(crate) fn parakeet_item() -> Result<Item> {
    let (sha256, size, name) = PARAKEET;
    Ok(Item {
        name: name.into(),
        url: format!("{PARAKEET_BASE}/{name}"),
        dest: parakeet_path()?,
        sha256,
        size,
    })
}

fn whisper_entry(size: &str) -> Result<Entry<'static>> {
    // The files are quantized: ggml-<size>-q5_<n>.bin.
    let prefix = format!("ggml-{size}-q5_");
    manifest(WHISPER, &prefix)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            format!(
                "unknown Whisper size {size}; choose tiny, base, small, medium or large-v3-turbo"
            )
            .into()
        })
}

fn whisper_dir() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/whisper"))
}

/// The model file `whisper_model` names: the user's own path, or a size Highdive downloads.
pub(crate) fn whisper_path(model: &str) -> Result<PathBuf> {
    if Path::new(model).is_absolute() {
        return Ok(model.into());
    }
    Ok(whisper_dir()?.join(whisper_entry(model)?.path))
}

pub fn whisper_size(size: &str) -> u64 {
    whisper_entry(size).map_or(0, |e| e.size)
}

pub fn whisper_installed(size: &str) -> bool {
    whisper_entry(size)
        .ok()
        .zip(whisper_dir().ok())
        .is_some_and(|(e, dir)| len(&dir.join(e.path)) == e.size)
}

pub(crate) fn whisper_item(size: &str) -> Result<Item> {
    let e = whisper_entry(size)?;
    Ok(Item {
        name: e.path.into(),
        url: format!("{WHISPER_BASE}/{}", e.path),
        dest: whisper_dir()?.join(e.path),
        sha256: e.sha256,
        size: e.size,
    })
}

fn piper_dir() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/piper"))
}

pub fn tts_languages() -> Vec<&'static str> {
    let mut all: Vec<&str> = manifest(PIPER, "")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.path.split('/').next())
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Whether spoken replies have a voice for this language: on Windows one of Windows' own.
pub fn tts_installed(language: &str) -> bool {
    #[cfg(windows)]
    return crate::speech::has_voice(language);
    #[cfg(not(windows))]
    piper_dir().is_ok_and(|dir| {
        voice_entries(language).is_ok_and(|e| e.iter().all(|e| len(&dir.join(e.path)) == e.size))
    })
}

/// The installed voice for a language, hashed on first use and only remeasured afterwards.
#[cfg(target_os = "linux")]
pub(crate) fn piper_model(language: &str) -> Option<PathBuf> {
    static CHECKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let trusted = CHECKED.lock().ok()?.iter().any(|l| l == language);
    let model = installed(&piper_dir().ok()?, voice_entries(language).ok()?, trusted)?;
    if !trusted {
        CHECKED.lock().ok()?.push(language.to_owned());
    }
    Some(model)
}

#[cfg(any(target_os = "linux", test))]
fn installed(dir: &Path, entries: Vec<Entry>, trusted: bool) -> Option<PathBuf> {
    let mut model = None;
    for entry in entries {
        let path = dir.join(entry.path);
        let whole = if trusted {
            len(&path) == entry.size
        } else {
            verified(&path, entry.sha256, entry.size)
        };
        if !whole {
            return None;
        }
        if entry.path.ends_with(".onnx") {
            model = Some(path);
        }
    }
    model
}

fn len(path: &Path) -> u64 {
    file_size(path).unwrap_or(0)
}

fn digest(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&chunk[..n]);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a file is there and is the one its checksum names.
pub fn matches(path: &Path, sha256: &str, size: u64) -> bool {
    verified(path, sha256, size)
}

/// One file that is not pinned here, with the checksum its publisher gives.
pub fn fetch_file(
    url: &str,
    dest: &Path,
    sha256: &str,
    size: u64,
    progress: &mut Progress,
) -> Result<()> {
    if verified(dest, sha256, size) {
        return Ok(());
    }
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    progress(&name, 0, size);
    fetch(url, dest, sha256, size, &mut |have| {
        progress(&name, have, size)
    })
}

/// A short text answer over HTTPS.
pub fn text(url: &str, max: u64) -> Result<String> {
    let mut response = agent().get(url).header("User-Agent", "highdive").call()?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(max)
        .read_to_string()?)
}

pub(crate) fn verified(path: &Path, sha256: &str, size: u64) -> bool {
    len(path) == size && digest(path).is_ok_and(|d| d == sha256)
}

/// The certificates this computer trusts, with those a company or an antivirus program added.
pub fn trusted() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

fn agent() -> ureq::Agent {
    // ring avoids aws-lc's C++ build. It lacks post-quantum key exchange, which public
    // model files do not need. An Err means a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .tls_config(trusted())
            .timeout_connect(Some(Duration::from_secs(15)))
            // A dead link must fail and resume, not hang. The body has no overall limit.
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build(),
    )
}

/// Download `url` to `dest` through `dest.part`, resuming with a Range request after
/// any dropped connection, and move it into place only when the SHA-256 matches.
pub(crate) fn fetch(
    url: &str,
    dest: &Path,
    sha256: &str,
    size: u64,
    on: &mut dyn FnMut(u64),
) -> Result<()> {
    fs::create_dir_all(dest.parent().ok_or("model path has no directory")?)?;
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let agent = agent();
    let (mut stalled, mut last) = (0, String::new());
    while len(&part) != size {
        let have = len(&part);
        if have > size {
            fs::remove_file(&part)?;
            continue;
        }
        if let Err(err) = pull(&agent, url, &part, have, size, on) {
            last = err.to_string();
        }
        if len(&part) > have {
            stalled = 0;
        } else {
            stalled += 1;
            if stalled == 3 {
                return Err(format!("download stalled at {have} of {size} bytes: {last}").into());
            }
        }
    }
    if digest(&part)? != sha256 {
        fs::remove_file(&part)?;
        return Err(format!("checksum mismatch for {url}; the partial file was deleted").into());
    }
    fs::rename(part, dest)?;
    Ok(())
}

/// One request, from byte `have` on. Whatever arrives before an error stays on disk.
fn pull(
    agent: &ureq::Agent,
    url: &str,
    part: &Path,
    have: u64,
    size: u64,
    on: &mut dyn FnMut(u64),
) -> Result<()> {
    let mut request = agent.get(url).header("Accept-Encoding", "identity");
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut response = request.call()?;
    // A plain 200 means the server ignored the range: start over, never append at a wrong offset.
    let resume = have > 0 && response.status() == 206;
    let mut options = OpenOptions::new();
    options.create(true);
    if resume {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    let mut out = options.open(part)?;
    let mut at = if resume { have } else { 0 };
    // Bounded: a hostile server cannot make us write past the pinned size.
    let mut body = response.body_mut().as_reader().take(size - at);
    let mut chunk = vec![0; 1 << 16];
    loop {
        let n = body.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        io::Write::write_all(&mut out, &chunk[..n])?;
        at += n as u64;
        on(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    fn body() -> Vec<u8> {
        (0..600_000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect()
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    /// A local server whose first connection dies after `cut` bytes of the body.
    /// Returns the URL and the Range header of each request ("none" if absent).
    fn serve(body: Vec<u8>, cut: usize, honor_range: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut range = "none".to_owned();
                for line in BufReader::new(&stream).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        range = format!("bytes={value}");
                    }
                }
                let start = match range
                    .strip_prefix("bytes=")
                    .and_then(|r| r.strip_suffix('-'))
                {
                    Some(from) if honor_range => from.parse().unwrap(),
                    _ => 0,
                };
                seen.lock().unwrap().push(range);
                let rest = &body[start..];
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    "HTTP/1.1 200 OK\r\n".into()
                };
                let head = format!(
                    "{head}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let sent = if n == 0 {
                    cut.min(rest.len())
                } else {
                    rest.len()
                };
                let _ = stream.write_all(&rest[..sent]);
            }
        });
        (url, ranges)
    }

    #[test]
    fn resumes_with_a_range_request_after_a_dropped_connection() {
        let data = body();
        let (url, ranges) = serve(data.clone(), 240_000, true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.bin");
        fetch(&url, &dest, &sha(&data), data.len() as u64, &mut |_| {}).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert!(!dir.path().join("model.bin.part").exists());
        let ranges = ranges.lock().unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0], "none");
        let from: usize = ranges[1]
            .strip_prefix("bytes=")
            .unwrap()
            .trim_end_matches('-')
            .parse()
            .unwrap();
        assert!(
            from > 0 && from <= 240_000,
            "resumed at {from}, not from zero"
        );
    }

    #[test]
    fn progress_runs_across_the_missing_files_as_one_download() {
        let data = body();
        let size = data.len() as u64;
        let sha256: &'static str = sha(&data).leak();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("have"), &data).unwrap();
        let items = ["have", "a", "b"]
            .map(|name| Item {
                name: name.into(),
                url: serve(data.clone(), data.len(), true).0,
                dest: dir.path().join(name),
                sha256,
                size,
            })
            .into();
        let mut seen = vec![];
        let n = fetch_all(items, &mut |_, done, total| seen.push((done, total))).unwrap();
        assert_eq!(n, 2);
        assert!(seen.iter().all(|(_, total)| *total == 2 * size), "{seen:?}");
        assert!(seen.is_sorted() && seen.last() == Some(&(2 * size, 2 * size)));
    }

    #[test]
    fn server_without_range_support_restarts_cleanly() {
        let data = body();
        let (url, ranges) = serve(data.clone(), 100_000, false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.bin");
        fetch(&url, &dest, &sha(&data), data.len() as u64, &mut |_| {}).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert_eq!(ranges.lock().unwrap().len(), 2);
    }

    #[test]
    fn wrong_checksum_never_installs_the_file() {
        let data = body();
        let (url, _) = serve(data.clone(), usize::MAX, true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.bin");
        let err = fetch(&url, &dest, &sha(b"other"), data.len() as u64, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"));
        assert!(!dest.exists() && !dir.path().join("model.bin.part").exists());
    }

    #[test]
    fn dead_server_gives_up_instead_of_looping() {
        let url = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/x", listener.local_addr().unwrap())
        };
        let dir = tempfile::tempdir().unwrap();
        let err = fetch(&url, &dir.path().join("m"), &sha(b""), 10, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("stalled"));
    }

    #[test]
    fn a_voice_is_hashed_once_and_then_only_measured() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("en")).unwrap();
        fs::write(dir.path().join("en/v.onnx"), b"voice").unwrap();
        let hash = sha(b"voice");
        let entries = || {
            vec![Entry {
                sha256: &hash,
                size: 5,
                path: "en/v.onnx",
            }]
        };
        let found = installed(dir.path(), entries(), false);
        assert_eq!(found, Some(dir.path().join("en/v.onnx")));
        // Same length, other bytes: only a full check notices.
        fs::write(dir.path().join("en/v.onnx"), b"VOICE").unwrap();
        assert!(installed(dir.path(), entries(), false).is_none());
        assert!(installed(dir.path(), entries(), true).is_some());
        // A truncated or missing file is never trusted.
        fs::write(dir.path().join("en/v.onnx"), b"voi").unwrap();
        assert!(installed(dir.path(), entries(), true).is_none());
        fs::remove_file(dir.path().join("en/v.onnx")).unwrap();
        assert!(installed(dir.path(), entries(), true).is_none());
    }

    #[test]
    fn every_manifest_line_is_a_whole_pinned_file() {
        for (text, what) in [(PIPER, "piper"), (WHISPER, "whisper")] {
            let all = manifest(text, "").unwrap();
            assert!(!all.is_empty(), "{what}");
            let mut seen = std::collections::HashSet::new();
            for e in all {
                assert!(
                    e.sha256.len() == 64
                        && e.sha256
                            .bytes()
                            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                    "{}",
                    e.path
                );
                assert!(e.size > 0 && !e.path.contains("..") && !e.path.starts_with('/'));
                assert!(seen.insert(e.path), "{} is pinned twice", e.path);
            }
        }
    }

    #[test]
    fn a_voice_is_pinned_whole_and_the_parakeet_file_has_a_checksum() {
        assert_eq!(voice_entries("en").unwrap().len(), 2);
        assert!(
            voice_entries("es")
                .unwrap()
                .iter()
                .all(|e| e.path.starts_with("es/"))
        );
        assert!(voice_entries("xx").is_err());
        let item = parakeet_item().unwrap();
        assert!(item.sha256.len() == 64 && item.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(item.url.ends_with(&item.name) && item.size == PARAKEET_SIZE);
    }

    #[test]
    fn only_the_old_ocr_folder_is_removed() {
        let cache = tempfile::tempdir().unwrap();
        for folder in ["highdive/tessdata", "highdive/gguf"] {
            fs::create_dir_all(cache.path().join(folder)).unwrap();
            fs::write(cache.path().join(folder).join("file"), b"x").unwrap();
        }
        remove_ocr_data_in(cache.path());
        assert!(!cache.path().join("highdive/tessdata").exists());
        assert!(cache.path().join("highdive/gguf/file").exists());
        // Nothing to remove is not a problem.
        remove_ocr_data_in(cache.path());
    }
}
