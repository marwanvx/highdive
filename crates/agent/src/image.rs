use crate::tools::Region;
use highdive_core::engine::Image as WireImage;
use highdive_desktop::capture::{bgr_to_jpeg, bgr_to_png, differing, shrink};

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
/// A PNG up to this size is sent as it is: exact pixels, and a JPEG would save no noticeable time.
const SMALL_PNG: usize = 60_000;

fn one_colour(bgr: &[u8]) -> bool {
    // Every pixel equals the one before it. One slice comparison is fast in a dev build too.
    bgr.len() <= 3 || bgr[3..] == bgr[..bgr.len() - 3]
}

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

    /// The image shrunk to this size: `sharp` for the model to read, else cheaply, to compare.
    #[cfg_attr(windows, allow(dead_code))] // For the Windows desktop adapter.
    pub(crate) fn sized(&self, (width, height): (u32, u32), sharp: bool) -> std::io::Result<Image> {
        Ok(Image {
            bgr: shrink(self.width, self.height, &self.bgr, (width, height), sharp)?,
            width,
            height,
        })
    }

    pub(crate) fn url(&self) -> std::io::Result<String> {
        Ok(self.encoded()?.data_url())
    }

    /// The frame as the model gets it: whichever of PNG and JPEG uploads faster.
    pub(crate) fn encoded(&self) -> std::io::Result<WireImage> {
        let png = self.to_png()?;
        if png.len() > SMALL_PNG {
            let jpeg = bgr_to_jpeg(self.width, self.height, &self.bgr)?;
            if jpeg.len() < png.len() {
                return Ok(WireImage {
                    mime: "image/jpeg",
                    bytes: jpeg,
                });
            }
        }
        Ok(WireImage {
            mime: "image/png",
            bytes: png,
        })
    }

    pub fn to_png(&self) -> std::io::Result<Vec<u8>> {
        bgr_to_png(self.width, self.height, &self.bgr)
    }

    pub(crate) fn to_jpeg(&self) -> std::io::Result<Vec<u8>> {
        bgr_to_jpeg(self.width, self.height, &self.bgr)
    }

    /// One flat colour: nothing has been drawn.
    pub(crate) fn is_blank(&self) -> bool {
        one_colour(&self.bgr)
    }

    /// One flat colour under the top quarter, where a browser keeps its bars: no page shows yet.
    pub(crate) fn is_bare_below_bars(&self) -> bool {
        one_colour(&self.bgr[(self.height / 4 * self.width * 3) as usize..])
    }

    /// The share of pixels that differ visibly, 1 for a different size.
    pub(crate) fn share_changed(&self, other: &Image) -> f64 {
        if (self.width, self.height) != (other.width, other.height) {
            return 1.;
        }
        let moved = differing(&self.bgr, &other.bgr, NOISE, 1, &[], usize::MAX);
        moved as f64 / (self.bgr.len() / 3).max(1) as f64
    }

    /// One colour, so nothing in it tells whether it is still the same place.
    pub(crate) fn plain(&self) -> bool {
        let (pixels, _) = self.bgr.as_chunks::<3>();
        let near = |p: &[u8; 3]| (0..3).all(|c| p[c].abs_diff(pixels[0][c]) <= NOISE);
        pixels.iter().filter(|p| !near(p)).count() * 20 < pixels.len()
    }

    /// The same beside `drawn`, what a drag of ours crossed.
    pub(crate) fn share_changed_beside(&self, other: &Image, drawn: &[Region]) -> f64 {
        if (self.width, self.height) != (other.width, other.height) {
            return 1.;
        }
        let boxes: Vec<_> = (drawn.iter())
            .map(|r| [r.x, r.y, r.x + r.w, r.y + r.h])
            .collect();
        let width = self.width as usize;
        let moved = differing(&self.bgr, &other.bgr, NOISE, width, &boxes, usize::MAX);
        moved as f64 / (self.bgr.len() / 3).max(1) as f64
    }

    /// Whether the frames differ visibly outside the ignored boxes. A different size always counts.
    pub fn changed(&self, other: &Image, ignore: &[Region]) -> bool {
        if (self.width, self.height) != (other.width, other.height) {
            return true;
        }
        if self.bgr == other.bgr {
            return false;
        }
        let boxes: Vec<_> = ignore
            .iter()
            .map(|r| [r.x, r.y, r.x + r.w, r.y + r.h])
            .collect();
        let width = self.width as usize;
        differing(&self.bgr, &other.bgr, NOISE, width, &boxes, MIN_PIXELS) >= MIN_PIXELS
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
    fn a_detailed_frame_is_sent_as_jpeg_and_a_simple_one_exactly() {
        assert_eq!(grey(640, 480).encoded().unwrap().mime, "image/png");
        let mut busy = grey(640, 480);
        let mut n = 1u32;
        for pixel in busy.bgr.chunks_mut(3) {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            pixel.fill((n >> 27) as u8 + 100);
        }
        let sent = busy.encoded().unwrap();
        assert_eq!(sent.mime, "image/jpeg");
        assert!(sent.bytes.len() < busy.to_png().unwrap().len());
        assert!(busy.url().unwrap().starts_with("data:image/jpeg;base64,"));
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
