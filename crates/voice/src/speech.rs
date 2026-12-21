//! Local synthesis. Only setup can fetch voices. Text goes over stdin, never argv.
use std::{
    io::{self, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

trait Tts {
    fn synthesize(&self, text: &str, language: &str) -> io::Result<(Process, u32)>;
}

struct Piper;
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The voice's own sample rate, from the `audio.sample_rate` of its `.onnx.json`.
fn sample_rate(model: &std::path::Path) -> Option<u32> {
    let mut config = model.as_os_str().to_owned();
    config.push(".json");
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(config).ok()?).ok()?;
    u32::try_from(json["audio"]["sample_rate"].as_u64()?).ok()
}

impl Tts for Piper {
    fn synthesize(&self, text: &str, language: &str) -> io::Result<(Process, u32)> {
        let model = crate::models::piper_model(language).ok_or(io::ErrorKind::NotFound)?;
        let rate = sample_rate(&model).ok_or(io::ErrorKind::InvalidData)?;
        let mut process = Process(
            Command::new("piper")
                .arg("-m")
                .arg(model)
                .arg("--output-raw")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        process
            .0
            .stdin
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(text.as_bytes())?;
        Ok((process, rate))
    }
}

fn play(
    mut source: Process,
    mut player: Command,
    cancelled: &dyn Fn() -> bool,
    started: &dyn Fn(),
) -> io::Result<()> {
    if cancelled() {
        return Ok(());
    }
    let audio = source.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut sink = Process(player.stdin(audio).stderr(Stdio::null()).spawn()?);
    started();
    let deadline = Instant::now() + Duration::from_secs(90);
    while !cancelled() && Instant::now() < deadline && sink.0.try_wait()?.is_none() {
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// The writing system a voice reads and a text is in: a Latin voice reading Arabic letters, or the
/// reverse, produces silence or noise, which is worse than staying quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Arabic,
    Devanagari,
    Cjk,
    Hangul,
}

fn script_of(c: char) -> Option<Script> {
    match c {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' => {
            Some(Script::Latin)
        }
        '\u{400}'..='\u{52f}' => Some(Script::Cyrillic),
        '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' => Some(Script::Arabic),
        '\u{900}'..='\u{97f}' => Some(Script::Devanagari),
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' => Some(Script::Cjk),
        '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' => Some(Script::Hangul),
        _ => None,
    }
}

/// The script most of the letters of `text` are in.
fn dominant(text: &str) -> Option<Script> {
    let mut count = [0usize; 6];
    for s in text.chars().filter_map(script_of) {
        count[s as usize] += 1;
    }
    let all = [
        Script::Latin,
        Script::Cyrillic,
        Script::Arabic,
        Script::Devanagari,
        Script::Cjk,
        Script::Hangul,
    ];
    all.into_iter()
        .zip(count)
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map(|(s, _)| s)
}

fn script_for(language: &str) -> Script {
    match language {
        "ru" | "uk" => Script::Cyrillic,
        "ar" => Script::Arabic,
        "hi" => Script::Devanagari,
        "ja" | "zh" => Script::Cjk,
        "ko" => Script::Hangul,
        _ => Script::Latin,
    }
}

/// The voice that can read `text`: the language's own when the text is in its script, English for
/// Latin text under a voice of another script, else none.
fn voice_language<'a>(text: &str, language: &'a str) -> Option<&'a str> {
    match dominant(text) {
        None => Some(language),
        Some(s) if s == script_for(language) => Some(language),
        Some(Script::Latin) => Some("en"),
        Some(_) => None,
    }
}

/// Say `text` with the voice installed for `language`; quiet when there is none, or when the text
/// is in a script that voice cannot read.
pub fn reply(text: &str, language: &str, cancelled: &dyn Fn() -> bool, started: &dyn Fn()) {
    if text.trim().is_empty() {
        return;
    }
    let Some(language) = voice_language(text, language) else {
        return;
    };
    if let Ok((source, rate)) = Piper.synthesize(text, language) {
        let mut player = Command::new("aplay");
        player.args(["-q", "-t", "raw", "-f", "S16_LE", "-r"]);
        player.arg(rate.to_string()).args(["-c", "1"]);
        let _ = play(source, player, cancelled, started);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn barge_in_reaps_both_children() {
        let source = Process(
            Command::new("sleep")
                .arg("30")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut player = Command::new("sleep");
        player.arg("30");
        let start = std::cell::Cell::new(None);
        play(
            source,
            player,
            &|| {
                start
                    .get()
                    .is_some_and(|t: Instant| t.elapsed() >= Duration::from_millis(25))
            },
            &|| start.set(Some(Instant::now())),
        )
        .unwrap();
        let elapsed = start.get().unwrap().elapsed() - Duration::from_millis(25);
        eprintln!("barge-in to reaped {elapsed:?}");
        assert!(elapsed < Duration::from_millis(200));
    }

    #[test]
    fn a_voice_only_reads_its_own_script() {
        for (text, language, want) in [
            ("Yes, I hear you.", "en", Some("en")),
            ("Sí, te escucho.", "es", Some("es")),
            ("Ja, ich höre dich.", "de", Some("de")),
            ("نعم، أسمعك", "ar", Some("ar")),
            ("はい、聞こえます", "ja", Some("ja")),
            ("12345", "ar", Some("ar")),
            // Latin text under a voice of another script is read by the English voice.
            ("Done. Opened the file.", "ar", Some("en")),
            ("Done.", "ja", Some("en")),
            // Text a voice cannot read stays silent rather than being read as noise.
            ("نعم، أسمعك", "en", None),
            ("はい", "es", None),
            ("Готово", "ar", None),
        ] {
            assert_eq!(
                voice_language(text, language),
                want,
                "{text} under {language}"
            );
        }
    }

    #[test]
    fn the_rate_comes_from_the_voice_file() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("v.onnx");
        assert_eq!(sample_rate(&model), None);
        std::fs::write(
            dir.path().join("v.onnx.json"),
            r#"{"audio":{"sample_rate":22050}}"#,
        )
        .unwrap();
        assert_eq!(sample_rate(&model), Some(22050));
        std::fs::write(dir.path().join("v.onnx.json"), "{").unwrap();
        assert_eq!(sample_rate(&model), None);
    }

    #[test]
    #[ignore = "requires Piper and the verified voice, no audio device"]
    fn english_pcm() {
        use std::io::Read;
        let (mut source, rate) = Piper.synthesize("Yes, I hear you.", "en").unwrap();
        let mut audio = Vec::new();
        source
            .0
            .stdout
            .take()
            .unwrap()
            .read_to_end(&mut audio)
            .unwrap();
        assert!(source.0.wait().unwrap().success());
        assert!(audio.len() > 3200 && audio.iter().any(|b| *b != 0));
        eprintln!("{} PCM bytes at {rate} Hz", audio.len());
    }
}
