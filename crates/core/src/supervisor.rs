//! Pause and stop for a running task. Every tool call reads it before the executor sees the
//! effect, so a pause or stop reaches calls that were already streamed in. The daemon holds the
//! same handle, so a stop never waits for the agent, the engine or the bar.
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct Supervisor(Arc<AtomicU8>, Arc<AtomicU64>);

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

#[cfg(target_os = "linux")]
impl Supervisor {
    /// Ready once stopped. A stop is an atomic store, not an event, so this looks every 5 ms.
    pub async fn stopped(&self) {
        while self.state() != State::Stopped {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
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
