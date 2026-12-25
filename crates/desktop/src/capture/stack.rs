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
    /// With its own transparency in each pixel, which a picture of the window alone tells. It may be opaque all over.
    PerPixel,
    Invisible,
}

/// Where a window is in the way, by how the system hit-tests it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// All of its rectangle.
    #[default]
    Whole,
    /// Nowhere: the pointer goes through it, or nothing of it is drawn.
    Nowhere,
    /// Parts that only asking the system point by point can tell.
    Parts,
}

/// What a window's settings say of whether it takes the pointer.
#[derive(Clone, Copy)]
pub struct Traits {
    pub click_through: bool,
    pub opacity: Opacity,
    pub layered: bool,
    /// Cut to a region.
    pub shaped: bool,
    pub disabled: bool,
    pub topmost: bool,
}

/// Overlays (of graphics drivers, chat and recording programs) cover the screen and show little or nothing of it. A
/// window that lets clicks through is see-through by design. A layered or shaped one may have holes, which take no
/// click. A disabled window is never an answer to the system's hit test, so it cannot be asked: one that is also
/// layered and above all others is an overlay that can never take a click, any other (an app behind its own dialog)
/// counts whole.
pub fn reach(window: Traits) -> Reach {
    if window.click_through
        || window.opacity == Opacity::Invisible
        || (window.disabled && window.layered && window.topmost)
    {
        Reach::Nowhere
    } else if (window.layered || window.shaped) && !window.disabled {
        Reach::Parts
    } else {
        Reach::Whole
    }
}

/// The side of a square asked about with one point; what is drawn smaller than this may be missed.
const CELL: i32 = 16;

/// The parts of `area` where `there` finds the window, rounded outwards to whole squares.
fn parts(area: Rect, there: impl Fn(i32, i32) -> bool) -> Vec<Rect> {
    let cells = |length: i32| (length + CELL - 1) / CELL;
    let (columns, rows) = (cells(area.width), cells(area.height));
    // The middle of a square, which the last of a row or column may hold less of.
    let middle =
        |start: i32, length: i32, i: i32| start + (i * CELL + (length - i * CELL).min(CELL) / 2);
    let found: Vec<bool> = (0..rows)
        .flat_map(|row| (0..columns).map(move |column| (column, row)))
        .map(|(column, row)| {
            there(
                middle(area.x, area.width, column),
                middle(area.y, area.height, row),
            )
        })
        .collect();
    let at = |column: i32, row: i32| {
        (0..columns).contains(&column)
            && (0..rows).contains(&row)
            && found[(row * columns + column) as usize]
    };
    // With its neighbours, so that an edge running through a square is inside.
    let near =
        |column: i32, row: i32| (-1..=1).any(|dx| (-1..=1).any(|dy| at(column + dx, row + dy)));
    let mut rects: Vec<Rect> = Vec::new();
    for row in 0..rows {
        let mut column = 0;
        while column < columns {
            let start = column;
            while column < columns && near(column, row) {
                column += 1;
            }
            if column == start {
                column += 1;
                continue;
            }
            let run = Rect {
                x: area.x + start * CELL,
                y: area.y + row * CELL,
                width: (column * CELL).min(area.width) - start * CELL,
                height: ((row + 1) * CELL).min(area.height) - row * CELL,
            };
            // The same run in the row above grows downwards.
            match rects
                .iter_mut()
                .find(|r| r.x == run.x && r.width == run.width && r.y + r.height == run.y)
            {
                Some(above) => above.height += run.height,
                None => rects.push(run),
            }
        }
    }
    rects
}

