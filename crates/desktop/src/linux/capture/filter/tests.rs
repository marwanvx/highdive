use super::*;
use std::time::Duration;

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}
fn scene() -> Scene {
    Scene {
        generation: 7,
        window: 3,
        transform: Transform {
            logical: rect(-6, 10, 6, 4),
            rotation: Rotation::Upright,
        },
        focused: rect(-5, 11, 4, 2),
        overlays: vec![rect(-6, 11, 2, 1)],
        notifications: vec![rect(-4, 11, 1, 1)],
        passwords: vec![rect(-4, 11, 2, 2)],
        marks: vec![],
        occluders: vec![rect(-2, 12, 2, 1)],
    }
}
fn frame() -> Frame {
    Frame {
        width: 6,
        height: 4,
        pixels: (1..=24).flat_map(|i| [i, i, i, 255]).collect(),
        timestamp: Duration::ZERO,
    }
}

#[test]
fn marks_are_drawn_on_the_model_copy_only_and_masks_still_win() {
    let big = |ts| Frame {
        width: 200,
        height: 100,
        pixels: [10, 20, 30, 255].repeat(200 * 100).into(),
        timestamp: ts,
    };
    let raw = big(Duration::ZERO);
    let mut s = Scene {
        generation: 1,
        window: 1,
        transform: Transform {
            logical: rect(0, 0, 200, 100),
            rotation: Rotation::Upright,
        },
        focused: rect(0, 0, 200, 100),
        overlays: vec![],
        notifications: vec![],
        passwords: vec![],
        occluders: vec![],
        marks: vec![(7, rect(50, 30, 60, 40)), (12, rect(120, 60, 60, 30))],
    };
    let at = |m: &ModelFrame, x: usize, y: usize| m.bgr[(y * 200 + x) * 3..][..3].to_vec();
    let marked = s.filter(&raw).unwrap();
    assert_eq!(at(&marked, 50, 30), [0, 0, 255], "box corner");
    assert_eq!(at(&marked, 109, 69), [0, 0, 255], "opposite corner");
    assert!(
        (50..70).any(|x| (30..45).any(|y| at(&marked, x, y) == [255, 255, 255])),
        "digit pixels"
    );
    assert_eq!(at(&marked, 0, 0), [10, 20, 30], "elsewhere untouched");
    assert_eq!(at(&marked, 80, 50), [10, 20, 30], "box interior untouched");
    assert!(
        raw.pixels.chunks(4).all(|p| p == [10, 20, 30, 255]),
        "raw frame is never drawn on"
    );
    // The same frame without marks has no red at all: the numbers come only from the map.
    s.marks.clear();
    let ordinary = s.filter(&raw).unwrap();
    assert!(!ordinary.bgr.chunks(3).any(|p| p == [0, 0, 255]));
    assert_eq!(marked.unmarked_bgr.as_ref(), Some(&ordinary.bgr));
    // A notification over an element hides its mark with the rest of the pixels.
    s.marks = vec![(7, rect(50, 30, 60, 40))];
    s.notifications = vec![rect(40, 20, 90, 60)];
    let marked = s.filter(&raw).unwrap();
    assert!(
        marked
            .bgr
            .chunks(3)
            .all(|p| p == [0, 0, 0] || p == [10, 20, 30])
    );
    s.marks.clear();
    let ordinary = s.filter(&raw).unwrap();
    assert!(
        ordinary.unmarked_bgr.is_none(),
        "no extra copy without marks"
    );
    assert_eq!(marked.unmarked_bgr.as_ref(), Some(&ordinary.bgr));
}

#[test]
fn a_point_under_a_popup_a_notification_or_our_drawing_is_covered() {
    let s = scene();
    // overlays (-6,11 2x1), notifications (-4,11 1x1), occluders (-2,12 2x1); the password at (-4,11 2x2) is no cover.
    for (x, y) in [
        (-6., 11.),
        (-5.5, 11.5),
        (-4., 11.),
        (-2., 12.),
        (-1.5, 12.9),
    ] {
        assert!(s.covers(x, y), "{x},{y}");
    }
    for (x, y) in [
        (-3., 12.),
        (-2., 11.),
        (0., 12.),
        (-4., 12.),
        (-7., 11.),
        (-6., 10.9),
    ] {
        assert!(!s.covers(x, y), "{x},{y}");
    }
}

#[test]
fn only_uncovered_focus_pixels_and_dimensions_reach_model() {
    let ModelFrame {
        width, height, bgr, ..
    } = scene().filter(&frame()).unwrap();
    assert_eq!((width, height), (4, 2));
    assert_eq!(bgr, [0, 0, 0, 11, 14, 0, 0, 0].map(|v| [v; 3]).concat());
    let mut only_notification = scene();
    only_notification.passwords.clear();
    assert_eq!(
        only_notification.filter(&frame()).unwrap().bgr,
        [0, 0, 10, 11, 14, 15, 16, 0].map(|v| [v; 3]).concat()
    );
}

