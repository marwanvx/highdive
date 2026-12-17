//! A scripted voice stream against a fake daemon.
use super::*;
use highdive_core::commands::Scroll;
use std::{sync::Mutex, time::Duration};

#[derive(Default)]
struct Fake {
    halts: Mutex<Vec<bool>>,
    asks: Mutex<Vec<String>>,
    answers: Mutex<Vec<(u64, bool)>>,
    /// What the task says after it was asked, in order: an approval for the action with this id.
    prompts: Mutex<Vec<u64>>,
}

impl Daemon for Arc<Fake> {
    fn halt(&self, pause: bool) {
        self.halts.lock().unwrap().push(pause);
    }

    fn ask(&self, request: &str, seen: &mut dyn FnMut(&TaskEvent)) {
        self.asks.lock().unwrap().push(request.into());
        for id in self.prompts.lock().unwrap().drain(..) {
            seen(&TaskEvent::Approve {
                text: "Chord([28])".into(),
                id,
            });
        }
    }

    fn answer(&self, id: u64, yes: bool) {
        self.answers.lock().unwrap().push((id, yes));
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
        Heard::Final("علي الصوت"),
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

/// The agent asks for approval while the user speaks: the router sees the prompt, so a whole-utterance
/// yes or no answers it, bound to that prompt's id, and the same words with no prompt are a request.
#[test]
fn a_spoken_yes_or_no_answers_the_open_prompt_only() {
    let fake = Arc::new(Fake::default());
    fake.prompts.lock().unwrap().push(7);
    let router = Router::new(fake.clone());
    assert_eq!(
        router.heard("no"),
        Routed::Agent,
        "no prompt yet: a request"
    );
    for _ in 0..100 {
        if router.prompt.lock().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(router.heard("yes, and send it to everyone"), Routed::Agent);
    assert_eq!(router.heard("أيوه"), Routed::Answered(true));
    assert_eq!(*fake.answers.lock().unwrap(), [(7, true)]);
    // One prompt, one answer: a second yes is just words for the agent.
    assert_eq!(router.heard("yes"), Routed::Agent);
    assert_eq!(fake.answers.lock().unwrap().len(), 1);
}

#[test]
fn stop_beats_an_open_prompt_and_is_never_an_answer() {
    let fake = Arc::new(Fake::default());
    fake.prompts.lock().unwrap().push(3);
    let router = Router::new(fake.clone());
    router.heard("click send");
    for _ in 0..100 {
        if router.prompt.lock().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(router.heard("cancel"), Routed::Halted);
    assert!(fake.answers.lock().unwrap().is_empty());
    assert_eq!(*fake.halts.lock().unwrap(), [false]);
}
