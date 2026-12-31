//! Per-stream logical <-> pixel transform. Pure math: round only at dispatch.
//!
//! Chain (inverse in reverse): subtract the monitor's signed logical origin, scale each axis by
//! display pixels / logical size, rotate into the stream buffer, resize for the model. A point on no stream, on overlapping streams or from an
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
    Outside,
    Ambiguous,
    Stale,
    Degenerate,
}

impl From<CoordError> for io::Error {
    fn from(e: CoordError) -> Self {
        io::Error::new(io::ErrorKind::InvalidInput, format!("{e:?}"))
    }
}

/// The largest picture a model is sent: what its provider does not shrink again, and no more than the
/// model can aim on. The model answers in the sent picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// Longest and shortest side.
    pub edge: u32,
    pub short: u32,
    /// Square tiles of this side that cover the picture, and the most there may be.
    pub patch: u32,
    pub patches: u32,
}

impl Limit {
    /// GPT models take a 4K picture whole and then misread positions past about 3200 pixels from the
    /// left, so theirs is no wider than 3200. At 2560 they read small text clearly worse.
    pub const GPT: Self = Self {
        edge: 3200,
        short: 3200,
        patch: 32,
        patches: 10_000,
    };

    fn holds(self, w: u32, h: u32) -> bool {
        w.max(h) <= self.edge
            && w.min(h) <= self.short
            && u64::from(w.div_ceil(self.patch)) * u64::from(h.div_ceil(self.patch))
                <= u64::from(self.patches)
    }

