//! Pinned model files: resumable download with a SHA-256 check, per language.
//!
//! Every file comes from the data manifests next to this module (`sha256 size path`): Moonshine
//! speech models (`models.sha256`), Piper voices (`piper.sha256`), Tesseract data (`ocr.sha256`)
//! the Moonshine library wheels (`wheels.sha256`) and Whisper models (`whisper.sha256`). A hash is pinned per published file; the
//! vendors' own size and CRC-32C listings were checked against each one when it was added.
//! Everything lives under the XDG cache and data directories.
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

const BASE: &str = "https://download.moonshine.ai/model";
const PIPER_BASE: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main";
const OCR_BASE: &str = "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/main";
const MOONSHINE: &str = include_str!("models.sha256");
const PIPER: &str = include_str!("piper.sha256");
const OCR: &str = include_str!("ocr.sha256");
const WHEELS: &str = include_str!("wheels.sha256");
const WHISPER: &str = include_str!("whisper.sha256");
const WHISPER_BASE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";
/// Moonshine's streaming sizes, smallest first.
const SIZES: [&str; 3] = ["tiny", "small", "medium"];

/// The XDG variable wins on Windows too, so one isolated setup covers both systems. There, both
/// cache and data are otherwise the user's local AppData.
fn xdg(var: &str, under_home: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        let _ = under_home;
        match xdg_from(env::var_os(var), None, under_home) {
            Some(dir) => Ok(dir),
            None => crate::windows::local_app_data(),
        }
    }
    #[cfg(not(windows))]
    xdg_from(env::var_os(var), env::var_os("HOME"), under_home)
        .ok_or_else(|| format!("set {var} or HOME to an absolute path").into())
}

/// An XDG base directory: the variable when it is an absolute path, else `under_home`.
fn xdg_from(var: Option<OsString>, home: Option<OsString>, under_home: &str) -> Option<PathBuf> {
    let absolute = |p: OsString| Some(PathBuf::from(p)).filter(|p| p.is_absolute());
    var.and_then(absolute)
        .or_else(|| home.and_then(absolute).map(|h| h.join(under_home)))
}

pub(crate) fn cache_home() -> Result<PathBuf> {
    xdg("XDG_CACHE_HOME", ".cache")
}

pub(crate) fn data_home() -> Result<PathBuf> {
    xdg("XDG_DATA_HOME", ".local/share")
}

struct Entry<'a> {
    sha256: &'a str,
    size: u64,
    path: &'a str,
}

/// The lines of a manifest whose path starts with `prefix`.
/// Hears the file name, the bytes done and the bytes of everything being fetched.
pub type Progress<'a> = dyn FnMut(&str, u64, u64) + 'a;

/// One pinned file and where it goes.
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

// Tesseract data

/// `$XDG_CACHE_HOME/highdive/tessdata`, where `highdive setup ocr download` puts verified files.
fn ocr_dir() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/tessdata"))
}

fn ocr_entry(id: &str) -> Option<Entry<'static>> {
    let name = format!("{id}.traineddata");
    manifest(OCR, "").ok()?.into_iter().find(|e| e.path == name)
}

/// Tesseract identifiers with a pinned download, such as `eng` or `ara`.
pub fn ocr_pinned() -> Vec<&'static str> {
    manifest(OCR, "")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.path.strip_suffix(".traineddata"))
        .collect()
}

