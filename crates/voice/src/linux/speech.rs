//! Piper and `aplay`. Only setup can fetch voices. Text goes over stdin, never argv.
use super::voice_language;
use std::{
    io::{self, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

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

/// A Piper process that has loaded its voice, or is loading it, and waits for the text.
struct Piper {
    model: PathBuf,
    process: Process,
    rate: u32,
}

/// The one started ahead of its reply. It exits by itself if the daemon dies: its input closes.
static EARLY: Mutex<Option<Piper>> = Mutex::new(None);

fn early() -> std::sync::MutexGuard<'static, Option<Piper>> {
    EARLY.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Piper {
    fn start(model: PathBuf) -> io::Result<Self> {
        let rate = sample_rate(&model).ok_or(io::ErrorKind::InvalidData)?;
        let process = Process(
            Command::new("piper")
                .arg("-m")
                .arg(&model)
                .arg("--output-raw")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        Ok(Self {
            model,
            process,
            rate,
        })
    }

    /// The early process when it is alive and has this voice; any other is killed.
    fn for_voice(early: Option<Self>, model: PathBuf) -> io::Result<Self> {
        let alive = |p: &mut Self| matches!(p.process.0.try_wait(), Ok(None));
        match early.and_then(|mut p| (p.model == model && alive(&mut p)).then_some(p)) {
            Some(p) => Ok(p),
            None => Self::start(model),
        }
    }

    /// Send the text and close the input, so Piper speaks it and ends.
    fn say(&mut self, text: &str) -> io::Result<()> {
        let stdin = self.process.0.stdin.take();
        stdin
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(text.as_bytes())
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

/// The first program spoken replies need that is not on PATH.
pub fn missing_program() -> Option<&'static str> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    ["piper", "aplay"]
        .into_iter()
        .find(|name| !std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

/// Say `text` with the voice installed for `language`; quiet when there is none, or when the text
/// is in a script that voice cannot read. No text means one is coming: start the voice now. Empty
/// text means none is: the started one is killed.
pub fn reply(text: Option<&str>, language: &str, cancelled: &dyn Fn() -> bool, started: &dyn Fn()) {
    let Some(text) = text else {
        let voice = crate::models::piper_model(language).and_then(|m| Piper::start(m).ok());
        *early() = voice;
        return;
    };
    let early = early().take();
    if text.trim().is_empty() {
        return;
    }
    let Some(model) = voice_language(text, language).and_then(crate::models::piper_model) else {
        return;
    };
    let Ok(mut piper) = Piper::for_voice(early, model) else {
        return;
    };
    if piper.say(text).is_ok() {
        let mut player = Command::new("aplay");
        player.args(["-q", "-t", "raw", "-f", "S16_LE", "-r"]);
        player.arg(piper.rate.to_string()).args(["-c", "1"]);
        let _ = play(piper.process, player, cancelled, started);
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
    fn a_voice_started_early_is_reused_only_for_its_own_voice_and_killed_otherwise() {
        let started = |model: &str| {
            let child = Command::new("sleep").arg("30").spawn().unwrap();
            Piper {
                model: model.into(),
                process: Process(child),
                rate: 1,
            }
        };
        let alive = |pid: u32| std::path::Path::new(&format!("/proc/{pid}")).exists();
        let ready = started("a");
        let pid = ready.process.0.id();
        let used = Piper::for_voice(Some(ready), "a".into()).unwrap();
        assert_eq!(used.process.0.id(), pid);
        // Another voice: the early one is reaped, whether or not the new one can start.
        assert!(Piper::for_voice(Some(used), "b".into()).is_err());
        assert!(!alive(pid));
        // No reply to say: reaped as well.
        let ready = started("a");
        let pid = ready.process.0.id();
        *early() = Some(ready);
        reply(Some(""), "en", &|| false, &|| {});
        assert!(!alive(pid));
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
        let model = crate::models::piper_model("en").unwrap();
        let mut piper = Piper::start(model).unwrap();
        piper.say("Yes, I hear you.").unwrap();
        let (mut source, rate) = (piper.process, piper.rate);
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
