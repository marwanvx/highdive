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
/// and every step uploads one. Encoding takes longer than anything else done to a frame, so strips of it
/// are encoded at once and joined with JPEG's own restart markers: an ordinary file, with the same pixels.
pub fn bgr_to_jpeg(width: u32, height: u32, bgr: &[u8]) -> io::Result<Vec<u8>> {
    let row = width as usize * 3;
    if bgr.is_empty() || row.checked_mul(height as usize) != Some(bgr.len()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    // Strips are whole rows of 8x8 blocks, and a marker counts at most 65535 blocks.
    let blocks = width.div_ceil(8) as usize;
    let rows = (height as usize)
        .div_ceil(threads)
        .next_multiple_of(8)
        .max(64)
        .min((usize::from(u16::MAX) / blocks).max(1) * 8);
    let strips: Vec<&[u8]> = bgr.chunks(row * rows).collect();
    if strips.len() == 1 {
        return encode_jpeg(width, height, bgr);
    }
    let encoded = std::thread::scope(|scope| {
        let work: Vec<_> = strips
            .into_iter()
            .map(|strip| scope.spawn(move || encode_jpeg(width, (strip.len() / row) as u32, strip)))
            .collect();
        work.into_iter()
            .map(|strip| {
                strip
                    .join()
                    .map_err(|_| io::Error::other("the JPEG encoder failed"))?
            })
            .collect::<io::Result<Vec<_>>>()
    })?;
    join_jpegs(&encoded, height, (blocks * rows / 8) as u16)
        .ok_or_else(|| io::Error::other("the JPEG strips do not fit together"))
}

/// One JPEG from strips of the same width and settings, each but the last `interval` blocks long.
fn join_jpegs(strips: &[Vec<u8>], height: u32, interval: u16) -> Option<Vec<u8>> {
    let height = u16::try_from(height).ok()?.to_be_bytes();
    let mut out = Vec::with_capacity(strips.iter().map(Vec::len).sum());
    for (n, strip) in strips.iter().enumerate() {
        // Segments up to the start of the scan: a marker, then the length of what follows it.
        let mut at = 2;
        let mut size = None;
        let scan = loop {
            let length = u16::from_be_bytes(*strip.get(at + 2..)?.first_chunk()?);
            match strip[at + 1] {
                0xC0 => size = Some(at + 5),
                0xDA => break at,
                _ => {}
            }
            at += 2 + usize::from(length);
        };
        if n == 0 {
            out.extend_from_slice(&strip[..scan]);
            out.get_mut(size?..)?.first_chunk_mut()?.clone_from(&height);
            out.extend_from_slice(&[0xFF, 0xDD, 0, 4]);
            out.extend_from_slice(&interval.to_be_bytes());
            out.extend_from_slice(strip.get(scan..strip.len() - 2)?);
        } else {
            let length = u16::from_be_bytes(*strip.get(scan + 2..)?.first_chunk()?);
            out.extend_from_slice(&[0xFF, 0xD0 + ((n - 1) % 8) as u8]);
            out.extend_from_slice(strip.get(scan + 2 + usize::from(length)..strip.len() - 2)?);
        }
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    Some(out)
}

fn encode_jpeg(width: u32, height: u32, bgr: &[u8]) -> io::Result<Vec<u8>> {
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

/// Rounded down, but not from 1366 to 1365 because `1366 / 2117 * 2117` falls a hair short.
fn scaled(length: u32, scale: f64) -> u32 {
    (f64::from(length) * scale + 1e-6) as u32
}

/// A JPEG made to about `most` bytes, for a line too slow for the whole one: fewer pixels and a
/// lower quality, but never under `side` pixels on its longer side. Here for the same reason.
pub fn fit_jpeg(jpeg: &[u8], most: usize, side: u32) -> io::Result<Vec<u8>> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(io::Error::other)?
        .into_rgb8();
    let (width, height) = picture.dimensions();
    let least = (f64::from(side) / f64::from(width.max(height))).min(1.);
    // At quality 55 the same pixels take about two thirds of the bytes.
    let scale = (most as f64 * 1.5 / jpeg.len() as f64)
        .sqrt()
        .clamp(least, 1.);
    let to = |length: u32| scaled(length, scale).max(1);
    let (width, height, rgb) = if scale < 1. {
        let small = (to(width), to(height));
        (
            small.0,
            small.1,
            shrink(width, height, picture.as_raw(), small, true)?,
        )
    } else {
        (width, height, picture.into_raw())
    };
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 55)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

/// A JPEG at exactly `to` pixels, however it came: a model whose video is one fixed resolution for
/// the whole session needs every frame at that size. Here for the same reason.
pub fn fixed_jpeg(jpeg: &[u8], to: (u32, u32)) -> io::Result<Vec<u8>> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(io::Error::other)?
        .into_rgb8();
    let (width, height) = picture.dimensions();
    let rgb = if (width, height) == to {
        picture.into_raw()
    } else {
        // Sharp, as for reading: the frame is small and text on it is read by eye.
        shrink(width, height, picture.as_raw(), to, true)?
    };
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 75)
        .encode(&rgb, to.0, to.1, image::ExtendedColorType::Rgb8)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

/// A JPEG as planar 4:2:0 video, in the studio range an H.264 decoder assumes: at most `most` pixels
/// and `side` on either side, both even. Gives the Y, U and V planes in one buffer, and the size.
/// Here for the same reason.
pub fn jpeg_to_i420(jpeg: &[u8], most: u32, side: u32) -> io::Result<(Vec<u8>, u32, u32)> {
    let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(io::Error::other)?
        .into_rgb8();
    let (width, height) = picture.dimensions();
    let scale = (f64::from(most) / f64::from(width) / f64::from(height))
        .sqrt()
        .min(f64::from(side) / f64::from(width.max(height)))
        .min(1.);
    let even = |length: u32| (scaled(length, scale) & !1).max(2);
    let to = (even(width), even(height));
    // An odd last row or column is cut off, not resampled: that would blur all the text.
    let (rgb, row) = if scale < 1. || width < 2 || height < 2 {
        let rgb = shrink(width, height, picture.as_raw(), to, true)?;
        (rgb, to.0 as usize * 3)
    } else {
        (picture.into_raw(), width as usize * 3)
    };
    let (w, h) = (to.0 as usize, to.1 as usize);
    let mut out = vec![0; w * h * 3 / 2];
    let (luma, chroma) = out.split_at_mut(w * h);
    let (blue, red) = chroma.split_at_mut(w * h / 4);
    // BT.601 in integers of 1/256.
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let mut sum = [0; 3];
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let at = (y * 2 + dy) * row + (x * 2 + dx) * 3;
                let [r, g, b] = [0, 1, 2].map(|c| i32::from(rgb[at + c]));
                luma[(y * 2 + dy) * w + x * 2 + dx] =
                    (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                sum = [sum[0] + r, sum[1] + g, sum[2] + b];
            }
            let [r, g, b] = sum.map(|c| (c + 2) / 4);
            blue[y * (w / 2) + x] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
            red[y * (w / 2) + x] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
        }
    }
    Ok((out, to.0, to.1))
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

