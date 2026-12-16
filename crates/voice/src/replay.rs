use super::{English, moonshine::paths};
use std::path::Path;
use std::time::Instant;

#[test]
fn english_commands() {
    let (library, model) = paths().unwrap();
    if !model.exists() || !library.exists() {
        eprintln!("skipping English replay: missing Moonshine library or model");
        return;
    }
    let mut engine = English::load().unwrap();
    let mut errors = vec![];
    for (i, expected) in [
        "scroll down",
        "open youtube",
        "close this tab",
        "turn the volume up",
        "search for the weather in cairo",
        "click the send button",
    ]
    .iter()
    .enumerate()
    {
        let file = format!("tests/fixtures/en{i}.wav");
        let path = Path::new(&file);
        let results = engine.transcribe(path).unwrap();
        assert_eq!(results.len(), 1, "en{i}");
        let gated = &results[0];

        // Measure the full WAV separately because the gate can close before EOF.
        let audio = hound::WavReader::open(path)
            .unwrap()
            .samples::<i16>()
            .map(|x| x.unwrap() as f32 / 32768.)
            .collect::<Vec<_>>();
        let mut stream = engine.start().unwrap();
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
    use std::{cell::Cell, time::Duration};
    let mut engine = English::load().unwrap();
    let frame_time = Duration::from_secs_f64(super::FRAME_SIZE as f64 / 16000.);
    for i in 0..6 {
        let audio = hound::WavReader::open(format!("tests/fixtures/en{i}.wav"))
            .unwrap()
            .samples::<i16>()
            .map(|x| x.unwrap() as f32 / 32768.)
            .collect::<Vec<_>>();
        let start = Instant::now();
        let due = Cell::new(Duration::ZERO);
        let frames = audio
            .as_chunks::<{ super::FRAME_SIZE }>()
            .0
            .iter()
            .map(|samples| {
                due.set(due.get() + frame_time);
                std::thread::sleep(due.get().saturating_sub(start.elapsed()));
                Ok(*samples)
            });
        let mut finals = 0;
        engine
            .run(frames, |result| {
                finals += 1;
                let lag = start.elapsed().saturating_sub(due.get());
                eprintln!(
                    "en{i} finish {:.2?}, after scheduled end {:.2?}, including pause {:.2?}",
                    result.latency,
                    lag,
                    lag + frame_time * super::PAUSE as u32
                );
            })
            .unwrap();
        assert_eq!(finals, 1);
    }
}
