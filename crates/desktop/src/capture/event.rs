//! A frame-ready hint for the developer pacing trial. It carries no pixels or coordinate target.
use super::{Frame, fresh};
use std::time::Duration;
use tokio::sync::watch;

async fn next_frame_hint(
    mut frames: watch::Receiver<Option<Frame>>,
    now: impl Fn() -> std::io::Result<Duration>,
) -> bool {
    let Ok(armed) = now() else {
        return false;
    };
    while frames.changed().await.is_ok() {
        let pts = frames.borrow_and_update().as_ref().map(|f| f.timestamp);
        if pts.is_some_and(|pts| pts > armed && now().is_ok_and(|at| fresh(pts, at))) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn frame(pts: u64) -> Option<Frame> {
        Some(Frame {
            width: 1,
            height: 1,
            pixels: Arc::new([0; 4]),
            timestamp: Duration::from_millis(pts),
        })
    }

    #[tokio::test]
    async fn a_hint_does_not_consume_the_capture_reader() {
        let (tx, capture) = watch::channel(frame(10));
        let time = std::cell::Cell::new(10);
        let mut hint = std::pin::pin!(next_frame_hint(capture.clone(), || {
            Ok(Duration::from_millis(time.get()))
        }));
        assert!(futures_util::poll!(&mut hint).is_pending());

        // A reset, old/duplicate event, or future presentation time is not a hint.
        for event in [None, frame(10), frame(11)] {
            tx.send_replace(event);
            assert!(futures_util::poll!(&mut hint).is_pending());
        }
        time.set(14);
        tx.send_replace(frame(13));
        assert!(hint.await);
        assert!(capture.has_changed().unwrap());
    }

    #[tokio::test]
    async fn a_disconnected_hint_source_does_not_walk_an_old_frame() {
        let (tx, capture) = watch::channel(frame(1));
        drop(tx);
        assert!(!next_frame_hint(capture, || Ok(Duration::from_millis(2))).await);
    }
}
