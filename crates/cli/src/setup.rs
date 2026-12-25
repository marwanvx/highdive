//! `highdive setup voice|whisper|ocr|library`: the only commands that fetch model files. Each takes the
//! language to fetch for, else the voice language in effect.
use highdive_core::language::{self, Language};
use highdive_voice::{Result, library, models};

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
fn reporter(json: bool) -> impl FnMut(&str, u64, u64) {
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

/// `setup voice download <tiny|small|medium|tts> [language]`. A speech model also brings the
/// Moonshine library when that is missing.
pub fn download(model: &str, language: Option<&str>, json: bool) -> Result<()> {
    let l = chosen(language)?;
    if !json {
        println!("{} ({})", l.name, l.code);
    }
    let mut report = reporter(json);
    let speech = models::size(model, l.code);
    // Progress runs over both downloads as one.
    let mut rest = speech;
    if model != "tts" && speech > 0 && !library::installed() {
        let both = library::size() + speech;
        library::download(&mut |name, done, total| report(name, both - rest - total + done, both))?;
        rest = 0;
    }
    let both = if rest == 0 {
        library::size() + speech
    } else {
        speech
    };
    let n = models::download(model, l.code, &mut |name, done, total| {
        report(name, both - total + done, both)
    })?;
    if !json {
        println!("{n} file(s) downloaded and checked against their SHA-256");
    }
    Ok(())
}

/// `setup whisper download <size>`: the model, and whisper.cpp itself when none is found.
pub fn whisper(size: &str, json: bool) -> Result<()> {
    let n = highdive_voice::whisper::download(size, &mut reporter(json))?;
    if !json {
        println!("{n} file(s) downloaded and checked against their SHA-256");
    }
    Ok(())
}

/// `setup ocr download [language]`: the language and English.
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

/// `setup library`: the Moonshine library for this CPU.
pub fn library(json: bool) -> Result<()> {
    let path = library::download(&mut reporter(json))?;
    if !json {
        println!("installed {}", path.display());
    }
    Ok(())
}

/// `setup voice languages [--json]`: what each language has, and what is installed.
pub fn languages(json: bool) -> Result<()> {
    use serde_json::json;
    let settings = highdive_core::voice_settings()?;
    let now = settings.language();
    let (stt, voices) = (models::moonshine_languages(), models::tts_languages());
    let pinned = models::ocr_pinned();
    let engine = if library::installed() {
        0
    } else {
        library::size()
    };
    let rows: Vec<_> = language::languages()
        .iter()
        .map(|l| {
            let sizes: Vec<_> = models::moonshine_sizes(l.code)
                .into_iter()
                .map(|size| {
                    let ready = highdive_voice::Recognizer::has_model(size, l.code).unwrap_or(false);
                    json!({"size": size, "installed": ready, "bytes": models::size(size, l.code) + engine})
                })
                .collect();
            json!({
                "code": l.code,
                "name": l.name,
                "native": l.native,
                "moonshine": stt.contains(&l.code) && !sizes.is_empty(),
                "sizes": sizes,
                // Whisper is multilingual, with a model the user supplies. Flux is English only.
                "whisper": true,
                "flux": l.code == "en",
                "voice": {"published": voices.contains(&l.code), "installed": models::tts_installed(l.code), "bytes": models::size("tts", l.code)},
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
            .map(|s| format!(", system language {s} has no local speech model"))
            .unwrap_or_default()
    );
    println!("code  language      speech models (installed *)   voice  ocr  reflexes");
    for r in report["languages"].as_array().into_iter().flatten() {
        let sizes: Vec<_> = r["sizes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                format!(
                    "{}{}",
                    s["size"].as_str().unwrap_or(""),
                    if s["installed"] == true { "*" } else { "" }
                )
            })
            .collect();
        let mark = |ok: bool, done: bool| match (ok, done) {
            (_, true) => "yes",
            (true, false) => "setup",
            _ => "-",
        };
        println!(
            "{:<5} {:<13} {:<29} {:<6} {:<4} {}",
            r["code"].as_str().unwrap_or(""),
            r["name"].as_str().unwrap_or(""),
            if sizes.is_empty() {
                "whisper only".into()
            } else {
                sizes.join(" ")
            },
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

/// What `setup ocr download` would fetch for this language, English included.
fn ocr_bytes(id: &str) -> u64 {
    let ids: &[&str] = if id == "eng" { &["eng"] } else { &[id, "eng"] };
    ids.iter()
        .filter(|id| !models::ocr_installed(id))
        .map(|id| models::ocr_size(id))
        .sum()
}

/// The Whisper sizes, what each still needs, and why the saved choice cannot be used.
fn whisper_report(model: &str, language: &str) -> serde_json::Value {
    use highdive_voice::whisper;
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
