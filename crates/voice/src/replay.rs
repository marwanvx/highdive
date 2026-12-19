use super::Recognizer;
use std::path::Path;
use std::time::Instant;

const COMMANDS: [&str; 6] = [
    "scroll down",
    "open youtube",
    "close this tab",
    "turn the volume up",
    "search for the weather in cairo",
    "click the send button",
];

#[test]
fn english_commands() {
    if !Recognizer::installed("en").unwrap() {
        eprintln!("skipping English replay: missing Moonshine library or model");
        return;
    }
    let mut engine = Recognizer::load("en").unwrap();
    let mut errors = vec![];
    for (i, expected) in COMMANDS.iter().enumerate() {
        let file = format!("tests/fixtures/en{i}.wav");
        let path = Path::new(&file);
        let results = engine.transcribe(path).unwrap();
        assert_eq!(results.len(), 1, "en{i}");
        let gated = &results[0];
        // Clean speech must never be mistaken for a garble.
        assert!(gated.confident && !gated.incomplete, "en{i}");

        // Measure the full WAV separately because the gate can close before EOF.
        let audio = hound::WavReader::open(path)
            .unwrap()
            .samples::<i16>()
            .map(|x| x.unwrap() as f32 / 32768.)
            .collect::<Vec<_>>();
        let mut stream = engine.primary.begin().unwrap();
        let mut chunks = audio.chunks(1600).peekable();
        let mut count = 0;
        while let Some(chunk) = chunks.next() {
            stream.feed(chunk).unwrap();
            count += 1;
            if count % 5 == 0 && chunks.peek().is_some() {
                stream.update().unwrap();
            }
        }
        let start = Instant::now();
        let full = stream.finish().unwrap();
        eprintln!(
            "en{i} gated {:?} {:.2?}, EOF {:?} {:.2?}",
            gated.text,
            gated.latency,
            full,
            start.elapsed()
        );
        for text in [&gated.text, &full] {
            let normalized = text
                .to_lowercase()
                .replace(|c: char| c.is_ascii_punctuation(), "");
            if normalized != *expected {
                errors.push((i, text.clone()));
            }
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn mid_sentence_pause() {
    let read = |file| {
        hound::WavReader::open(file)
            .unwrap()
            .samples::<i16>()
            .map(|x| x.unwrap())
            .collect::<Vec<_>>()
    };
    let mut audio = read("tests/fixtures/en0.wav");
    let second = read("tests/fixtures/en1.wav");
    // Trim fixture padding before inserting 300 ms of silence at 16 kHz.
    let loud = |x: &i16| x.unsigned_abs() > 500;
    audio.truncate(audio.iter().rposition(loud).unwrap() + 1);
    audio.extend([0; 4800]);
    audio.extend_from_slice(&second[second.iter().position(loud).unwrap()..]);
    let mut gate = super::Gate::default();
    let mut events = vec![];
    for samples in audio.as_chunks::<{ super::FRAME_SIZE }>().0 {
        let frame = std::array::from_fn(|j| samples[j] as f32 / 32768.);
        if let Some(event) = gate.push(frame) {
            events.push(event);
        }
    }
    assert_eq!(events, [super::Event::Onset, super::Event::EndOfSpeech]);
}

#[test]
#[ignore = "requires Moonshine and real-time playback"]
fn paced_commands() {
    let mut engine = Recognizer::load("en").unwrap();
    for (i, expected) in COMMANDS.iter().enumerate() {
        let file = format!("tests/fixtures/en{i}.wav");
        let mut finals = 0;
        engine
            .replay(Path::new(&file), |result| {
                let elapsed = result.speech_end.elapsed();
                finals += 1;
                eprintln!(
                    "en{i} finish {:.2?}, including pause {:.1} ms {:?}",
                    result.latency,
                    elapsed.as_secs_f64() * 1000.,
                    result.text
                );
                assert_eq!(
                    result
                        .text
                        .to_lowercase()
                        .replace(|c: char| c.is_ascii_punctuation(), ""),
                    *expected
                );
                Ok(())
            })
            .unwrap();
        assert_eq!(finals, 1);
    }
}

#[test]
fn live_gate_runs_ahead_of_stalled_decoder() {
    use std::sync::mpsc;
    use std::time::Duration;
    let audio = hound::WavReader::open("tests/fixtures/en0.wav")
        .unwrap()
        .samples::<i16>()
        .map(|x| x.unwrap() as f32 / 32768.)
        .collect::<Vec<_>>();
    let frames = audio.as_chunks::<{ super::FRAME_SIZE }>().0;
    let (done, wait) = mpsc::channel();
    let input = frames
        .iter()
        .map(|f| Ok(super::Input::Frame(*f)))
        .chain(std::iter::from_fn(|| {
            done.send(()).unwrap();
            None
        }));
    super::pipeline(input, super::Mode::Live, false, move |rx| {
        wait.recv_timeout(Duration::from_secs(3))?;
        // Returning at the first pause can disconnect the producer before it sends EOF.
        let mut saw_pause = false;
        while let Some(packet) = rx.recv()? {
            saw_pause |= packet.quiet == super::PAUSE;
        }
        assert!(saw_pause);
        Ok(())
    })
    .unwrap();
}

#[test]
fn paced_endpoint_excludes_silence_even_when_producer_is_late() {
    use std::time::Duration;
    let wav = &include_bytes!("../tests/fixtures/en0.wav")[..];
    let mut gate = super::Gate::default();
    let end = super::wav_frames(wav)
        .unwrap()
        .position(|input| {
            matches!(input.unwrap(), super::Input::Frame(f) if gate.push(f) == Some(super::Event::EndOfSpeech))
        })
        .unwrap();
    let start = Instant::now() - Duration::from_secs(10);
    let mut endpoints = Vec::new();
    super::produce(
        super::wav_frames(wav).unwrap(),
        Some(start),
        false,
        None,
        |packet| {
            if packet.quiet == super::PAUSE {
                endpoints.push(packet.speech_end);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        endpoints,
        [start + Duration::from_millis(16 * (end + 1 - super::PAUSE) as u64)]
    );
}

const ARABIC: [&str; 6] = [
    "انزل لتحت",
    "افتح يوتيوب",
    "اقفل التاب ده",
    "علي الصوت",
    "ابحث عن حالة الطقس في القاهرة",
    "اضغط على زر الإرسال",
];

#[test]
fn bilingual_commands() {
    if !Recognizer::installed("ar").unwrap() {
        eprintln!("missing Arabic model or library");
        return;
    }
    for language in ["ar", "auto"] {
        if language == "auto" && !Recognizer::installed("en").unwrap() {
            eprintln!("missing English model");
            continue;
        }
        let mut engine = Recognizer::load(language).unwrap();
        for (prefix, expected) in [("ar", ARABIC), ("en", COMMANDS)] {
            if language == "ar" && prefix == "en" {
                continue;
            }
            let mut score = 0;
            for (i, want) in expected.iter().enumerate() {
                let results = engine
                    .transcribe(Path::new(&format!("tests/fixtures/{prefix}{i}.wav")))
                    .unwrap();
                assert_eq!(results.len(), 1, "{prefix}{i}");
                eprintln!("{language}/{prefix}{i} {}", results[0].text);
                assert!(results[0].confident, "{language}/{prefix}{i}");
                let got = super::normalize(&results[0].text);
                score += usize::from(got == *want);
            }
            eprintln!("{language}/{prefix} {score}/6");
            assert_eq!(score, 6);
        }
    }
}

#[test]
fn automatic_language_switches_only_on_clear_evidence() {
    let secs = std::time::Duration::from_secs(2);
    assert_eq!(
        super::select_arabic("noise", "افتح يوتيوب", false, secs),
        (true, false)
    );
    assert_eq!(
        super::select_arabic("Scroll down", "شيء", true, secs),
        (false, false)
    );
    assert!(Recognizer::load("fr").is_err());
}

/// No command verb in either transcript: the one the audio can really be wins, whatever came before.
#[test]
fn without_a_verb_the_plausible_transcript_wins_and_a_guess_from_the_last_one_is_flagged() {
    let secs = std::time::Duration::from_secs(2);
    let loop_ar = "ما ما ما ما ما";
    let loop_en = "the the the the the";
    // English after an Arabic utterance.
    let weather = "What is the weather in Cairo today";
    assert_eq!(
        super::select_arabic(weather, loop_ar, true, secs),
        (false, false)
    );
    assert_eq!(
        super::select_arabic(loop_en, "ما هو الطقس اليوم", false, secs),
        (true, false)
    );
    // Both fluent, or neither: only the last utterance is left to go on.
    assert_eq!(
        super::select_arabic(weather, "ما هو الطقس في القاهرة اليوم", true, secs),
        (true, true)
    );
    assert_eq!(
        super::select_arabic(loop_en, loop_ar, false, secs),
        (false, true)
    );
}

#[test]
fn skips_late_or_expensive_partials_and_recovers() {
    use super::{FRAME_TIME as frame, update_due};
    const ZERO: std::time::Duration = std::time::Duration::ZERO;
    for (count, quiet) in [(64, 0), (65, 4), (73, 12), (81, 20)] {
        assert!(!update_due(count, quiet, frame, ZERO));
        assert!(!update_due(count, quiet, ZERO, frame * 21));
        assert!(update_due(count, quiet, ZERO, ZERO));
    }
    assert!(!update_due(81, 20, ZERO, frame));
    assert!(!update_due(10, 0, ZERO, ZERO));
}

#[test]
#[ignore = "paced local inference with CPU contention"]
fn loaded_finals() {
    use super::{FRAME_TIME, PAUSE};
    let test = std::thread::spawn(|| {
        let mut failures = vec![];
        let mut tested = 0;
        for (lang, model, clip) in [
            ("en", "tiny", 0),
            ("ar", "tiny", 1),
            ("en", "small", 0),
            ("en", "medium", 0),
            ("en", "whisper", 0),
        ] {
            if model == "whisper" && std::env::var_os("HIGHDIVE_WHISPER_CLI").is_none()
                || model != "whisper" && !Recognizer::available(lang == "ar", model).unwrap()
            {
                eprintln!("missing {lang}/{model}");
                continue;
            }
            let mut engine = Recognizer::with_model(lang, model).unwrap();
            tested += 1;
            for _ in 0..2 {
                let mut count = 0;
                let path = format!("tests/fixtures/{lang}{clip}.wav");
                engine.replay(Path::new(&path), |r| {
                    let elapsed = r.speech_end.elapsed();
                    let excess = elapsed.saturating_sub(FRAME_TIME * PAUSE as u32 + r.latency);
                    eprintln!(
                        "{lang}/{model} total {elapsed:.2?} finish {:.2?} extra {excess:.2?} {}",
                        r.latency, r.text
                    );
                    // Keep scheduler jitter separate from whole frames of backlog.
                    if excess >= FRAME_TIME {
                        failures.push(model);
                    }
                    count += 1;
                    Ok(())
                })
                .unwrap();
                assert_eq!(count, 1);
            }
        }
        assert!(tested > 0);
        assert!(failures.is_empty(), "{failures:?}");
    });
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                while !test.is_finished() {
                    std::hint::spin_loop()
                }
            });
        }
    });
    test.join().unwrap();
}

