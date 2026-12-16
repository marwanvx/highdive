use crate::tools::Region;

/// What the model sees: packed BGR rows, no padding, nothing but the focused window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgr: Vec<u8>,
}

impl Image {
    /// The part of the image inside the region, rounded outwards. None when it misses the image.
    pub fn crop(&self, r: &Region) -> Option<Image> {
        let clamp = |v: f64, max: u32| v.clamp(0., f64::from(max)) as u32;
        let (x0, y0) = (
            clamp(r.x.floor(), self.width),
            clamp(r.y.floor(), self.height),
        );
        let (x1, y1) = (
            clamp((r.x + r.w).ceil(), self.width),
            clamp((r.y + r.h).ceil(), self.height),
        );
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let (stride, w) = (self.width as usize * 3, (x1 - x0) as usize);
        let bgr = (y0..y1)
            .flat_map(|row| {
                let start = row as usize * stride + x0 as usize * 3;
                self.bgr[start..start + w * 3].iter().copied()
            })
            .collect();
        Some(Image {
            width: x1 - x0,
            height: y1 - y0,
            bgr,
        })
    }
}
