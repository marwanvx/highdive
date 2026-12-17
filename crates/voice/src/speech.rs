//! Local synthesis. Only setup can fetch voices. Text goes over stdin, never argv.
use std::{
    io::{self, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

trait Tts {
    fn synthesize(&self, text: &str) -> io::Result<Process>;
}

struct Piper;
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Most letters are Arabic: an English reply that names one Arabic word keeps the English voice.
fn arabic(text: &str) -> bool {
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    letters()
        .filter(|c| ('\u{0600}'..='\u{06ff}').contains(c))
        .count()
        * 2
        > letters().count()
}

impl Tts for Piper {
    fn synthesize(&self, text: &str) -> io::Result<Process> {
        let model = crate::models::piper_model(arabic(text)).ok_or(io::ErrorKind::NotFound)?;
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
        Ok(process)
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

pub fn reply(text: &str, cancelled: &dyn Fn() -> bool, started: &dyn Fn()) {
    if text.trim().is_empty() {
        return;
    }
    if let Ok(source) = Piper.synthesize(text) {
        let mut player = Command::new("aplay");
        player.args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"]);
        let _ = play(source, player, cancelled, started);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_voice_by_reply_script() {
        assert!(arabic("فتحت لك Highdive الآن"));
        assert!(arabic("أيوه، سامعك."));
        assert!(!arabic("Yes, I hear you!"));
        assert!(!arabic("Highdive سامعك"));
    }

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
    #[ignore = "requires Piper and both verified voices, no audio device"]
    fn bilingual_pcm() {
        use std::io::Read;
        for text in ["Yes, I hear you.", "أيوه، سامعك."] {
            let mut source = Piper.synthesize(text).unwrap();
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
            eprintln!("{} PCM bytes", audio.len());
        }
    }
}
