//! Whisper through whisper.cpp's `whisper-cli`: where the program and the model come from, and
//! the recognizer that runs it. Setup installs the official build beside a pinned model.
use crate::{Buffered, Decode, Engine, Result, Utterance, archive, found, models};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const RELEASE: &str = "b5907";

const PROGRAM: &str = if cfg!(windows) {
    "whisper-cli.exe"
} else {
    "whisper-cli"
};

/// The official build for a system and CPU architecture: file, SHA-256, size. The x86-64 ones pick
/// their CPU backend when they start, so they also run without AVX2. Linux needs glibc 2.34 and
/// libgomp; Windows needs the Visual C++ runtime.
fn build(os: &str, arch: &str) -> Option<(&'static str, &'static str, u64)> {
    match (os, arch) {
        ("windows", "x86_64") => Some((
            "whisper-bin-x64.zip",
            "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
            9_168_428,
        )),
        ("windows", "aarch64") => Some((
            "whisper-bin-win-cpu-arm64.zip",
            "4e522946827dcbc517d3cd7ee8d6cfe760e8143076924ac8513622694aa3ccfd",
            4_379_517,
        )),
        ("linux", "x86_64") => Some((
            "whisper-bin-ubuntu-x64.tar.gz",
            "a6199027fe5b4239c84171d2bca4c0ff44ec86a515494d5a39b237b212d429bd",
            10_413_708,
        )),
        ("linux", "aarch64") => Some((
            "whisper-bin-ubuntu-arm64.tar.gz",
            "da2e86ac058e1db0281167355428665b82c0d92e4506d186a3894bec55ceefef",
            4_623_550,
        )),
        _ => None,
    }
}

fn install_dir() -> Result<PathBuf> {
    Ok(highdive_core::folders::data_home()?
        .join("highdive/whisper")
        .join(RELEASE))
}

/// The `whisper-cli` to run: `HIGHDIVE_WHISPER_CLI`, else the build setup installed, else PATH.
pub fn program() -> Result<PathBuf> {
    find(
        env::var_os("HIGHDIVE_WHISPER_CLI"),
        install_dir().ok(),
        env::var_os("PATH").as_deref(),
    )
}

fn find(
    chosen: Option<OsString>,
    installed: Option<PathBuf>,
    path: Option<&OsStr>,
) -> Result<PathBuf> {
    if let Some(chosen) = chosen {
        return Some(PathBuf::from(chosen))
            .filter(|p| p.is_absolute() && p.is_file())
            .ok_or_else(|| "set HIGHDIVE_WHISPER_CLI to an absolute file path".into());
    }
    installed
        .into_iter()
        .chain(path.into_iter().flat_map(env::split_paths))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(PROGRAM))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            "whisper-cli is not installed. Press Download in Settings → Voice and microphone, or install whisper.cpp so that whisper-cli is on PATH".into()
        })
}

/// What setup still has to fetch for the program, in bytes: 0 when one is found or none is published.
pub fn program_size() -> u64 {
    match build(env::consts::OS, env::consts::ARCH) {
        Some((_, _, size)) if program().is_err() => size,
        _ => 0,
    }
}

fn model_file(setting: &str) -> Result<PathBuf> {
    match env::var_os("HIGHDIVE_WHISPER_MODEL") {
        Some(path) => Ok(path.into()),
        None => models::whisper_path(setting),
    }
}

/// Why the `whisper_model` setting cannot be used for this language, checked without running it.
pub fn check_model(setting: &str, language: &str) -> Result<()> {
    let own = Path::new(setting).is_absolute();
    let path = model_file(setting)?;
    let shown = path.display();
    let meta = fs::metadata(&path).map_err(|_| {
        if own {
            format!("there is no file at {shown}")
        } else {
            format!("the Whisper {setting} model is not downloaded yet")
        }
    })?;
    if !meta.is_file() {
        return Err(format!("{shown} is not a regular file").into());
    }
    // A Parakeet file has the same first bytes, and whisper.cpp cannot run it.
    if !matches!(found::identify(&path), Some(model) if !model.gguf) {
        return Err(format!("{shown} is not a whisper.cpp Whisper model").into());
    }
    // Said here, where Settings shows it, not when the first words are lost.
    #[cfg(windows)]
    crate::windows::ascii_file(&path)?;
    multilingual(&path, language)
}