    /// The largest size of the same shape within the limit; the same size when it already is.
    /// Anthropic's published algorithm, so a size from here is never shrunk again.
    pub fn size(self, w: u32, h: u32) -> (u32, u32) {
        if self.holds(w, h) {
            return (w, h);
        }
        if h > w {
            let (h, w) = self.size(h, w);
            return (w, h);
        }
        let aspect = f64::from(w) / f64::from(h);
        let short = |long: u32| ((f64::from(long) / aspect).round_ties_even() as u32).max(1);
        let (mut fits, mut over) = (1, w);
        while fits + 1 < over {
            let mid = fits + (over - fits) / 2;
            if self.holds(mid, short(mid)) {
                fits = mid;
            } else {
                over = mid;
            }
        }
        (fits, short(fits))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stream {
    /// Monitor in global logical units, origin may be negative.
    pub logical: Rect,
    pub rotation: Rotation,
    /// Negotiated buffer size in pixels.
    pub buffer: (u32, u32),
    /// Size of the image the model sees after resizing the buffer.
    pub model: (u32, u32),
}

impl Stream {
    pub fn new(logical: Rect, buffer: (u32, u32)) -> Result<Self, CoordError> {
        Self {
            logical,
            rotation: Rotation::None,
            buffer,
            model: buffer,
        }
        .validated()
    }

    pub fn fitted(mut self, limit: Option<Limit>) -> Self {
        self.model = limit.map_or(self.buffer, |l| l.size(self.buffer.0, self.buffer.1));
        self
    }

    pub fn validated(self) -> Result<Self, CoordError> {
        let (bw, bh) = (f64::from(self.buffer.0), f64::from(self.buffer.1));
        if self.logical.valid() && bw > 0. && bh > 0. && self.model.0 > 0 && self.model.1 > 0 {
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

    /// Between two sizes of one picture, pixel centre to pixel centre: pixel 0 of a picture shrunk to a third is
    /// the middle one of three. Kept on the picture, whose last pixel is `to - 1`.
    fn resized(at: f64, from: f64, to: f64) -> f64 {
        ((at + 0.5) * to / from - 0.5).clamp(0., to - 1.)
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

    pub fn to_model(self, x: f64, y: f64) -> Result<(f64, f64), CoordError> {
        let (dx, dy) = self.to_display(x, y)?;
        let (dw, dh) = self.display();
        let (bx, by) = match self.rotation {
            Rotation::None => (dx, dy),
            Rotation::Cw90 => (dh - 1. - dy, dx),
            Rotation::Cw180 => (dw - 1. - dx, dh - 1. - dy),
            Rotation::Cw270 => (dy, dw - 1. - dx),
        };
        let (b, m) = (self.buffer, self.model);
        Ok((
            Self::resized(bx, b.0.into(), m.0.into()),
            Self::resized(by, b.1.into(), m.1.into()),
        ))
    }

    pub fn to_logical(self, mx: f64, my: f64) -> Result<(f64, f64), CoordError> {
        let m = self.model;
        if !(0. ..f64::from(m.0)).contains(&mx) || !(0. ..f64::from(m.1)).contains(&my) {
            return Err(CoordError::Outside);
        }
        let (bx, by) = (
            Self::resized(mx, m.0.into(), self.buffer.0.into()),
            Self::resized(my, m.1.into(), self.buffer.1.into()),
        );
        let (dw, dh) = self.display();
        let (dx, dy) = match self.rotation {
            Rotation::None => (bx, by),
            Rotation::Cw90 => (by, dh - 1. - bx),
            Rotation::Cw180 => (dw - 1. - bx, dh - 1. - by),
            Rotation::Cw270 => (dw - 1. - by, bx),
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
    pub fn new(generation: u64, stream: usize, x: f64, y: f64) -> Self {
        Self {
            generation,
            stream,
            x,
            y,
        }
    }
}

/// Where a pixel is on a 0 to 65535 scale over `size` pixels from `start`, for systems that take the pointer so
/// (Windows' `SendInput`). Rounded up, so that the system's own division gives the pixel back.
pub fn absolute(value: f64, start: i32, size: i32) -> Result<i32, CoordError> {
    let pixel = value.round() - f64::from(start);
    if !(pixel >= 0. && pixel < f64::from(size)) {
        return Err(CoordError::Outside);
    }
    let size = i64::from(size);
    Ok(((pixel as i64 * 65536 + size - 1) / size) as i32)
}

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

    /// Invalidates every outstanding point.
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

    /// For desktops whose logical unit is a screen pixel (X11): the part of `window` inside the
    /// bounding box of the monitors it touches, as one unrotated stream with a buffer pixel per
    /// unit. A window across two monitors is one picture, with any gap between them.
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
        (left, top) = (left.max(window.x), top.max(window.y));
        right = right.min(window.x + window.w);
        bottom = bottom.min(window.y + window.h);
        if !any {
            return Err(CoordError::Outside);
        }
        let (w, h) = (right - left, bottom - top);
        if w.fract() != 0. || h.fract() != 0. {
            return Err(CoordError::Degenerate);
        }
        Stream::new(Rect::new(left, top, w, h), (w as u32, h as u32))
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

    /// The model answers in whole pixels.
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
            stream(left, (1280, 720), Rotation::None),
            stream(Rect::new(0., 0., 1280., 720.), (1920, 1080), Rotation::None),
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
        let mut resized = stream(
            Rect::new(-1920., 0., 1920., 1080.),
            (1920, 1080),
            Rotation::None,
        );
        resized.model = (900, 600);
        cases.push(resized);
        for s in &cases {
            assert!(worst_round_trip(s) <= 3., "{s:?}");
        }
    }

    #[test]
    fn rotation_moves_the_right_corner() {
        let s = stream(Rect::new(0., 0., 200., 100.), (100, 200), Rotation::Cw90);
        // Displayed top-left lands at the buffer's top-right.
        assert_eq!(s.to_model(0., 0.).unwrap(), (99., 0.));
        assert_eq!(s.to_logical(99., 0.).unwrap(), (0., 0.));
    }

    #[test]
    fn every_pixel_of_a_rotated_picture_is_the_one_shown_there() {
        let (w, h) = (6, 4);
        for rotation in [
            Rotation::None,
            Rotation::Cw90,
            Rotation::Cw180,
            Rotation::Cw270,
        ] {
            // Turn a numbered picture a quarter at a time: the new column 0 is the old last row.
            let mut rows: Vec<Vec<(u32, u32)>> =
                (0..h).map(|y| (0..w).map(|x| (x, y)).collect()).collect();
            for _ in 0..rotation as u32 {
                rows = (0..rows[0].len())
                    .map(|x| rows.iter().rev().map(|row| row[x]).collect())
                    .collect();
            }
            let buffer = (rows[0].len() as u32, rows.len() as u32);
            let s = stream(Rect::new(-6., 10., 6., 4.), buffer, rotation);
            for (by, row) in rows.iter().enumerate() {
                for (bx, &(x, y)) in row.iter().enumerate() {
                    let (on_screen, sent) = (
                        (f64::from(x) - 6., f64::from(y) + 10.),
                        (bx as f64, by as f64),
                    );
                    assert_eq!(s.to_logical(sent.0, sent.1), Ok(on_screen), "{rotation:?}");
                    assert_eq!(
                        s.to_model(on_screen.0, on_screen.1),
                        Ok(sent),
                        "{rotation:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_point_on_a_shrunk_picture_is_the_middle_of_what_it_shows() {
        let mut s = stream(Rect::new(0., 0., 90., 30.), (90, 30), Rotation::None);
        s.model = (30, 10);
        assert_eq!(s.to_logical(0., 0.), Ok((1., 1.)));
        assert_eq!(s.to_logical(29., 9.), Ok((88., 28.)));
        // Not a whole pixel, and past the middle of the last one: still on the screen.
        assert_eq!(s.to_logical(29.9, 9.9), Ok((89., 29.)));
    }

    #[test]
    fn every_pixel_survives_the_absolute_scale() {
        for size in [1, 768, 1024, 1366, 1920, 2560, 3840, 7680, 16384] {
            for pixel in 0..size {
                let sent = absolute(f64::from(pixel - 100), -100, size).unwrap();
                assert_eq!(i64::from(sent) * i64::from(size) / 65536, i64::from(pixel));
            }
        }
        for outside in [-101., 924., f64::NAN, f64::INFINITY] {
            assert_eq!(absolute(outside, -100, 1024), Err(CoordError::Outside));
        }
    }

    #[test]
    fn refuses_what_it_cannot_map() {
        let s = stream(Rect::new(0., 0., 100., 100.), (100, 100), Rotation::None);
        assert_eq!(s.to_model(-5., 5.), Err(CoordError::Outside));
        assert_eq!(s.to_model(100., 5.), Err(CoordError::Outside));
        assert_eq!(s.to_logical(-1., 0.), Err(CoordError::Outside));
        assert_eq!(s.to_model(f64::NAN, 5.), Err(CoordError::Outside));
        let mut bad = s;
        bad.model = (0, 100);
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
            layout.to_logical(&click).unwrap(),
            (150., 20.),
            "unchanged layout keeps clicks valid"
        );
        // The second monitor is unplugged and the first replaced at the same index.
        layout.replace(vec![b]);
        assert_eq!(layout.to_logical(&click), Err(CoordError::Stale));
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
    fn a_window_is_its_own_picture_and_points_land_in_screen_pixels() {
        let layout = dual();
        let right = layout
            .root_region(Rect::new(2000., 300., 400., 300.))
            .unwrap();
        assert_eq!(right.logical, Rect::new(2000., 300., 400., 300.));
        assert_eq!(right.buffer, (400, 300));
        assert_eq!(right.to_logical(80., 180.).unwrap(), (2080., 480.));
        // A window across the seam is one picture.
        let both = layout
            .root_region(Rect::new(1800., 500., 400., 100.))
            .unwrap();
        assert_eq!(both.logical, Rect::new(1800., 500., 400., 100.));
        assert_eq!(both.to_logical(150., 20.).unwrap(), (1950., 520.));
        // What hangs off the screen is not in the picture.
        let off_left = layout
            .root_region(Rect::new(-50., 10., 100., 100.))
            .unwrap();
        assert_eq!(off_left.logical, Rect::new(0., 10., 50., 100.));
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
            // The window's pixels as the filter cuts them: buffer size follows the rotation.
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

    #[test]
    fn a_fitted_size_is_the_providers_and_points_come_back_to_the_screen() {
        let tier = |edge, patches| Limit {
            edge,
            short: edge,
            patch: 28,
            patches,
        };
        let (standard, high) = (tier(1568, 1568), tier(2576, 4784));
        // Anthropic's published table and example.
        for ((w, h), limit, fitted) in [
            ((1920, 1080), standard, (1456, 819)),
            ((1920, 1080), high, (1920, 1080)),
            ((3840, 2160), standard, (1456, 819)),
            ((3840, 2160), high, (2576, 1449)),
            // Their reference code; the table beside it says 1269. Either fits, so neither is shrunk.
            ((2000, 1500), standard, (1270, 952)),
            ((1075, 1520), standard, (924, 1307)),
        ] {
            assert_eq!(limit.size(w, h), fitted, "{w}x{h}");
        }
        for buffer in [(3840, 2160), (2560, 1600), (1920, 1080)] {
            // A second monitor, scaled by two, as the portal reports it.
            let logical = Rect::new(
                -100.,
                40.,
                f64::from(buffer.0) / 2.,
                f64::from(buffer.1) / 2.,
            );
            let s = Stream::new(logical, buffer).unwrap().fitted(Some(standard));
            assert!(s.model.0 < buffer.0 && standard.holds(s.model.0, s.model.1));
            let last = (f64::from(s.model.0) - 1., f64::from(s.model.1) - 1.);
            for (mx, my) in [(0., 0.), (700., 400.), last] {
                let (x, y) = s.to_logical(mx, my).unwrap();
                let (bx, by) = s.to_model(x, y).unwrap();
                assert!((bx - mx).abs() < 1e-9 && (by - my).abs() < 1e-9);
                // From here to there is the same part of the screen as of the picture.
                let along = ((x - logical.x) * 2. + 0.5) / f64::from(buffer.0);
                assert!((along - (mx + 0.5) / f64::from(s.model.0)).abs() < 1e-9);
            }
            assert!(s.to_logical(f64::from(s.model.0), 0.).is_err());
        }
    }
}
