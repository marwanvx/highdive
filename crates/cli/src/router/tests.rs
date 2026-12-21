//! A scripted voice stream against a fake daemon.
use super::*;
use highdive_core::commands::{Phrases, Scroll, reflex};
use std::{sync::Mutex, time::Duration};

#[derive(Default)]
struct Fake {
    halts: Mutex<Vec<bool>>,
    asks: Mutex<Vec<String>>,
}

impl Daemon for Arc<Fake> {
    fn halt(&self, pause: bool) {
        self.halts.lock().unwrap().push(pause);
    }

    fn say(&self, text: &str, _: highdive_core::InputContext) -> Option<Ended> {
        self.asks.lock().unwrap().push(text.into());
        None
    }
}

/// What the recognizer says, in order: partials while a phrase is spoken, then its final.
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
    let routed = script
        .iter()
        .filter_map(|heard| match heard {
            Heard::Partial(text) => {
                router.partial(text, Instant::now());
                None
            }
            Heard::Final(text) => Some(router.heard(text)),
        })
        .collect();
    // Requests run on their own thread.
    for _ in 0..100 {
        if fake.asks.lock().unwrap().len()
            == script
                .iter()
                .filter(
                    |h| matches!(h, Heard::Final(t) if reflex(t).is_none() && !t.trim().is_empty()),
                )
                .count()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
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
fn nothing_is_asked_while_speech_is_still_going_or_for_a_reflex() {
    // Partials of a request and every local reflex: the agent is never asked, so nothing is uploaded.
    let (routed, fake) = play(&[
        Heard::Partial("open"),
        Heard::Partial("open you"),
        Heard::Partial("open youtube"),
        Heard::Final("scroll down"),
        Heard::Final("turn the volume up"),
        Heard::Final("mute"),
        Heard::Final("   "),
    ]);
    assert!(fake.asks.lock().unwrap().is_empty());
    assert_eq!(routed.iter().filter(|r| **r == Routed::Agent).count(), 0);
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
fn volume_and_media_reflexes_are_left_to_the_caller_and_never_asked_of_the_agent() {
    let (routed, fake) = play(&[
        Heard::Final("turn the volume up"),
        Heard::Final("raise the volume"),
        Heard::Final("mute"),
        Heard::Final("pause the music"),
        Heard::Final("pause"),
    ]);
    assert_eq!(
        routed,
        [
            Routed::Reflex(Reflex::VolumeUp),
            Routed::Reflex(Reflex::VolumeUp),
            Routed::Reflex(Reflex::ToggleMute),
            Routed::Reflex(Reflex::PlayPause),
            Routed::Halted,
        ]
    );
    assert!(fake.asks.lock().unwrap().is_empty());
    assert_eq!(
        *fake.halts.lock().unwrap(),
        [true],
        "a bare pause is the agent's"
    );
}

#[test]
fn scroll_is_left_to_the_caller_and_silence_goes_nowhere() {
    let (routed, fake) = play(&[Heard::Final("scroll down"), Heard::Final("  ")]);
    assert_eq!(
        routed,
        [
            Routed::Reflex(Reflex::Scroll(Scroll::Down)),
            Routed::Nothing
        ]
    );
    assert!(fake.halts.lock().unwrap().is_empty() && fake.asks.lock().unwrap().is_empty());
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
