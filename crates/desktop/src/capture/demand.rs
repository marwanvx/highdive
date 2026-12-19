//! Request-scoped CPU ownership for the opt-in monitor capture experiment.
//! The stream still dequeues and returns buffers continuously. Never keep an
//! fd, PipeWire buffer or reference to producer pixels here.
use super::{Frame, fresh, pixels};
use std::{
    io,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Ticket {
    number: u64,
    not_before: Duration,
}

#[derive(Default)]
struct State {
    next: u64,
    ticket: Option<Ticket>,
}

pub(super) struct Demand {
    state: Mutex<State>,
    output: Weak<watch::Sender<Option<Frame>>>,
}

impl Demand {
    pub(super) fn new(output: &Arc<watch::Sender<Option<Frame>>>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            output: Arc::downgrade(output),
        })
    }

    pub(super) fn arm(self: &Arc<Self>, not_before: Duration) -> io::Result<Lease> {
        let mut state = self.state.lock().unwrap();
        if state.ticket.is_some() {
            return Err(io::Error::other("capture demand is already pending"));
        }
        state.next = state
            .next
            .checked_add(1)
            .ok_or_else(|| io::Error::other("capture demand epoch exhausted"))?;
        let ticket = Ticket {
            number: state.next,
            not_before,
        };
        state.ticket = Some(ticket);
        Ok(Lease {
            demand: self.clone(),
            ticket,
        })
    }

    pub(super) fn ticket(&self) -> Option<Ticket> {
        self.state.lock().unwrap().ticket
    }

    pub(super) fn wants(ticket: Option<Ticket>, pts: Duration) -> bool {
        ticket.is_some_and(|t| pts >= t.not_before)
    }

    /// Recheck after the copy. Serialize only publication against cancellation, never packing.
    /// A dropped or superseded capture cannot publish a late observation.
    pub(super) fn complete(&self, submitted: Option<Ticket>, frame: Option<Frame>) -> bool {
        let state = self.state.lock().unwrap();
        if submitted.is_none()
            || state.ticket != submitted
            || frame.as_ref().is_some_and(|f| {
                !Self::wants(submitted, f.timestamp)
                    || !pixels::now().is_ok_and(|now| fresh(f.timestamp, now))
            })
        {
            return false;
        }
        let Some(output) = self.output.upgrade() else {
            return false;
        };
        output.send_replace(frame);
        true
    }
}

pub(super) struct Lease {
    demand: Arc<Demand>,
    ticket: Ticket,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.demand.state.lock().unwrap();
        if state.ticket == Some(self.ticket) {
            state.ticket = None;
            // The receiver took an owned copy for filtering or canceled. Do not leave raw
            // monitor content in an idle demand cache. A weak sender cannot keep a dead
            // producer/closed channel alive.
            if let Some(output) = self.demand.output.upgrade() {
                output.send_replace(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny(timestamp: Duration) -> Frame {
        Frame {
            width: 1,
            height: 1,
            pixels: Arc::from([1, 2, 3, 255]),
            timestamp,
        }
    }

    #[test]
    fn idle_pts_and_frames_from_cancelled_leases_are_not_published() {
        let (output, receiver) = watch::channel(None);
        let output = Arc::new(output);
        let demand = Demand::new(&output);
        let now = pixels::now().unwrap();
        assert!(!Demand::wants(demand.ticket(), now));
        assert!(!demand.complete(demand.ticket(), Some(tiny(now))));
        let lease = demand.arm(now).unwrap();
        let first = demand.ticket();
        assert!(!Demand::wants(first, now - Duration::from_micros(1)));
        assert!(Demand::wants(first, now));
        assert!(demand.complete(first, Some(tiny(now))));
        assert!(receiver.borrow().is_some());
        drop(lease);
        assert!(receiver.borrow().is_none());
        let lease = demand.arm(now).unwrap();
        let second = demand.ticket();
        assert_ne!(first, second);
        assert!(!demand.complete(first, Some(tiny(now))));
        assert!(demand.complete(second, Some(tiny(now))));
        drop(lease);
        assert!(receiver.borrow().is_none());
    }

    #[test]
    fn stale_completion_is_rejected_and_demand_does_not_keep_the_stream_open() {
        let (output, receiver) = watch::channel(None);
        let output = Arc::new(output);
        let demand = Demand::new(&output);
        let old = pixels::now().unwrap() - Duration::from_millis(100);
        let _lease = demand.arm(old).unwrap();
        assert!(!demand.complete(demand.ticket(), Some(tiny(old))));
        assert!(receiver.borrow().is_none());
        drop(output);
        assert!(receiver.has_changed().is_err());
    }
}
