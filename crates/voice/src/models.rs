//! Pinned Moonshine and Tesseract model files: resumable download with a SHA-256 check.
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

const BASE: &str = "https://download.moonshine.ai/model";
/// `sha256 size model-dir/quantization/file`, hashed from the copies that pass the
/// benchmark on the reference machine. Nothing here was fetched from the server.
const MANIFEST: &str = include_str!("models.sha256");
const OCR: [(&str, u64, &str); 2] = [
    (
        "eng.traineddata",
        4113088,
        "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2",
    ),
    (
        "ara.traineddata",
        1432056,
        "e3206d3dc87fd50c24a0fb9f01838615911d25168f4e64415244b67d2bb3e729",
    ),
];

fn ocr_dir() -> Result<PathBuf> {
    let cache = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .ok_or("missing cache directory")?;
    Ok(cache.join("highdive/tessdata"))
}

/// Only setup can initiate a network request. Inference stays offline.
pub fn download_ocr() -> Result<()> {
    let dir = ocr_dir()?;
    for (name, size, hash) in OCR {
        let path = dir.join(name);
        if !verified(&path, hash, size) {
            fetch(
                &format!(
                    "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/main/{name}"
                ),
                &path,
                hash,
                size,
            )?;
        }
    }
    Ok(())
}

/// Check before taking an extra frame on installations without OCR.
pub fn ocr_available() -> bool {
    ocr_dir().is_ok_and(|dir| {
        OCR.iter()
            .all(|(name, size, _)| len(&dir.join(name)) == *size)
    })
}

/// Recheck both pins before letting the OCR engine load the files.
pub fn installed_ocr() -> Option<PathBuf> {
    let dir = ocr_dir().ok()?;
    OCR.iter()
        .all(|(name, size, hash)| verified(&dir.join(name), hash, *size))
        .then_some(dir)
}

pub(crate) fn root() -> Result<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("missing HOME")?);
    Ok(home.join(".cache/moonshine_voice/download.moonshine.ai/model"))
}

struct Entry<'a> {
    sha256: &'a str,
    size: u64,
    path: &'a str,
}

/// `tiny` and `medium` are the English models, `ar` the Arabic one. Small has no
/// pinned checksums yet, so it cannot be downloaded.
fn entries(model: &str) -> Result<Vec<Entry<'static>>> {
    let dir = match model {
        "tts" => "",
        "tiny" => "tiny-streaming-en/",
        "medium" => "medium-streaming-en/",
        "ar" => "tiny-streaming-ar/",
        _ => {
            return Err(
                format!("no pinned checksums for {model}; choose tiny, medium, ar or tts").into(),
            );
        }
    };
    (if model == "tts" {
        include_str!("piper.sha256")
    } else {
        MANIFEST
    })
    .lines()
    .filter(|line| line.split(' ').nth(2).is_some_and(|p| p.starts_with(dir)))
    .map(|line| {
        let mut fields = line.split(' ');
        let (Some(sha256), Some(size), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err("malformed model manifest".into());
        };
        Ok(Entry {
            sha256,
            size: size.parse()?,
            path,
        })
    })
    .collect()
}

