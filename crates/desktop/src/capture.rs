//! Raw, local observations. These frames still require isolation and masking before sharing.
pub mod filter;
mod params;
mod pixels;

use crate::adapters::Capture;
use crate::portal::PortalSession;
use pipewire::{
    self as pw,
    spa::{
        param::{ParamType, video::VideoInfoRaw},
        utils::Direction,
    },
    stream::{StreamBox, StreamFlags, StreamState},
};
use std::{
    cell::Cell,
    io,
    os::fd::OwnedFd,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;

// Base limits, stretched for slow machines by `highdive_core::budget` (never shortened).
const MAX_AGE: Duration = Duration::from_millis(100);
const STARTUP: Duration = Duration::from_secs(2);
const RESTART: Duration = Duration::from_millis(500);

fn max_age() -> Duration {
    highdive_core::budget::scaled(MAX_AGE)
}

fn startup() -> Duration {
    highdive_core::budget::scaled(STARTUP)
}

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
    /// CLOCK_MONOTONIC presentation time from the producer.
    pub timestamp: Duration,
}

pub struct ScreenStream {
    frames: watch::Receiver<Option<Frame>>,
}

impl ScreenStream {
    /// Keep the granted combined session alive for the lifetime of the stream.
    pub async fn from_session(session: &PortalSession, index: usize) -> io::Result<Self> {
        let source = session
            .streams
            .get(index)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let fd = session.pipewire().await.map_err(io::Error::other)?;
        Self::connect(fd, source.pipe_wire_node_id())
    }

    /// The remote and node must belong to the same ScreenCast grant.
    pub fn connect(remote: OwnedFd, node: u32) -> io::Result<Self> {
        if node == u32::MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (tx, frames) = watch::channel(None);
        std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || {
                // Dropping the sender invalidates even a recent frame on disconnect.
                let _ = run(remote, node, tx);
            })?;
        Ok(Self { frames })
    }

    /// Require a known visual effect when one is expected. Static content alone
    /// cannot distinguish a frozen stream from an idle desktop.
    pub async fn capture_matching(
        &mut self,
        matches: impl Fn(&Frame) -> bool + Send,
    ) -> io::Result<Frame> {
        tokio::time::timeout(startup() * 2 + max_age(), async {
            loop {
                self.frames
                    .has_changed()
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
                let candidate = self.frames.borrow_and_update().clone();
                if let Some(frame) = candidate
                    && matches(&frame)
                    && fresh(frame.timestamp, pixels::now()?)
                    && matches!(self.frames.has_changed(), Ok(false))
                {
                    return Ok(frame);
                }
                self.frames
                    .changed()
                    .await
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
        })
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no fresh matching screen frame"))?
    }
}

fn fresh(pts: Duration, now: Duration) -> bool {
    now.checked_sub(pts).is_some_and(|age| age < max_age())
}

