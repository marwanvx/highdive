//! Windows' own voices, through `Windows.Media.SpeechSynthesis`, played like any app's sound.
//! Nothing is written to disk and nothing leaves the computer.
use super::voice_language;
use crate::Result;
use ::windows::{
    Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation},
    Storage::Streams::DataReader,
    core::HSTRING,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::Write as _;
use std::{
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// Spoken replies need no program on Windows.
pub fn missing_program() -> Option<&'static str> {
    None
}

/// Say `text` with an installed voice for `language`; quiet when there is none, or when the text
/// is in a script that voice cannot read. No text means one is coming: ready the voice now.
pub fn reply(text: Option<&str>, language: &str, cancelled: &dyn Fn() -> bool, started: &dyn Fn()) {
    let Some(text) = text else {
        // A process's first synthesis takes about a second: spend it while the reply is written.
        if let Some(voice) = voice_for(language) {
            thread::spawn(move || drop(render(&voice, &HSTRING::from("."))));
        }
        return;
    };
    if text.trim().is_empty() {
        return;
    }
    let Some(voice) = voice_language(text, language).and_then(voice_for) else {
        return;
    };
    let said = synthesize(&voice, text, cancelled)
        .and_then(|wav| wav.map_or(Ok(()), |wav| play(wav, cancelled, started)));
    if let Err(error) = said {
        // The reply stays on screen. The error names no text.
        let _ = writeln!(
            std::io::stderr(),
            "highdive: could not speak the reply: {error}"
        );
    }
}

/// The installed voices and their language tags, the user's default first.
pub(crate) fn voices() -> Vec<(String, VoiceInformation)> {
    let default = SpeechSynthesizer::DefaultVoice().ok();
    let mut voices: Vec<_> = SpeechSynthesizer::AllVoices()
        .into_iter()
        .flatten()
        .filter_map(|voice| Some((voice.Language().ok()?.to_string(), voice)))
        .collect();
    let id = default.and_then(|voice| voice.Id().ok());
    voices.sort_by_key(|(_, voice)| voice.Id().ok() != id);
    voices
}

pub(crate) fn has_voice(language: &str) -> bool {
    voice_for(language).is_some()
}

fn voice_for(language: &str) -> Option<VoiceInformation> {
    let mut voices = voices();
    let at = pick(voices.iter().map(|(tag, _)| tag.as_str()), language)?;
    Some(voices.swap_remove(at).1)
}

/// The first voice that speaks `language`, so the default one when it does.
fn pick<'a>(tags: impl IntoIterator<Item = &'a str>, language: &str) -> Option<usize> {
    // Windows' names for two of the catalog's languages.
    let also: &[&str] = match language {
        "tl" => &["fil"],
        "no" => &["nb", "nn"],
        _ => &[],
    };
    tags.into_iter().position(|tag| {
        let primary = tag.split('-').next().unwrap_or(tag);
        std::iter::once(&language)
            .chain(also)
            .any(|l| l.eq_ignore_ascii_case(primary))
    })
}

/// `text` as the bytes of a WAV file in memory; None when cancelled on the way.
fn synthesize(
    voice: &VoiceInformation,
    text: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<u8>>> {
    if cancelled() {
        return Ok(None);
    }
    // Windows can take most of a second to take a long text, and as long to cancel it. A barge-in
    // must not wait for either, so the work is left to finish alone on its own thread.
    let (tx, rx) = mpsc::channel();
    let (voice, text) = (voice.clone(), HSTRING::from(text));
    thread::spawn(move || {
        let _ = tx.send(render(&voice, &text).map_err(|error| error.to_string()));
    });
    let limit = Instant::now() + Duration::from_secs(30);
    while Instant::now() < limit {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(wav) => return Ok(Some(wav?)),
            Err(RecvTimeoutError::Timeout) if cancelled() => return Ok(None),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("synthesis stopped".into()),
        }
    }
    Err("Windows did not finish synthesizing".into())
}

