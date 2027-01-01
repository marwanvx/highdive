//! The model boundary. Raw frames and desktop metadata stay local.
use super::{Frame, stack::Unseen};
use crate::{blocked::Block, coords::Limit};
use highdive_core::capture_stats::record;
use std::{fmt, io, time::Duration};

#[cfg(target_os = "linux")]
pub use crate::linux::capture::filter::{accessibility, gnome, x11};

mod marks;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    Upright,
    Clockwise,
    Half,
    CounterClockwise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transform {
    pub logical: Rect,
    pub rotation: Rotation,
}

/// Trusted, global logical coordinates for one stream. Advance generation on
/// focus, layout, visibility or stream changes, including changes back.
#[derive(PartialEq, Eq)]
pub struct Scene {
    pub generation: u64,
    /// The compositor's id of the focused window: later points and input must land on this one.
    pub window: u64,
    pub transform: Transform,
    pub focused: Rect,
    pub overlays: Vec<Rect>,
    pub notifications: Vec<Rect>,
    pub passwords: Vec<Rect>,
    pub occluders: Vec<Rect>,
    /// Element ids and rectangles to number on the model's copy of the frame.
    pub marks: Vec<(u32, Rect)>,
    /// What the frame is shrunk to afterwards, so that the numbers stay legible.
    pub limit: Option<Limit>,
}

/// Packed BGR, without source padding, desktop coordinates, labels or IDs.
pub struct ModelFrame {
    pub width: u32,
    pub height: u32,
    pub bgr: Vec<u8>,
    /// The same filtered pixels without accessibility marks, when marks were drawn.
    pub unmarked_bgr: Option<Vec<u8>>,
}

#[derive(Debug)]
struct Denial(&'static str);

impl fmt::Display for Denial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Denial {}

pub fn denied(code: &'static str) -> io::Error {
    record(code, Duration::ZERO);
    io::Error::other(Denial(code))
}

/// Why a capture gave no picture, as a fixed word of ours.
pub fn reason(error: &io::Error) -> &'static str {
    let Some(inner) = error.get_ref() else {
        return "unavailable";
    };
    if let Some(denial) = inner.downcast_ref::<Denial>() {
        denial.0
    } else if let Some(unseen) = inner.downcast_ref::<Unseen>() {
        unseen.code()
    } else if let Some(block) = inner.downcast_ref::<Block>() {
        block.code()
    } else {
        "unavailable"
    }
}

impl Scene {
    /// Whether the point lies under a window above the focused one, a notification or one of our
    /// own drawings: the model never sees those pixels, so no click may land there.
    pub fn covers(&self, x: f64, y: f64) -> bool {
        let inside = |r: &Rect| {
            (f64::from(r.x)..f64::from(r.x) + f64::from(r.width)).contains(&x)
                && (f64::from(r.y)..f64::from(r.y) + f64::from(r.height)).contains(&y)
        };
        let all = self
            .overlays
            .iter()
            .chain(&self.notifications)
            .chain(&self.occluders);
        all.into_iter().any(inside)
    }

    /// Refuses a frame when the screen changed while it was taken.
    pub fn validate(&self, after: &Self) -> io::Result<()> {
        if self == after {
            return Ok(());
        }
        let code = if self.window != after.window {
            "changed_window"
        } else if self.transform != after.transform {
            "changed_transform"
        } else if self.focused != after.focused {
            "changed_focus"
        } else if self.overlays != after.overlays {
            "changed_overlays"
        } else if self.notifications != after.notifications {
            "changed_notifications"
        } else if self.passwords != after.passwords {
            "changed_passwords"
        } else if self.occluders != after.occluders {
            "changed_occluders"
        } else if self.marks != after.marks {
            "changed_marks"
        } else {
            "changed_generation"
        };
        Err(denied(code))
    }
}

/// Blacks out rectangles of a packed BGR image that starts at the desktop origin: for desktops that
/// send the whole root, where no [`Scene`] crops the frame and masks it.
pub fn blank(bgr: &mut [u8], width: usize, rects: &[Rect]) {
    let height = bgr.len().checked_div(width * 3).unwrap_or(0);
    let span = |from: i32, len: i32, max: usize| {
        let end = i64::from(from) + i64::from(len);
        (
            i64::from(from).clamp(0, max as i64) as usize,
            end.clamp(0, max as i64) as usize,
        )
    };
    for r in rects {
        let ((left, right), (top, bottom)) =
            (span(r.x, r.width, width), span(r.y, r.height, height));
        if left < right {
            for row in top..bottom {
                bgr[(row * width + left) * 3..(row * width + right) * 3].fill(0);
            }
        }
    }
}