/// Fetch the files for these Tesseract identifiers that are missing or fail their checksum.
/// Only setup can initiate a network request. Inference stays offline.
pub fn download_ocr(ids: &[&str], progress: &mut Progress) -> Result<usize> {
    let dir = ocr_dir()?;
    let items = ids
        .iter()
        .map(|id| {
            let e = ocr_entry(id).ok_or_else(|| {
                format!(
                    "no pinned Tesseract data for {id}; available: {}",
                    ocr_pinned().join(", ")
                )
            })?;
            Ok(Item {
                name: e.path.into(),
                url: format!("{OCR_BASE}/{}", e.path),
                dest: dir.join(e.path),
                sha256: e.sha256,
                size: e.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    fetch_all(items, progress)
}

/// The bytes of the pinned data for one language; 0 when there is none.
pub fn ocr_size(id: &str) -> u64 {
    ocr_entry(id).map_or(0, |e| e.size)
}

/// Check before taking an extra frame on installations without OCR: any language counts.
pub fn ocr_available() -> bool {
    ocr_dir().is_ok_and(|dir| {
        ocr_pinned()
            .into_iter()
            .any(|id| ocr_entry(id).is_some_and(|e| len(&dir.join(e.path)) == e.size))
    })
}

pub fn ocr_installed(id: &str) -> bool {
    ocr_dir().is_ok_and(|dir| ocr_entry(id).is_some_and(|e| len(&dir.join(e.path)) == e.size))
}

/// Whether Tesseract can read this language here, from verified pinned data or its own.
pub fn ocr_ready(id: &str) -> bool {
    ocr_plan(id).is_some_and(|p| p.languages.split('+').any(|l| l == id))
}

/// How to run Tesseract for one language.
#[derive(Debug, PartialEq, Eq)]
pub struct Ocr {
    /// `--tessdata-dir`; None is Tesseract's own installed data.
    pub dir: Option<PathBuf>,
    /// The `-l` value, such as `ara+eng`: the language first, English second.
    pub languages: String,
}

/// The Tesseract program: on `PATH`, else where its Windows installers put it, which they do not
/// add to `PATH`.
pub fn tesseract() -> PathBuf {
    #[cfg(windows)]
    {
        let on_path = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("tesseract.exe").is_file())
        });
        // The installer records its folder, which the user may have chosen; the usual ones follow.
        let usual = [("ProgramFiles", ""), ("LOCALAPPDATA", "Programs")]
            .iter()
            .filter_map(|(base, under)| {
                let base = PathBuf::from(std::env::var_os(base)?);
                Some(base.join(under).join("Tesseract-OCR"))
            });
        let installed = crate::windows::tesseract_dirs()
            .chain(usual)
            .map(|dir| dir.join("tesseract.exe"))
            .find(|exe| exe.is_file());
        if let Some(exe) = installed.filter(|_| !on_path) {
            return exe;
        }
    }
    "tesseract".into()
}

/// The languages Tesseract itself has installed (`tesseract --list-langs`), asked once.
fn system_ocr() -> &'static [String] {
    static LANGS: OnceLock<Vec<String>> = OnceLock::new();
    LANGS.get_or_init(|| {
        let mut command = std::process::Command::new(tesseract());
        #[cfg(windows)]
        crate::windows::hidden(&mut command);
        let mut child = match command
            .arg("--list-langs")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => return Vec::new(),
        };
        // A probe never hangs OCR: bounded like every other external probe.
        let until = std::time::Instant::now() + Duration::from_secs(2);
        while child.try_wait().ok().flatten().is_none() {
            if std::time::Instant::now() > until {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut text = String::new();
        let _ = child
            .stdout
            .take()
            .map(|mut out| out.read_to_string(&mut text));
        parse_langs(&text)
    })
}

fn parse_langs(listing: &str) -> Vec<String> {
    // The first line is a heading, "List of available languages in "/path" (n):".
    listing
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "osd")
        .map(str::to_owned)
        .collect()
}

/// What Tesseract can read for `id` (the user's language) beside English: verified pinned files
/// first, then the system's own data, whichever has the user's language. Recheck the pin before
/// letting the OCR engine load a file.
pub fn ocr_plan(id: &str) -> Option<Ocr> {
    plan(id, ocr_dir().ok().as_deref(), system_ocr())
}

