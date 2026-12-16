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
    /// Nothing runs; the bar asks the user to repeat. Empty text: audio was lost.
    Retry(String),
}

fn route(result: &Final) -> Route {
    if result.incomplete {
        return Route::Retry(String::new());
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
    use std::time::{Duration, Instant};

    fn heard(text: &str, incomplete: bool) -> Final {
        Final {
            speech_end: Instant::now(),
            text: text.into(),
            incomplete,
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
    fn lost_audio_never_acts_even_if_the_text_looks_like_a_command() {
        assert_eq!(
            route(&heard("scroll down", true)),
            Route::Retry(String::new())
        );
    }
}