struct Bounds {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Transform {
    /// Whether a buffer of this size can be the monitor shown this way: a quarter turn swaps its
    /// sides. A compositor that hands over a buffer rotated differently from what the transform says
    /// would crop the wrong pixels, so such a frame is refused (the aspect of a square monitor
    /// cannot tell, and the transform decides alone).
    pub fn fits(self, width: u32, height: u32) -> bool {
        let (w, h) = match self.rotation {
            Rotation::Upright | Rotation::Half => (width, height),
            Rotation::Clockwise | Rotation::CounterClockwise => (height, width),
        };
        let (sx, sy) = (
            f64::from(w) / f64::from(self.logical.width.max(1)),
            f64::from(h) / f64::from(self.logical.height.max(1)),
        );
        // Fractional scales round each side to a pixel; a whole percent is far above that.
        w > 0 && h > 0 && (sx - sy).abs() <= 0.01 * sx.max(sy)
    }

    fn project(self, rect: Rect, frame: &Frame, outward: bool) -> io::Result<Bounds> {
        let s = self.logical;
        if [rect.width, rect.height, s.width, s.height]
            .into_iter()
            .any(|v| v <= 0)
        {
            return Err(denied("invalid_rect"));
        }
        let axis = |pos: i32, origin: i32, length: i32, size: i32, flip: bool, pixels: u32| {
            let size = i64::from(size);
            let start = i64::from(pos) - i64::from(origin);
            let end = start + i64::from(length);
            let (lo, hi) = if flip {
                (size - end, size - start)
            } else {
                (start, end)
            };
            let scale = |v: i64, up: bool| {
                let n = v.clamp(0, size) as u64 * u64::from(pixels);
                (if up {
                    n.div_ceil(size as u64)
                } else {
                    n / size as u64
                }) as usize
            };
            (scale(lo, !outward), scale(hi, outward))
        };
        let x = |flip, n| axis(rect.x, s.x, rect.width, s.width, flip, n);
        let y = |flip, n| axis(rect.y, s.y, rect.height, s.height, flip, n);
        let (w, h) = (frame.width, frame.height);
        let ((left, right), (top, bottom)) = match self.rotation {
            Rotation::Upright => (x(false, w), y(false, h)),
            Rotation::Clockwise => (y(true, w), x(false, h)),
            Rotation::Half => (x(true, w), y(true, h)),
            Rotation::CounterClockwise => (y(false, w), x(true, h)),
        };
        Ok(Bounds {
            left,
            right,
            top,
            bottom,
        })
    }
}

impl Scene {
    /// `filter`, after proving the buffer is the monitor the transform describes.
    pub fn filter_fitting(&self, frame: &Frame) -> io::Result<ModelFrame> {
        if !self.transform.fits(frame.width, frame.height) {
            return Err(denied("stream_rotation"));
        }
        self.filter(frame)
    }

    pub(crate) fn filter(&self, frame: &Frame) -> io::Result<ModelFrame> {
        let stride = frame.width as usize;
        if stride
            .checked_mul(frame.height as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(frame.pixels.len())
        {
            return Err(denied("stream_buffer"));
        }
        let crop = self.transform.project(self.focused, frame, false)?;
        if crop.left >= crop.right || crop.top >= crop.bottom {
            return Err(denied("crop_empty"));
        }
        let width = crop.right - crop.left;
        let height = crop.bottom - crop.top;
        let mut bgr = vec![0; width * height * 3];
        for (row, to) in (crop.top..crop.bottom).zip(bgr.chunks_exact_mut(width * 3)) {
            let offset = (row * stride + crop.left) * 4;
            super::bgrx_to_bgr(&frame.pixels[offset..offset + width * 4], to);
        }
        // Before the masks, so a mark never survives over a masked area.
        let marks: Vec<marks::Mark> = self
            .marks
            .iter()
            .filter_map(|(id, rect)| {
                let b = self.transform.project(*rect, frame, true).ok()?;
                let (left, top) = (b.left.max(crop.left), b.top.max(crop.top));
                let (right, bottom) = (b.right.min(crop.right), b.bottom.min(crop.bottom));
                // Lazy: for a control outside the window the differences would underflow.
                (left < right && top < bottom).then(|| marks::Mark {
                    id: *id,
                    left: left - crop.left,
                    top: top - crop.top,
                    right: right - crop.left,
                    bottom: bottom - crop.top,
                })
            })
            .collect();
        let mut unmarked_bgr = (!marks.is_empty()).then(|| bgr.clone());
        let sent = (self.limit).map_or(width, |l| l.size(width as u32, height as u32).0 as usize);
        marks::draw(&mut bgr, width, sent, &marks);
        for rect in self
            .overlays
            .iter()
            .chain(&self.notifications)
            .chain(&self.passwords)
            .chain(&self.occluders)
        {
            let mask = self.transform.project(*rect, frame, true)?;
            let left = crop.left.max(mask.left);
            let right = crop.right.min(mask.right);
            if left >= right {
                continue;
            }
            for row in crop.top.max(mask.top)..crop.bottom.min(mask.bottom) {
                let start = (row - crop.top) * width + (left - crop.left);
                let span = start * 3..(start + right - left) * 3;
                bgr[span.clone()].fill(0);
                if let Some(unmarked) = &mut unmarked_bgr {
                    unmarked[span].fill(0);
                }
            }
        }
        Ok(ModelFrame {
            width: width as u32,
            height: height as u32,
            bgr,
            unmarked_bgr,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
