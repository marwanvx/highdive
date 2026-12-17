//! What happens to each thing the recognizer hears. Stop, cancel and pause are matched here, on the
//! device, and go straight to the daemon's supervisor: never to an engine, and not only after the
//! final, because a partial that already reads "stop" is a few hundred milliseconds earlier.
use highdive_core::{
    commands::{Reflex, answer, reflex},
    task::TaskEvent,
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// The daemon as the voice client sees it.
pub trait Daemon: Send + Sync + 'static {
    /// Stop (or pause) the task that is running. The daemon ignores it when nothing is.
    fn halt(&self, pause: bool);
    /// A request for the agent; `seen` gets every line of the task, which returns when it ends.
    fn ask(&self, request: &str, seen: &mut dyn FnMut(&TaskEvent));
    /// The user's answer to the prompt with this id.
    fn answer(&self, id: u64, yes: bool);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Routed {
    /// A stop reflex went to the supervisor.
    Halted,
    /// A spoken yes or no went to the prompt that was open.
    Answered(bool),
    /// A local control for the caller to run (scroll).
    Reflex(Reflex),
    /// Everything else goes to the agent.
    Agent,
    Nothing,
}

pub struct Router<D> {
    daemon: Arc<D>,
    /// The prompt waiting for the user, while there is one. Only then is "yes" or "no" an answer.
    prompt: Arc<Mutex<Option<u64>>>,
}

impl<D> Clone for Router<D> {
    fn clone(&self) -> Self {
        Self {
            daemon: self.daemon.clone(),
            prompt: self.prompt.clone(),
        }
    }
}

impl<D: Daemon> Router<D> {
    pub fn new(daemon: D) -> Self {
        Self {
            daemon: Arc::new(daemon),
            prompt: Arc::default(),
        }
    }

    /// Text of an utterance that is still going. Only a stop reflex acts on it.
    pub fn partial(&self, text: &str, speech_end: Instant) {
        if let Some(r) = reflex(text).filter(|r| r.is_halt()) {
            self.daemon.halt(r == Reflex::Pause);
            eprintln!(
                "{r:?} from a partial, {:.0?} after the end of speech",
                speech_end.elapsed()
            );
        }
    }

    /// A finished utterance.
    #[cfg(test)]
    pub fn heard(&self, text: &str) -> Routed {
        self.route(text, |_| {})
    }

    pub fn route(&self, text: &str, finished: impl FnOnce(&TaskEvent) + Send + 'static) -> Routed {
        match reflex(text) {
            Some(r) if r.is_halt() => {
                self.daemon.halt(r == Reflex::Pause);
                Routed::Halted
            }
            None if let Some(yes) = answer(text)
                && let Some(id) = self.prompt.lock().unwrap().take() =>
            {
                self.daemon.answer(id, yes);
                Routed::Answered(yes)
            }
            Some(r) => Routed::Reflex(r),
            None if text.trim().is_empty() => Routed::Nothing,
            None => {
                let (daemon, request) = (self.daemon.clone(), text.to_owned());
                let prompt = self.prompt.clone();
                std::thread::spawn(move || {
                    let mut reply = None;
                    daemon.ask(&request, &mut |event| {
                        if matches!(event, TaskEvent::End(_)) {
                            reply = Some(event.clone());
                        }
                        // A prompt stays open until the task says anything else.
                        *prompt.lock().unwrap() = match event {
                            TaskEvent::Approve { id, .. } => Some(*id),
                            _ => None,
                        };
                    });
                    if let Some(event) = reply {
                        finished(&event);
                    }
                });
                Routed::Agent
            }
        }
    }
}

#[cfg(test)]
mod tests;