/// Whether `rects` together leave nothing of `area`.
fn covers(rects: &[Rect], area: Rect) -> bool {
    let edges = |start: i32, length: i32, sides: fn(&Rect) -> (i32, i32)| {
        let mut all: Vec<i32> = rects
            .iter()
            .flat_map(|r| {
                let (from, size) = sides(r);
                [from, from.saturating_add(size)]
            })
            .filter(|&edge| edge > start && edge < start + length)
            .chain([start])
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let ys = edges(area.y, area.height, |r| (r.y, r.height));
    edges(area.x, area.width, |r| (r.x, r.width))
        .iter()
        .all(|&x| {
            ys.iter().all(|&y| {
                let pixel = Rect {
                    x,
                    y,
                    width: 1,
                    height: 1,
                };
                rects.iter().any(|&r| shared(r, pixel).is_some())
            })
        })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Layer {
    pub id: u64,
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
    pub reach: Reach,
}

/// Why there is no picture of the focused window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unseen {
    NoWindow,
    Minimized,
    OffScreen,
    Own,
    Hidden,
    SeeThrough,
    /// By the named program, when the system tells.
    Covered(String),
    Restless,
}

impl fmt::Display for Unseen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Covered(program) => {
                let program = if program.is_empty() {
                    "another program"
                } else {
                    program
                };
                return write!(
                    f,
                    "{program} has a window over the whole of the focused window; close or move it, then try again"
                );
            }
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

/// Puts `own`, a window's drawing of itself without anything behind it (BGRx, `at` in the screen's pixels), in place of
/// what the screen shows of the window, except under `popups`. Windows does not tell where such a drawing is opaque,
/// so all of it is taken.
pub fn unveil(screen: &mut [u8], width: i32, height: i32, own: &[u8], at: Rect, popups: &[Rect]) {
    let whole = Rect {
        x: 0,
        y: 0,
        width,
        height,
    };
    let Some(area) = shared(at, whole) else {
        return;
    };
    for y in area.y..area.y + area.height {
        let from = (((y - at.y) * at.width + area.x - at.x) * 4) as usize;
        let to = ((y * width + area.x) * 4) as usize;
        let length = (area.width * 4) as usize;
        let row = screen[to..to + length].as_chunks_mut::<4>().0;
        let mine = own[from..from + length].as_chunks::<4>().0;
        for (x, (pixel, mine)) in (area.x..).zip(row.iter_mut().zip(mine)) {
            let under = |p: &Rect| {
                (p.x..p.x + p.width).contains(&x) && (p.y..p.y + p.height).contains(&y)
            };
            if !popups.iter().any(under) {
                *pixel = *mine;
            }
        }
    }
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

/// Whether a window is a menu, dialog or other pop-up of the focused window's program: part of what is looked at.
pub fn popup(layer: &Layer, apps: &[u32]) -> bool {
    layer.owned || (!layer.switchable && apps.contains(&layer.pid))
}

/// The scene of `focused` on `monitor`, in screen pixels. `above` are the windows stacked over it, in any order,
/// and `apps` the processes that make up its program. `there` asks the system whether a window takes the pointer
/// at a point, and `program` names a process's program.
pub fn scene(
    generation: u64,
    monitor: Rect,
    focused: Layer,
    apps: &[u32],
    above: &[Layer],
    there: impl Fn(u64, i32, i32) -> bool,
    program: impl Fn(u32) -> String,
) -> io::Result<Scene> {
    let visible = shared(focused.rect, monitor).ok_or(Unseen::OffScreen)?;
    if focused.ours {
        return Err(Unseen::Own.into());
    }
    if focused.hidden {
        return Err(Unseen::Hidden.into());
    }
    if matches!(focused.opacity, Opacity::Translucent | Opacity::Invisible) {
        return Err(Unseen::SeeThrough.into());
    }
    let (mut overlays, mut occluders) = (vec![], vec![]);
    // How much of the window each process's windows mask.
    let mut culprits: Vec<(i64, u32)> = vec![];
    for layer in above {
        let Some(overlap) = shared(layer.rect, visible) else {
            continue;
        };
        // Our own are masked wherever they are, but for marks that are neither in a picture nor in the way.
        let masks = if layer.ours {
            if layer.hidden && layer.click_through {
                continue;
            }
            &mut overlays
        } else {
            if layer.reach == Reach::Nowhere || (popup(layer, apps) && !layer.hidden) {
                continue;
            }
            &mut occluders
        };
        let rects = if !layer.ours && layer.reach == Reach::Parts {
            parts(overlap, |x, y| there(layer.id, x, y))
        } else {
            vec![layer.rect]
        };
        let area: i64 = rects
            .iter()
            .filter_map(|&r| shared(r, visible))
            .map(|r| i64::from(r.width) * i64::from(r.height))
            .sum();
        culprits.push((area, layer.pid));
        masks.extend(rects);
    }
    let all: Vec<Rect> = overlays.iter().chain(&occluders).copied().collect();
    if covers(&all, visible) {
        let worst = culprits.iter().max().map_or(0, |&(_, pid)| pid);
        return Err(Unseen::Covered(program(worst)).into());
    }
    Ok(Scene {
        generation,
        window: focused.id,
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
        error
            .get_ref()
            .unwrap()
            .downcast_ref::<Unseen>()
            .unwrap()
            .clone()
    }

    fn seen(focused: Layer, above: &[Layer], monitor: Rect) -> io::Result<Scene> {
        scene(
            3,
            monitor,
            focused,
            &[1],
            above,
            |_, _, _| true,
            |pid| format!("app{pid}.exe"),
        )
    }

    #[test]
    fn other_windows_and_ours_are_masked_and_the_apps_own_popups_kept() {
        let monitor = rect(0, 0, 1000, 800);
        let focused = Layer {
            id: 7,
            ..layer(rect(100, 100, 600, 500), 1)
        };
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
            reach: Reach::Nowhere,
            ..layer(monitor, 3)
        };
        let ghost = Layer {
            reach: Reach::Nowhere,
            ..layer(monitor, 4)
        };
        let away = layer(rect(800, 0, 100, 100), 2);
        let above = [
            other, ours, menu, dialog, second, tip, secret, marks, ghost, away,
        ];
        let scene = seen(focused, &above, monitor).unwrap();
        assert_eq!(scene.overlays, [ours.rect]);
        assert_eq!(
            scene.occluders,
            [other.rect, second.rect, tip.rect, secret.rect]
        );
        assert_eq!((scene.window, scene.generation), (7, 3));
    }

    #[test]
    fn an_overlay_blocks_only_what_of_it_takes_the_pointer() {
        let overlay = Traits {
            click_through: false,
            opacity: Opacity::Translucent,
            layered: true,
            shaped: false,
            disabled: false,
            topmost: true,
        };
        let click_through = Traits {
            click_through: true,
            ..overlay
        };
        let invisible = Traits {
            opacity: Opacity::Invisible,
            ..overlay
        };
        let disabled = Traits {
            disabled: true,
            ..overlay
        };
        assert_eq!(reach(click_through), Reach::Nowhere);
        assert_eq!(reach(invisible), Reach::Nowhere);
        assert_eq!(reach(overlay), Reach::Parts);
        assert_eq!(reach(disabled), Reach::Nowhere);
        // An app behind its own dialog: disabled, but not both layered and above all.
        for kept in [
            Traits {
                topmost: false,
                ..disabled
            },
            Traits {
                layered: false,
                ..disabled
            },
        ] {
            assert_eq!(reach(kept), Reach::Whole);
        }
        let plain = Traits {
            opacity: Opacity::Solid,
            layered: false,
            topmost: false,
            ..overlay
        };
        assert_eq!(reach(plain), Reach::Whole);

        let monitor = rect(0, 0, 1000, 800);
        let focused = layer(rect(100, 100, 600, 500), 1);
        let overlay = Layer {
            id: 9,
            reach: Reach::Parts,
            ..layer(monitor, 2)
        };
        let over = |there: fn(i32, i32) -> bool| {
            scene(
                0,
                monitor,
                focused,
                &[1],
                &[overlay],
                |id, x, y| id == 9 && there(x, y),
                |_| "app.exe".into(),
            )
        };
        assert!(over(|_, _| false).unwrap().occluders.is_empty());
        // A badge 100 by 40 in the window's corner: all of it black, and little around it.
        let badge = |x, y| (100..200).contains(&x) && (100..140).contains(&y);
        let masks = over(badge).unwrap().occluders;
        for point in [(100, 100), (199, 139)] {
            assert!(
                masks
                    .iter()
                    .any(|&m| shared(m, rect(point.0, point.1, 1, 1)).is_some())
            );
        }
        assert!(
            masks
                .iter()
                .all(|m| m.x + m.width <= 228 && m.y + m.height <= 164),
            "{masks:?}"
        );
        // One that takes the pointer everywhere covers, and its edges stay exact.
        assert_eq!(unseen(over(|_, _| true)), Unseen::Covered("app.exe".into()));
        assert_eq!(parts(rect(3, 5, 50, 20), |_, _| true), [rect(3, 5, 50, 20)]);
    }

    #[test]
    fn a_windows_own_drawing_replaces_it_but_for_its_popups() {
        // Two by two, one column of it off the left edge of a screen two wide.
        let mut screen = [9u8; 16];
        let own = [[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 0], [4, 4, 4, 128]].concat();
        unveil(&mut screen, 2, 2, &own, rect(-1, 0, 2, 2));
        assert_eq!(screen, [9, 9, 9, 9, 9, 9, 9, 9, 4, 4, 4, 128, 9, 9, 9, 9]);
    }

    #[test]
    fn what_cannot_be_shown_is_named() {
        let monitor = rect(0, 0, 1000, 800);
        let window = layer(rect(100, 100, 600, 500), 1);
        let refused = |focused: Layer, above: &[Layer]| unseen(seen(focused, above, monitor));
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
        assert_eq!(
            refused(window, &[layer(monitor, 2)]),
            Unseen::Covered("app2.exe".into())
        );
        // Two that only together cover it; the one with the larger share is named.
        let halves = [
            layer(rect(0, 0, 500, 800), 2),
            layer(rect(500, 0, 500, 800), 4),
        ];
        assert_eq!(refused(window, &halves), Unseen::Covered("app2.exe".into()));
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
        let scene = seen(layer(window, 1), &[cover], monitors[1]).unwrap();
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
}        let own = [[1; 4], [2; 4], [3; 4], [4; 4]].concat();
        unveil(&mut screen, 2, 2, &own, rect(-1, 0, 2, 2), &[rect(0, 0, 1, 1)]);
        assert_eq!(screen, [9, 9, 9, 9, 9, 9, 9, 9, 4, 4, 4, 4, 9, 9, 9, 9]);
    }

    #[test]
    fn what_cannot_be_shown_is_named() {
        let monitor = rect(0, 0, 1000, 800);
        let window = layer(rect(100, 100, 600, 500), 1);
        let refused = |focused: Layer, above: &[Layer]| unseen(seen(focused, above, monitor));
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
        assert_eq!(
            refused(window, &[layer(monitor, 2)]),
            Unseen::Covered("app2.exe".into())
        );
        // Two that only together cover it; the one with the larger share is named.
        let halves = [
            layer(rect(0, 0, 500, 800), 2),
            layer(rect(500, 0, 500, 800), 4),
        ];
        assert_eq!(refused(window, &halves), Unseen::Covered("app2.exe".into()));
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
        let scene = seen(layer(window, 1), &[cover], monitors[1]).unwrap();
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
