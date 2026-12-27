//! Speech models already on this computer, in the folders where apps keep them. Only those folders
//! are listed, one level deep, when Settings asks: nothing is copied or moved, and of each file only
//! the header is read. A file from another app is input to a native parser, so it is loaded only
//! after the user picked it.
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Read, Seek},
    path::{Path, PathBuf},
};

/// What a model file's header says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    /// A `.gguf` file, for transcribe.cpp; else whisper.cpp's `ggml`.
    pub gguf: bool,
    /// The languages it lists; empty when it does not say, which a Whisper model means as all.
    pub languages: Vec<String>,
}

impl Header {
    pub fn knows(&self, language: &str) -> bool {
        self.languages.is_empty() || self.languages.iter().any(|l| l == language)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    /// The app that keeps it there.
    pub app: &'static str,
    pub bytes: u64,
    pub header: Header,
}

/// Smaller files in these folders are no speech model.
const SMALLEST: u64 = 20_000_000;
/// Bounds on a folder that holds something else, and on the list.
const ENTRIES: usize = 500;
const MOST: usize = 40;

/// The header of the regular file `path`, when an engine here can load it.
pub fn identify(path: &Path) -> Option<Header> {
    // A pipe would hang the open.
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut file = BufReader::new(File::open(path).ok()?);
    let mut magic = [0; 4];
    file.read_exact(&mut magic).ok()?;
    match &magic {
        // "ggml" as a little-endian word. Parakeet's files begin the same way.
        b"lmgg" => ggml(&mut file),
        b"GGUF" => gguf(&mut file).ok().flatten(),
        _ => None,
    }
}

fn u32_from(file: &mut impl Read) -> io::Result<u32> {
    let mut word = [0; 4];
    file.read_exact(&mut word)?;
    Ok(u32::from_le_bytes(word))
}

fn u64_from(file: &mut impl Read) -> io::Result<u64> {
    let mut word = [0; 8];
    file.read_exact(&mut word)?;
    Ok(u64::from_le_bytes(word))
}

/// whisper.cpp's header: vocabulary, audio context, state, heads and layers, then the same for text.
fn ggml(file: &mut impl Read) -> Option<Header> {
    let mut head = [0; 9];
    for value in &mut head {
        *value = u32_from(file).ok()?;
    }
    let [vocabulary, audio, _, _, layers, _, _, _, text_layers] = head;
    if !(51864..=51866).contains(&vocabulary) || audio != 1500 {
        return None;
    }
    let size = match (layers, text_layers) {
        (4, _) => " Tiny",
        (6, _) => " Base",
        (12, _) => " Small",
        (24, _) => " Medium",
        (32, 4) => " Large v3 Turbo",
        (32, _) => " Large",
        _ => "",
    };
    let english = vocabulary == 51864;
    Some(Header {
        name: format!(
            "Whisper{size}{}",
            if english { " (English only)" } else { "" }
        ),
        gguf: false,
        languages: if english { vec!["en".into()] } else { vec![] },
    })
}

/// No key or value that matters is longer; longer ones are skipped.
const TEXT: u64 = 256;

fn text(file: &mut (impl Read + Seek)) -> io::Result<String> {
    let length = u64_from(file)?;
    if length > TEXT {
        file.seek_relative(i64::try_from(length).map_err(|_| io::ErrorKind::InvalidData)?)?;
        return Ok(String::new());
    }
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The size of a fixed-width GGUF value type.
fn width(kind: u32) -> Option<i64> {
    match kind {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

const STRING: u32 = 8;
const ARRAY: u32 = 9;
/// Architectures that transcribe.cpp loads and that make no text from speech, and the one Highdive
/// gave up.
const NOT_OFFERED: &[&str] = &[
    "moonshine",
    "moonshine_streaming",
    "sortformer",
    "nemotron3_diar",
    "silero_vad",
    "smart_turn",
    "ecapa_tdnn",
    "sava",
];

/// A speech model for transcribe.cpp has `stt.` keys, which no language model has. Its converter
/// writes them after the `general.` ones and before the long token lists.
fn gguf(file: &mut (impl Read + Seek)) -> io::Result<Option<Header>> {
    let _version = u32_from(file)?;
    let _tensors = u64_from(file)?;
    let keys = u64_from(file)?;
    let (mut architecture, mut name, mut languages, mut speech) =
        (String::new(), String::new(), Vec::new(), false);
    for _ in 0..keys.min(200) {
        let key = text(file)?;
        let kind = u32_from(file)?;
        if key.starts_with("stt.") {
            speech = true;
            break;
        }
        match kind {
            STRING => {
                let value = text(file)?;
                match key.as_str() {
                    "general.architecture" => architecture = value,
                    "general.name" => name = value,
                    _ => {}
                }
            }
            ARRAY => {
                let (of, count) = (u32_from(file)?, u64_from(file)?);
                // Token lists are long; none of what is read here is.
                if count > 1000 {
                    break;
                }
                for _ in 0..count {
                    if of == STRING {
                        let value = text(file)?;
                        if key == "general.languages" {
                            languages.push(value);
                        }
                    } else if let Some(width) = width(of) {
                        file.seek_relative(width)?;
                    } else {
                        return Ok(None);
                    }
                }
            }
            _ => match width(kind) {
                Some(width) => file.seek_relative(width)?,
                None => return Ok(None),
            },
        }
    }
    if !speech || architecture.is_empty() || NOT_OFFERED.contains(&architecture.as_str()) {
        return Ok(None);
    }
    let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    let name = match name.trim() {
        "" => {
            let mut letters = architecture.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        }
        name => name.to_owned(),
    };
    Ok(Some(Header {
        name,
        gguf: true,
        languages,
    }))
}

/// One place to look.
enum Place {
    /// The files directly in a folder.
    Folder(PathBuf),
    /// A Hugging Face hub: `models--*/snapshots/*/`, whose files are links into `blobs`.
    Hub(PathBuf),
}

/// Where each app keeps its models. `var` reads the environment.
fn places(windows: bool, var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<(&'static str, Place)> {
    use Place::{Folder, Hub};
    let var = |name: &str| var(name).filter(|p| p.is_absolute());
    let Some(home) = var(if windows { "USERPROFILE" } else { "HOME" }) else {
        return Vec::new();
    };
    let or = |name: &str, under: &str| var(name).unwrap_or_else(|| home.join(under));
    let mut places = Vec::new();
    let mut add = |app, place| places.push((app, place));
    let hugging_face = |cache: PathBuf| {
        var("HF_HUB_CACHE")
            .or_else(|| var("HF_HOME").map(|home| home.join("hub")))
            .unwrap_or_else(|| cache.join("huggingface/hub"))
    };
    // Roaming settings, local data and caches: one folder each on Linux.
    let (roaming, local, cache) = if windows {
        (
            or("APPDATA", "AppData/Roaming"),
            or("LOCALAPPDATA", "AppData/Local"),
            home.join(".cache"),
        )
    } else {
        let data = or("XDG_DATA_HOME", ".local/share");
        (data.clone(), data, or("XDG_CACHE_HOME", ".cache"))
    };
    let ours = if windows { &local } else { &cache };
    add("Highdive", Folder(ours.join("highdive/whisper")));
    add("Highdive", Folder(ours.join("highdive/gguf")));
    add("Handy", Folder(roaming.join("com.pais.handy/models")));
    let mut buzz = vec![if windows {
        local.join("Buzz/Buzz/Cache/models")
    } else {
        cache.join("Buzz/models")
    }];
    if !windows {
        buzz.push(home.join(".var/app/io.github.chidiwilliams.Buzz/cache/Buzz/models"));
        buzz.push(home.join("snap/buzz/common/.cache/Buzz/models"));
    }
    for models in buzz {
        add("Buzz", Folder(models.join("custom")));
        add("Buzz", Hub(models.clone()));
        add("Buzz", Folder(models));
    }
    add("Vibe", Folder(local.join("github.com.thewh1teagle.vibe")));
    add(
        "OpenWhispr",
        Folder(cache.join("openwhispr/whisper-models")),
    );
    add(
        "Whispering",
        Folder(roaming.join("com.bradenwong.whispering/models/whisper")),
    );
    if !windows {
        add("Voxtype", Folder(local.join("voxtype/models")));
        add(
            "Vocalinux",
            Folder(local.join("vocalinux/models/whispercpp")),
        );
        add("hyprwhspr", Folder(local.join("pywhispercpp/models")));
        add(
            "Speech Note",
            Folder(cache.join("net.mkiol/dsnote/speech-models")),
        );
        add(
            "Speech Note",
            Folder(home.join(".var/app/net.mkiol.SpeechNote/cache/net.mkiol/dsnote/speech-models")),
        );
    }
    add("Hugging Face", Hub(hugging_face(cache)));
    let downloads = var("XDG_DOWNLOAD_DIR")
        .filter(|_| !windows)
        .or_else(|| {
            (!windows)
                .then(|| user_dir(&home, var("XDG_CONFIG_HOME")))
                .flatten()
        })
        .unwrap_or_else(|| home.join("Downloads"));
    // Someone without a Downloads folder may name the home folder itself.
    if downloads != home {
        add("Downloads", Folder(downloads));
    }
    places
}

/// The Downloads folder the desktop names, which may be translated.
fn user_dir(home: &Path, config: Option<PathBuf>) -> Option<PathBuf> {
    let file = config
        .unwrap_or_else(|| home.join(".config"))
        .join("user-dirs.dirs");
    if !fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() < 65_536) {
        return None;
    }
    let text = fs::read_to_string(file).ok()?;
    let value = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(value.into()).filter(|p: &PathBuf| p.is_absolute()),
    }
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .take(ENTRIES)
        .flatten()
        .map(|entry| entry.path())
}

/// Every model in the known folders, each file once.
pub fn look() -> Vec<Found> {
    let mut places = places(cfg!(windows), &|name| {
        std::env::var_os(name).map(PathBuf::from)
    });
    // Packaged whisper.cpp models.
    if cfg!(target_os = "linux") {
        places.extend(
            entries(Path::new("/usr/share"))
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("whisper.cpp-model-"))
                })
                .map(|p| ("System package", Place::Folder(p))),
        );
    }
    look_in(places)
}