/// Fetch the model of this size, and the official program when none is found. The size
/// `program` fetches only the latter, for someone who brings their own model.
pub fn download(size: &str, progress: &mut models::Progress) -> Result<usize> {
    let mut items = match size {
        "program" => vec![],
        size => vec![models::whisper_item(size)?],
    };
    let missing = program().is_err();
    let dir = install_dir()?;
    let mut archive = None;
    if missing && let Some((name, sha256, bytes)) = build(env::consts::OS, env::consts::ARCH) {
        let dest = dir.with_file_name(name);
        items.push(models::Item {
            name: name.into(),
            url: format!(
                "https://github.com/ggml-org/whisper.cpp/releases/download/{RELEASE}/{name}"
            ),
            dest: dest.clone(),
            sha256,
            size: bytes,
        });
        archive = Some(dest);
    }
    let fetched = models::fetch_all(items, progress)?;
    if let Some(file) = archive {
        let programs = ["whisper-cli", "whisper-cli.exe"];
        archive::install(&file, &dir, &programs, windows_member, |_| false)?;
        let _ = fs::remove_file(file);
    } else if missing {
        return Err(format!(
            "whisper.cpp publishes no build for {}: install it so that whisper-cli is on PATH",
            env::consts::ARCH
        )
        .into());
    }
    Ok(fetched)
}

/// `whisper-cli.exe` and the libraries beside it in the Windows zip's one folder, without it.
fn windows_member(name: &str) -> Option<&str> {
    let (_, file) = name.split_once(['/', '\\'])?;
    let wanted = file == "whisper-cli.exe" || file.ends_with(".dll");
    (wanted && !file.contains(['/', '\\', ':'])).then_some(file)
}

pub(super) struct Whisper {
    cli: PathBuf,
    model: PathBuf,
    /// Whisper's language code, which is the catalog's.
    language: String,
}

impl Whisper {
    pub fn load(model: &str, language: &str) -> Result<Self> {
        check_model(model, language)?;
        Ok(Self {
            cli: program()?,
            model: model_file(model)?,
            language: language.to_owned(),
        })
    }
}

/// whisper.cpp names its English-only models "ggml-base.en.bin" or "ggml-base.en-q5_1.bin"; they
/// cannot decode anything else.
fn multilingual(model: &Path, language: &str) -> Result<()> {
    if language != "en"
        && model.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.contains(".en.") || n.contains(".en-")
        })
    {
        return Err(format!(
            "this is an English-only Whisper model; use a multilingual one (without .en in its name) for '{language}'"
        )
        .into());
    }
    Ok(())
}

impl Engine for Whisper {
    fn begin(&mut self) -> Result<Box<dyn Utterance + '_>> {
        Ok(Box::new(Buffered::new(self)))
    }
}

impl Decode for Whisper {
    fn decode(&mut self, samples: &[f32]) -> Result<String> {
        if samples.len() > 16000 * 60 {
            return Err("Whisper command exceeds one minute".into());
        }
        let mut wav = Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(
            &mut wav,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for x in samples {
            writer.write_sample((x * 32768.) as i16)?;
        }
        writer.finalize()?;
        // whisper.cpp reads WAV from stdin and writes plain text to stdout.
        let mut command = Command::new(&self.cli);
        #[cfg(not(windows))]
        command.arg("-m").arg(&self.model);
        #[cfg(windows)]
        {
            let (folder, name) = crate::windows::ascii_file(&self.model)?;
            command.current_dir(folder).args(["-m", &name]);
            crate::windows::with_our_libraries(crate::windows::hidden(&mut command))?;
        }
        // The microphone has gone quiet, so the cores are free. More than four gain whisper.cpp little.
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get().min(4))
            .to_string();
        command.args(["-l", &self.language]).args([
            "-t",
            threads.as_str(),
            "-bs",
            "1",
            "-bo",
            "1",
            "-np",
            "-nt",
            "-otxt",
            "-of",
            "-",
            "-f",
            "-",
        ]);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            highdive_core::end_with_highdive(child.as_raw_handle())?;
        }
        let sent = child
            .stdin
            .take()
            .ok_or("missing Whisper stdin")?
            .write_all(wav.get_ref());
        let result = child.wait_with_output()?;
        sent?;
        if !result.status.success() {
            // STATUS_DLL_NOT_FOUND: Windows could not even start it.
            if cfg!(windows) && result.status.code() == Some(0xC000_0135_u32 as i32) {
                return Err(crate::SpeechError::Runtime.into());
            }
            return Err(format!("whisper-cli failed: {}", result.status).into());
        }
        let text = String::from_utf8_lossy(&result.stdout);
        // The same text on every system.
        Ok(text.trim().replace("\r\n", "\n"))
    }
}

