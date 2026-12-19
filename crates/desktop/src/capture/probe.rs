//! Content-free counters used only for the opt-in, provider-free native probe.
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};

#[derive(Clone, Default)]
pub struct CaptureProbe(Arc<Counts>);

#[derive(Default)]
struct Counts {
    dequeued: AtomicU64,
    skipped: AtomicU64,
    invalid: AtomicU64,
    import_errors: AtomicU64,
    owned_frames: AtomicU64,
    owned_bytes: AtomicU64,
    late_discarded: AtomicU64,
}

/// Totals since this stream was opened, including idle and failed work. Rows can
/// be slightly out of phase while the producer is running. Bytes are owned raw
/// payload bytes, not RSS, memory-bus traffic, model bytes or stride staging.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct CaptureProbeCounts {
    pub dequeued: u64,
    pub skipped: u64,
    pub invalid: u64,
    pub import_errors: u64,
    pub owned_frames: u64,
    pub owned_bytes: u64,
    pub late_discarded: u64,
}

impl CaptureProbe {
    pub fn snapshot(&self) -> CaptureProbeCounts {
        let c = &self.0;
        CaptureProbeCounts {
            dequeued: c.dequeued.load(Relaxed),
            skipped: c.skipped.load(Relaxed),
            invalid: c.invalid.load(Relaxed),
            import_errors: c.import_errors.load(Relaxed),
            owned_frames: c.owned_frames.load(Relaxed),
            owned_bytes: c.owned_bytes.load(Relaxed),
            late_discarded: c.late_discarded.load(Relaxed),
        }
    }

    pub(super) fn dequeued(&self) {
        self.0.dequeued.fetch_add(1, Relaxed);
    }

    pub(super) fn skipped(&self) {
        self.0.skipped.fetch_add(1, Relaxed);
    }

    pub(super) fn invalid(&self) {
        self.0.invalid.fetch_add(1, Relaxed);
    }

    pub(super) fn import_error(&self) {
        self.0.import_errors.fetch_add(1, Relaxed);
    }

    /// Even if the caller cancels while packing, count work actually done.
    pub(super) fn owned(&self, bytes: usize) {
        self.0.owned_frames.fetch_add(1, Relaxed);
        self.0.owned_bytes.fetch_add(bytes as u64, Relaxed);
    }

    pub(super) fn late_discarded(&self) {
        self.0.late_discarded.fetch_add(1, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_keeps_idle_skips_rejections_and_paid_copy_work_distinct() {
        let probe = CaptureProbe::default();
        let actor = probe.clone();
        for _ in 0..4 {
            actor.dequeued();
        }
        actor.skipped();
        actor.invalid();
        actor.import_error();
        actor.owned(64);
        actor.late_discarded();
        assert_eq!(
            probe.snapshot(),
            CaptureProbeCounts {
                dequeued: 4,
                skipped: 1,
                invalid: 1,
                import_errors: 1,
                owned_frames: 1,
                owned_bytes: 64,
                late_discarded: 1
            }
        );
    }
}
