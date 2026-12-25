//! What a frame of the focused window may show, decided from the windows stacked above it, for systems that list
//! windows front to back (Windows). Plain logic over what the adapter reads, so every system tests it.
use super::filter::{Rect, Rotation, Scene, Transform};
use std::{fmt, io};

/// How much of what is behind a window shows through it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opacity {
    #[default]
    Solid,
    Translucent,
    Invisible,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Layer {
    pub rect: Rect,
    pub pid: u32,
    /// Highdive's own.
    pub ours: bool,
    /// Owned by the focused window: its dialogs and most of its pop-ups.
    pub owned: bool,
    /// The system would offer to switch to it: a window of its own, not a menu, tooltip or drop-down.
    pub switchable: bool,
    /// Excluded from screen capture, so a picture shows what is behind it.
    pub hidden: bool,
    /// The pointer goes through it.
    pub click_through: bool,
    pub opacity: Opacity,
}

/// Why there is no picture of the focused window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    NoWindow,
    Minimized,
    OffScreen,
    Own,
    Hidden,
    SeeThrough,
    Covered,
    Restless,
}

impl fmt::Display for Unseen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoWindow => "no window has the keyboard, so there is nothing to look at",
            Self::Minimized => "the focused window is minimized",
            Self::OffScreen => "the focused window is not on any screen",
            Self::Own => "Highdive's own window has the keyboard; switch to the window to work in",
            Self::Hidden => {
                "this window hides itself from screen capture, so Highdive cannot see it"
            }
            Self::SeeThrough => {
                "this window is see-through, so a picture of it would show what is behind it"
            }
            Self::Covered => "another window covers the whole of the focused window",
            Self::Restless => "the window kept changing while Highdive looked at it; try again",
        })
    }
}

impl std::error::Error for Unseen {}

impl From<Unseen> for io::Error {
    fn from(unseen: Unseen) -> Self {
        io::Error::other(unseen)
    }
}

