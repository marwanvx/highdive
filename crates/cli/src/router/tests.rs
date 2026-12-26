//! A scripted voice stream against a fake daemon.
use super::*;
use highdive_core::commands::Phrases;
use highdive_core::recording::Recording;
use std::{
    sync::{Condvar, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Fake {
    halts: Mutex<Vec<bool>>,
    asks: Mutex<Vec<String>>,
    asked: Condvar,
    acting: bool,
}

impl Fake {
    /// Requests run on their own thread, which a busy machine may start late.
    fn wait_for(&self, asks: usize) {
        let _ = self
            .asked
            .wait_timeout_while(self.asks.lock().unwrap(), Duration::from_secs(10), |a| {
                a.len() < asks
            })
            .unwrap();
    }
}

impl Daemon for Arc<Fake> {
    fn halt(&self, pause: bool) -> bool {
        self.halts.lock().unwrap().push(pause);
        self.acting
    }

    fn say(&self, text: &str, _: highdive_core::InputContext) -> Option<Ended> {
        self.asks.lock().unwrap().push(text.into());
        self.asked.notify_all();
        None
    }

    fn record(&self, recording: &Recording, _: highdive_core::InputContext) -> Option<Ended> {
        self.asks.lock().unwrap().push(format!("{recording:?}"));
        self.asked.notify_all();
        None
    }
}

enum Heard {
    Partial(&'static str),
    Final(&'static str),
}

fn play(script: &[Heard]) -> (Vec<Routed>, Arc<Fake>) {
    play_as(true, script)
}

fn play_as(push_to_talk: bool, script: &[Heard]) -> (Vec<Routed>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let router = Router::new(fake.clone(), push_to_talk);
    let routed: Vec<_> = script
        .iter()
        .filter_map(|heard| match heard {
            Heard::Partial(text) => {
                router.partial(text, Instant::now());
                None
            }
            Heard::Final(text) => Some(router.heard(text)),
        })
        .collect();
    fake.wait_for(routed.iter().filter(|r| **r == Routed::Agent).count());
    (routed, fake)
}

#[test]
fn a_spoken_stop_reaches_the_supervisor_and_never_the_agent() {
    for (text, pause) in [("stop", false), ("Cancel.", false), ("pause", true)] {
        let (routed, fake) = play(&[Heard::Final(text)]);
        assert_eq!(routed, [Routed::Halted], "{text}");
        assert_eq!(*fake.halts.lock().unwrap(), [pause], "{text}");
        assert!(
            fake.asks.lock().unwrap().is_empty(),
            "{text} reached the agent"
        );
    }
}

#[test]
fn a_partial_stop_that_stopped_nothing_may_start_a_sentence() {
    for acting in [false, true] {
        let router = Router::new(
            Arc::new(Fake {
                acting,
                ..Default::default()
            }),
            true,
        );
        assert_eq!(router.partial("stop", Instant::now()), !acting);
        assert!(!router.partial("stop the music", Instant::now()));
    }
}

#[test]
fn a_stop_is_heard_in_the_partial_before_the_final() {
    let (routed, fake) = play(&[Heard::Partial("stop"), Heard::Final("stop")]);
    assert_eq!(routed, [Routed::Halted]);
    assert_eq!(
        fake.halts.lock().unwrap().len(),
        2,
        "the first one already stopped it"
    );
}

#[test]
fn nothing_is_asked_while_speech_is_still_going() {
    // Partials of a request: the agent is never asked, so nothing is uploaded.
    let (routed, fake) = play(&[
        Heard::Partial("open"),
        Heard::Partial("open you"),
        Heard::Partial("open youtube"),
        Heard::Final("   "),
    ]);
    assert!(fake.asks.lock().unwrap().is_empty());
    assert_eq!(routed, [Routed::Nothing]);
    // The same words as a finished request are the one thing that asks.
    let (routed, fake) = play(&[Heard::Partial("open youtube"), Heard::Final("open youtube")]);
    assert_eq!(routed, [Routed::Agent]);
    assert_eq!(*fake.asks.lock().unwrap(), ["open youtube"]);
}

#[test]
fn only_a_whole_utterance_stops_and_the_rest_goes_to_the_agent() {
    let (routed, fake) = play(&[
        Heard::Partial("stop the"),
        Heard::Partial("don't stop"),
        Heard::Final("stop the music"),
        Heard::Final("open youtube"),
        Heard::Final("she said stop"),
    ]);
    assert_eq!(routed, [Routed::Agent, Routed::Agent, Routed::Agent]);
    assert!(fake.halts.lock().unwrap().is_empty());
    let mut asks = fake.asks.lock().unwrap().clone();
    asks.sort();
    assert_eq!(asks, ["open youtube", "she said stop", "stop the music"]);
}

#[test]
fn spoken_scroll_and_volume_are_ordinary_requests() {
    for (code, text) in [
        ("en", "scroll down"),
        ("en", "volume up"),
        ("es", "sube el volumen"),
        ("ja", "下にスクロール"),
    ] {
        let fake = Arc::new(Fake::default());
        let router = Router::with_phrases(fake.clone(), true, Phrases::for_language(code));
        router.partial(text, Instant::now());
        assert_eq!(router.heard(text), Routed::Agent, "{code} {text}");
        fake.wait_for(1);
        assert_eq!(*fake.asks.lock().unwrap(), [text], "{code}");
        assert!(fake.halts.lock().unwrap().is_empty(), "{code} {text}");
    }
}

/// The daemon routes a yes or no (it knows the open prompt), so the router only has to keep a yes out
/// of hands-free, where any voice the microphone catches would otherwise allow a risky action.
#[test]
fn a_spoken_yes_goes_to_the_daemon_only_with_the_talk_key() {
    for yes in ["yes", "Yeah.", "Allow it!"] {
        let (routed, fake) = play_as(true, &[Heard::Final(yes)]);
        assert_eq!(routed, [Routed::Agent], "{yes} with the key");
        assert_eq!(*fake.asks.lock().unwrap(), [yes]);
        let (routed, fake) = play_as(false, &[Heard::Final(yes)]);
        assert_eq!(routed, [Routed::Nothing], "{yes} hands-free");
        assert!(
            fake.asks.lock().unwrap().is_empty(),
            "{yes} reached the daemon"
        );
    }
}

#[test]
fn a_spoken_no_and_stop_still_work_hands_free() {
    let (routed, fake) = play_as(false, &[Heard::Final("no"), Heard::Final("stop")]);
    assert_eq!(routed, [Routed::Agent, Routed::Halted]);
    assert_eq!(*fake.asks.lock().unwrap(), ["no"]);
    assert_eq!(*fake.halts.lock().unwrap(), [false]);
}

#[test]
fn a_stop_in_the_voice_language_halts_and_english_still_does() {
    let fake = Arc::new(Fake::default());
    let router = Router::with_phrases(fake.clone(), true, Phrases::for_language("es"));
    router.partial("detente", Instant::now());
    assert_eq!(router.heard("¡Detente!"), Routed::Halted);
    assert_eq!(router.heard("stop"), Routed::Halted);
    assert_eq!(*fake.halts.lock().unwrap(), [false, false, false]);
    // A sentence that merely starts with a stop word is a request, in either language.
    assert_eq!(router.heard("para abrir el navegador"), Routed::Agent);
    // Without the language, its words are an ordinary request.
    let english = Router::new(fake.clone(), true);
    assert_eq!(english.heard("detente"), Routed::Agent);
}
