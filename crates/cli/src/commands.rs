use highdive_core::{
    action::{Target, instant_scroll},
    commands::scroll,
    timeline::{RequestTimer, Stage},
};
use highdive_desktop::Desktop;
use highdive_voice::{Final, Result};
use std::path::Path;

/// Per-window element counts; with `list` also role, rectangle and name of every element, to stdout only.
#[tokio::main(flavor = "current_thread")]
pub async fn elements(list: bool) -> Result<()> {
    for row in highdive_desktop::elements::survey::survey().await? {
        let focus = if row.focused { "*" } else { " " };
        let ms = row.took.as_secs_f64() * 1000.;
        match row.outcome {
            Ok((found, complete)) => {
                let mut roles = std::collections::BTreeMap::new();
                for e in &found {
                    *roles.entry(e.role).or_insert(0) += 1;
                }
                let roles: Vec<_> = roles.iter().map(|(r, n)| format!("{r}={n}")).collect();
                let partial = if complete { "" } else { " partial" };
                println!(
                    "{focus} {:<20} elements={} {} {ms:.0}ms{partial}",
                    row.app,
                    found.len(),
                    roles.join(" ")
                );
                if list {
                    for e in found {
                        let r = e.rect;
                        println!(
                            "    {} {},{} {}x{} {:?}",
                            e.role, r.x, r.y, r.width, r.height, e.name
                        );
                    }
                }
            }
            Err(why) => println!("{focus} {:<20} none ({why}) {ms:.0}ms", row.app),
        }
    }
    Ok(())
}

/// A spoken request to the agent. No terminal is listening, so a confirmation is a no and the
/// agent's question stays on the bar for the user to answer by speaking again.
fn ask(request: &str) {
    match highdive_core::ask(request, |_| {}, |_| false) {
        Ok(_) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) => {}
        Err(e) => eprintln!("could not ask the agent: {e}"),
    }
}

pub fn run(path: Option<&Path>) -> Result<()> {
    let mut engine = super::recognizer()?;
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
        // Anything that is not a reflex is a request for the agent. The daemon shows it on the bar.
        if direction.is_none() && !result.text.trim().is_empty() {
            let request = result.text.clone();
            std::thread::spawn(move || ask(&request));
        }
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
