//! `highdive setup voice|whisper|ocr`: the only commands that fetch model files, and the ones that
//! look for speech models already here and try one.
use highdive_core::language::{self, Language};
use highdive_voice::{
    Recognizer, Result,
    found::{self, Found},
    models, transcribe, whisper,
};
use std::{path::Path, time::Duration};

fn chosen(code: Option<&str>) -> Result<&'static Language> {
    let code = match code {
        Some(code) => code.to_owned(),
        None => highdive_core::voice_settings()?.language().code,
    };
    language::find(&code).ok_or_else(|| {
        let known: Vec<_> = language::languages().iter().map(|l| l.code).collect();
        format!(
            "unknown language '{code}'; choose one of {}",
            known.join(", ")
        )
        .into()
    })
}

/// Progress for the terminal, or one JSON object per line for the settings page (`--json-progress`).
pub(crate) fn reporter(json: bool) -> impl FnMut(&str, u64, u64) {
    let (mut file, mut percent) = (String::new(), u64::MAX);
    move |name, done, total| {
        let new_file = name != file;
        if new_file {
            file = name.to_owned();
        }
        let now = (done * 100).checked_div(total).unwrap_or(100);
        if json && (new_file || now != percent) {
            println!(r#"{{"done":{done},"total":{total}}}"#);
        } else if !json && new_file {
            eprintln!("downloading {name}");
        }
        percent = now;
    }
}

/// `setup voice download <parakeet|engine|tts> [language]`. A speech model also brings the
/// transcribe.cpp library when that is missing; `engine` fetches only the library.
pub fn download(what: &str, language: Option<&str>, json: bool) -> Result<()> {
    let n = match what {
        "parakeet" | "engine" => transcribe::download(what == "parakeet", &mut reporter(json))?,
        "tts" => {
            let l = chosen(language)?;
            if !json {
                println!("{} ({})", l.name, l.code);
            }
            models::download_voice(l.code, &mut reporter(json))?
        }
        _ => return Err("setup voice download takes parakeet, engine or tts".into()),
    };
    if !json {
        println!("{n} file(s) downloaded and checked against their SHA-256");
    }
    Ok(())
}

/// A short command that takes longer than this to read makes speaking slower than typing it: with
/// the pause that ends a sentence, the answer would start 4 seconds after the last word.
const SLOW: Duration = Duration::from_secs(3);
/// A model that has not answered by then never will, as far as anyone waits.
const GIVE_UP: Duration = Duration::from_secs(120);

/// `setup voice try <whisper|gguf> <model>`, and `setup voice` for the chosen one: load it and read
/// one short English clip that comes with Highdive. A process of its own, so that a crash in a speech
/// library takes nothing else with it.
pub fn try_model(chosen: Option<(&str, &str)>) -> Result<()> {
    let settings = highdive_core::voice_settings()?;
    let language = settings.language().code;
    std::thread::spawn(|| {
        std::thread::sleep(GIVE_UP);
        eprintln!("highdive: the model did not answer within 2 minutes");
        std::process::exit(1);
    });
    let mut engine = match chosen {
        Some((kind, model)) => Recognizer::local(kind, model, model, &language)?,
        None => Recognizer::local(
            &settings.model,
            &settings.whisper_model,
            &settings.gguf_model,
            &language,
        )?,
    };
    let took = engine.try_clip()?;
    let seconds = took.as_secs_f32();
    if took > SLOW {
        return Err(format!(
            "This model is slow on this computer: a short sentence took {seconds:.0} s"
        )
        .into());
    }
    println!("the model works: a short sentence took {seconds:.1} s");
    Ok(())
}

fn avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    return std::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// The one model to offer someone who has none.
fn suggested(l: &Language) -> serde_json::Value {
    use serde_json::json;
    if l.parakeet && transcribe::available() {
        let here = models::parakeet_installed();
        let bytes = if here { 0 } else { models::PARAKEET_SIZE } + transcribe::size();
        return json!({
            "id": "parakeet",
            "name": "Parakeet",
            "bytes": bytes,
            "installed": bytes == 0,
            "path": models::parakeet_path().ok(),
        });
    }
    let size = if avx2() { "small" } else { "base" };
    let here = models::whisper_installed(size);
    let bytes = if here { 0 } else { models::whisper_size(size) } + whisper::program_size();
    json!({
        "id": size,
        "name": format!("Whisper {size}"),
        "bytes": bytes,
        "installed": here && whisper::program().is_ok(),
        "path": size,
    })
}

/// Which of the models on this computer to name first.
fn rank(found: &Found, language: &str, avx2: bool) -> (bool, u8) {
    let name = found.header.name.to_lowercase();
    let size = |size: &str| name.starts_with(&format!("whisper {size}"));
    let (first, second) = if avx2 {
        ("small", "base")
    } else {
        ("base", "small")
    };
    let kind = if name.contains("parakeet") {
        0
    } else if size(first) {
        1
    } else if size(second) {
        2
    } else if size("tiny") {
        3
    } else if size("large v3 turbo") {
        4
    } else if size("medium") {
        5
    } else {
        6
    };
    (!found.header.knows(language), kind)
}

/// `setup voice found [--json]`: the speech models apps keep on this computer, best first.
pub fn found(json: bool) -> Result<()> {
    use serde_json::json;
    let language = highdive_core::voice_settings()?.language().code;
    let mut models = found::look();
    models.retain(|m| !m.header.gguf || transcribe::available());
    models.sort_by_cached_key(|m| rank(m, &language, avx2()));
    if json {
        let rows: Vec<_> = models
            .iter()
            .map(|m| {
                json!({
                    "path": m.path,
                    "name": m.header.name,
                    "app": m.app,
                    "gguf": m.header.gguf,
                    "bytes": m.bytes,
                    // What using it still needs: the program that runs this kind of file.
                    "engine_bytes": if m.header.gguf { transcribe::size() } else { whisper::program_size() },
                    "knows": m.header.knows(&language),
                })
            })
            .collect();
        println!("{}", json!({ "found": rows }));
        return Ok(());
    }
    if models.is_empty() {
        println!("no speech model found in the folders of other apps");
    }
    for m in models {
        println!("{} ({}): {}", m.header.name, m.app, m.path.display());
    }
    Ok(())
}

/// `setup whisper download <size>`: the model, and whisper.cpp itself when none is found.
pub fn whisper_download(size: &str, json: bool) -> Result<()> {
    let n = whisper::download(size, &mut reporter(json))?;
    if !json {
        println!("{n} file(s) downloaded and checked against their SHA-256");
    }
    Ok(())
}

pub fn ocr(language: Option<&str>, json: bool) -> Result<()> {
    let l = chosen(language)?;
    let ids: Vec<_> = [l.tesseract, "eng"].into_iter().collect();
    let ids = if l.tesseract == "eng" {
        &ids[..1]
    } else {
        &ids[..]
    };
    if !json {
        println!("{} ({})", l.name, l.tesseract);
    }
    let n = models::download_ocr(ids, &mut reporter(json))?;
    if !json {
        println!("{n} file(s) downloaded and checked against their SHA-256");
    }
    // Linux names its package; Windows users have nothing that would tell them.
    #[cfg(windows)]
    if !tesseract_runs() {
        return Err("the data is downloaded, but Tesseract, the program that reads it, is not installed. Install it with `winget install UB-Mannheim.TesseractOCR` or from https://github.com/tesseract-ocr/tesseract/releases".into());
    }
    Ok(())
}

#[cfg(windows)]
fn tesseract_runs() -> bool {
    use std::{os::windows::process::CommandExt, process::Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(models::tesseract())
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub fn languages(json: bool) -> Result<()> {
    use serde_json::json;
    let settings = highdive_core::voice_settings()?;
    let now = settings.language();
    let language = language::find(&now.code).ok_or("unknown language")?;
    let voices = models::tts_languages();
    let pinned = models::ocr_pinned();
    let rows: Vec<_> = language::languages()
        .iter()
        .map(|l| {
            json!({
                "code": l.code,
                "name": l.name,
                "native": l.native,
                "voice": {"published": voices.contains(&l.code), "installed": models::tts_installed(l.code), "bytes": models::voice_size(l.code)},
                "ocr": {"id": l.tesseract, "pinned": pinned.contains(&l.tesseract), "installed": models::ocr_ready(l.tesseract), "bytes": ocr_bytes(l.tesseract)},
                "reflexes": l.code == "en" || highdive_core::commands::has_reflexes(l.code),
            })
        })
        .collect();
    let report = json!({
        "setting": settings.language_setting,
        "language": now.code,
        "auto": now.auto,
        "unserved": now.unserved,
        "languages": rows,
        "whisper": whisper_report(&settings.whisper_model, &now.code),
        "local": {
            "suggested": suggested(language),
            "gguf": gguf_report(&settings.gguf_model, &now.code),
            "retired": matches!(settings.model.as_str(), "tiny" | "small" | "medium"),
        },
        "speaker_missing": speaker_missing(),
    });
    if json {
        println!("{report}");
        return Ok(());
    }
    println!(
        "voice language: {} ({}){}",
        now.code,
        if now.auto { "automatic" } else { "chosen" },
        now.unserved
            .map(|s| format!(", Highdive does not know the system language {s}"))
            .unwrap_or_default()
    );
    println!("code  language      voice  ocr  reflexes");
    for r in report["languages"].as_array().into_iter().flatten() {
        let mark = |ok: bool, done: bool| match (ok, done) {
            (_, true) => "yes",
            (true, false) => "setup",
            _ => "-",
        };
        println!(
            "{:<5} {:<13} {:<6} {:<4} {}",
            r["code"].as_str().unwrap_or(""),
            r["name"].as_str().unwrap_or(""),
            mark(
                r["voice"]["published"] == true,
                r["voice"]["installed"] == true
            ),
            mark(r["ocr"]["pinned"] == true, r["ocr"]["installed"] == true),
            if r["reflexes"] == true {
                "yes"
            } else {
                "English"
            },
        );
    }
    Ok(())
}

/// The `gguf_model` file: its name, and why it cannot be used.
fn gguf_report(model: &str, language: &str) -> serde_json::Value {
    let path = Path::new(model);
    let checked = (!model.is_empty()).then(|| transcribe::check_model(path));
    let (name, error) = match checked {
        Some(Ok(header)) => {
            let error = (!header.knows(language))
                .then(|| "this model does not know your language. Choose another model".to_owned());
            (Some(header.name), error)
        }
        Some(Err(e)) => (None, Some(e.to_string())),
        None => (None, None),
    };
    serde_json::json!({
        "model": model,
        "name": name,
        "file": path.file_name().map(|n| n.to_string_lossy()),
        "error": error,
        "gone": !model.is_empty() && !path.exists(),
        "engine_bytes": transcribe::size(),
    })
}

fn ocr_bytes(id: &str) -> u64 {
    let ids: &[&str] = if id == "eng" { &["eng"] } else { &[id, "eng"] };
    ids.iter()
        .filter(|id| !models::ocr_installed(id))
        .map(|id| models::ocr_size(id))
        .sum()
}

fn whisper_report(model: &str, language: &str) -> serde_json::Value {
    use serde_json::json;
    let program = whisper::program();
    let sizes: Vec<_> = highdive_core::WHISPER_SIZES
        .iter()
        .map(|size| {
            let here = models::whisper_installed(size);
            // The program is wanted by every size, so it is part of what a size still needs.
            let fetch = if here { 0 } else { models::whisper_size(size) };
            json!({
                "size": size,
                "installed": here && program.is_ok(),
                "bytes": fetch + whisper::program_size(),
            })
        })
        .collect();
    let error = whisper::check_model(model, language)
        .err()
        .map(|e| e.to_string());
    let program = json!({
        "bytes": whisper::program_size(),
        "error": program.err().map(|e| e.to_string()),
    });
    json!({"model": model, "sizes": sizes, "program": program, "error": error})
}

/// The program spoken replies need and lack.
#[cfg(target_os = "linux")]
fn speaker_missing() -> Option<&'static str> {
    highdive_voice::speech::missing_program()
}

/// Windows plays sound itself.
#[cfg(windows)]
fn speaker_missing() -> Option<&'static str> {
    None
}