/// Whether at least one pixel in a thousand of two packed BGR buffers differs by more than 48 over its
/// three channels together. Here for the same reason.
pub fn moved(a: &[u8], b: &[u8]) -> bool {
    let pixels = a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0);
    let moved = pixels
        .filter(|(p, q)| {
            let sum: u32 = p
                .iter()
                .zip(*q)
                .map(|(x, y)| u32::from(x.abs_diff(*y)))
                .sum();
            sum > 48
        })
        .count();
    moved > 0 && moved * 1000 >= a.len() / 3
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_frame_jpeg_is_exactly_the_size_asked() {
        use image::GenericImageView as _;
        let noise: Vec<u8> = (0..1280 * 720 * 3usize)
            .map(|n| (n.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        let whole = bgr_to_jpeg(1280, 720, &noise).unwrap();
        let size = |jpeg: &[u8]| {
            image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
                .unwrap()
                .dimensions()
        };
        assert_eq!(size(&whole), (1280, 720));
        let fixed = fixed_jpeg(&whole, (640, 360)).unwrap();
        assert_eq!(size(&fixed), (640, 360));
        // One already at the size is kept, not resampled again.
        let once = fixed_jpeg(&fixed, (640, 360)).unwrap();
        assert_eq!(size(&once), (640, 360));
        assert!(fixed_jpeg(b"no picture", (640, 360)).is_err());
    }

    #[test]
    fn a_jpeg_becomes_video_planes_of_an_even_size_that_fits() {
        // Red above, white below, with a side and a row to cut off.
        let bgr: Vec<u8> = (0..101 * 65)
            .flat_map(|n| if n < 101 * 32 { [0, 0, 255] } else { [255; 3] })
            .collect();
        let (planes, w, h) =
            jpeg_to_i420(&bgr_to_jpeg(101, 65, &bgr).unwrap(), 10_000, 200).unwrap();
        assert_eq!((w, h, planes.len()), (100, 64, 100 * 64 * 3 / 2));
        let near =
            |at: usize, value: u8| assert!(planes[at].abs_diff(value) <= 3, "{}", planes[at]);
        // BT.601 in the studio range: red is 82, 90, 240 and white 235, 128, 128.
        near(0, 82);
        near(100 * 64 - 1, 235);
        near(100 * 64, 90);
        near(100 * 64 + 100 * 16, 240);
        near(planes.len() - 1, 128);
        // Fewer pixels, and no side over the limit.
        let grey = bgr_to_jpeg(400, 1000, &vec![128; 400 * 1000 * 3]).unwrap();
        let (_, w, h) = jpeg_to_i420(&grey, 100_000, 10_000).unwrap();
        assert!(w * h <= 100_000 && w % 2 == 0 && h % 2 == 0, "{w}x{h}");
        assert_eq!(jpeg_to_i420(&grey, 1_000_000, 500).unwrap().2, 500);
        assert!(jpeg_to_i420(b"no picture", 100, 100).is_err());
    }

    #[test]
    fn a_jpeg_made_of_strips_has_the_pixels_of_one_made_whole() {
        use image::{ImageDecoder, codecs::jpeg::JpegDecoder};
        let pixels = |jpeg: &[u8]| {
            let decoder = JpegDecoder::new(io::Cursor::new(jpeg)).unwrap();
            let size = decoder.dimensions();
            let mut rgb = vec![0; decoder.total_bytes() as usize];
            decoder.read_image(&mut rgb).unwrap();
            (size, rgb)
        };
        // More strips than the eight marker numbers, and sizes that end inside a block.
        for (width, height) in [(333, 70), (333, 1101), (9000, 135)] {
            let bgr: Vec<u8> = (0..width * height * 3)
                .map(|n: u32| ((n.wrapping_mul(2_654_435_761) >> 26) + n / 5000) as u8)
                .collect();
            let whole = encode_jpeg(width, height, &bgr).unwrap();
            let made = bgr_to_jpeg(width, height, &bgr).unwrap();
            assert_eq!(pixels(&made), pixels(&whole), "{width}x{height}");
            let strips: Vec<_> = bgr
                .chunks(width as usize * 3 * 8)
                .map(|s| encode_jpeg(width, s.len() as u32 / width / 3, s).unwrap())
                .collect();
            let joined = join_jpegs(&strips, height, width.div_ceil(8) as u16).unwrap();
            assert_eq!(pixels(&joined), pixels(&whole), "{width}x{height}");
        }
        assert!(bgr_to_jpeg(0, 0, &[]).is_err());
        for from in 1367..8000 {
            let scale = 1366. / f64::from(from);
            assert_eq!(scaled(from, scale), 1366, "{from}");
        }
        // For a slow line it gets fewer pixels, but no fewer than the caller can read.
        let noise: Vec<u8> = (0..2000 * 1000 * 3usize)
            .map(|n| (n.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        let whole = bgr_to_jpeg(2000, 1000, &noise).unwrap();
        let small = fit_jpeg(&whole, 10_000, 1366).unwrap();
        let (_, width, height) = jpeg_to_i420(&small, u32::MAX, u32::MAX).unwrap();
        assert_eq!((width, height), (1366, 682));
        assert!(small.len() < whole.len() * 3 / 4);
        assert!(bgr_to_jpeg(2, 2, &[0; 11]).is_err());
    }
}
