//! What happens to each thing the recognizer hears. Stop, cancel and pause are matched here, on the
//! device, and go straight to the daemon's supervisor: never to an engine, and not only after the
//! final, because a partial that already reads "stop" is a few hundred milliseconds earlier.
use highdive_core::{
    commands::{Phrases, Reflex},
    recording::Recording,
    task::Ended,
};
use std::{sync::Arc, time::Instant};

pub trait Daemon: Send + Sync + 'static {
    /// Stop (or pause) the task that is running, and say whether one was.
    fn halt(&self, pause: bool) -> bool;
    /// What was said, routed by the daemon as it routes typed text: a yes or no answers the open
    /// prompt, anything else is a request for the agent. Returns when the task ends.
    fn say(&self, text: &str, context: highdive_core::InputContext) -> Option<Ended>;
    /// The same for a request with no transcript: the model hears what the user said.
    fn record(&self, recording: &Recording, context: highdive_core::InputContext) -> Option<Ended>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Routed {
    Halted,
    Agent,
    Nothing,
}

pub struct Router<D> {
    daemon: Arc<D>,
    /// Whether a key was held while the user said this. The open microphone hears whatever it catches,
    /// so there a spoken yes never allows anything: the Allow button or a typed yes does.
    push_to_talk: bool,
    phrases: Arc<Phrases>,
}

impl<D> Clone for Router<D> {
    fn clone(&self) -> Self {
        Self {
            daemon: self.daemon.clone(),
            push_to_talk: self.push_to_talk,
            phrases: self.phrases.clone(),
        }
    }
}

impl<D: Daemon> Router<D> {
    #[cfg(test)]
    pub fn new(daemon: D, push_to_talk: bool) -> Self {
        Self::with_phrases(daemon, push_to_talk, Phrases::english())
    }

    pub fn with_phrases(daemon: D, push_to_talk: bool, phrases: Phrases) -> Self {
        Self {
            daemon: Arc::new(daemon),
            push_to_talk,
            phrases: Arc::new(phrases),
        }
    }

    /// The same router for an utterance heard with the key held, or not.
    pub fn with_key(&self, held: bool) -> Self {
        Self {
            push_to_talk: held,
            ..self.clone()
        }
    }

    /// Text of an utterance that is still going. Only a stop reflex acts on it. True when that had
    /// nothing to stop: then it may be the start of a sentence, such as "stop the music".
    pub fn partial(&self, text: &str, speech_end: Instant) -> bool {
        let Some(r) = self.phrases.reflex(text) else {
            return false;
        };
        let acting = self.daemon.halt(r == Reflex::Pause);
        highdive_core::note!(
            "{r:?} from a partial, {:.0?} after the end of speech",
            speech_end.elapsed()
        );
        !acting
    }

    #[cfg(test)]
    pub fn heard(&self, text: &str) -> Routed {
        self.route(text, Default::default(), |_| {})
    }

    /// A recording is always a request: there are no words here to be a stop or a yes.
    pub fn record(
        &self,
        recording: Recording,
        context: highdive_core::InputContext,
        finished: impl FnOnce(&Ended) + Send + 'static,
    ) -> Routed {
        let daemon = self.daemon.clone();
        std::thread::spawn(move || {
            if let Some(end) = daemon.record(&recording, context) {
                finished(&end);
            }
        });
        Routed::Agent
    }

    pub fn route(
        &self,
        text: &str,
        context: highdive_core::InputContext,
        finished: impl FnOnce(&Ended) + Send + 'static,
    ) -> Routed {
        match self.phrases.reflex(text) {
            Some(r) => {
                self.daemon.halt(r == Reflex::Pause);
                Routed::Halted
            }
            None if !self.push_to_talk && self.phrases.answer(text) == Some(true) => {
                Routed::Nothing
            }
            None if text.trim().is_empty() => Routed::Nothing,
            None => {
                let (daemon, request) = (self.daemon.clone(), text.to_owned());
                std::thread::spawn(move || {
                    if let Some(end) = daemon.say(&request, context) {
                        finished(&end);
                    }
                });
                Routed::Agent
            }
        }
    }
}

#[cfg(test)]
mod tests;
