use crate::router::{Daemon, Routed, Router};
use highdive_core::{
    Said, VoiceEvent,
    action::{Control, Target, instant_control, instant_scroll},
    commands::Reflex,
    task::Ended,
    timeline::{RequestTimer, Stage},
};
#[cfg(target_os = "linux")]
use highdive_desktop::Desktop;
use highdive_voice::{Final, Result, TalkFeedback};
use std::{path::Path, sync::Mutex, time::Instant};

/// Per-window element counts; with `list` also role, rectangle and name of every element, to stdout only.
#[cfg(target_os = "linux")]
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
            highdive_core::note!("could not stop the agent: {e}");
        }
    }

    fn say(&self, text: &str, context: highdive_core::InputContext) -> Option<Ended> {
        // Nobody answers a prompt from here: the bar's buttons or the user's voice do, and silence is a no.
        match highdive_core::say_from(text, context) {
            Ok(Said::Ended(end)) => Some(end),
            Ok(Said::Halted(_) | Said::Answered(_)) => None,
            Err(e) if gone(&e) => None,
            Err(e) => {
                highdive_core::note!("could not reach the agent: {e}");
                None
            }
        }
    }
}

/// Run `open` on each press of the type shortcut (the release edge does nothing), on a thread of its own.
#[cfg(any(target_os = "linux", test))]
pub fn open_text_on_press(
    keys: std::sync::mpsc::Receiver<Option<bool>>,
    open: impl Fn() + Send + 'static,
) {
    std::thread::spawn(move || {
        for down in keys.into_iter().flatten() {
            if down {
                open();
            }
        }
    });
}

/// Lost or doubtful audio never acts: the bar shows what was heard and asks to repeat.
/// Some(empty text) means the audio was lost.
fn retry(result: &Final) -> Option<String> {
    if result.incomplete {
        return Some(String::new());
    }
    (!result.confident).then(|| result.text.clone())
}

#[derive(Default)]
struct Feedback {
    turn: Mutex<Option<(Instant, highdive_core::InputContext)>>,
    bus: Mutex<highdive_core::Feedback>,
    timed_out_through: Mutex<Option<Instant>>,
}

impl Feedback {
    fn begin(&self) {
        let start = Instant::now();
        *self.turn.lock().unwrap() = highdive_core::input_context().ok().map(|ctx| (start, ctx));
    }

    fn final_context(&self, end: Instant) -> Option<highdive_core::InputContext> {
        self.validate(end, highdive_core::input_context().ok())
    }

    fn validate(
        &self,
        end: Instant,
        current: Option<highdive_core::InputContext>,
    ) -> Option<highdive_core::InputContext> {
        let (start, ctx) = (*self.turn.lock().unwrap())?;
        (end >= start && self.current(end) && current == Some(ctx)).then_some(ctx)
    }

    fn capture_event(&self, event: TalkFeedback) -> VoiceEvent {
        match event {
            TalkFeedback::Push(down) => VoiceEvent::Push { down },
            TalkFeedback::Level(percent) => VoiceEvent::Level { percent },
            TalkFeedback::TimedOut { through } => {
                *self.timed_out_through.lock().unwrap() = Some(through);
                VoiceEvent::TalkTimedOut
            }
        }
    }

    fn send(&self, event: VoiceEvent) {
        self.bus.lock().unwrap().send(event);
    }

    fn current(&self, end: Instant) -> bool {
        self.timed_out_through
            .lock()
            .unwrap()
            .is_none_or(|through| end > through)
    }

    fn route_partial(&self, end: Instant, route: impl FnOnce()) {
        // Stop must not wait for the feedback socket, and routing can itself block.
        if self.current(end) {
            route();
        }
    }

    fn partial(&self, text: &str, end: Instant) {
        let mut bus = self.bus.lock().unwrap();
        // Recheck once the socket is available: the hold may have expired during routing.
        if self.current(end) {
            bus.send(VoiceEvent::Partial {
                text: highdive_core::task::clip(text),
            });
        }
    }
}