fn plan(id: &str, dir: Option<&Path>, system: &[String]) -> Option<Ocr> {
    let wanted: Vec<&str> = if id == "eng" {
        vec!["eng"]
    } else {
        vec![id, "eng"]
    };
    let pinned: Vec<&str> = dir
        .map(|dir| {
            wanted
                .iter()
                .copied()
                .filter(|id| {
                    ocr_entry(id).is_some_and(|e| verified(&dir.join(e.path), e.sha256, e.size))
                })
                .collect()
        })
        .unwrap_or_default();
    let own: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|id| system.iter().any(|s| s == id))
        .collect();
    let (list, dir) =
        if pinned.first() == Some(&id) || (own.first() != Some(&id) && !pinned.is_empty()) {
            (pinned, dir.map(Path::to_path_buf))
        } else {
            (own, None)
        };
    (!list.is_empty()).then(|| Ocr {
        dir,
        languages: list.join("+"),
    })
}

// Moonshine speech models

/// Moonshine's cache layout, shared with its own Python package.
pub(crate) fn root() -> Result<PathBuf> {
    Ok(cache_home()?.join("moonshine_voice/download.moonshine.ai/model"))
}

/// The sizes Moonshine publishes a streaming model of for this language, smallest first.
pub fn moonshine_sizes(language: &str) -> Vec<&'static str> {
    SIZES
        .into_iter()
        .filter(|size| {
            manifest(MOONSHINE, &format!("{size}-streaming-{language}/"))
                .is_ok_and(|e| !e.is_empty())
        })
        .collect()
}

/// Languages with at least one pinned Moonshine model, sorted.
pub fn moonshine_languages() -> Vec<&'static str> {
    let mut all: Vec<&str> = manifest(MOONSHINE, "")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.path.split_once("-streaming-")?.1.split('/').next())
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The size to load for `language`: the one asked for, else the nearest published one (smaller
/// first, so a slow machine is not given more than it asked for). The bool says it was not the one asked for.
pub fn pick_size(language: &str, wanted: &str) -> Result<(&'static str, bool)> {
    let have = moonshine_sizes(language);
    let rank = |s: &str| SIZES.iter().position(|x| *x == s);
    let want = rank(wanted)
        .ok_or_else(|| format!("unknown speech model {wanted}; choose tiny, small or medium"))?;
    have.iter()
        .rev()
        .find(|s| rank(s) <= Some(want))
        .or(have.first())
        .map(|s| (*s, *s != wanted))
        .ok_or_else(|| {
            format!(
                "Moonshine publishes no streaming model for '{language}' (it has {}). Choose another language, or Whisper in Settings → Voice.",
                moonshine_languages().join(", ")
            )
            .into()
        })
}

/// `<root>/<size>-streaming-<language>/<dated directory>` for a pinned model.
pub(crate) fn moonshine_dir(size: &str, language: &str) -> Result<PathBuf> {
    let prefix = format!("{size}-streaming-{language}/");
    let first = manifest(MOONSHINE, &prefix)?
        .into_iter()
        .next()
        .ok_or_else(|| format!("no pinned {size} model for '{language}'"))?;
    let (dir, _) = first
        .path
        .rsplit_once('/')
        .ok_or("invalid model manifest path")?;
    Ok(root()?.join(dir))
}

fn entries(model: &str, language: &str) -> Result<Vec<Entry<'static>>> {
    let found = match model {
        "tts" => manifest(PIPER, &format!("{language}/"))?,
        "tiny" | "small" | "medium" => {
            manifest(MOONSHINE, &format!("{model}-streaming-{language}/"))?
        }
        _ => {
            return Err(format!(
                "no pinned checksums for {model}; choose tiny, small, medium or tts"
            )
            .into());
        }
    };
    if found.is_empty() {
        return Err(if model == "tts" {
            format!("no pinned Piper voice for '{language}'")
        } else {
            format!(
                "no {model} model for '{language}'; Moonshine publishes: {}",
                moonshine_sizes(language).join(", ")
            )
        }
        .into());
    }
    Ok(found)
}

