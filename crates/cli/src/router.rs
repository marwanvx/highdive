//! What happens to each thing the recognizer hears. Stop, cancel and pause are matched here, on the
//! device, and go straight to the daemon's supervisor: never to an engine, and not only after the
//! final, because a partial that already reads "stop" is a few hundred milliseconds earlier.
use highdive_core::commands::{Reflex, reflex};
use std::{sync::Arc, time::Instant};

/// The daemon as the voice client sees it.
pub trait Daemon: Send + Sync + 'static {
    /// Stop (or pause) the task that is running. The daemon ignores it when nothing is.
    fn halt(&self, pause: bool);
    /// A request for the agent; returns when the task ends.
    fn ask(&self, request: &str);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Routed {
    /// A stop reflex went to the supervisor.
    Halted,
    /// A local control for the caller to run (scroll).
    Reflex(Reflex),
    /// Everything else goes to the agent.
    Agent,
    Nothing,
}

pub struct Router<D> {
    daemon: Arc<D>,
}

impl<D> Clone for Router<D> {
    fn clone(&self) -> Self {
        Self {
            daemon: self.daemon.clone(),
        }
    }
}

impl<D: Daemon> Router<D> {
    pub fn new(daemon: D) -> Self {
        Self {
            daemon: Arc::new(daemon),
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
    pub fn heard(&self, text: &str) -> Routed {
        match reflex(text) {
            Some(r) if r.is_halt() => {
                self.daemon.halt(r == Reflex::Pause);
                Routed::Halted
            }
            Some(r) => Routed::Reflex(r),
            None if text.trim().is_empty() => Routed::Nothing,
            None => {
                let (daemon, request) = (self.daemon.clone(), text.to_owned());
                std::thread::spawn(move || daemon.ask(&request));
                Routed::Agent
            }
        }
    }
}

#[cfg(test)]
mod tests;
