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
        transform: Transform {
            logical: rect(-6, 10, 6, 4),
            rotation: Rotation::Upright,
        },
        focused: rect(-5, 11, 4, 2),
        overlays: vec![rect(-6, 11, 2, 1)],
        notifications: vec![rect(-4, 11, 1, 1)],
        passwords: vec![rect(-4, 11, 2, 2)],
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
fn only_uncovered_focus_pixels_and_dimensions_reach_model() {
    let ModelFrame { width, height, bgr } = scene().filter(&frame()).unwrap();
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
fn malformed_or_unmapped_geometry_has_no_full_screen_fallback() {
    let mut s = scene();
    s.overlays.push(rect(0, 0, -1, 1));
    assert!(s.filter(&frame()).is_err());
    s.overlays.clear();
    s.focused = rect(i32::MAX, i32::MIN, 10, 10);
    assert!(s.filter(&frame()).is_err());
    s.focused = scene().focused;
    s.transform.logical.width = 0;
    assert!(s.filter(&frame()).is_err());
    let mut short = frame();
    short.width = u32::MAX;
    short.height = u32::MAX;
    assert!(scene().filter(&short).is_err());
}

#[tokio::test]
async fn stale_or_missing_publication_never_yields_a_model_frame() {
    let (tx, frames) = tokio::sync::watch::channel(None);
    let mut stream = ScreenStream { frames };
    assert!(
        stream
            .capture_for_model(async || Err(uncertain()))
            .await
            .is_err()
    );
    let mut generation = 0;
    let (result, ()) = tokio::join!(
        stream.capture_for_model(async || {
            generation += 1;
            Ok(Scene {
                generation,
                ..scene()
            })
        }),
        async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            tx.send_replace(Some(Frame {
                timestamp: pixels::now().unwrap(),
                ..frame()
            }));
        }
    );
    assert!(result.is_err());
}