#[test]
fn fractional_crop_rounds_in_masks_round_out_after_rotation() {
    let mut s = scene();
    s.transform.logical = rect(-4, 10, 4, 4);
    s.focused = rect(-3, 10, 4, 4);
    s.overlays = vec![rect(-2, 11, 1, 1)];
    s.notifications.clear();
    s.passwords.clear();
    s.occluders.clear();
    for (rotation, expected) in [
        (
            Rotation::Upright,
            vec![3, 4, 5, 6, 9, 0, 0, 12, 15, 16, 17, 18, 21, 22, 23, 24],
        ),
        (
            Rotation::Half,
            vec![1, 2, 3, 4, 7, 8, 9, 10, 13, 0, 0, 16, 19, 20, 21, 22],
        ),
        (
            Rotation::Clockwise,
            vec![
                7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 0, 18, 19, 20, 21, 22, 23, 24,
            ],
        ),
        (
            Rotation::CounterClockwise,
            vec![
                1, 2, 3, 4, 5, 6, 7, 0, 0, 10, 11, 12, 13, 14, 15, 16, 17, 18,
            ],
        ),
    ] {
        s.transform.rotation = rotation;
        assert_eq!(
            s.filter(&frame()).unwrap().bgr,
            expected
                .into_iter()
                .flat_map(|v| [v; 3])
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_buffer_rotated_differently_from_the_transform_is_refused_not_cropped_wrong() {
    // Landscape logical 6x4 (the scene's monitor is 6x4 at scale 1).
    let mut s = scene();
    s.passwords.clear();
    let landscape = frame();
    let portrait = Frame {
        width: 4,
        height: 6,
        ..frame()
    };
    let at_rounding = Frame {
        width: 600,
        height: 399,
        pixels: [0, 0, 0, 255].repeat(600 * 399).into(),
        timestamp: Duration::ZERO,
    };
    assert!(s.filter_fitting(&landscape).is_ok());
    assert_eq!(
        reason(&s.filter_fitting(&portrait).err().unwrap()),
        "stream_rotation"
    );
    assert!(
        s.transform.fits(at_rounding.width, at_rounding.height),
        "a rounded pixel"
    );
    // The same monitor shown rotated a quarter turn has a portrait buffer, and only then.
    for rotation in [Rotation::Clockwise, Rotation::CounterClockwise] {
        s.transform.rotation = rotation;
        assert!(s.transform.fits(4, 6));
        assert!(!s.transform.fits(6, 4));
    }
    s.transform.rotation = Rotation::Half;
    assert!(s.transform.fits(6, 4) && !s.transform.fits(4, 6));
}

#[test]
fn malformed_or_unmapped_geometry_has_no_full_screen_fallback() {
    let mut s = scene();
    s.overlays.push(rect(0, 0, -1, 1));
    assert_eq!(reason(&s.filter(&frame()).err().unwrap()), "invalid_rect");
    s.overlays.clear();
    s.focused = rect(i32::MAX, i32::MIN, 10, 10);
    assert_eq!(reason(&s.filter(&frame()).err().unwrap()), "crop_empty");
    s.focused = scene().focused;
    s.transform.logical.width = 0;
    assert_eq!(reason(&s.filter(&frame()).err().unwrap()), "invalid_rect");
    let mut short = frame();
    short.width = u32::MAX;
    short.height = u32::MAX;
    assert_eq!(
        reason(&scene().filter(&short).err().unwrap()),
        "stream_buffer"
    );
}

#[tokio::test]
async fn stale_or_missing_publication_never_yields_a_model_frame() {
    let (tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream { frames };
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
        let mut stream = ScreenStream { frames };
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

#[test]
fn changes_identify_the_affected_field() {
    let before = scene();
    for (after, code) in [
        (
            Scene {
                window: 4,
                ..scene()
            },
            "changed_window",
        ),
        (
            Scene {
                focused: rect(0, 0, 1, 1),
                ..scene()
            },
            "changed_focus",
        ),
        (
            Scene {
                transform: Transform {
                    rotation: Rotation::Half,
                    ..scene().transform
                },
                ..scene()
            },
            "changed_transform",
        ),
        (
            Scene {
                overlays: vec![],
                ..scene()
            },
            "changed_overlays",
        ),
        (
            Scene {
                notifications: vec![],
                ..scene()
            },
            "changed_notifications",
        ),
        (
            Scene {
                passwords: vec![],
                ..scene()
            },
            "changed_passwords",
        ),
        (
            Scene {
                occluders: vec![],
                ..scene()
            },
            "changed_occluders",
        ),
        (
            Scene {
                marks: vec![(1, before.focused)],
                ..scene()
            },
            "changed_marks",
        ),
    ] {
        assert_eq!(reason(&before.validate(&after).unwrap_err()), code)
    }
    assert_eq!(
        reason(&io::Error::other("private window name")),
        "unavailable"
    );
}

#[test]
fn blank_clears_only_the_rectangles_inside_the_image() {
    let mut bgr = vec![9u8; 5 * 3 * 3];
    // One inside, one hanging off the left and top, one entirely outside, one empty.
    blank(
        &mut bgr,
        5,
        &[
            rect(3, 1, 2, 1),
            rect(-4, -4, 5, 5),
            rect(9, 9, 2, 2),
            rect(1, 1, 0, 0),
        ],
    );
    let black: Vec<(usize, usize)> = (0..3)
        .flat_map(|y| (0..5).map(move |x| (x, y)))
        .filter(|(x, y)| bgr[(y * 5 + x) * 3..][..3] == [0, 0, 0])
        .collect();
    assert_eq!(black, [(0, 0), (3, 1), (4, 1)]);
    assert!(bgr.iter().filter(|&&b| b == 9).count() == 12 * 3);
    // Degenerate input is not a panic.
    blank(&mut [], 0, &[rect(0, 0, 1, 1)]);
    blank(&mut bgr, 5, &[rect(i32::MAX, i32::MAX, i32::MAX, i32::MAX)]);
}

#[tokio::test]
async fn cancellation_drops_pending_snapshot_and_permanent_denials_do_not_retry() {
    let (_tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream { frames };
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
    let mut stream = ScreenStream { frames };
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
