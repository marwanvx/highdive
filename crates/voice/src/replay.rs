use super::Recognizer;
use std::path::Path;
use std::time::Instant;

const COMMANDS: [&str; 2] = ["scroll down", "open the folder and show me the report"];

/// Fetch the engine the tests below read, through Highdive's own pinned downloader. CI only.
#[test]
#[ignore = "downloads about 70 MB into the XDG or AppData folders"]
fn download_the_engines() {
    let mut report = |_: &str, _: u64, _: u64| {};
    crate::whisper::download("base", &mut report).unwrap();
}

#[test]
#[ignore = "needs whisper.cpp and its base model"]
fn whisper_hears_the_english_commands() {
    let mut engine = Recognizer::whisper("base", "en").unwrap();
    for (i, expected) in COMMANDS.iter().enumerate() {
        let file = format!("tests/fixtures/en{i}.wav");
        let results = engine.transcribe(Path::new(&file)).unwrap();
        assert_eq!(results.len(), 1, "en{i}");
        assert_eq!(results[0].error, None, "en{i}");
        eprintln!(
            "en{i} whisper {:?} {:.2?}",
            results[0].text, results[0].latency
        );
        assert_eq!(normalized(&results[0].text), *expected, "en{i}");
    }
}

fn normalized(text: &str) -> String {
    text.to_lowercase()
        .replace(|c: char| c.is_ascii_punctuation(), "")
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
        // Silence past the longest pause, so the turn ends.
        .chain((0..200).map(|_| Ok(super::Input::Frame([0.; super::FRAME_SIZE]))))
        .chain(std::iter::from_fn(|| {
            done.send(()).unwrap();
            None
        }));
    let turns = super::Turns {
        open: true,
        ..Default::default()
    };
    super::pipeline(input, super::Mode::Live, turns, move |rx| {
        wait.recv_timeout(Duration::from_secs(3))?;
        // Returning at the first pause can disconnect the producer before it sends EOF.
        let mut saw_pause = false;
        while let Some(packet) = rx.recv()? {
            saw_pause |= packet.kind == super::Kind::End;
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
    let mut gate = super::Gate::open_ended();
    let frames: Vec<_> = super::wav_frames(wav)
        .unwrap()
        .map(Result::unwrap)
        .chain((0..200).map(|_| super::Input::Frame([0.; super::FRAME_SIZE])))
        .collect();
    let mut last_voiced = 0;
    for (index, input) in frames.iter().enumerate() {
        if let super::Input::Frame(frame) = input {
            gate.push(*frame);
            if gate.remaining == gate.hang {
                last_voiced = index;
            }
        }
    }
    let start = Instant::now() - Duration::from_secs(10);
    let mut endpoints = Vec::new();
    let turns = super::Turns {
        open: true,
        ..Default::default()
    };
    super::produce(
        frames.into_iter().map(Ok),
        Some(start),
        turns,
        None,
        |packet| {
            if packet.kind == super::Kind::End {
                endpoints.push(packet.speech_end);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        endpoints,
        [start + Duration::from_millis(16 * (last_voiced as u64 + 1))]
    );
}

#[test]
fn a_local_models_early_text_is_the_final_unless_voice_follows() {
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
            Ok("stop the music".into())
        }
    }
    for (resumes, expected) in [
        (false, ["partial stop", "final stop"]),
        (true, ["partial stop", "final stop the music"]),
    ] {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut engine = Recognizer::around(Box::new(Mock));
        let seen = log.clone();
        engine.on_partial(move |text, _| seen.lock().unwrap().push(format!("partial {text}")));
        let (tx, rx) = std::sync::mpsc::channel();
        let end = Instant::now();
        let audio = |quiet, voiced| super::Packet {
            quiet,
            voiced,
            ..super::Packet::marker(super::Kind::Audio, end, 1)
        };
        for quiet in 0..=super::EARLY {
            tx.send(Some(audio(quiet, quiet == 0))).unwrap();
        }
        if resumes {
            // More voice than a short utterance has, so it is not decoded early again.
            for _ in 0..100 {
                tx.send(Some(audio(0, true))).unwrap();
            }
        }
        tx.send(Some(super::Packet::marker(super::Kind::End, end, 1)))
            .unwrap();
        tx.send(None).unwrap();
        let seen = log.clone();
        engine
            .decode(rx, |r| {
                seen.lock().unwrap().push(format!("final {}", r.text));
                Ok(())
            })
            .unwrap();
        assert_eq!(*log.lock().unwrap(), expected, "resumes={resumes}");
    }
}

/// Turns of speech that end as `texts` say, one after the other.
struct Says(std::collections::VecDeque<&'static str>);
impl super::Engine for Says {
    fn begin(&mut self) -> super::Result<Box<dyn super::Utterance + '_>> {
        Ok(Box::new(Said(self.0.pop_front().unwrap_or_default())))
    }
}
struct Said(&'static str);
impl super::Utterance for Said {
    fn feed(&mut self, _: &[f32]) -> super::Result<()> {
        Ok(())
    }
    fn update(&mut self) -> super::Result<String> {
        Ok(String::new())
    }
    fn finish(self: Box<Self>) -> super::Result<String> {
        Ok(self.0.into())
    }
}

/// What is sent, and how long after the last turn's speech, for turns `gap` apart.
fn sent_for(texts: &[&'static str], gap: std::time::Duration) -> Vec<(String, bool)> {
    let mut engine = Recognizer::around(Box::new(Says(texts.iter().copied().collect())));
    let (tx, rx) = std::sync::mpsc::channel();
    let turns = texts.len() as u64;
    let producer = std::thread::spawn(move || {
        for turn in 1..=turns {
            if turn > 1 {
                std::thread::sleep(gap);
            }
            let end = Instant::now();
            for n in 0..32 {
                let packet = super::Packet {
                    voiced: n < 30,
                    ..super::Packet::marker(super::Kind::Audio, end, turn)
                };
                tx.send(Some(packet)).unwrap();
            }
            tx.send(Some(super::Packet::marker(super::Kind::End, end, turn)))
                .unwrap();
        }
        // An open microphone: no end of input while the decoder could still be waiting.
        std::thread::sleep(super::FRAME_TIME * 200);
        tx.send(None).unwrap();
    });
    let mut finals = Vec::new();
    engine
        .decode(rx, |r| {
            let waited = r.speech_end.elapsed() >= super::FRAME_TIME * 100;
            finals.push((r.text, waited));
            Ok(())
        })
        .unwrap();
    producer.join().unwrap();
    finals
}

#[test]
fn a_sentence_that_asks_for_more_waits_for_it() {
    let soon = std::time::Duration::from_millis(300);
    let late = std::time::Duration::from_millis(2800);
    let sent = |text: &str, waited| (text.to_owned(), waited);
    // The next turn joins it.
    assert_eq!(
        sent_for(&["Open the folder and", "show the report."], soon),
        [sent("Open the folder and show the report.", false)]
    );
    // Nothing follows: sent once the unfinished wait is over, and not before.
    assert_eq!(
        sent_for(&["Open the folder and"], soon),
        [sent("Open the folder and", true)]
    );
    assert_eq!(
        sent_for(&["Send it to", "Ann."], late),
        [sent("Send it to", true), sent("Ann.", false)]
    );
    // A stop is never swallowed by the words before it.
    assert_eq!(
        sent_for(&["Send it to", "Stop."], soon),
        [sent("Stop.", false)]
    );
    // A finished sentence is not held up.
    assert_eq!(
        sent_for(&["Open the folder."], soon),
        [sent("Open the folder.", false)]
    );
}
