//! What the agent draws on the overlay: plain data shared by the agent, the daemon and the UI.
//! Coordinates are global logical pixels, the space of `Scene` and `InputEvent::Move`.
use serde::{Deserialize, Serialize};

/// A frame to the bar must fit 4096 bytes, so a drawing is small.
pub const MAX_SHAPES: usize = 4;
pub const MAX_LABEL: usize = 80;
pub const DEFAULT_SECONDS: u32 = 8;
pub const MAX_SECONDS: u32 = 60;
/// Far outside any screen; keeps the arithmetic of every renderer in range.
const LIMIT: i32 = 100_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// An ellipse around the rectangle.
    Circle {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    Highlight {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    /// From the tail (x, y) to the tip (tx, ty).
    Arrow {
        x: i32,
        y: i32,
        tx: i32,
        ty: i32,
    },
    /// A short label with its top-left corner at (x, y).
    Text {
        x: i32,
        y: i32,
        text: String,
    },
}

impl Shape {
    fn valid(&self) -> bool {
        let sane = |v: &[i32]| v.iter().all(|n| (-LIMIT..=LIMIT).contains(n));
        match self {
            Self::Circle { x, y, w, h } | Self::Highlight { x, y, w, h } => {
                *w > 0 && *h > 0 && sane(&[*x, *y, *w, *h])
            }
            Self::Arrow { x, y, tx, ty } => sane(&[*x, *y, *tx, *ty]),
            Self::Text { x, y, text } => {
                sane(&[*x, *y])
                    && !text.trim().is_empty()
                    && text.chars().count() <= MAX_LABEL
                    && !text.contains(char::is_control)
            }
        }
    }
}

/// How long Highdive's own pointer glides when `pointer_speed` leaves the real one instant.
pub const POINTER_GLIDE_MS: u32 = 180;

/// What Highdive's own pointer and its click ring can cover, relative to the tip: x, y, width and
/// height. The renderers draw inside it (crates/ui/Overlay.qml, gnome-extension/overlay.js).
pub const POINTER_BOX: (i32, i32, i32, i32) = (-24, -24, 56, 58);

/// What the renderers of Highdive's own pointer are told. It is no [`Shape`]: the model cannot
/// draw it, and clearing its drawings leaves the pointer where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cue", rename_all = "snake_case")]
pub enum Cue {
    /// Glide the tip to (x, y) in `ms` (no glide on its first appearance), with a ring for a click.
    Point {
        x: i32,
        y: i32,
        ms: u32,
        click: bool,
    },
    /// Out of sight while a picture is taken, then back.
    Hide {
        on: bool,
    },
    Gone,
}

pub fn check(shapes: &[Shape]) -> Result<(), String> {
    if shapes.is_empty() || shapes.len() > MAX_SHAPES {
        return Err(format!("1 to {MAX_SHAPES} shapes"));
    }
    if !shapes.iter().all(Shape::valid) {
        return Err("a shape is empty, out of range or has a label over 80 characters".into());
    }
    Ok(())
}

/// Pull a drawing into `area` (x, y, width, height), the screen it is for, so no renderer is asked
/// for a surface bigger than the screen or one past it. A rectangle keeps only its part inside, a
/// point moves to the nearest edge; refused when a rectangle lies wholly outside.
pub fn fit(shapes: &mut [Shape], (ax, ay, aw, ah): (i32, i32, i32, i32)) -> Result<(), String> {
    if aw <= 0 || ah <= 0 {
        return Err("the screen has no drawable area".into());
    }
    let (right, bottom) = (ax.saturating_add(aw), ay.saturating_add(ah));
    let (px, py) = (
        |v: &mut i32| *v = (*v).clamp(ax, right - 1),
        |v: &mut i32| *v = (*v).clamp(ay, bottom - 1),
    );
    for shape in shapes {
        match shape {
            Shape::Circle { x, y, w, h } | Shape::Highlight { x, y, w, h } => {
                let (left, top) = ((*x).max(ax), (*y).max(ay));
                let (end_x, end_y) = (
                    x.saturating_add(*w).min(right),
                    y.saturating_add(*h).min(bottom),
                );
                if end_x <= left || end_y <= top {
                    return Err("a shape is outside the screen".into());
                }
                (*x, *y, *w, *h) = (left, top, end_x - left, end_y - top);
            }
            Shape::Arrow { x, y, tx, ty } => {
                px(x);
                py(y);
                px(tx);
                py(ty);
            }
            Shape::Text { x, y, .. } => {
                px(x);
                py(y);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(w: i32) -> Shape {
        Shape::Circle {
            x: 1,
            y: 2,
            w,
            h: 10,
        }
    }

    #[test]
    fn bad_drawings_are_refused() {
        assert!(check(&[circle(10)]).is_ok());
        assert!(check(&[]).is_err());
        assert!(check(&vec![circle(10); MAX_SHAPES + 1]).is_err());
        assert!(check(&[circle(0)]).is_err());
        assert!(check(&[circle(LIMIT + 1)]).is_err());
        let text = |t: &str| Shape::Text {
            x: 0,
            y: 0,
            text: t.into(),
        };
        assert!(check(&[text("Click here")]).is_ok());
        for bad in ["", "  ", "line\nbreak", &"x".repeat(MAX_LABEL + 1)] {
            assert!(check(&[text(bad)]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn coordinates_are_validated_across_the_whole_integer_domain() {
        let point = |x| Shape::Text {
            x,
            y: 0,
            text: "Here".into(),
        };
        for x in [i32::MIN, -LIMIT - 1, LIMIT + 1, i32::MAX] {
            assert!(check(&[point(x)]).is_err());
        }
        for x in [-LIMIT, 0, LIMIT] {
            assert!(check(&[point(x)]).is_ok());
        }
    }

    #[test]
    fn a_point_cannot_be_fitted_to_an_empty_screen() {
        let point = Shape::Text {
            x: 5,
            y: 6,
            text: "Here".into(),
        };
        for screen in [(0, 0, 0, 10), (0, 0, 10, 0), (0, 0, -1, 10), (0, 0, 10, -1)] {
            assert!(fit(&mut [point.clone()], screen).is_err());
        }
    }

    #[test]
    fn a_drawing_is_cut_to_the_screen_it_is_for() {
        let screen = (0, 0, 1920, 1080);
        // A ring a hundred thousand pixels wide would be a surface no renderer can allocate.
        let mut huge = [Shape::Circle {
            x: -500,
            y: 20,
            w: LIMIT,
            h: 40,
        }];
        fit(&mut huge, screen).unwrap();
        assert_eq!(
            huge,
            [Shape::Circle {
                x: 0,
                y: 20,
                w: 1920,
                h: 40
            }]
        );
        let mut loose = [
            Shape::Arrow {
                x: -50,
                y: 10,
                tx: 5000,
                ty: 1070,
            },
            Shape::Text {
                x: 99_999,
                y: -3,
                text: "Click".into(),
            },
        ];
        fit(&mut loose, screen).unwrap();
        assert_eq!(
            loose,
            [
                Shape::Arrow {
                    x: 0,
                    y: 10,
                    // Its last pixel: one further is no screen, or the next one.
                    tx: 1919,
                    ty: 1070
                },
                Shape::Text {
                    x: 1919,
                    y: 0,
                    text: "Click".into()
                },
            ]
        );
        let mut inside = [Shape::Highlight {
            x: 10,
            y: 10,
            w: 5,
            h: 5,
        }];
        fit(&mut inside, screen).unwrap();
        assert_eq!(
            inside,
            [Shape::Highlight {
                x: 10,
                y: 10,
                w: 5,
                h: 5
            }]
        );
        // Nothing of it is on this screen.
        for gone in [
            Shape::Circle {
                x: 1920,
                y: 0,
                w: 10,
                h: 10,
            },
            Shape::Highlight {
                x: -20,
                y: 0,
                w: 20,
                h: 10,
            },
            Shape::Circle {
                x: i32::MAX,
                y: 0,
                w: i32::MAX,
                h: 10,
            },
        ] {
            assert!(fit(&mut [gone], screen).is_err());
        }
        // A second monitor to the left has negative coordinates.
        let mut left = [Shape::Highlight {
            x: -1800,
            y: 5,
            w: 100,
            h: 5,
        }];
        fit(&mut left, (-1920, 0, 3840, 1080)).unwrap();
    }

    #[test]
    fn shape_json_is_what_the_renderers_read() {
        let json = serde_json::to_string(&Shape::Arrow {
            x: 1,
            y: 2,
            tx: 3,
            ty: 4,
        })
        .unwrap();
        assert_eq!(json, r#"{"kind":"arrow","x":1,"y":2,"tx":3,"ty":4}"#);
        assert!(
            serde_json::from_str::<Shape>(r#"{"kind":"circle","x":1,"y":2,"w":3,"h":4,"z":0}"#)
                .is_err()
        );
    }
}