#[test]
#[ignore = "requires Arabic Tiny and real-time playback"]
fn paced_egyptian_commands() {
    let mut engine = Recognizer::load("ar").unwrap();
    for i in [0, 2] {
        let path = format!("tests/fixtures/ar{i}.wav");
        let mut finals = Vec::new();
        engine
            .replay(Path::new(&path), |r| {
                eprintln!("ar{i} {:?} {:.2?}", r.text, r.speech_end.elapsed());
                finals.push(super::normalize(&r.text));
                Ok(())
            })
            .unwrap();
        assert_eq!(finals, [ARABIC[i]]);
    }
}

#[test]
fn overdue_audio_reaches_one_final_without_partial_work() {
    struct Mock(usize);
    impl super::Engine for Mock {
        fn begin(&mut self) -> super::Result<Box<dyn super::Utterance + '_>> {
            Ok(Box::new(Mock(0)))
        }
    }
    impl super::Utterance for Mock {
        fn feed(&mut self, audio: &[f32]) -> super::Result<()> {
            assert_eq!(audio[0], self.0 as f32);
            self.0 += 1;
            Ok(())
        }
        fn update(&mut self) -> super::Result<String> {
            panic!("updated a stale frame")
        }
        fn finish(self: Box<Self>) -> super::Result<String> {
            Ok(self.0.to_string())
        }
    }
    let mut engine = Recognizer {
        primary: Box::new(Mock(0)),
        vad: None,
        alternate: None,
        prefer_arabic: false,
        decode_cost: Some(std::time::Duration::ZERO),
        partial: None,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let end = Instant::now() - std::time::Duration::from_secs(2);
    for n in 0..64 + super::PAUSE {
        tx.send(Some(super::Packet {
            speech_end: end,
            frame: [n as f32; super::FRAME_SIZE],
            quiet: n.saturating_sub(63),
            gap: false,
            talk_timed_out: false,
            voiced: false,
        }))
        .unwrap();
    }
    tx.send(None).unwrap();
    let mut finals = Vec::new();
    engine
        .decode(rx, true, |r| {
            finals.push(r.text);
            Ok(())
        })
        .unwrap();
    assert_eq!(finals, [(64 + super::PAUSE).to_string()]);
}

