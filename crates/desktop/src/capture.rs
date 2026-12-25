//! Frames and the model boundary, the same on every system; each system's folder gets the frames.
pub mod filter;
pub mod hdr;
pub mod stack;

#[cfg(target_os = "linux")]
pub use crate::linux::capture::ScreenStream;
use std::{io, sync::Arc, time::Duration};

/// Packed BGR pixels as a PNG, fast deflate: a frame is encoded in every round, and the smallest
/// file is not worth the wait. Here because this crate is optimized in dev builds, and the loops
/// below (the encoder's are generic, so they compile with their caller) cost about 140 ms unoptimized.
pub fn bgr_to_png(width: u32, height: u32, bgr: &[u8]) -> io::Result<Vec<u8>> {
    let mut rgb = bgr.to_vec();
    for pixel in rgb.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2);
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fastest);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer.write_image_data(&rgb).map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    Ok(bytes)
}

/// Packed BGR pixels as a JPEG that keeps small text readable. A full-screen page is a third of its PNG,
/// and every step uploads one.
pub fn bgr_to_jpeg(width: u32, height: u32, bgr: &[u8]) -> io::Result<Vec<u8>> {
    let mut rgb = bgr.to_vec();
    for pixel in rgb.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2);
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 75)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

/// Packed BGR pixels shrunk to `to`: `sharp` keeps small text, otherwise single pixels are picked. Here for the same reason.
pub fn shrink(
    width: u32,
    height: u32,
    bgr: &[u8],
    to: (u32, u32),
    sharp: bool,
) -> io::Result<Vec<u8>> {
    use fast_image_resize as fr;
    let from = fr::images::ImageRef::new(width, height, bgr, fr::PixelType::U8x3)
        .map_err(io::Error::other)?;
    let mut small = fr::images::Image::new(to.0, to.1, fr::PixelType::U8x3);
    let how = fr::ResizeOptions::new().resize_alg(if sharp {
        fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom)
    } else {
        fr::ResizeAlg::Nearest
    });
    fr::Resizer::new()
        .resize(&from, &mut small, &how)
        .map_err(io::Error::other)?;
    Ok(small.into_vec())
}

/// How many pixels of two packed BGR buffers differ by more than `noise` in any channel, outside the
/// ignored `[left, top, right, bottom]` boxes; counting stops at `limit`. Here for the same reason.
pub fn differing(
    a: &[u8],
    b: &[u8],
    noise: u8,
    width: usize,
    ignore: &[[f64; 4]],
    limit: usize,
) -> usize {
    let mut count = 0;
    let pixels = a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0);
    for (i, (a, b)) in pixels.enumerate() {
        if !a.iter().zip(b).any(|(p, q)| p.abs_diff(*q) > noise) {
            continue;
        }
        let (x, y) = ((i % width) as f64, (i / width) as f64);
        let hidden = |r: &[f64; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
        if !ignore.iter().any(hidden) {
            count += 1;
            if count >= limit {
                break;
            }
        }
    }
    count
}

/// Copy packed BGRx pixels into packed BGR. Here for the same reason.
pub fn bgrx_to_bgr(from: &[u8], to: &mut [u8]) {
    for (dst, src) in to
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(from.as_chunks::<4>().0)
    {
        dst.copy_from_slice(&src[..3]);
    }
}

#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Packed BGRx. Ignore the fourth byte.
    pub pixels: Arc<[u8]>,
    /// Presentation time on the producer's monotonic clock (CLOCK_MONOTONIC on Linux).
    pub timestamp: Duration,
}