#[cfg(all(test, unix))]
#[test]
fn whisper_receives_the_chosen_language_and_preserves_unicode_in_the_transcript() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("whisper-cli");
    fs::write(
        &cli,
        r#"#!/bin/sh
while [ "$#" -gt 0 ] && [ "$1" != -l ]; do shift; done
[ "$1" = -l ] && [ "$2" = es ] || exit 1
[ "$(head -c 4)" = RIFF ] || exit 1
cat >/dev/null
printf '%s\n' 'Open Café Studio'
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let mut whisper = Whisper {
        cli,
        model: dir.path().join("test-model"),
        language: "es".into(),
    };
    let mut stream = whisper.begin().unwrap();
    stream.feed(&[0.0; 256]).unwrap();
    assert_eq!(stream.finish().unwrap(), "Open Café Studio");
}

#[test]
fn an_english_only_model_is_refused_for_another_language_before_any_audio_is_decoded() {
    assert!(multilingual(Path::new("/m/ggml-base.en.bin"), "en").is_ok());
    let err = multilingual(Path::new("/m/ggml-base.en.bin"), "es")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("English-only") && err.contains("'es'"),
        "{err}"
    );
    assert!(multilingual(Path::new("/m/ggml-base.bin"), "es").is_ok());
    assert!(multilingual(Path::new("/m/ggml-large-v3.bin"), "ar").is_ok());
}

#[test]
fn the_program_is_the_override_then_the_installed_build_then_path() {
    let dir = tempfile::tempdir().unwrap();
    let make = |name: &str| {
        let folder = dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(PROGRAM), "").unwrap();
        folder
    };
    let (chosen, installed, path) = (make("chosen"), make("installed"), make("path"));
    let chosen = chosen.join(PROGRAM).into_os_string();
    let look = |chosen: Option<OsString>, installed: &Path| {
        find(chosen, Some(installed.into()), Some(path.as_os_str()))
    };
    assert_eq!(
        look(Some(chosen.clone()), &installed).unwrap(),
        PathBuf::from(chosen)
    );
    assert_eq!(look(None, &installed).unwrap(), installed.join(PROGRAM));
    assert_eq!(look(None, dir.path()).unwrap(), path.join(PROGRAM));
    // A wrong override is reported, not silently replaced.
    assert!(look(Some("/nowhere/whisper-cli".into()), &installed).is_err());
    let none = find(None, None, None).unwrap_err().to_string();
    assert!(none.contains("PATH"), "{none}");
    for os in ["linux", "windows"] {
        assert!(build(os, "x86_64").is_some() && build(os, "aarch64").is_some());
        assert!(build(os, "riscv64").is_none());
    }
}

#[cfg(test)]
fn whisper_header(vocabulary: u32) -> Vec<u8> {
    found::tests::ggml(vocabulary, 1500, 512, 6, 6)
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "uses Unix paths")]
fn an_own_model_must_be_a_ggml_file_that_speaks_the_language() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let file = dir.path().join(name);
        fs::write(&file, bytes).unwrap();
        file.display().to_string()
    };
    let good = write("ggml-mine.bin", &whisper_header(51865));
    check_model(&good, "es").unwrap();
    let error = |path: &str, language| check_model(path, language).unwrap_err().to_string();
    assert!(error("/nowhere/x.bin", "en").contains("no file"));
    assert!(error(&dir.path().display().to_string(), "en").contains("not a regular file"));
    assert!(error(&write("notes.txt", b"hello"), "en").contains("not a whisper.cpp"));
    assert!(error(&write("empty.bin", b""), "en").contains("not a whisper.cpp"));
    assert!(error(&write("cut.bin", b"lmgg"), "en").contains("not a whisper.cpp"));
    // Parakeet's file starts like Whisper's.
    let parakeet = write(
        "ggml-parakeet.bin",
        &found::tests::ggml(8192, 5000, 1024, 24, 1),
    );
    assert!(error(&parakeet, "en").contains("not a whisper.cpp"));
    let english = write("ggml-base.en-q5_1.bin", &whisper_header(51864));
    check_model(&english, "en").unwrap();
    assert!(error(&english, "es").contains("English-only"));
    for size in ["tiny", "base", "small", "medium", "large-v3-turbo"] {
        assert!(models::whisper_size(size) > 30_000_000, "{size}");
    }
    assert_eq!(models::whisper_size("huge"), 0);
}

#[test]
fn only_the_program_and_its_libraries_leave_the_windows_zip() {
    for (name, to) in [
        ("Release/whisper-cli.exe", Some("whisper-cli.exe")),
        ("Release\\ggml-cpu-x64.dll", Some("ggml-cpu-x64.dll")),
        ("Release/main.exe", None),
        ("whisper-cli.exe", None),
        ("Release/../evil.dll", None),
        ("Release/deep/evil.dll", None),
        ("Release/C:evil.dll", None),
    ] {
        assert_eq!(windows_member(name), to, "{name}");
    }
}
