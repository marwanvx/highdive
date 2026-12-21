//! `highdive setup voice|ocr|library`: the only commands that fetch model files. Each takes the
//! language to fetch for, else the voice language in effect.
use highdive_core::language::{self, Language};
use highdive_voice::{Result, library, models};

fn chosen(code: Option<&str>) -> Result<&'static Language> {
    let code = match code {
        Some(code) => code.to_owned(),
        #[cfg(target_os = "linux")]
        None => highdive_core::voice_settings()?.language().code,
        #[cfg(not(target_os = "linux"))]
        None => "en".to_owned(),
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

/// `setup voice download <tiny|small|medium|tts> [language]`
pub fn download(model: &str, language: Option<&str>) -> Result<()> {
    let l = chosen(language)?;
    println!("{} ({})", l.name, l.code);
    let n = models::download(model, l.code, |file| eprintln!("downloading {file}"))?;
    println!("{n} file(s) downloaded and checked against their SHA-256");
    Ok(())
}

/// `setup ocr download [language]`: the language and English.
pub fn ocr(language: Option<&str>) -> Result<()> {
    let l = chosen(language)?;
    let ids: Vec<_> = [l.tesseract, "eng"].into_iter().collect();
    let ids = if l.tesseract == "eng" {
        &ids[..1]
    } else {
        &ids[..]
    };
    println!("{} ({})", l.name, l.tesseract);
    let n = models::download_ocr(ids, |file| eprintln!("downloading {file}"))?;
    println!("{n} file(s) downloaded and checked against their SHA-256");
    Ok(())
}

/// `setup library`: the Moonshine library for this CPU.
pub fn library() -> Result<()> {
    let path = library::download(|file| eprintln!("downloading {file}"))?;
    println!("installed {}", path.display());
    Ok(())
}

/// `setup voice languages [--json]`: what each language has, and what is installed.
#[cfg(target_os = "linux")]
pub fn languages(json: bool) -> Result<()> {
    use serde_json::json;
    let settings = highdive_core::voice_settings()?;
    let now = settings.language();
    let (stt, voices) = (models::moonshine_languages(), models::tts_languages());
    let pinned = models::ocr_pinned();
    let rows: Vec<_> = language::languages()
        .iter()
        .map(|l| {
            let sizes: Vec<_> = models::moonshine_sizes(l.code)
                .into_iter()
                .map(|size| {
                    let ready = highdive_voice::Recognizer::has_model(size, l.code).unwrap_or(false);
                    json!({"size": size, "installed": ready})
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
                "voice": {"published": voices.contains(&l.code), "installed": models::tts_installed(l.code)},
                "ocr": {"id": l.tesseract, "pinned": pinned.contains(&l.tesseract), "installed": models::ocr_ready(l.tesseract)},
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
