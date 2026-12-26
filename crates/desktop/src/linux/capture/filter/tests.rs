use super::*;
use crate::capture::filter::tests::{frame, scene};
use std::time::Duration;

#[tokio::test]
async fn stale_or_missing_publication_never_yields_a_model_frame() {
    let (tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream {
        frames,
        wanted: Default::default(),
    };
    assert!(
        stream
            .capture_for_model(async |_| Err(denied("snapshot")), async || {})
            .await
            .is_err()
    );
    let stale = Frame {
        timestamp: pixels::now()
            .unwrap()
            .saturating_sub(super::super::max_age()),
        ..frame()
    };
    tx.send_replace(Some(stale));
    let err = stream
        .capture_for_model(async |_| Ok(scene()), async || {})
        .await
        .err()
        .unwrap();
    assert_eq!(reason(&err), "acquisition_timeout");
    drop(tx);
    let err = stream
        .capture_for_model(async |_| Ok(scene()), async || {})
        .await
        .err()
        .unwrap();
    assert_eq!(reason(&err), "stream_closed");
}

#[tokio::test]
async fn retries_reacquire_and_slow_filtering_does_not_expire_a_fresh_frame() {
    for churn in [true, false] {
        let (tx, frames) = tokio::sync::watch::channel(None);
        let mut stream = ScreenStream {
            frames,
            wanted: Default::default(),
        };
        let mut reads = 0;
        let result = stream
            .capture_with(
                async |_| {
                    reads += 1;
                    if reads % 2 == 1 {
                        let tx = tx.clone();
                        tokio::spawn(async move {
                            tx.send_replace(Some(Frame {
                                timestamp: pixels::now().unwrap(),
                                ..frame()
                            }));
                        });
                    }
                    Ok(Scene {
                        generation: if churn { reads } else { reads.min(2) },
                        ..scene()
                    })
                },
                async || {},
                |scene, frame| {
                    std::thread::sleep(Duration::from_millis(120));
                    scene.filter(frame)
                },
            )
            .await;
        if churn {
            assert_eq!(reason(&result.err().unwrap()), "changed_generation");
            assert_eq!(reads, 6);
        } else {
            assert_eq!(result.unwrap().bgr, scene().filter(&frame()).unwrap().bgr);
            assert_eq!(reads, 4);
        }
    }
}

#[tokio::test]
async fn cancellation_drops_pending_snapshot_and_permanent_denials_do_not_retry() {
    let (_tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream {
        frames,
        wanted: Default::default(),
    };
    let mut reads = 0;
    let err = stream
        .capture_for_model(
            async |_| {
                reads += 1;
                Err(denied("opacity"))
            },
            async || {},
        )
        .await
        .err()
        .unwrap();
    assert_eq!(reads, 1);
    assert_eq!(reason(&err), "opacity");
    let pending = stream.capture_for_model(
        async |_| {
            reads += 1;
            std::future::pending().await
        },
        async || {},
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(10), pending)
            .await
            .is_err()
    );
    assert_eq!(reads, 2);
}

#[tokio::test]
async fn a_still_screen_is_painted_after_the_request_for_it() {
    let (tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream {
        frames,
        wanted: Default::default(),
    };
    // Nothing arrives unless the repaint is asked for, and only after the capture started.
    let image = stream
        .capture_for_model(
            async |_| Ok(scene()),
            async || {
                tx.send_replace(Some(Frame {
                    timestamp: pixels::now().unwrap(),
                    ..frame()
                }));
            },
        )
        .await
        .unwrap();
    assert_eq!(image.bgr, scene().filter(&frame()).unwrap().bgr);
}