/// The part two rectangles share, none when they only touch or are apart.
pub fn shared(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let right = a.x.saturating_add(a.width).min(b.x.saturating_add(b.width));
    let bottom =
        a.y.saturating_add(a.height)
            .min(b.y.saturating_add(b.height));
    (right > x && bottom > y).then_some(Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// The monitor that shows most of `window`.
pub fn monitor(window: Rect, monitors: &[Rect]) -> Option<usize> {
    let area =
        |m: &Rect| shared(window, *m).map_or(0, |r| i64::from(r.width) * i64::from(r.height));
    monitors
        .iter()
        .enumerate()
        .map(|(i, m)| (area(m), i))
        .filter(|&(area, _)| area > 0)
        // The first of equals, which is the primary.
        .max_by_key(|&(area, i)| (area, std::cmp::Reverse(i)))
        .map(|(_, i)| i)
}

/// The scene of `focused` on `monitor`, in screen pixels. `above` are the windows stacked over it, in any order,
/// and `apps` the processes that make up its program.
pub fn scene(
    window: u64,
    generation: u64,
    monitor: Rect,
    focused: Layer,
    apps: &[u32],
    above: &[Layer],
) -> io::Result<Scene> {
    let visible = shared(focused.rect, monitor).ok_or(Unseen::OffScreen)?;
    if focused.ours {
        return Err(Unseen::Own.into());
    }
    if focused.hidden {
        return Err(Unseen::Hidden.into());
    }
    if focused.opacity != Opacity::Solid {
        return Err(Unseen::SeeThrough.into());
    }
    let (mut overlays, mut occluders) = (vec![], vec![]);
    for layer in above {
        if shared(layer.rect, visible).is_none() || layer.opacity == Opacity::Invisible {
            continue;
        }
        // Our marks over the screen: not in the picture, and the pointer goes through them.
        if layer.ours && layer.hidden && layer.click_through {
            continue;
        }
        let popup = layer.owned || (!layer.switchable && apps.contains(&layer.pid));
        let masks = if layer.ours {
            &mut overlays
        } else if popup && !layer.hidden {
            continue;
        } else {
            &mut occluders
        };
        if shared(layer.rect, visible) == Some(visible) {
            return Err(Unseen::Covered.into());
        }
        masks.push(layer.rect);
    }
    Ok(Scene {
        generation,
        window,
        transform: Transform {
            logical: monitor,
            rotation: Rotation::Upright,
        },
        focused: focused.rect,
        overlays,
        occluders,
        notifications: vec![],
        passwords: vec![],
        marks: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Frame;
    use std::time::Duration;

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn layer(rect: Rect, pid: u32) -> Layer {
        Layer {
            rect,
            pid,
            switchable: true,
            ..Default::default()
        }
    }

    fn unseen(result: io::Result<Scene>) -> Unseen {
        let error = result.err().expect("refused");
        *error.get_ref().unwrap().downcast_ref().unwrap()
    }

    #[test]
    fn other_windows_and_ours_are_masked_and_the_apps_own_popups_kept() {
        let monitor = rect(0, 0, 1000, 800);
        let focused = layer(rect(100, 100, 600, 500), 1);
        let other = layer(rect(600, 500, 200, 200), 2);
        let ours = Layer {
            ours: true,
            ..layer(rect(300, 90, 100, 40), 3)
        };
        let menu = Layer {
            switchable: false,
            ..layer(rect(150, 150, 100, 200), 1)
        };
        let dialog = Layer {
            owned: true,
            ..layer(rect(200, 200, 100, 100), 9)
        };
        let second = layer(rect(400, 100, 100, 100), 1);
        let tip = Layer {
            switchable: false,
            ..layer(rect(500, 100, 50, 20), 2)
        };
        let secret = Layer {
            hidden: true,
            switchable: false,
            ..layer(rect(120, 120, 10, 10), 1)
        };
        let marks = Layer {
            ours: true,
            hidden: true,
            click_through: true,
            ..layer(monitor, 3)
        };
        let ghost = Layer {
            opacity: Opacity::Invisible,
            ..layer(monitor, 4)
        };
        let away = layer(rect(800, 0, 100, 100), 2);
        let above = [
            other, ours, menu, dialog, second, tip, secret, marks, ghost, away,
        ];
        let scene = scene(7, 3, monitor, focused, &[1], &above).unwrap();
        assert_eq!(scene.overlays, [ours.rect]);
        assert_eq!(
            scene.occluders,
            [other.rect, second.rect, tip.rect, secret.rect]
        );
        assert_eq!((scene.window, scene.generation), (7, 3));
    }

    #[test]
    fn what_cannot_be_shown_is_named() {
        let monitor = rect(0, 0, 1000, 800);
        let window = layer(rect(100, 100, 600, 500), 1);
        let refused =
            |focused: Layer, above: &[Layer]| unseen(scene(1, 0, monitor, focused, &[1], above));
        let with = |change: fn(&mut Layer)| {
            let mut l = window;
            change(&mut l);
            l
        };
        assert_eq!(refused(with(|l| l.hidden = true), &[]), Unseen::Hidden);
        assert_eq!(refused(with(|l| l.ours = true), &[]), Unseen::Own);
        assert_eq!(
            refused(with(|l| l.opacity = Opacity::Translucent), &[]),
            Unseen::SeeThrough
        );
        assert_eq!(refused(with(|l| l.rect.x = 5000), &[]), Unseen::OffScreen);
        assert_eq!(refused(window, &[layer(monitor, 2)]), Unseen::Covered);
    }

    #[test]
    fn a_window_on_a_monitor_left_of_the_primary_is_cut_to_the_pixel() {
        // Primary 4x3, and a taller monitor left of and above it, at another scale as far as pixels go.
        let monitors = [rect(0, 0, 4, 3), rect(-6, -2, 6, 5)];
        let window = rect(-5, -1, 6, 3);
        assert_eq!(monitor(window, &monitors), Some(1));
        assert_eq!(monitor(rect(-2, 0, 4, 2), &monitors), Some(0), "a tie");
        assert_eq!(monitor(rect(50, 0, 4, 2), &monitors), None);
        let cover = layer(rect(-2, 0, 1, 1), 2);
        let scene = scene(1, 0, monitors[1], layer(window, 1), &[1], &[cover]).unwrap();
        // Each pixel holds its own column and row.
        let frame = Frame {
            width: 6,
            height: 5,
            pixels: (0..5u8)
                .flat_map(|y| (0..6u8).flat_map(move |x| [x, y, 9, 0]))
                .collect(),
            timestamp: Duration::ZERO,
        };
        let cut = scene.filter_fitting(&frame).unwrap();
        // The part on this monitor: columns 1 to 5, rows 1 to 3 of its picture.
        assert_eq!((cut.width, cut.height), (5, 3));
        assert_eq!(cut.bgr[..3], [1, 1, 9]);
        assert_eq!(cut.bgr[cut.bgr.len() - 3..], [5, 3, 9]);
        let at = |x: usize, y: usize| cut.bgr[(y * 5 + x) * 3..][..3].to_vec();
        assert_eq!(at(3, 1), [0, 0, 0], "the covering window");
        assert_eq!(at(2, 1), [3, 2, 9]);
    }
}
