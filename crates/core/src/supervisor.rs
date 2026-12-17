//! Pause and stop for a running task. Every tool call reads it before the executor sees the
//! effect, so a pause or stop reaches calls that were already streamed in. The daemon holds the
//! same handle, so a stop never waits for the agent, the engine or the bar.
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct Supervisor(Arc<AtomicU8>);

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

    pub fn stop(&self) {
        self.0.store(2, Ordering::SeqCst);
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
}
