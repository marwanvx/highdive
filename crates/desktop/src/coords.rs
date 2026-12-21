//! Per-stream logical <-> pixel transform. Pure math: round only at dispatch.
//!
//! Chain (inverse in reverse): subtract the monitor's signed logical origin, scale each axis by
//! display pixels / logical size, rotate into the stream buffer, subtract the crop offset and
//! resize for the model. A point on no stream, outside the crop, on overlapping streams or from an
//! older layout is refused rather than guessed.
use std::io;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    fn valid(&self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 0.
            && self.h > 0.
    }
}

/// The stream buffer is the displayed image rotated clockwise by this much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    None,
    Cw90,
    Cw180,
    Cw270,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordError {
    /// Not on any stream, or outside the crop.
    Outside,
    /// More than one stream claims the point.
    Ambiguous,
    /// The point was made for a layout that has since changed, for example by hotplug.
    Stale,
    Degenerate,
}

impl From<CoordError> for io::Error {
    fn from(e: CoordError) -> Self {
        io::Error::new(io::ErrorKind::InvalidInput, format!("{e:?}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stream {
    /// Monitor in global logical units, origin may be negative.
    pub logical: Rect,
    pub rotation: Rotation,
    /// Negotiated buffer size in pixels.
    pub buffer: (u32, u32),
    /// Region of the buffer the model sees, in buffer pixels.
    pub crop: Rect,
    /// Size of the image the model sees after resizing the crop.
    pub model: (u32, u32),
    /// Top-left of the displayed image in X11 root pixels.
    pub root_origin: (f64, f64),
}

impl Stream {
    /// Whole-buffer view with no rotation, crop or resize.
    pub fn new(logical: Rect, buffer: (u32, u32)) -> Result<Self, CoordError> {
        Self {
            logical,
            rotation: Rotation::None,
            buffer,
            crop: Rect::new(0., 0., f64::from(buffer.0), f64::from(buffer.1)),
            model: buffer,
            root_origin: (logical.x, logical.y),
        }
        .validated()
    }

    pub fn validated(self) -> Result<Self, CoordError> {
        let (bw, bh) = (f64::from(self.buffer.0), f64::from(self.buffer.1));
        let c = self.crop;
        if self.logical.valid()
            && c.valid()
            && bw > 0.
            && bh > 0.
            && c.x >= 0.
            && c.y >= 0.
            && c.x + c.w <= bw
            && c.y + c.h <= bh
            && self.model.0 > 0
            && self.model.1 > 0
            && self.root_origin.0.is_finite()
            && self.root_origin.1.is_finite()
        {
            Ok(self)
        } else {
            Err(CoordError::Degenerate)
        }
    }

    /// Displayed image size in pixels.
    fn display(self) -> (f64, f64) {
        let (w, h) = (f64::from(self.buffer.0), f64::from(self.buffer.1));
        match self.rotation {
            Rotation::None | Rotation::Cw180 => (w, h),
            Rotation::Cw90 | Rotation::Cw270 => (h, w),
        }
    }

    /// Logical point to displayed-image pixels relative to this monitor.
    fn to_display(self, x: f64, y: f64) -> Result<(f64, f64), CoordError> {
        let l = self.logical;
        if !l.contains(x, y) {
            return Err(CoordError::Outside);
        }
        let (dw, dh) = self.display();
        Ok(((x - l.x) * dw / l.w, (y - l.y) * dh / l.h))
    }

    pub fn to_root(self, x: f64, y: f64) -> Result<(f64, f64), CoordError> {
        let (dx, dy) = self.to_display(x, y)?;
        Ok((dx + self.root_origin.0, dy + self.root_origin.1))
    }

    pub fn to_model(self, x: f64, y: f64) -> Result<(f64, f64), CoordError> {
        let (dx, dy) = self.to_display(x, y)?;
        let (dw, dh) = self.display();
        let (bx, by) = match self.rotation {
            Rotation::None => (dx, dy),
            Rotation::Cw90 => (dh - dy, dx),
            Rotation::Cw180 => (dw - dx, dh - dy),
            Rotation::Cw270 => (dy, dw - dx),
        };
        let c = self.crop;
        if !c.contains(bx, by) {
            return Err(CoordError::Outside);
        }
        Ok((
            (bx - c.x) * f64::from(self.model.0) / c.w,
            (by - c.y) * f64::from(self.model.1) / c.h,
        ))
    }

    pub fn to_logical(self, mx: f64, my: f64) -> Result<(f64, f64), CoordError> {
        let (m, c) = (self.model, self.crop);
        if !(0. ..f64::from(m.0)).contains(&mx) || !(0. ..f64::from(m.1)).contains(&my) {
            return Err(CoordError::Outside);
        }
        let (bx, by) = (
            mx * c.w / f64::from(m.0) + c.x,
            my * c.h / f64::from(m.1) + c.y,
        );
        let (dw, dh) = self.display();
        let (dx, dy) = match self.rotation {
            Rotation::None => (bx, by),
            Rotation::Cw90 => (by, dh - bx),
            Rotation::Cw180 => (dw - bx, dh - by),
            Rotation::Cw270 => (dw - by, bx),
        };
        let l = self.logical;
        Ok((dx * l.w / dw + l.x, dy * l.h / dh + l.y))
    }
}

/// A click in model pixels, bound to the layout it was made for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPoint {
    generation: u64,
    stream: usize,
    pub x: f64,
    pub y: f64,
}

impl ModelPoint {
    /// A point the model gave for the image taken under this layout generation.
    pub fn new(generation: u64, stream: usize, x: f64, y: f64) -> Self {
        Self {
            generation,
            stream,
            x,
            y,
        }
    }
}

/// All streams plus a version that changes whenever any of them does.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    generation: u64,
    streams: Vec<Stream>,
}

impl Layout {
    pub fn new(streams: Vec<Stream>) -> Self {
        Self {
            generation: 0,
            streams,
        }
    }