pub fn run(path: Option<&Path>) -> Result<()> {
    let (mut engine, hotkey) = super::recognizer(path.is_none())?;
    // A worker keeps the shared portal connection served while this thread blocks on the shortcut
    // threads' registration; on a current-thread runtime both wait for each other forever.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    // Speech and typed agent requests do not need a second remote desktop session.
    // Only the local scroll reflex uses this connection.
    #[cfg(target_os = "linux")]
    let mut desktop = None;
    let voice = std::sync::Arc::new(Feedback::default());
    let session = voice.clone();
    let feedback = move |event| session.send(event);
    let partial = voice.clone();
    let router = Router::with_phrases(Socket, hotkey.is_some(), highdive_core::phrases());
    let early = router.clone();
    engine.on_partial(move |text, end| {
        partial.route_partial(end, || {
            early.partial(text, end);
            partial.partial(text, end);
        });
    });
    let emit = |result: Final| -> Result<()> {
        // The producer already notified the bar, before any new key events.
        if result.talk_timed_out {
            return Ok(());
        }
        let context = if path.is_some() {
            Default::default()
        } else if let Some(ctx) = voice.final_context(result.speech_end) {
            ctx
        } else {
            return Ok(());
        };
        if let Some(error) = result.error {
            let text = error.to_string();
            // Noise is not a fault: the bar says it like any local result.
            feedback(if error == highdive_voice::SpeechError::NoWords {
                VoiceEvent::Heard { text, done: true }
            } else {
                VoiceEvent::SpeechError { message: text }
            });
            return Ok(());
        }
        let mut timer = RequestTimer::new(result.speech_end);
        timer.mark(Stage::TranscriptFinal);
        let retry = retry(&result);
        // Anything that is not a reflex is a request for the agent. The daemon shows it on the bar.
        let mut reply_timer = timer.clone();
        let routed = if retry.is_some() {
            Routed::Nothing
        } else {
            reply_timer.mark(Stage::RouteDecision);
            router.route(&result.text, context, move |end| {
                if !end.text.is_empty() {
                    reply_timer.mark(Stage::FirstReplyText);
                    let _ = highdive_core::publish(reply_timer.finish());
                }
            })
        };
        timer.mark(Stage::RouteDecision);
        match routed {
            #[cfg(windows)]
            Routed::Reflex(Reflex::Scroll(direction)) => {
                match instant_scroll(Target::Focused, direction, crate::windows::scroll) {
                    Ok(scroll) => match runtime.block_on(scroll) {
                        Ok(()) => timer.mark(Stage::FirstAction),
                        Err(e) => highdive_core::note!("scroll failed: {e}"),
                    },
                    Err(_) => highdive_core::note!("focused scroll blocked"),
                }
            }
            #[cfg(target_os = "linux")]
            Routed::Reflex(Reflex::Scroll(direction)) => {
                // A reflex that fails is said and forgotten: an error out of here would end listening.
                match instant_scroll(Target::Focused, direction, |action| action) {
                    Ok(action) => match runtime.block_on(async {
                        let connection = match &desktop {
                            Some(connection) => connection,
                            None => desktop.insert(Desktop::start().await?),
                        };
                        connection.dispatch(action).await
                    }) {
                        Ok(_) => timer.mark(Stage::FirstAction),
                        Err(e) => highdive_core::note!("scroll failed: {e}"),
                    },
                    Err(_) => highdive_core::note!("focused scroll blocked"),
                }
            }
            Routed::Reflex(reflex) => {
                if let Some(control) = reflex.control() {
                    // The same executor and the same functions as the agent's volume and media tools.
                    let media = control == Control::PlayPause;
                    match instant_control(control, |authorized| async move {
                        if media {
                            highdive_agent::control::media(authorized).await
                        } else {
                            highdive_agent::control::volume(authorized).await
                        }
                    }) {
                        Ok(run) => {
                            match runtime.block_on(run) {
                                Ok(state) => highdive_core::note!("{reflex:?}: {state}"),
                                Err(e) => highdive_core::note!("{reflex:?} failed: {e}"),
                            }
                            timer.mark(Stage::FirstAction);
                        }
                        Err(_) => highdive_core::note!("volume and media control blocked"),
                    }
                }
            }
            _ => {}
        }
        let timeline = timer.finish();
        let done = routed != Routed::Agent;
        if let Some(text) = &retry {
            feedback(VoiceEvent::Retry { text: text.clone() });
        } else if routed != Routed::Agent {
            feedback(VoiceEvent::Heard {
                text: result.text,
                done,
            });
        }
        let times: String = timeline
            .stages()
            .map(|(stage, _, elapsed)| {
                format!("{}={:.1}ms ", stage.name(), elapsed.as_secs_f64() * 1000.)
            })
            .collect();
        highdive_core::note!(
            "{times}{}",
            match routed {
                _ if retry.is_some() => "retry",
                Routed::Halted => "halted",
                Routed::Reflex(Reflex::Scroll(_)) => "portal",
                Routed::Reflex(_) => "control",
                _ => "ignored",
            }
        );
        if routed != Routed::Agent
            && let Err(err) = highdive_core::publish(timeline)
            && !gone(&err)
        {
            highdive_core::note!("could not publish timeline: {err}");
        }
        Ok(())
    };
    let result = match path {
        Some(path) => engine.replay(path, emit),
        // Registered only for a live session: replay needs no permission.
        None => {
            // The feedback socket accepts audio events only. A shortcut diagnostic sent
            // as a task status would close it and discard the first speech events.
            let keys = super::talk_keys(hotkey)?;
            engine.listen_with_feedback(keys, emit, |event| {
                if event == TalkFeedback::Push(true) {
                    voice.begin();
                }
                voice.send(voice.capture_event(event))
            })
        }
    };
    #[cfg(target_os = "linux")]
    if let Some(desktop) = desktop {
        let closed = runtime.block_on(desktop.close());
        result?;
        closed?;
        return Ok(());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use highdive_voice::Recognizer;
    use std::time::Duration;

    #[test]
    fn stopped_or_superseded_voice_input_never_reaches_the_router() {
        let voice = Feedback::default();
        let start = Instant::now();
        let snapshot = |n| highdive_core::InputContext {
            stops: Some(n),
            prompt: None,
            typed: false,
        };
        *voice.turn.lock().unwrap() = Some((start, snapshot(3)));
        assert!(voice.validate(start, Some(snapshot(4))).is_none());
        assert!(voice.validate(start, None).is_none());
        assert!(voice.validate(start, Some(snapshot(3))).is_some());
        *voice.turn.lock().unwrap() = Some((start + Duration::from_secs(1), snapshot(4)));
        assert!(voice.validate(start, Some(snapshot(4))).is_none());
    }

    #[test]
    fn expired_hold_cannot_route_a_late_partial_even_after_a_new_press() {
        let voice = Feedback::default();
        let expiry = Instant::now();
        let mut routed = Vec::new();
        voice.route_partial(expiry, || routed.push("before timeout"));
        assert!(matches!(
            voice.capture_event(TalkFeedback::TimedOut { through: expiry }),
            VoiceEvent::TalkTimedOut
        ));
        assert!(matches!(
            voice.capture_event(TalkFeedback::Push(true)),
            VoiceEvent::Push { down: true }
        ));
        voice.route_partial(expiry, || routed.push("expired"));
        voice.route_partial(expiry + Duration::from_millis(16), || routed.push("fresh"));
        assert_eq!(routed, ["before timeout", "fresh"]);
    }

    fn heard(text: &str, incomplete: bool) -> Final {
        Final {
            speech_end: Instant::now(),
            text: text.into(),
            incomplete,
            talk_timed_out: false,
            error: None,
            confident: true,
            latency: Duration::ZERO,
        }
    }

    #[test]
    fn only_a_press_of_the_type_shortcut_opens_the_text_box() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        };
        let (edges, keys) = mpsc::channel();
        let opened = Arc::new(AtomicUsize::new(0));
        let count = opened.clone();
        let (done, finished) = mpsc::channel();
        open_text_on_press(keys, move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = done.send(());
        });
        for edge in [true, false, true, false] {
            edges.send(Some(edge)).unwrap();
        }
        // Two presses, two opens; the two releases opened nothing.
        for _ in 0..2 {
            finished.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        drop(edges);
        assert!(finished.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn complete_command_is_not_retried() {
        assert_eq!(retry(&heard("Scroll down.", false)), None);
    }

    #[test]
    fn doubtful_text_is_shown_not_run_even_if_it_is_a_command() {
        let mut result = heard("scroll down", false);
        result.confident = false;
        assert_eq!(retry(&result), Some("scroll down".into()));
    }

    #[test]
    fn lost_audio_never_acts_even_if_the_text_looks_like_a_command() {
        assert_eq!(retry(&heard("scroll down", true)), Some(String::new()));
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
        if !Recognizer::has_model("tiny", "en").unwrap() {
            eprintln!("skipping garbled clip: Moonshine tiny is not installed");
            return;
        }
        let wav = garbled(include_bytes!("../../voice/tests/fixtures/en0.wav"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("garbled.wav");
        std::fs::write(&path, wav).unwrap();
        let mut engine = Recognizer::with_model("tiny", "en").unwrap();
        for result in engine.transcribe(&path).unwrap() {
            eprintln!(
                "garbled clip heard {:?} confident={}",
                result.text, result.confident
            );
            assert!(
                retry(&result).is_some() || highdive_core::commands::scroll(&result.text).is_none(),
                "{:?}",
                result.text
            );
        }
    }
}
