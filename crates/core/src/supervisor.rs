//! Pause and stop for a running task. Every tool call reads it before the executor sees the
//! effect, so a pause or stop reaches calls that were already streamed in. The daemon holds the
//! same handle, so a stop never waits for the agent, the engine or the bar.
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// How long an open text box holds actions back, in case the bar dies with it open.
const COMPOSING: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct Supervisor(
    Arc<AtomicU8>,
    Arc<AtomicU64>,
    Arc<Mutex<Typed>>,
    Arc<tokio::sync::Notify>,
);

/// What the user types while a task runs.
#[derive(Debug, Default)]
struct Typed {
    /// Corrections the task has not read; None while no task takes them.
    mail: Option<Vec<String>>,
    /// The bar's text box is open until then at the latest.
    composing: Option<Instant>,
}

impl Supervisor {
    pub fn state(&self) -> State {
        match self.0.load(Ordering::SeqCst) {
            0 => State::Running,
            1 => State::Paused,
            _ => State::Stopped,
        }
    }

    /// A stopped task stays stopped: only a new request ([`Supervisor::reset`]) runs again.
    pub fn pause(&self) {
        let _ = self
            .0
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        let _ = self
            .0
            .compare_exchange(1, 0, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Stop the running task and every request already queued behind it: a request remembers
    /// [`Supervisor::stops`] when it is queued and does not start once that has moved on. The count
    /// moves before the state, so a worker that resets and then compares never misses a stop.
    pub fn stop(&self) {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.store(2, Ordering::SeqCst);
        *self.typed() = Typed::default();
    }

    fn typed(&self) -> MutexGuard<'_, Typed> {
        self.2.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The task that starts now takes corrections.
    pub fn open(&self) {
        self.typed().mail = Some(Vec::new());
    }

    /// Hand a correction to the running task; false when none takes it.
    pub fn steer(&self, text: &str) -> bool {
        let mut typed = self.typed();
        typed.mail.as_mut().map(|m| m.push(text.into())).is_some()
    }

    pub fn has_steer(&self) -> bool {
        self.typed().mail.as_ref().is_some_and(|m| !m.is_empty())
    }

    pub fn take_steer(&self) -> Option<String> {
        let mut typed = self.typed();
        let mail = typed.mail.as_mut().filter(|m| !m.is_empty())?;
        Some(std::mem::take(mail).join("\n"))
    }

    /// What arrived too late for the task, which goes on taking more; with nothing, it closes in
    /// the same step so that no correction falls between.
    pub fn next_or_close(&self) -> Option<String> {
        let mut typed = self.typed();
        match typed.mail.as_mut().filter(|m| !m.is_empty()) {
            Some(mail) => Some(std::mem::take(mail).join("\n")),
            None => {
                typed.mail = None;
                None
            }
        }
    }

    /// Stop taking corrections; returns the unread ones.
    pub fn close(&self) -> Option<String> {
        let mail = self.typed().mail.take()?;
        (!mail.is_empty()).then(|| mail.join("\n"))
    }

    pub fn compose(&self, open: bool) {
        self.typed().composing = open.then(|| Instant::now() + COMPOSING);
        if open {
            self.expect();
        }
    }

    /// A request is likely to follow: the text box opened or the talk key went down.
    pub fn expect(&self) {
        self.3.notify_one();
    }

    /// Stop only the running task (its client hung up); requests queued behind it still run.
    pub fn stop_current(&self) {
        self.0.store(2, Ordering::SeqCst);
    }

    /// How many times [`Supervisor::stop`] was called: the token a queued request carries.
    pub fn stops(&self) -> u64 {
        self.1.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

#[cfg(any(target_os = "linux", windows))]
impl Supervisor {
    /// Ready once stopped. A stop is an atomic store, not an event, so this looks every 5 ms.
    pub async fn stopped(&self) {
        while self.state() != State::Stopped {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Ready when a request is likely to follow (see [`Supervisor::expect`]).
    pub async fn opened(&self) {
        self.3.notified().await;
    }

    /// Wait while the user is typing, so their keystrokes do not land in the app an action focuses.
    pub async fn hold(&self) {
        while self.state() == State::Running
            && self
                .typed()
                .composing
                .is_some_and(|until| Instant::now() < until)
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_cannot_be_undone_by_resume() {
        let s = Supervisor::default();
        s.pause();
        assert_eq!(s.state(), State::Paused);
        s.resume();
        assert_eq!(s.state(), State::Running);
        s.stop();
        s.pause();
        s.resume();
        assert_eq!(s.state(), State::Stopped);
        s.reset();
        assert_eq!(s.state(), State::Running);
    }

    #[test]
    fn a_correction_is_taken_only_while_a_task_takes_them_and_stop_discards_it() {
        let s = Supervisor::default();
        assert!(!s.steer("too early"));
        s.open();
        assert!(s.steer("one") && s.steer("two"));
        assert_eq!(s.next_or_close().as_deref(), Some("one\ntwo"));
        assert!(s.steer("three"), "still open for the follow-up");
        s.stop();
        assert_eq!(s.close(), None);
        assert!(!s.steer("after stop"));
        s.open();
        assert_eq!(s.next_or_close(), None);
        assert!(!s.steer("late"), "it queues as a request instead");
    }

    #[test]
    fn only_a_stop_moves_the_token_a_queued_request_carries() {
        let s = Supervisor::default();
        let queued = s.stops();
        s.pause();
        s.stop_current();
        assert_eq!(s.stops(), queued, "a hang-up stops one task, not the queue");
        s.stop();
        assert_ne!(s.stops(), queued);
        s.reset();
        assert_ne!(
            s.stops(),
            queued,
            "a reset does not forgive a queued request"
        );
    }
}
