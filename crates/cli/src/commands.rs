use crate::router::{Daemon, Routed, Router};
use highdive_core::debuglog::{self, Entry};
use highdive_core::{
    Said, VoiceEvent,
    recording::Recording,
    task::Ended,
    timeline::{RequestTimer, Stage},
};
use highdive_voice::{Control, Final, Result, TalkFeedback};
use std::{
    io::BufRead,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
    },
    thread,
    time::Instant,
};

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
    fn halt(&self, pause: bool) -> bool {
        let sent = if pause {
            highdive_core::pause()
        } else {
            highdive_core::stop()
        };
        sent.unwrap_or_else(|e| {
            if !gone(&e) {
                highdive_core::note!("could not stop the agent: {e}");
            }
            // Unknown: the rest of the sentence must not run.
            true
        })
    }

    fn say(&self, text: &str, context: highdive_core::InputContext) -> Option<Ended> {
        // Nobody answers a prompt from here: the bar's buttons or the user's voice do, and silence is a no.
        ended(highdive_core::say_from(text, context))
    }

    fn record(&self, recording: &Recording, context: highdive_core::InputContext) -> Option<Ended> {
        ended(highdive_core::say_recording(recording, context))
    }
}

fn ended(said: std::io::Result<Said>) -> Option<Ended> {
    match said {
        Ok(Said::Ended(end)) => Some(end),
        Ok(Said::Halted(_) | Said::Answered(_) | Said::Live) => None,
        Err(e) if gone(&e) => None,
        Err(e) => {
            highdive_core::note!("could not reach the agent: {e}");
            None
        }
    }
}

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

fn speech_error(error: highdive_voice::SpeechError) -> &'static str {
    use highdive_voice::SpeechError as E;
    match error {
        E::Consent => "settings_changed",
        E::Key | E::Keyring | E::MissingKey => "speech_key",
        E::Network => "speech_network",
        E::Timeout => "speech_timeout",
        E::NoMicrophone | E::MicrophoneBlocked | E::Microphone => "microphone",
        E::NoWords => "no_words",
        E::Runtime | E::ModelPath | E::Decoder => "recognizer",
    }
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
    key_down: AtomicBool,
    mic_on: AtomicBool,
    /// The current utterance began under a held key with the mic button off.
    keyed: AtomicBool,
}

impl Feedback {
    fn note(&self, control: Control) {
        match control {
            Control::Key(down) => self.key_down.store(down, Ordering::SeqCst),
            Control::Open(on) => self.mic_on.store(on, Ordering::SeqCst),
            Control::Lost => self.key_down.store(false, Ordering::SeqCst),
        }
    }

    fn begin(&self) {
        let start = Instant::now();
        let keyed = self.key_down.load(Ordering::SeqCst) && !self.mic_on.load(Ordering::SeqCst);
        self.keyed.store(keyed, Ordering::SeqCst);
        *self.turn.lock().unwrap() = highdive_core::input_context().ok().map(|ctx| (start, ctx));
    }

