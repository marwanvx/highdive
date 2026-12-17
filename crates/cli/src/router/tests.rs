//! A scripted voice stream against a fake daemon.
use super::*;
use highdive_core::commands::Scroll;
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

    fn ask(&self, request: &str) {
        self.asks.lock().unwrap().push(request.into());
    }
}

/// What the recognizer says, in order: partials while a phrase is spoken, then its final.
enum Heard {
    Partial(&'static str),
    Final(&'static str),
}

fn play(script: &[Heard]) -> (Vec<Routed>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let router = Router::new(fake.clone());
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
    for (text, pause) in [
        ("stop", false),
        ("Cancel.", false),
        ("وقف", false),
        ("خلاص", false),
        ("pause", true),
        ("استنى", true),
    ] {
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