#[test]
fn partial_text_reaches_the_listener_before_the_final() {
    struct Mock;
    impl super::Engine for Mock {
        fn begin(&mut self) -> super::Result<Box<dyn super::Utterance + '_>> {
            Ok(Box::new(Mock))
        }
    }
    impl super::Utterance for Mock {
        fn feed(&mut self, _: &[f32]) -> super::Result<()> {
            Ok(())
        }
        fn update(&mut self) -> super::Result<String> {
            Ok("stop".into())
        }
        fn finish(self: Box<Self>) -> super::Result<String> {
            Ok("stop".into())
        }
    }
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut engine = Recognizer {
        primary: Box::new(Mock),
        vad: None,
        alternate: None,
        prefer_arabic: false,
        decode_cost: None,
        partial: None,
    };
    let seen = log.clone();
    engine.on_partial(move |text, _| seen.lock().unwrap().push(format!("partial {text}")));
    let (tx, rx) = std::sync::mpsc::channel();
    let end = Instant::now();
    for quiet in 0..=super::PAUSE {
        let frame = [0.; super::FRAME_SIZE];
        tx.send(Some(super::Packet {
            speech_end: end,
            frame,
            quiet,
            gap: false,
            talk_timed_out: false,
            voiced: false,
        }))
        .unwrap();
    }
    tx.send(None).unwrap();
    let seen = log.clone();
    engine
        .decode(rx, false, |r| {
            seen.lock().unwrap().push(format!("final {}", r.text));
            Ok(())
        })
        .unwrap();
    // The decoder is asked at 4, 12 and 20 quiet frames; the final comes last.
    assert_eq!(
        *log.lock().unwrap(),
        ["partial stop", "partial stop", "partial stop", "final stop"]
    );
}

/// End of speech to the first partial and to the final, for a stop reflex to count on. Run with
/// `HIGHDIVE_MOONSHINE_EN=tiny cargo test -p highdive-voice partials_vs_final -- --ignored --nocapture`.
#[test]
#[ignore = "needs the Moonshine library and models; paced, so it takes a few seconds"]
fn partials_vs_final() {
    let mut engine = Recognizer::load("en")
        .expect("the requested partial/final timing diagnostic needs an installed English model");
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = log.clone();
    engine.on_partial(move |text, end| {
        seen.lock()
            .unwrap()
            .push(format!("partial {text:?} {:.0?}", end.elapsed()))
    });
    for i in [0, 1, 0, 1, 0] {
        let seen = log.clone();
        seen.lock().unwrap().push(format!("--- en{i}"));
        engine
            .replay(Path::new(&format!("tests/fixtures/en{i}.wav")), move |r| {
                seen.lock().unwrap().push(format!(
                    "final {:?} {:.0?}",
                    r.text,
                    r.speech_end.elapsed()
                ));
                Ok(())
            })
            .unwrap();
    }
    eprintln!("{}", log.lock().unwrap().join("\n"));
}
