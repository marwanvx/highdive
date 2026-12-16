use highdive_core::{
    action::{Target, instant_scroll},
    commands::scroll,
    timeline::{RequestTimer, Stage},
};
use highdive_desktop::Desktop;
use highdive_voice::{Final, Result};
use std::path::Path;

/// What a final transcript may cause. Only a complete, heard command can act.
#[derive(Debug, PartialEq)]
enum Route {
    Scroll(highdive_core::commands::Scroll),
    Ignore,
    /// Nothing runs; the bar shows what was heard and asks the user to repeat.
    /// Empty text: audio was lost.
    Retry(String),
}

fn route(result: &Final) -> Route {
    if result.incomplete {
        return Route::Retry(String::new());
    }
    if !result.confident {
        return Route::Retry(result.text.clone());
    }
    scroll(&result.text).map_or(Route::Ignore, Route::Scroll)
}

pub fn run(path: Option<&Path>) -> Result<()> {
    let (mut engine, hotkey) = super::recognizer()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let desktop = runtime
        .block_on(Desktop::start())
        .map_err(|e| e.to_string())?;
    let mut session = highdive_core::VoiceSession::start().ok();
    let emit = |result: Final| -> Result<()> {
        let mut timer = RequestTimer::new(result.speech_end);
        timer.mark(Stage::TranscriptFinal);
        let route = route(&result);
        let direction = match route {
            Route::Scroll(direction) => Some(direction),
            _ => None,
        };
        timer.mark(Stage::RouteDecision);
        if let Some(direction) = direction {
            let dispatch = instant_scroll(Target::Focused, direction, |action| {
                desktop.dispatch(action)
            })
            .map_err(|_| "focused scroll blocked")?;
            runtime.block_on(dispatch).map_err(|e| e.to_string())?;
            timer.mark(Stage::FirstAction);
        }
        let timeline = timer.finish();
        if let Some(stream) = &mut session {
            let sent = match &route {
                Route::Retry(text) => stream.retry(text.clone()),
                _ => stream.heard(result.text, direction.is_some()),
            };
            if sent.is_err() {
                session = None;
            }
        }
        for (stage, _, elapsed) in timeline.stages() {
            eprint!("{}={:.1}ms ", stage.name(), elapsed.as_secs_f64() * 1000.);
        }
        eprintln!(
            "{}",
            match route {
                Route::Scroll(_) => "portal",
                Route::Ignore => "ignored",
                Route::Retry(_) => "retry",
            }
        );
        if let Err(err) = highdive_core::publish(timeline)
            && !matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            )
        {
            eprintln!("could not publish timeline: {err}");
        }
        Ok(())
    };
    // Registered only for a live session: replay needs no permission.
    let result = match path {
        Some(path) => engine.replay(path, emit),
        None => engine.listen(super::talk_keys(hotkey)?, emit),
    };
    let closed = runtime.block_on(desktop.close());
    result?;
    closed?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_core::commands::Scroll;
    use highdive_voice::Recognizer;
    use std::time::{Duration, Instant};

    fn heard(text: &str, incomplete: bool) -> Final {
        Final {
            speech_end: Instant::now(),
            text: text.into(),
            incomplete,
            confident: true,
            latency: Duration::ZERO,
        }
    }

    #[test]
    fn complete_command_acts() {
        assert_eq!(
            route(&heard("Scroll down.", false)),
            Route::Scroll(Scroll::Down)
        );
        assert_eq!(route(&heard("open youtube", false)), Route::Ignore);
    }

    #[test]
    fn doubtful_text_is_shown_not_run_even_if_it_is_a_command() {
        let mut result = heard("scroll down", false);
        result.confident = false;
        assert_eq!(route(&result), Route::Retry("scroll down".into()));
    }

    #[test]
    fn lost_audio_never_acts_even_if_the_text_looks_like_a_command() {
        assert_eq!(
            route(&heard("scroll down", true)),
            Route::Retry(String::new())
        );
    }

    /// `scroll down` played backwards over noise: whatever the model makes of it, no action.
    fn garbled(wav: &[u8]) -> Vec<u8> {
        let mut samples: Vec<i16> = hound::WavReader::new(wav)
            .unwrap()
            .into_samples::<i16>()
            .map(|s| s.unwrap())
            .collect();
        samples.reverse();
        let mut seed = 7u32;
        for s in &mut samples {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *s = s.saturating_add(((seed >> 16) as i16) / 6);
        }
        let mut out = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
        for s in samples {
            writer.write_sample(s).unwrap();
        }
        writer.finalize().unwrap();
        out.into_inner()
    }

    #[test]
    fn garbled_clip_through_the_real_model_runs_nothing() {
        if !Recognizer::has_model(false, "tiny").unwrap() {
            eprintln!("skipping garbled clip: Moonshine tiny is not installed");
            return;
        }
        let wav = garbled(include_bytes!("../../voice/tests/fixtures/en0.wav"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("garbled.wav");
        std::fs::write(&path, wav).unwrap();
        let mut engine = Recognizer::with_model("en", "tiny").unwrap();
        for result in engine.transcribe(&path).unwrap() {
            eprintln!(
                "garbled clip heard {:?} confident={}",
                result.text, result.confident
            );
            assert!(
                !matches!(route(&result), Route::Scroll(_)),
                "{:?}",
                result.text
            );
        }
    }
}
