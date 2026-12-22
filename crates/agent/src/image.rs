use crate::tools::Region;

/// What the model sees: packed BGR rows, no padding, nothing but the focused window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgr: Vec<u8>,
}

/// Channel differences up to this are compression and cursor-blink noise.
const NOISE: u8 = 8;
/// Fewer differing pixels than this is not a change anyone could see.
const MIN_PIXELS: usize = 12;

impl Image {
    /// Don't arm a fresh window target for a malformed image the transport could not publish.
    pub(crate) fn has_tight_rows(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|pixels| pixels.checked_mul(3))
                == Some(self.bgr.len())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn png_url(&self) -> std::io::Result<String> {
        Ok(highdive_core::engine::Image {
            mime: "image/png",
            bytes: self.to_png()?,
        }
        .data_url())
    }

    /// The frame as a PNG, which is what the model's image input takes. Fast deflate: a frame is
    /// encoded in every round, and the smallest file is not worth the wait.
    pub fn to_png(&self) -> std::io::Result<Vec<u8>> {
        let mut rgb = self.bgr.clone();
        for pixel in rgb.as_chunks_mut::<3>().0 {
            pixel.swap(0, 2);
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fastest);
        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        writer
            .write_image_data(&rgb)
            .map_err(std::io::Error::other)?;
        writer.finish().map_err(std::io::Error::other)?;
        Ok(bytes)
    }

    /// One flat colour: nothing has been drawn.
    pub(crate) fn is_blank(&self) -> bool {
        let pixels = self.bgr.as_chunks::<3>().0;
        pixels.iter().all(|p| Some(p) == pixels.first())
    }

    /// The share of pixels that differ visibly, 1 for a different size.
    pub(crate) fn share_changed(&self, other: &Image) -> f64 {
        if (self.width, self.height) != (other.width, other.height) {
            return 1.;
        }
        let (a, b) = (self.bgr.as_chunks::<3>().0, other.bgr.as_chunks::<3>().0);
        let moved = a
            .iter()
            .zip(b)
            .filter(|(a, b)| a.iter().zip(*b).any(|(p, q)| p.abs_diff(*q) > NOISE))
            .count();
        moved as f64 / a.len().max(1) as f64
    }

    /// Whether the frames differ visibly outside the ignored boxes. A different size always counts.
    pub fn changed(&self, other: &Image, ignore: &[Region]) -> bool {
        if (self.width, self.height) != (other.width, other.height) {
            return true;
        }
        if self.bgr == other.bgr {
            return false;
        }
        let w = self.width as usize;
        let mut differing = 0;
        for (i, (a, b)) in self
            .bgr
            .as_chunks::<3>()
            .0
            .iter()
            .zip(other.bgr.as_chunks::<3>().0)
            .enumerate()
        {
            if !a.iter().zip(b).any(|(p, q)| p.abs_diff(*q) > NOISE) {
                continue;
            }
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            let hidden = |r: &Region| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
            if !ignore.iter().any(hidden) {
                differing += 1;
                if differing >= MIN_PIXELS {
                    return true;
                }
            }
        }
        false
    }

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
        let stride = (self.width as usize).checked_mul(3)?;
        if self.bgr.len() != stride.checked_mul(self.height as usize)? {
            return None;
        }
        let row_bytes = (x1 - x0) as usize * 3;
        let mut bgr = Vec::with_capacity(row_bytes * (y1 - y0) as usize);
        for row in y0..y1 {
            let start = row as usize * stride + x0 as usize * 3;
            bgr.extend_from_slice(&self.bgr[start..start + row_bytes]);
        }
        Some(Image {
            width: x1 - x0,
            height: y1 - y0,
            bgr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(w: u32, h: u32) -> Image {
        Image {
            width: w,
            height: h,
            bgr: vec![100; (w * h * 3) as usize],
        }
    }

    fn paint(image: &mut Image, x: u32, y: u32, n: u32, value: u8) {
        for i in 0..n {
            let at = ((y * image.width + x + i) * 3) as usize;
            image.bgr[at..at + 3].fill(value);
        }
    }

    #[test]
    fn crop_rounds_outwards_and_copies_only_each_visible_row_span() {
        let image = Image {
            width: 4,
            height: 3,
            bgr: (0..36).collect(),
        };
        let region = Region {
            x: 1.8,
            y: 1.1,
            w: 1.1,
            h: 4.0,
        };
        let crop = image.crop(&region).unwrap();
        assert_eq!((crop.width, crop.height), (2, 2));
        assert_eq!(crop.bgr, [15, 16, 17, 18, 19, 20, 27, 28, 29, 30, 31, 32]);
        assert!(image.crop(&Region { x: 4.0, ..region }).is_none());
    }

    #[test]
    fn crop_refuses_inconsistent_packed_dimensions() {
        let mut image = grey(4, 3);
        image.bgr.pop();
        let region = Region {
            x: 0.,
            y: 0.,
            w: 4.,
            h: 3.,
        };
        assert!(image.crop(&region).is_none());
    }

    #[test]
    fn png_round_trips_the_pixels_with_red_and_blue_in_place() {
        let mut image = grey(3, 2);
        image.bgr[..3].copy_from_slice(&[10, 20, 30]); // b, g, r of the first pixel
        let bytes = image.to_png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(rgb[..3], [30, 20, 10]);
        assert_eq!(rgb[3..6], [100, 100, 100]);
    }

    #[test]
    fn only_a_visible_difference_outside_the_ignored_boxes_counts() {
        let base = grey(100, 50);
        let mut b = grey(100, 50);
        assert!(!base.changed(&b, &[]));
        paint(&mut b, 10, 10, 40, 104);
        assert!(!base.changed(&b, &[]), "within noise");
        paint(&mut b, 10, 10, 11, 200);
        assert!(!base.changed(&b, &[]), "fewer pixels than a change needs");
        paint(&mut b, 10, 10, 12, 200);
        assert!(base.changed(&b, &[]));
        let cursor = Region {
            x: 0.,
            y: 0.,
            w: 60.,
            h: 20.,
        };
        assert!(!base.changed(&b, &[cursor]), "the cursor box is ignored");
        assert!(
            base.changed(&grey(100, 51), &[cursor]),
            "a resized window changed"
        );
    }
}