    pub fn streams(&self) -> &[Stream] {
        &self.streams
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Hotplug, rotation, scale, crop or focus change. Invalidates every outstanding point.
    pub fn replace(&mut self, streams: Vec<Stream>) {
        if streams != self.streams {
            self.streams = streams;
            self.generation += 1;
        }
    }

    pub fn to_model(&self, x: f64, y: f64) -> Result<ModelPoint, CoordError> {
        let mut hits = self
            .streams
            .iter()
            .enumerate()
            .filter(|(_, s)| s.logical.contains(x, y));
        let (stream, s) = hits.next().ok_or(CoordError::Outside)?;
        if hits.next().is_some() {
            return Err(CoordError::Ambiguous);
        }
        let (mx, my) = s.to_model(x, y)?;
        Ok(ModelPoint {
            generation: self.generation,
            stream,
            x: mx,
            y: my,
        })
    }

    fn stream(&self, p: &ModelPoint) -> Result<&Stream, CoordError> {
        match self.streams.get(p.stream) {
            Some(s) if p.generation == self.generation => Ok(s),
            _ => Err(CoordError::Stale),
        }
    }

    pub fn to_logical(&self, p: &ModelPoint) -> Result<(f64, f64), CoordError> {
        self.stream(p)?.to_logical(p.x, p.y)
    }

    /// For desktops whose logical unit is a screen pixel (X11): the bounding box of every monitor
    /// `window` touches, as one unrotated stream with a buffer pixel per unit. A window on one
    /// monitor gives that monitor; one across two gives both and the gap between them. Nothing
    /// outside the window is ever copied into it, so the box only decides where points land.
    pub fn root_region(&self, window: Rect) -> Result<Stream, CoordError> {
        let touched = self.streams.iter().map(|s| s.logical).filter(|m| {
            m.x < window.x + window.w
                && window.x < m.x + m.w
                && m.y < window.y + window.h
                && window.y < m.y + m.h
        });
        let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let mut any = false;
        for m in touched {
            any = true;
            (left, top) = (left.min(m.x), top.min(m.y));
            (right, bottom) = (right.max(m.x + m.w), bottom.max(m.y + m.h));
        }
        if !any {
            return Err(CoordError::Outside);
        }
        let (w, h) = (right - left, bottom - top);
        if w.fract() != 0. || h.fract() != 0. {
            return Err(CoordError::Degenerate);
        }
        Stream::new(Rect::new(left, top, w, h), (w as u32, h as u32))
    }

    /// X11 root pixels, rounded by the dispatcher.
    pub fn to_root(&self, p: &ModelPoint) -> Result<(f64, f64), CoordError> {
        let s = self.stream(p)?;
        let (x, y) = s.to_logical(p.x, p.y)?;
        s.to_root(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(logical: Rect, buffer: (u32, u32), rotation: Rotation) -> Stream {
        Stream {
            rotation,
            ..Stream::new(logical, buffer).unwrap()
        }
    }

    /// Logical -> model -> integer model pixel (the model answers in whole pixels) -> logical.
    fn worst_round_trip(s: &Stream) -> f64 {
        let l = s.logical;
        let mut worst: f64 = 0.;
        for i in 0..40 {
            for j in 0..40 {
                let (x, y) = (
                    l.x + l.w * (f64::from(i) + 0.5) / 40.,
                    l.y + l.h * (f64::from(j) + 0.5) / 40.,
                );
                let Ok((mx, my)) = s.to_model(x, y) else {
                    continue;
                };
                let (rx, ry) = s
                    .to_logical(
                        mx.round().min(f64::from(s.model.0) - 1.),
                        my.round().min(f64::from(s.model.1) - 1.),
                    )
                    .unwrap();
                worst = worst.max((rx - x).abs()).max((ry - y).abs());
            }
        }
        worst
    }

    #[test]
    fn round_trips_within_three_logical_pixels() {
        let left = Rect::new(-1280., -200., 1280., 720.);
        let mut cases = vec![
            // Negative origin at 100%.
            stream(left, (1280, 720), Rotation::None),
            // 150% scale: 1920x1080 pixels for 1280x720 logical.
            stream(Rect::new(0., 0., 1280., 720.), (1920, 1080), Rotation::None),
            // Portrait panel rotated into a landscape logical monitor, mixed scale.
            stream(
                Rect::new(1280., 100., 1080., 1920.),
                (2560, 1440),
                Rotation::Cw90,
            ),
            stream(
                Rect::new(0., 0., 1920., 1080.),
                (1920, 1080),
                Rotation::Cw180,
            ),
            stream(
                Rect::new(-2000., -1000., 1440., 900.),
                (2160, 1350),
                Rotation::Cw270,
            ),
        ];
        // Crop with a model resize (1920x1080 buffer, crop 600x400 shown as 900x600).
        let mut cropped = stream(
            Rect::new(-1920., 0., 1920., 1080.),
            (1920, 1080),
            Rotation::None,
        );
        cropped.crop = Rect::new(100., 50., 600., 400.);
        cropped.model = (900, 600);
        cases.push(cropped);
        // XWayland: root pixels sit at a pixel origin unrelated to the logical origin.
        let mut xwl = stream(
            Rect::new(1280., 0., 1280., 720.),
            (1920, 1080),
            Rotation::None,
        );
        xwl.root_origin = (1920., 0.);
        cases.push(xwl);
        for s in &cases {
            assert!(worst_round_trip(s) <= 3., "{s:?}");
        }
        assert_eq!(xwl.to_root(1280., 0.).unwrap(), (1920., 0.));
        assert_eq!(xwl.to_root(1920., 360.).unwrap(), (2880., 540.));
    }

    #[test]
    fn rotation_moves_the_right_corner() {
        let s = stream(Rect::new(0., 0., 200., 100.), (100, 200), Rotation::Cw90);
        // Displayed top-left lands at the buffer's top-right.
        assert_eq!(s.to_model(0.5, 0.5).unwrap(), (99.5, 0.5));
        assert_eq!(s.to_logical(99.5, 0.5).unwrap(), (0.5, 0.5));
    }

    #[test]
    fn refuses_what_it_cannot_map() {
        let mut s = stream(Rect::new(0., 0., 100., 100.), (100, 100), Rotation::None);
        s.crop = Rect::new(10., 10., 50., 50.);
        assert_eq!(s.to_model(5., 5.), Err(CoordError::Outside));
        assert_eq!(s.to_model(100., 5.), Err(CoordError::Outside));
        assert_eq!(s.to_logical(-1., 0.), Err(CoordError::Outside));
        assert_eq!(s.to_model(f64::NAN, 5.), Err(CoordError::Outside));
        let mut bad = s;
        bad.crop = Rect::new(60., 0., 50., 50.);
        assert_eq!(bad.validated(), Err(CoordError::Degenerate));
        assert_eq!(
            Stream::new(Rect::new(0., 0., 0., 10.), (10, 10)),
            Err(CoordError::Degenerate)
        );
        let a = Stream::new(Rect::new(0., 0., 100., 100.), (100, 100)).unwrap();
        let b = Stream::new(Rect::new(50., 0., 100., 100.), (100, 100)).unwrap();
        assert_eq!(
            Layout::new(vec![a, b]).to_model(60., 5.),
            Err(CoordError::Ambiguous)
        );
    }

    #[test]
    fn click_made_before_hotplug_is_rejected() {
        let a = Stream::new(Rect::new(0., 0., 100., 100.), (100, 100)).unwrap();
        let b = Stream::new(Rect::new(100., 0., 100., 100.), (100, 100)).unwrap();
        let mut layout = Layout::new(vec![a, b]);
        let click = layout.to_model(150., 20.).unwrap();
        assert_eq!(layout.to_logical(&click).unwrap(), (150., 20.));
        layout.replace(vec![a, b]);
        assert_eq!(
            layout.to_root(&click).unwrap(),
            (150., 20.),
            "unchanged layout keeps clicks valid"
        );
        // The second monitor is unplugged and the first replaced at the same index.
        layout.replace(vec![b]);
        assert_eq!(layout.to_logical(&click), Err(CoordError::Stale));
        assert_eq!(layout.to_root(&click), Err(CoordError::Stale));
        layout.replace(vec![a, b]);
        assert_eq!(
            layout.to_logical(&click),
            Err(CoordError::Stale),
            "replugging does not revive it"
        );
    }

    fn dual() -> Layout {
        let left = Stream::new(Rect::new(0., 0., 1920., 1080.), (1920, 1080)).unwrap();
        let right = Stream::new(Rect::new(1920., 120., 1280., 1024.), (1280, 1024)).unwrap();
        Layout::new(vec![left, right])
    }

    #[test]
    fn a_window_gets_the_monitors_it_touches_and_points_land_in_root_pixels() {
        let layout = dual();
        let right = layout
            .root_region(Rect::new(2000., 300., 400., 300.))
            .unwrap();
        assert_eq!(right.logical, Rect::new(1920., 120., 1280., 1024.));
        assert_eq!(right.buffer, (1280, 1024));
        assert_eq!(right.to_logical(80., 180.).unwrap(), (2000., 300.));
        // A window across the seam gets both monitors, and the strip above the shorter one.
        let both = layout
            .root_region(Rect::new(1800., 500., 400., 100.))
            .unwrap();
        assert_eq!(both.logical, Rect::new(0., 0., 3200., 1144.));
        assert_eq!(both.to_logical(1900., 520.).unwrap(), (1900., 520.));
        let only_left = layout.root_region(Rect::new(10., 10., 100., 100.)).unwrap();
        assert_eq!(only_left.logical, Rect::new(0., 0., 1920., 1080.));
        // Off every monitor, or touching one only by an edge, is refused.
        for off in [
            Rect::new(5000., 0., 10., 10.),
            Rect::new(-50., 0., 50., 10.),
            Rect::new(1920., 0., 50., 120.),
        ] {
            assert_eq!(layout.root_region(off), Err(CoordError::Outside), "{off:?}");
        }
    }

    #[test]
    fn a_window_clipped_to_a_rotated_monitor_maps_back_to_the_same_points() {
        // A portrait monitor right of a landscape one; the stream buffer arrives rotated by each step.
        for rotation in [
            Rotation::None,
            Rotation::Cw90,
            Rotation::Cw180,
            Rotation::Cw270,
        ] {
            let portrait = Rect::new(1920., 0., 1080., 1920.);
            // The window's pixels as the filter crops them: buffer size follows the rotation.
            let window = Rect::new(2000., 100., 400., 300.);
            let buffer = match rotation {
                Rotation::Cw90 | Rotation::Cw270 => (300, 400),
                _ => (400, 300),
            };
            let stream = Stream {
                rotation,
                ..Stream::new(window, buffer).unwrap()
            };
            let layout = Layout::new(vec![stream]);
            assert!(portrait.contains(window.x, window.y));
            for (x, y) in [(2000.5, 100.5), (2200., 250.), (2399., 399.)] {
                let click = layout.to_model(x, y).unwrap();
                let (rx, ry) = layout.to_logical(&click).unwrap();
                assert!(
                    (rx - x).abs() < 1e-9 && (ry - y).abs() < 1e-9,
                    "{rotation:?}"
                );
            }
        }
    }
}