    /// The utterance itself moved the stop count, so its final must not count as superseded. Any
    /// other stop since it began, such as one its own first words caused, still ends it.
    fn renew(&self, current: Option<highdive_core::InputContext>) {
        if let (Some((_, ctx)), Some(current)) = (&mut *self.turn.lock().unwrap(), current)
            && current.stops <= ctx.stops.map(|n| n + 1)
        {
            *ctx = current;
        }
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
            // For the debug log only, which `record_turn` has seen.
            TalkFeedback::Ended { .. } => unreachable!("not sent to the bar"),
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
}

/// Both ways to talk feed one stream. The key is bound beside the button: the desktop may ask the
/// user first or refuse, and the button must work either way. With no button to wait for (a terminal),
/// the mic is on from the start. A line that is a JSON string is text the user typed.
pub(crate) fn controls(
    bind: impl FnOnce() -> Result<Option<Receiver<Option<bool>>>> + Send + 'static,
    button: Option<impl BufRead + Send + 'static>,
    refused: impl FnOnce(String) + Send + 'static,
    gone: impl FnOnce() + Send + 'static,
    send: impl Fn(Control) + Clone + Send + 'static,
    types: impl Fn(String) + Send + 'static,
) {
    match button {
        Some(button) => {
            let send = send.clone();
            thread::spawn(move || {
                for line in button.lines().map_while(std::io::Result::ok) {
                    match line.as_str() {
                        "open" => send(Control::Open(true)),
                        "close" => send(Control::Open(false)),
                        _ => {
                            if let Ok(text) = serde_json::from_str(&line) {
                                types(text);
                            }
                        }
                    }
                }
                gone();
            });
        }
        None => send(Control::Open(true)),
    }
    thread::spawn(move || match bind() {
        Ok(keys) => {
            for edge in keys.into_iter().flatten() {
                send(edge.map_or(Control::Lost, Control::Key));
            }
        }
        Err(e) => refused(e.to_string()),
    });
}

/// `bar`: the mic button's "open" and "close" arrive on stdin, and its end is the bar's.
pub fn run(path: Option<&Path>, bar: bool) -> Result<()> {
    if path.is_none() && highdive_core::live_settings()?.is_some() {
        return crate::live::listen(bar);
    }
    let (mut engine, hotkey, warm) = super::recognizer(path.is_none())?;
    let voice = Arc::new(Feedback::default());
    let session = voice.clone();
    let feedback = move |event| session.send(event);
    let partial = voice.clone();
    let router = Router::with_phrases(Socket, false, highdive_core::phrases());
    let early = router.clone();
    engine.on_partial(move |text, end| {
        partial.route_partial(end, || {
            if early.partial(text, end) {
                partial.renew(highdive_core::input_context().ok());
            }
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
            debuglog::record(Entry::VoiceResult {
                outcome: speech_error(error),
            });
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
            let router = router.with_key(voice.keyed.load(Ordering::SeqCst));
            let finished = move |end: &Ended| {
                if !end.text.is_empty() {
                    reply_timer.mark(Stage::FirstReplyText);
                    let _ = highdive_core::publish(reply_timer.finish());
                }
            };
            match result.recording {
                Some(recording) => router.record(recording, context, finished),
                None => router.route(&result.text, context, finished),
            }
        };
        timer.mark(Stage::RouteDecision);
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
        let outcome = match routed {
            _ if retry.is_some() => "retry",
            Routed::Halted => "halted",
            Routed::Agent => "agent",
            Routed::Nothing => "ignored",
        };
        highdive_core::note!("{times}{outcome}");
        debuglog::record(Entry::VoiceResult { outcome });
        if routed != Routed::Agent
            && let Err(err) = highdive_core::publish(timeline)
            && !gone(&err)
        {
            highdive_core::note!("could not publish timeline: {err}");
        }
        Ok(())
    };
    match path {
        Some(path) => engine.replay(path, emit),
        // Registered only for a live session: replay needs no permission.
        None => {
            let (tx, heard) = channel();
            let state = voice.clone();
            let warm = Arc::new(warm);
            let send = move |control| {
                state.note(control);
                if matches!(control, Control::Key(true) | Control::Open(true)) {
                    warm();
                }
                let _ = tx.send(control);
            };
            let refused = voice.clone();
            controls(
                move || super::talk_keys(hotkey),
                bar.then(|| std::io::BufReader::new(std::io::stdin())),
                move |message| {
                    highdive_core::note!("highdive: {message}");
                    refused.send(VoiceEvent::SpeechError { message });
                },
                || std::process::exit(0),
                send,
                // Only a live model gets typed text from here.
                |_| {},
            );
            // The feedback socket accepts audio events only. A shortcut diagnostic sent
            // as a task status would close it and discard the first speech events.
            engine.listen_with_feedback(heard, emit, |event| {
                if let TalkFeedback::Ended { why, ms } = event {
                    debuglog::record(Entry::VoiceEnd { why, ms });
                    return;
                }
                if event == TalkFeedback::Push(true) {
                    voice.begin();
                    debuglog::record(Entry::VoiceStart);
                }
                voice.send(voice.capture_event(event))
            })
        }
    }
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
        // "Stop the music" with nothing running: its own early stop does not drop the sentence.
        voice.renew(Some(snapshot(4)));
        assert!(voice.validate(start, Some(snapshot(4))).is_some());
        assert!(voice.validate(start, Some(snapshot(5))).is_none());
        // Two stops: one of them ended a task, so the sentence was a stop.
        voice.renew(Some(snapshot(6)));
        assert!(voice.validate(start, Some(snapshot(6))).is_none());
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

    fn wired(
        bind: impl FnOnce() -> Result<Option<Receiver<Option<bool>>>> + Send + 'static,
        lines: &'static str,
    ) -> (Vec<Control>, Vec<String>) {
        let (tx, sent) = channel();
        let (says, refusals) = channel();
        let (end, ended) = channel();
        controls(
            bind,
            Some(lines.as_bytes()),
            move |why| says.send(why).unwrap(),
            move || end.send(()).unwrap(),
            move |control| tx.send(control).unwrap(),
            |_| {},
        );
        ended.recv_timeout(Duration::from_secs(3)).unwrap();
        // Both senders end with their threads.
        (sent.iter().collect(), refusals.iter().collect())
    }

    #[test]
    fn a_refused_shortcut_is_said_once_and_the_button_still_works() {
        let (sent, refusals) = wired(|| Err("refused".into()), "open\nnoise\nclose\n");
        assert_eq!(sent, [Control::Open(true), Control::Open(false)]);
        assert_eq!(refusals, ["refused"]);
    }

    #[test]
    fn key_edges_and_a_lost_session_become_controls() {
        let (edges, keys) = channel();
        for edge in [Some(true), Some(false), None] {
            edges.send(edge).unwrap();
        }
        drop(edges);
        let (sent, refusals) = wired(move || Ok(Some(keys)), "");
        assert_eq!(
            sent,
            [Control::Key(true), Control::Key(false), Control::Lost]
        );
        assert!(refusals.is_empty());
    }

    #[test]
    fn only_a_held_key_with_the_mic_off_can_say_yes() {
        let voice = Feedback::default();
        let keyed = |controls: &[Control]| {
            controls.iter().for_each(|&c| voice.note(c));
            voice.begin();
            voice.keyed.load(Ordering::SeqCst)
        };
        assert!(keyed(&[Control::Key(true)]));
        assert!(!keyed(&[Control::Open(true)]));
        assert!(!keyed(&[Control::Open(false), Control::Key(false)]));
    }

    fn heard(text: &str, incomplete: bool) -> Final {
        Final {
            speech_end: Instant::now(),
            text: text.into(),
            recording: None,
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
        for _ in 0..2 {
            finished.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        drop(edges);
        assert!(finished.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn complete_command_is_not_retried() {
        assert_eq!(retry(&heard("Stop.", false)), None);
    }

    #[test]
    fn doubtful_text_is_shown_not_run_even_if_it_is_a_command() {
        let mut result = heard("stop", false);
        result.confident = false;
        assert_eq!(retry(&result), Some("stop".into()));
    }

    #[test]
    fn lost_audio_never_acts_even_if_the_text_looks_like_a_command() {
        assert_eq!(retry(&heard("stop", true)), Some(String::new()));
    }

    /// A clip played backwards over noise: whatever the model makes of it, it is no command.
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
    fn garbled_clip_through_the_real_model_is_no_command() {
        if Recognizer::whisper("base", "en").is_err() {
            eprintln!("skipping garbled clip: whisper.cpp and its base model are not installed");
            return;
        }
        let wav = garbled(include_bytes!("../../voice/tests/fixtures/en0.wav"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("garbled.wav");
        std::fs::write(&path, wav).unwrap();
        let mut engine = Recognizer::whisper("base", "en").unwrap();
        for result in engine.transcribe(&path).unwrap() {
            eprintln!(
                "garbled clip heard {:?} confident={}",
                result.text, result.confident
            );
            let command = highdive_core::commands::reflex(&result.text).is_some()
                || highdive_core::commands::answer(&result.text).is_some();
            assert!(retry(&result).is_some() || !command, "{:?}", result.text);
        }
    }
}
