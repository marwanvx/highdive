use highdive_core::{
    action::{Target, instant_scroll},
    commands::scroll,
    timeline::{RequestTimer, Stage},
};
use highdive_desktop::Desktop;
use highdive_voice::{English, Final, Result};
use std::path::Path;

pub fn run(path: Option<&Path>) -> Result<()> {
    let mut engine = English::load()?;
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
        let direction = scroll(&result.text);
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
        if let Some(stream) = &mut session
            && stream.heard(result.text, direction.is_some()).is_err()
        {
            session = None;
        }
        for (stage, _, elapsed) in timeline.stages() {
            eprint!("{}={:.1}ms ", stage.name(), elapsed.as_secs_f64() * 1000.);
        }
        eprintln!(
            "{}",
            if direction.is_some() {
                "portal"
            } else {
                "ignored"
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
    let result = match path {
        Some(path) => engine.replay(path, emit),
        None => engine.listen(emit),
    };
    let closed = runtime.block_on(desktop.close());
    result?;
    closed?;
    Ok(())
}
