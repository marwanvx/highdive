use crate::router::{Daemon, Routed, Router};
use highdive_core::{
    action::{Control, Target, instant_control, instant_scroll},
    commands::Reflex,
    task::TaskEvent,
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

/// The running daemon, over its control socket. Nothing here needs a terminal: a confirmation is
/// answered on the bar, and the agent's question stays there for the user to answer by speaking.
struct Socket;

fn gone(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

impl Daemon for Socket {
    fn halt(&self, pause: bool) {
        let sent = if pause {
            highdive_core::pause()
        } else {
            highdive_core::stop()
        };
        if let Err(e) = sent
            && !gone(&e)
        {
            eprintln!("could not stop the agent: {e}");
        }
    }

    fn ask(&self, request: &str, seen: &mut dyn FnMut(&TaskEvent)) {
        // Nobody answers a prompt from here: the bar's buttons or the user's voice do, and silence is a no.
        match highdive_core::ask(request, seen, |_| None) {
            Ok(_) => {}
            Err(e) if gone(&e) => {}
            Err(e) => eprintln!("could not ask the agent: {e}"),
        }
    }

    fn answer(&self, id: u64, yes: bool) {
        match highdive_core::answer(id, yes) {
            Ok(true) => {}
            Ok(false) => eprintln!("that prompt is already over"),
            Err(e) if gone(&e) => {}
            Err(e) => eprintln!("could not answer the prompt: {e}"),
        }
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
    let router = Router::new(Socket);
    let early = router.clone();
    engine.on_partial(move |text, end| early.partial(text, end));
    let emit = |result: Final| -> Result<()> {
        let mut timer = RequestTimer::new(result.speech_end);
        timer.mark(Stage::TranscriptFinal);
        // Anything that is not a reflex is a request for the agent. The daemon shows it on the bar.
        let routed = router.heard(&result.text);
        timer.mark(Stage::RouteDecision);
        match routed {
            Routed::Reflex(Reflex::Scroll(direction)) => {
                let dispatch = instant_scroll(Target::Focused, direction, |action| {
                    desktop.dispatch(action)
                })
                .map_err(|_| "focused scroll blocked")?;
                runtime.block_on(dispatch).map_err(|e| e.to_string())?;
                timer.mark(Stage::FirstAction);
            }
            Routed::Reflex(reflex) => {
                if let Some(control) = reflex.control() {
                    // The same executor and the same functions as the agent's volume and media tools.
                    let media = control == Control::PlayPause;
                    let run = instant_control(control, |authorized| async move {
                        if media {
                            highdive_agent::control::media(authorized).await
                        } else {
                            highdive_agent::control::volume(authorized).await
                        }
                    })
                    .map_err(|_| "volume and media control blocked")?;
                    match runtime.block_on(run) {
                        Ok(state) => eprintln!("{reflex:?}: {state}"),
                        Err(e) => eprintln!("{reflex:?} failed: {e}"),
                    }
                    timer.mark(Stage::FirstAction);
                }
            }
            _ => {}
        }
        let timeline = timer.finish();
        let done = matches!(
            routed,
            Routed::Halted | Routed::Answered(_) | Routed::Reflex(_)
        );
        if let Some(stream) = &mut session
            && stream.heard(result.text, done).is_err()
        {
            session = None;
        }
        for (stage, _, elapsed) in timeline.stages() {
            eprint!("{}={:.1}ms ", stage.name(), elapsed.as_secs_f64() * 1000.);
        }
        eprintln!(
            "{}",
            match routed {
                Routed::Halted => "halted",
                Routed::Answered(_) => "answered",
                Routed::Reflex(Reflex::Scroll(_)) => "portal",
                Routed::Reflex(_) => "control",
                _ => "ignored",
            }
        );
        if let Err(err) = highdive_core::publish(timeline)
            && !gone(&err)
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