/// Setup creates the directory before the first download. Only finished components count.
/// Small is installed manually: it uses the same filenames as Tiny but has no size pins.
pub(super) fn moonshine_ready(dir: &Path, arabic: bool, name: &str) -> Result<bool> {
    let model = if arabic { "ar" } else { name };
    let manual = model == "small";
    for entry in entries(if manual { "tiny" } else { model })? {
        let (_, filename) = entry
            .path
            .rsplit_once('/')
            .ok_or("invalid model manifest path")?;
        let size = file_size(&dir.join(filename))?;
        if size == 0 || (!manual && size != entry.size) {
            return Ok(false);
        }
    }
    Ok(true)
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

/// Fetch every file of `model` that is missing or fails its checksum, one at a time.
/// Returns how many were downloaded; `progress` hears each file before it starts.
pub fn download(model: &str, mut progress: impl FnMut(&str)) -> Result<usize> {
    let (root, base) = if model == "tts" {
        (
            piper_dir()?,
            "https://huggingface.co/rhasspy/piper-voices/resolve/main",
        )
    } else {
        (root()?, BASE)
    };
    let mut fetched = 0;
    for entry in entries(model)? {
        let dest = root.join(entry.path);
        if verified(&dest, entry.sha256, entry.size) {
            continue;
        }
        progress(entry.path);
        fetch(
            &format!("{base}/{}", entry.path),
            &dest,
            entry.sha256,
            entry.size,
        )?;
        fetched += 1;
    }
    Ok(fetched)
}

fn piper_dir() -> Result<PathBuf> {
    Ok(ocr_dir()?.with_file_name("piper"))
}

/// The voice of one language, once its files match their pins. Hashing them takes half a second, so
/// that happens on the first reply of each language and every later one only compares lengths.
pub(crate) fn piper_model(arabic: bool) -> Option<PathBuf> {
    static CHECKED: [OnceLock<()>; 2] = [OnceLock::new(), OnceLock::new()];
    let checked = &CHECKED[usize::from(arabic)];
    let prefix = if arabic { "ar/" } else { "en/" };
    let model = installed(
        &piper_dir().ok()?,
        entries("tts").ok()?,
        prefix,
        checked.get().is_some(),
    )?;
    let _ = checked.set(());
    Some(model)
}

fn installed(dir: &Path, entries: Vec<Entry>, prefix: &str, trusted: bool) -> Option<PathBuf> {
    let mut model = None;
    for entry in entries.into_iter().filter(|e| e.path.starts_with(prefix)) {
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

fn verified(path: &Path, sha256: &str, size: u64) -> bool {
    len(path) == size && digest(path).is_ok_and(|d| d == sha256)
}

fn agent() -> ureq::Agent {
    // ring avoids aws-lc's C++ build. It lacks post-quantum key exchange, which public
    // model files do not need. An Err means a provider is already installed.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            // A dead link must fail and resume, not hang. The body has no overall limit.
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build(),
    )
}

/// Download `url` to `dest` through `dest.part`, resuming with a Range request after
/// any dropped connection, and move it into place only when the SHA-256 matches.
fn fetch(url: &str, dest: &Path, sha256: &str, size: u64) -> Result<()> {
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
        if let Err(err) = pull(&agent, url, &part, have, size) {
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
fn pull(agent: &ureq::Agent, url: &str, part: &Path, have: u64, size: u64) -> Result<()> {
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
    let wanted = size - if resume { have } else { 0 };
    // Bounded: a hostile server cannot make us write past the pinned size.
    io::copy(&mut response.body_mut().as_reader().take(wanted), &mut out)?;
    Ok(())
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
        fetch(&url, &dest, &sha(&data), data.len() as u64).unwrap();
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
    fn server_without_range_support_restarts_cleanly() {
        let data = body();
        let (url, ranges) = serve(data.clone(), 100_000, false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.bin");
        fetch(&url, &dest, &sha(&data), data.len() as u64).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert_eq!(ranges.lock().unwrap().len(), 2);
    }

    #[test]
    fn wrong_checksum_never_installs_the_file() {
        let data = body();
        let (url, _) = serve(data.clone(), usize::MAX, true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.bin");
        let err = fetch(&url, &dest, &sha(b"other"), data.len() as u64).unwrap_err();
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
        let err = fetch(&url, &dir.path().join("m"), &sha(b""), 10).unwrap_err();
        assert!(err.to_string().contains("stalled"));
    }

    #[test]
    fn moonshine_readiness_requires_all_finished_components_of_the_selected_model() {
        for (arabic, name, manifest) in [
            (false, "tiny", "tiny"),
            (false, "medium", "medium"),
            (true, "medium", "ar"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let ready = || moonshine_ready(dir.path(), arabic, name).unwrap();
            let mut files = entries(manifest).unwrap().into_iter().map(|entry| {
                (
                    dir.path().join(Path::new(entry.path).file_name().unwrap()),
                    entry.size,
                )
            });
            let (first, size) = files.next().unwrap();
            for (file, size) in files {
                // Sparse files exercise the real manifest sizes without loading any model data.
                File::create(file).unwrap().set_len(size).unwrap();
            }
            assert!(!ready(), "missing component");
            let part = first.with_extension("ort.part");
            File::create(&part).unwrap().set_len(size).unwrap();
            assert!(!ready(), "a .part file is not installed");
            fs::rename(part, &first).unwrap();
            assert!(ready());
            File::create(&first).unwrap().set_len(size - 1).unwrap();
            assert!(!ready(), "truncated component");
        }
    }

    #[test]
    fn manual_small_checks_component_names_without_applying_tiny_size_pins() {
        let dir = tempfile::tempdir().unwrap();
        let ready = || moonshine_ready(dir.path(), false, "small").unwrap();
        for entry in entries("tiny").unwrap() {
            fs::write(
                dir.path().join(Path::new(entry.path).file_name().unwrap()),
                b"fixture",
            )
            .unwrap();
        }
        assert!(ready());
        let component = dir.path().join("tokenizer.bin");
        fs::write(&component, []).unwrap();
        assert!(!ready());
        fs::remove_file(&component).unwrap();
        fs::create_dir(component).unwrap();
        assert!(!ready(), "a directory is not a model component");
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
        let found = installed(dir.path(), entries(), "en/", false);
        assert_eq!(found, Some(dir.path().join("en/v.onnx")));
        // Same length, other bytes: only a full check notices.
        fs::write(dir.path().join("en/v.onnx"), b"VOICE").unwrap();
        assert!(installed(dir.path(), entries(), "en/", false).is_none());
        assert!(installed(dir.path(), entries(), "en/", true).is_some());
        // A truncated or missing file is never trusted.
        fs::write(dir.path().join("en/v.onnx"), b"voi").unwrap();
        assert!(installed(dir.path(), entries(), "en/", true).is_none());
        fs::remove_file(dir.path().join("en/v.onnx")).unwrap();
        assert!(installed(dir.path(), entries(), "en/", true).is_none());
    }

    #[test]
    fn manifest_lists_whole_models_and_refuses_unpinned_ones() {
        for (model, files) in [("tiny", 8), ("medium", 8), ("ar", 8), ("tts", 4)] {
            let entries = entries(model).unwrap();
            assert_eq!(entries.len(), files, "{model}");
            for e in entries {
                assert!(e.sha256.len() == 64 && e.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
                assert!(e.size > 0 && !e.path.contains(".."));
            }
        }
        assert!(entries("small").is_err());
    }

    #[test]
    #[ignore = "hashes 300 MB of installed models; slow in a debug build"]
    fn installed_files_match_their_pins() {
        // Skips models that are not installed on this machine.
        let root = root().unwrap();
        for model in ["tiny", "medium", "ar"] {
            for e in entries(model).unwrap() {
                let path = root.join(e.path);
                if path.exists() {
                    assert!(verified(&path, e.sha256, e.size), "{}", e.path);
                }
            }
        }
    }
}