/// Setup creates the directory before the first download. Only finished components count.
pub(super) fn moonshine_ready(dir: &Path, model: &str, language: &str) -> Result<bool> {
    for entry in entries(model, language)? {
        let (_, filename) = entry
            .path
            .rsplit_once('/')
            .ok_or("invalid model manifest path")?;
        if file_size(&dir.join(filename))? != entry.size {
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

/// Fetch every file of `model` (tiny, small, medium or tts) for `language` that is missing or
/// fails its checksum. Returns how many were downloaded.
pub fn download(model: &str, language: &str, progress: &mut Progress) -> Result<usize> {
    if cfg!(windows) && model == "tts" {
        return Err("Windows has its own voices: add one for this language in Settings → Time & language → Speech".into());
    }
    let (root, base) = if model == "tts" {
        (piper_dir()?, PIPER_BASE)
    } else {
        (root()?, BASE)
    };
    let items = entries(model, language)?
        .into_iter()
        .map(|e| Item {
            name: e.path.into(),
            url: format!("{base}/{}", e.path),
            dest: root.join(e.path),
            sha256: e.sha256,
            size: e.size,
        })
        .collect();
    fetch_all(items, progress)
}

/// The bytes of one model or voice; 0 when none is published, and for voices on Windows.
pub fn size(model: &str, language: &str) -> u64 {
    if cfg!(windows) && model == "tts" {
        return 0;
    }
    entries(model, language).map_or(0, |e| e.iter().map(|e| e.size).sum())
}

// Whisper models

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

// Piper voices

fn piper_dir() -> Result<PathBuf> {
    Ok(cache_home()?.join("highdive/piper"))
}

/// Languages with a pinned Piper voice, sorted.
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
        entries("tts", language).is_ok_and(|e| e.iter().all(|e| len(&dir.join(e.path)) == e.size))
    })
}