/// One voice for the whole process, used by one text at a time: Windows' engine ends the process when two
/// start in it together, as a new task's warm-up and the reply before it did.
static SYNTHESIZER: Mutex<Option<SpeechSynthesizer>> = Mutex::new(None);

fn render(voice: &VoiceInformation, text: &HSTRING) -> Result<Vec<u8>> {
    let mut kept = SYNTHESIZER.lock().unwrap_or_else(|e| e.into_inner());
    let synthesizer = match &mut *kept {
        Some(synthesizer) => synthesizer,
        none => none.insert(SpeechSynthesizer::new()?),
    };
    synthesizer.SetVoice(voice)?;
    let stream = synthesizer.SynthesizeTextToStreamAsync(text)?.join()?;
    let size = u32::try_from(stream.Size()?)?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut wav = vec![0; size as usize];
    reader.ReadBytes(&mut wav)?;
    Ok(wav)
}

fn play(wav: Vec<u8>, cancelled: &dyn Fn() -> bool, started: &dyn Fn()) -> Result<()> {
    if cancelled() {
        return Ok(());
    }
    let wav = hound::WavReader::new(Cursor::new(wav))?;
    let spec = wav.spec();
    let samples = wav
        .into_samples::<i16>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no speaker")?;
    // Windows converts the voice's rate and channels to the device's.
    let config = cpal::StreamConfig {
        channels: spec.channels,
        sample_rate: spec.sample_rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let done = Arc::new(AtomicBool::new(false));
    let (finished, failed) = (done.clone(), done.clone());
    let mut at = 0;
    let stream = device.build_output_stream(
        config,
        move |out: &mut [i16], _| {
            if fill(out, &samples, &mut at) {
                finished.store(true, Ordering::SeqCst);
            }
        },
        move |error| {
            // A speaker that was unplugged or changed ends this reply; the next opens the new one.
            if !matches!(
                error.kind(),
                cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
            ) {
                failed.store(true, Ordering::SeqCst);
            }
        },
        Some(Duration::from_secs(10)),
    )?;
    stream.play()?;
    started();
    let done = || done.load(Ordering::SeqCst);
    until_played(cancelled, &done, Duration::from_secs(90));
    Ok(())
}

/// Copy the next samples to `out`, silence after the last. True once there is nothing left, which
/// is one call after the last samples were handed over.
fn fill(out: &mut [i16], samples: &[i16], at: &mut usize) -> bool {
    let rest = &samples[(*at).min(samples.len())..];
    let n = rest.len().min(out.len());
    out[..n].copy_from_slice(&rest[..n]);
    out[n..].fill(0);
    *at += n;
    n == 0
}

/// Return at once on cancel; else when the sound is through, with a moment for what the device
/// still holds. Dropping the stream after this stops it.
fn until_played(cancelled: &dyn Fn() -> bool, done: &dyn Fn() -> bool, limit: Duration) {
    let limit = Instant::now() + limit;
    let mut drained = None;
    while !cancelled() && Instant::now() < limit {
        if done()
            && drained.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(200)
        {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voice_is_the_first_one_of_the_language() {
        // The default voice is listed first.
        let installed = [
            "de-DE", "en-GB", "en-US", "ar-SA", "nb-NO", "fil-PH", "ja-JP",
        ];
        let pick = |language| pick(installed, language).map(|at| installed[at]);
        assert_eq!(pick("en"), Some("en-GB"));
        assert_eq!(pick("de"), Some("de-DE"));
        assert_eq!(pick("ar"), Some("ar-SA"));
        assert_eq!(pick("ja"), Some("ja-JP"));
        assert_eq!(pick("no"), Some("nb-NO"));
        assert_eq!(pick("tl"), Some("fil-PH"));
        assert_eq!(pick("fr"), None);
        assert_eq!(pick("a"), None);
    }

    #[test]
    fn every_sample_is_played_once_and_then_silence() {
        let samples = [1, 2, 3, 4, 5];
        let (mut at, mut heard, mut out) = (0, Vec::new(), [9; 2]);
        while !fill(&mut out, &samples, &mut at) {
            heard.extend(out);
        }
        assert_eq!(heard, [1, 2, 3, 4, 5, 0]);
        assert_eq!(out, [0, 0]);
    }

    #[test]
    fn playback_ends_on_barge_in_or_when_the_sound_is_through() {
        let start = Instant::now();
        let cancelled = || start.elapsed() >= Duration::from_millis(30);
        until_played(&cancelled, &|| false, Duration::from_secs(30));
        let late = start.elapsed() - Duration::from_millis(30);
        eprintln!("barge-in to return {late:?}");
        assert!(late < Duration::from_millis(100));

        let start = Instant::now();
        until_played(&|| false, &|| true, Duration::from_secs(30));
        assert!(start.elapsed() >= Duration::from_millis(200));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    /// Real synthesis by every installed voice; no audio device is needed.
    #[test]
    fn installed_voices_make_audio_of_plausible_length() {
        let voices = voices();
        assert!(!voices.is_empty(), "this Windows has no voice at all");
        let english = "Done. I opened the file you asked for and saved your changes.";
        let sentences = [
            (
                "de",
                "Fertig. Ich habe die Datei geöffnet und die Änderungen gespeichert.",
            ),
            (
                "es",
                "Listo. He abierto el archivo que pediste y guardado los cambios.",
            ),
            (
                "fr",
                "Voilà. J'ai ouvert le fichier demandé et enregistré vos modifications.",
            ),
            (
                "ar",
                "تم. فتحت الملف الذي طلبته وحفظت التغييرات التي أجريتها.",
            ),
            (
                "ja",
                "完了しました。ご依頼のファイルを開いて、変更を保存しました。",
            ),
        ];
        let mut spoken = Vec::new();
        for (tag, voice) in &voices {
            let language = tag.split('-').next().unwrap();
            let chosen = voice_for(language).unwrap().Language().unwrap().to_string();
            assert_eq!(chosen.split('-').next(), Some(language), "{tag}");
            let text = sentences
                .iter()
                .find(|(l, _)| *l == language)
                .map_or(english, |(_, text)| text);
            let began = Instant::now();
            let wav = synthesize(voice, text, &|| false).unwrap().unwrap();
            let took = began.elapsed();
            let mut reader = hound::WavReader::new(Cursor::new(wav)).unwrap();
            let spec = reader.spec();
            let samples: Vec<i16> = reader.samples().map(|s| s.unwrap()).collect();
            let seconds =
                samples.len() as f64 / f64::from(spec.channels) / f64::from(spec.sample_rate);
            let loud = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            eprintln!(
                "{tag} {}: {seconds:.2} s at {} Hz, {} channel(s), peak {loud}, made in {took:?}",
                voice.DisplayName().unwrap(),
                spec.sample_rate,
                spec.channels,
            );
            assert!((1.5..20.0).contains(&seconds), "{tag}: {seconds} s");
            assert!(loud > 2000, "{tag}: silence");
            spoken.push(samples);
        }
        // SetVoice chooses: two voices do not sound alike.
        if spoken.len() > 1 {
            assert_ne!(spoken[0], spoken[1]);
        }
    }

    /// Two at once ended the whole process (0xC0000409) in Windows' own engine.
    #[test]
    fn replies_made_at_the_same_time_do_not_crash_windows_engine() {
        let (_, voice) = voices().into_iter().next().expect("Windows has a voice");
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..25 {
                        assert!(!render(&voice, &HSTRING::from("Done.")).unwrap().is_empty());
                    }
                });
            }
        });
    }

    #[test]
    fn cancelling_stops_synthesis_of_a_long_reply() {
        let Some(voice) = voices().into_iter().next() else {
            panic!("this Windows has no voice at all");
        };
        let long = "This sentence is one of very many in a long reply. ".repeat(400);
        let began = Instant::now();
        let cancelled = || began.elapsed() >= Duration::from_millis(50);
        assert!(synthesize(&voice.1, &long, &cancelled).unwrap().is_none());
        let late = began.elapsed() - Duration::from_millis(50);
        eprintln!("barge-in during synthesis to return {late:?}");
        assert!(late < Duration::from_millis(200));
    }
}
