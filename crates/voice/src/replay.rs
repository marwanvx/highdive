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