impl Capture for ScreenStream {
    type Frame = Frame;
    async fn capture(&mut self) -> io::Result<Frame> {
        self.capture_matching(|_| true).await
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(remote: OwnedFd, node: u32, tx: watch::Sender<Option<Frame>>) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    keep_streaming(&tx, RESTART, |dma| listen(&main, &core, node, &tx, dma));
    Ok(())
}

/// One bad frame or a stream that never started must not end capture for good: start the stream
/// again until nobody listens. A reader waiting meanwhile gets its own timeout.
fn keep_streaming(
    tx: &watch::Sender<Option<Frame>>,
    pause: Duration,
    mut attempt: impl FnMut(bool) -> Result<()>,
) {
    while !tx.is_closed() {
        let _ = with_fallback(tx, &mut attempt);
        tx.send_replace(None);
        if !tx.is_closed() {
            std::thread::sleep(pause);
        }
    }
}

/// An all-black frame is a stream that is alive (a locked screen, a screen being switched on), so
/// only silence ends the wait for the first frame.
fn silent(elapsed: Duration, heard: bool) -> bool {
    !heard && elapsed >= startup()
}

fn with_fallback(
    tx: &watch::Sender<Option<Frame>>,
    mut attempt: impl FnMut(bool) -> Result<()>,
) -> Result<()> {
    if attempt(true).is_err() && !tx.is_closed() {
        tx.send_replace(None);
        attempt(false)?;
    }
    Ok(())
}

fn listen(
    main: &pw::main_loop::MainLoopRc,
    core: &pw::core::Core,
    node: u32,
    tx: &watch::Sender<Option<Frame>>,
    allow_dma: bool,
) -> Result<()> {
    let stream = StreamBox::new(
        core,
        "highdive",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let failed = Rc::new(Cell::new(false));
    let negotiation = failed.clone();
    let import = failed.clone();
    let heard = Rc::new(Cell::new(false));
    let alive = heard.clone();
    let output = tx.clone();
    let reset = tx.clone();
    let mut previous = Duration::ZERO;
    let _listener = stream
        .add_local_listener_with_user_data(None::<VideoInfoRaw>)
        .param_changed(move |stream, info, id, param| {
            if id != ParamType::Format.as_raw() {
                return;
            }
            reset.send_replace(None);
            *info = None;
            if let Some(pod) = param {
                match params::configure(stream, pod, allow_dma) {
                    Ok(format) => *info = Some(format),
                    Err(_) => negotiation.set(true),
                }
            }
        })
        .process(move |stream, format| {
            let Some(mut buf) = stream.dequeue_buffer() else {
                return;
            };
            let Some(format) = *format else { return };
            match pixels::read(&mut buf, format, previous) {
                Ok(Some(frame)) => {
                    alive.set(true);
                    previous = frame.timestamp;
                    output.send_replace(Some(frame));
                }
                Ok(None) => {
                    alive.set(true);
                    output.send_replace(None);
                }
                Err(_) => import.set(true),
            }
        })
        .register()?;
    let shm = params::format(false)?;
    let dma = params::format(true)?;
    let mut offers = vec![params::pod(&shm)?];
    if allow_dma {
        offers.push(params::pod(&dma)?);
    }
    stream.connect(
        Direction::Input,
        Some(node),
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
        &mut offers,
    )?;
    let start = Instant::now();
    while !tx.is_closed() {
        if main
            .loop_()
            .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(25)))
            < 0
            || failed.get()
            || matches!(
                stream.state(),
                StreamState::Error(_) | StreamState::Unconnected
            )
        {
            return Err("PipeWire stream failed".into());
        }
        if silent(start.elapsed(), heard.get()) {
            return Err("no frame".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> Frame {
        Frame {
            width: 1,
            height: 1,
            pixels: Arc::from([0, 0, 255, 255]),
            timestamp: pixels::now().unwrap(),
        }
    }

    #[test]
    fn refuses_wildcard_node() {
        let (fd, _) = std::os::unix::net::UnixStream::pair().unwrap();
        assert_eq!(
            ScreenStream::connect(fd.into(), u32::MAX)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn refuses_future_and_exactly_100_ms_old_frames() {
        let now = Duration::from_secs(2);
        assert!(fresh(now - Duration::from_millis(99), now));
        assert!(!fresh(now - max_age(), now));
        assert!(!fresh(now + Duration::from_nanos(1), now));
    }

    #[test]
    fn a_failing_stream_is_restarted_until_nobody_listens() {
        let (tx, rx) = watch::channel(Some(red()));
        let mut rx = Some(rx);
        let mut starts = 0;
        keep_streaming(&tx, Duration::ZERO, |_| {
            starts += 1;
            // Every try fails (a bad frame, a stream that never started); the reader leaves at the sixth.
            if starts >= 6 {
                rx.take();
            }
            Err("bad frame".into())
        });
        // Each restart tries DMA, then SHM: it did not stop at the first failure.
        assert_eq!(starts, 6);
        assert!(
            tx.borrow().is_none(),
            "no stale frame is served after a failure"
        );
    }

    #[test]
    fn black_frames_keep_the_stream_waiting_only_silence_gives_up() {
        assert!(
            !silent(startup() * 2, true),
            "black frames are a live stream"
        );
        assert!(!silent(startup() / 2, false));
        assert!(silent(startup(), false));
    }

    #[test]
    fn failed_import_invalidates_cache_and_retries_only_shm() {
        let (tx, rx) = watch::channel(Some(red()));
        let mut attempts = Vec::new();
        with_fallback(&tx, |dma| {
            attempts.push(dma);
            if dma {
                return pixels::dma_read(-1, 0, 4096, |_| panic!("invalid fd mapped"));
            }
            assert!(rx.borrow().is_none());
            tx.send_replace(Some(red()));
            Ok(())
        })
        .unwrap();
        assert_eq!(attempts, [true, false]);
        assert!(rx.borrow().is_some());
    }

    #[test]
    fn static_frame_is_valid_until_change_required_or_grant_lost() {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let (tx, frames) = watch::channel(Some(red()));
                let mut stream = ScreenStream { frames };
                assert!(stream.capture().await.is_ok());
                let expected_blue = stream.capture_matching(|frame| frame.pixels[0] == 255);
                assert!(
                    tokio::time::timeout(Duration::from_millis(10), expected_blue)
                        .await
                        .is_err()
                );
                tx.send_replace(Some(red()));
                drop(tx);
                assert_eq!(
                    stream.capture().await.err().unwrap().kind(),
                    io::ErrorKind::BrokenPipe
                );
            });
    }
}