fn look_in(places: Vec<(&'static str, Place)>) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (app, place) in places {
        match place {
            Place::Folder(folder) => {
                for file in entries(&folder) {
                    add(&mut found, &mut seen, app, file, None);
                }
            }
            Place::Hub(hub) => {
                let Ok(root) = hub.canonicalize() else {
                    continue;
                };
                for repository in entries(&hub) {
                    let Some(name) = repository.file_name().map(|n| n.to_string_lossy()) else {
                        continue;
                    };
                    if !name.starts_with("models--") {
                        continue;
                    }
                    // Handy keeps what it downloads in the shared hub.
                    let app = if name.starts_with("models--handy-computer--") {
                        "Handy"
                    } else {
                        app
                    };
                    for snapshot in entries(&repository.join("snapshots")) {
                        for file in entries(&snapshot) {
                            add(&mut found, &mut seen, app, file, Some(&root));
                        }
                    }
                }
            }
        }
    }
    found
}

/// Keep `file` when it is a model. `within`: where a link in a hub must stay.
fn add(
    found: &mut Vec<Found>,
    seen: &mut HashSet<PathBuf>,
    app: &'static str,
    file: PathBuf,
    within: Option<&Path>,
) {
    let model = file.extension().is_some_and(|x| {
        ["bin", "ggml", "gguf"]
            .iter()
            .any(|known| x.eq_ignore_ascii_case(known))
    });
    if found.len() >= MOST || !model {
        return;
    }
    let Ok(real) = file.canonicalize() else {
        return;
    };
    if within.is_some_and(|root| !real.starts_with(root)) {
        return;
    }
    let Ok(meta) = fs::metadata(&real) else {
        return;
    };
    if !meta.is_file() || meta.len() < SMALLEST || seen.contains(&real) {
        return;
    }
    if let Some(header) = identify(&real) {
        seen.insert(real);
        found.push(Found {
            // The app's own name for it, which outlives an update of the file behind the link.
            path: file,
            app,
            bytes: meta.len(),
            header,
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The first 48 bytes of a whisper.cpp or Parakeet ggml file.
    pub(crate) fn ggml(
        vocabulary: u32,
        audio: u32,
        state: u32,
        layers: u32,
        text_layers: u32,
    ) -> Vec<u8> {
        let mut out = b"lmgg".to_vec();
        for value in [
            vocabulary,
            audio,
            state,
            8,
            layers,
            448,
            state,
            8,
            text_layers,
            80,
            1,
        ] {
            out.extend(value.to_le_bytes());
        }
        out
    }

    /// A GGUF header with these string values, the languages, and then `extra` as a last key.
    pub(crate) fn gguf_file(strings: &[(&str, &str)], languages: &[&str], extra: &str) -> Vec<u8> {
        let text = |out: &mut Vec<u8>, s: &str| {
            out.extend((s.len() as u64).to_le_bytes());
            out.extend(s.as_bytes());
        };
        let mut out = b"GGUF".to_vec();
        out.extend(3u32.to_le_bytes());
        out.extend(0u64.to_le_bytes());
        out.extend((strings.len() as u64 + 3).to_le_bytes());
        for (key, value) in strings {
            text(&mut out, key);
            out.extend(STRING.to_le_bytes());
            text(&mut out, value);
        }
        text(&mut out, "general.file_type");
        out.extend(4u32.to_le_bytes());
        out.extend(7u32.to_le_bytes());
        text(&mut out, "general.languages");
        out.extend(ARRAY.to_le_bytes());
        out.extend(STRING.to_le_bytes());
        out.extend((languages.len() as u64).to_le_bytes());
        for language in languages {
            text(&mut out, language);
        }
        text(&mut out, extra);
        out.extend(STRING.to_le_bytes());
        text(&mut out, "tdt-0.6b-v3");
        out
    }

    fn parakeet() -> Vec<u8> {
        gguf_file(
            &[
                ("general.architecture", "parakeet"),
                ("general.name", "Parakeet TDT 0.6B v3"),
            ],
            &["en", "de"],
            "stt.variant",
        )
    }

    /// A file of `bytes` that looks as large as a model, without taking the disk for it.
    fn model(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(SMALLEST + 1)
            .unwrap();
    }

    fn listed(windows: bool, home: &Path) -> Vec<(String, &'static str, String)> {
        let var = |name: &str| {
            (name == if windows { "USERPROFILE" } else { "HOME" }).then(|| home.to_owned())
        };
        let mut all: Vec<_> = look_in(places(windows, &var))
            .into_iter()
            .map(|f| {
                let file = f.path.file_name().unwrap().to_string_lossy().into_owned();
                (file, f.app, f.header.name)
            })
            .collect();
        all.sort();
        all
    }

    #[test]
    fn headers_name_the_model_and_refuse_what_no_engine_here_loads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("m");
        let is = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            identify(&file).map(|h| (h.name, h.gguf, h.languages.join(" ")))
        };
        let some =
            |name: &str, gguf, languages: &str| Some((name.to_owned(), gguf, languages.to_owned()));
        assert_eq!(
            is(&ggml(51865, 1500, 512, 6, 6)),
            some("Whisper Base", false, "")
        );
        assert_eq!(
            is(&ggml(51864, 1500, 768, 12, 12)),
            some("Whisper Small (English only)", false, "en")
        );
        assert_eq!(
            is(&ggml(51866, 1500, 1280, 32, 4)),
            some("Whisper Large v3 Turbo", false, "")
        );
        // Parakeet's ggml file has the same magic and no engine here.
        assert_eq!(is(&ggml(8192, 5000, 1024, 24, 1)), None);
        assert_eq!(is(&parakeet()), some("Parakeet TDT 0.6B v3", true, "en de"));
        assert_eq!(
            is(&gguf_file(
                &[("general.architecture", "whisper")],
                &[],
                "stt.variant"
            )),
            some("Whisper", true, "")
        );
        // A language model, and the family Highdive gave up.
        assert_eq!(
            is(&gguf_file(
                &[("general.architecture", "llama")],
                &[],
                "llama.context"
            )),
            None
        );
        assert_eq!(
            is(&gguf_file(
                &[("general.architecture", "moonshine")],
                &[],
                "stt.variant"
            )),
            None
        );
        for short in [&b""[..], b"lmgg", b"GGUF", b"GGUF\x03\0\0\0", b"notes"] {
            assert_eq!(is(short), None, "{short:?}");
        }
        // A length that runs past the end.
        let mut lying = parakeet();
        lying[24..32].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(is(&lying), None);
        assert_eq!(identify(&dir.path().join("missing")), None);
        assert_eq!(identify(dir.path()), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_fake_home_lists_each_model_once_under_the_app_that_keeps_it() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let at = |path: &str| home.join(path);
        let base = ggml(51865, 1500, 512, 6, 6);
        model(
            &at(".local/share/github.com.thewh1teagle.vibe/ggml-base.bin"),
            &base,
        );
        model(
            &at(".local/share/com.pais.handy/models/ggml-small.bin"),
            &ggml(51865, 1500, 768, 12, 12),
        );
        model(
            &at(".local/share/com.pais.handy/models/ggml-parakeet.bin"),
            &ggml(8192, 5000, 1024, 24, 1),
        );
        model(&at(".config/unlisted/ggml-base.bin"), &base);
        model(&at(".local/share/voxtype/models/notes.txt"), &base);
        // Too small to be a model.
        fs::create_dir_all(at(".cache/openwhispr/whisper-models")).unwrap();
        fs::write(at(".cache/openwhispr/whisper-models/ggml-tiny.bin"), &base).unwrap();
        // A pipe must not be opened.
        assert!(
            std::process::Command::new("mkfifo")
                .arg(at(".cache/openwhispr/whisper-models/pipe.bin"))
                .status()
                .unwrap()
                .success()
        );
        // A hub: a link into blobs counts, one that leaves the hub does not.
        let hub = at(".cache/huggingface/hub");
        let repository = hub.join("models--handy-computer--parakeet-gguf");
        model(&repository.join("blobs/abc"), &parakeet());
        let snapshot = repository.join("snapshots/1");
        fs::create_dir_all(&snapshot).unwrap();
        symlink("../../blobs/abc", snapshot.join("parakeet.gguf")).unwrap();
        model(&dir.path().join("outside"), &parakeet());
        symlink(dir.path().join("outside"), snapshot.join("outside.gguf")).unwrap();
        // The same file through a second folder, and a folder that is itself a link to another disk.
        model(
            &dir.path().join("disk/ggml-medium.bin"),
            &ggml(51865, 1500, 1024, 24, 24),
        );
        fs::create_dir_all(at(".local/share/vocalinux/models")).unwrap();
        symlink(
            dir.path().join("disk"),
            at(".local/share/vocalinux/models/whispercpp"),
        )
        .unwrap();
        fs::create_dir_all(at("Downloads")).unwrap();
        symlink(
            dir.path().join("disk/ggml-medium.bin"),
            at("Downloads/copy.bin"),
        )
        .unwrap();
        let all = listed(false, &home);
        let want = |file: &str, app, name: &str| (file.to_owned(), app, name.to_owned());
        assert_eq!(
            all,
            [
                want("ggml-base.bin", "Vibe", "Whisper Base"),
                want("ggml-medium.bin", "Vocalinux", "Whisper Medium"),
                want("ggml-small.bin", "Handy", "Whisper Small"),
                want("parakeet.gguf", "Handy", "Parakeet TDT 0.6B v3"),
            ]
        );
        assert_eq!(listed(false, &dir.path().join("nobody")), []);
    }

    #[test]
    fn windows_has_its_own_folders_and_a_named_downloads_folder_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let base = ggml(51865, 1500, 512, 6, 6);
        model(
            &home.join("AppData/Local/github.com.thewh1teagle.vibe/vibe.bin"),
            &base,
        );
        model(
            &home.join("AppData/Roaming/com.pais.handy/models/handy.bin"),
            &base,
        );
        model(&home.join("Downloads/saved.bin"), &base);
        let names: Vec<_> = listed(true, &home)
            .into_iter()
            .map(|(f, app, _)| (f, app))
            .collect();
        assert_eq!(
            names,
            [
                ("handy.bin".into(), "Handy"),
                ("saved.bin".into(), "Downloads"),
                ("vibe.bin".into(), "Vibe")
            ]
        );
        fs::create_dir_all(home.join(".config")).unwrap();
        fs::write(
            home.join(".config/user-dirs.dirs"),
            "XDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n",
        )
        .unwrap();
        assert_eq!(user_dir(&home, None), Some(home.join("Téléchargements")));
    }
}