/// The installed voice for a language, hashed on first use and only remeasured afterwards.
#[cfg(target_os = "linux")]
pub(crate) fn piper_model(language: &str) -> Option<PathBuf> {
    static CHECKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let trusted = CHECKED.lock().ok()?.iter().any(|l| l == language);
    let model = installed(&piper_dir().ok()?, entries("tts", language).ok()?, trusted)?;
    CHECKED.lock().ok()?.push(language.to_owned());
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

pub(crate) struct Wheel {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// The pinned moonshine-voice wheel with this platform tag.
pub(crate) fn wheel(tag: &str) -> Result<Wheel> {
    let e = manifest(WHEELS, "")?
        .into_iter()
        .find(|e| e.path.ends_with(&format!("{tag}.whl")))
        .ok_or_else(|| format!("no pinned Moonshine library for {tag}"))?;
    Ok(Wheel {
        name: e.path.rsplit('/').next().unwrap_or(e.path),
        url: e.path,
        sha256: e.sha256,
        size: e.size,
    })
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

pub(crate) fn verified(path: &Path, sha256: &str, size: u64) -> bool {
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
    fn moonshine_readiness_requires_all_finished_components_of_the_selected_model() {
        for (name, language) in [("tiny", "en"), ("medium", "en"), ("tiny", "ar")] {
            let dir = tempfile::tempdir().unwrap();
            let ready = || moonshine_ready(dir.path(), name, language).unwrap();
            let mut files = entries(name, language).unwrap().into_iter().map(|entry| {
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
        for (text, what) in [
            (MOONSHINE, "moonshine"),
            (PIPER, "piper"),
            (OCR, "ocr"),
            (WHEELS, "wheels"),
        ] {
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
    fn each_model_is_pinned_whole_and_an_unpublished_one_is_refused_with_what_exists() {
        for (model, language, files) in [
            ("tiny", "en", 8),
            ("medium", "en", 8),
            ("tiny", "es", 8),
            ("tiny", "ja", 8),
            ("tts", "en", 2),
            ("tts", "es", 2),
        ] {
            assert_eq!(
                entries(model, language).unwrap().len(),
                files,
                "{model} {language}"
            );
        }
        // Moonshine publishes no Korean streaming model, and Medium only exists for English.
        let err = entries("tiny", "ko").err().unwrap().to_string();
        assert!(err.contains("no tiny model for 'ko'"), "{err}");
        assert!(entries("medium", "es").is_err());
        // Small is published for English, German, Spanish and Japanese but not pinned yet.
        assert_eq!(pick_size("es", "small").unwrap(), ("tiny", true));
        assert!(entries("huge", "en").is_err());
        assert!(entries("tts", "xx").is_err());
        assert!(
            entries("tts", "en")
                .unwrap()
                .iter()
                .all(|e| e.path.starts_with("en/"))
        );
        // Every language's files sit in one dated directory.
        for language in moonshine_languages() {
            for size in moonshine_sizes(language) {
                let dirs: std::collections::HashSet<_> = entries(size, language)
                    .unwrap()
                    .iter()
                    .map(|e| e.path.rsplit_once('/').unwrap().0)
                    .collect();
                assert_eq!(dirs.len(), 1, "{size} {language}");
            }
        }
    }

    #[test]
    fn a_size_that_is_not_published_falls_back_to_the_nearest_smaller_one() {
        assert_eq!(pick_size("en", "medium").unwrap(), ("medium", false));
        assert_eq!(pick_size("ar", "medium").unwrap(), ("tiny", true));
        assert_eq!(pick_size("ar", "tiny").unwrap(), ("tiny", false));
        assert!(
            pick_size("ko", "tiny")
                .unwrap_err()
                .to_string()
                .contains("no streaming model for 'ko'")
        );
        assert!(pick_size("en", "huge").is_err());
        // Languages with a model are the ones the catalog in highdive-core says (see crates/cli/tests/languages.rs).
        assert!(moonshine_languages().contains(&"en") && !moonshine_languages().contains(&"fr"));
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "uses Unix paths")]
    fn caches_follow_xdg_and_ignore_relative_paths() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(
            xdg_from(os("/xdg/cache"), os("/home/u"), ".cache"),
            Some("/xdg/cache".into())
        );
        assert_eq!(
            xdg_from(os("relative"), os("/home/u"), ".cache"),
            Some("/home/u/.cache".into())
        );
        assert_eq!(
            xdg_from(None, os("/home/u"), ".local/share"),
            Some("/home/u/.local/share".into())
        );
        assert_eq!(xdg_from(None, os("home"), ".cache"), None);
        assert_eq!(xdg_from(None, None, ".cache"), None);
    }

    #[test]
    fn ocr_uses_the_users_language_first_then_english() {
        let dir = tempfile::tempdir().unwrap();
        let system = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Nothing installed anywhere.
        assert_eq!(plan("ara", Some(dir.path()), &[]), None);
        // Tesseract's own data: both languages, user's first.
        let own = plan("ara", Some(dir.path()), &system(&["eng", "ara", "osd"])).unwrap();
        assert_eq!((own.dir, own.languages.as_str()), (None, "ara+eng"));
        // Only English there: English alone is better than nothing.
        assert_eq!(
            plan("ara", Some(dir.path()), &system(&["eng"]))
                .unwrap()
                .languages,
            "eng"
        );
        // A verified pinned file wins when it has the user's language.
        let e = ocr_entry("fra").unwrap();
        fs::write(dir.path().join(e.path), b"fake").unwrap();
        assert_eq!(
            plan("fra", Some(dir.path()), &system(&["eng"]))
                .unwrap()
                .languages,
            "eng",
            "a file that fails its pin is not used"
        );
        assert_eq!(
            parse_langs("List of available languages in \"/x\" (3):\neng\nara\nosd\n"),
            ["eng", "ara"]
        );
    }
    #[test]
    #[ignore = "hashes 300 MB of installed models; slow in a debug build"]
    fn installed_files_match_their_pins() {
        // Skips models that are not installed on this machine.
        let root = root().unwrap();
        for model in ["tiny", "medium"] {
            for e in entries(model, "en").unwrap() {
                let path = root.join(e.path);
                if path.exists() {
                    assert!(verified(&path, e.sha256, e.size), "{}", e.path);
                }
            }
        }
    }
}
