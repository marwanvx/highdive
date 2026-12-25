//! Raw, local observations. These frames still require isolation and masking before sharing.
pub mod filter;
mod params;
mod pixels;

use crate::adapters::Capture;
use crate::capture::Frame;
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
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

// MAX_AGE and STARTUP stretch on slow machines (`highdive_core::budget`), never shrink.
const MAX_AGE: Duration = Duration::from_millis(100);
const STARTUP: Duration = Duration::from_secs(2);
const RESTART: Duration = Duration::from_millis(500);

fn max_age() -> Duration {
    highdive_core::budget::scaled(MAX_AGE)
}

fn startup() -> Duration {
    highdive_core::budget::scaled(STARTUP)
}

/// How long frames are still copied after a capture: the next one of a series starts from the newest.
const LINGER: Duration = Duration::from_secs(1);

/// Until when, on the monotonic clock in milliseconds, someone wants frames. The stream outlives the
/// task, and copying each frame of a moving screen for nobody is hundreds of megabytes a second.
#[derive(Clone, Default)]
struct Wanted(Arc<AtomicU64>);

impl Wanted {
    fn within(&self, now: Duration, time: Duration) {
        self.0
            .store((now + time).as_millis() as u64, Ordering::Relaxed);
    }

    fn at(&self, now: Duration) -> bool {
        now.as_millis() as u64 <= self.0.load(Ordering::Relaxed)
    }
}

pub struct ScreenStream {
    frames: watch::Receiver<Option<Frame>>,
    wanted: Wanted,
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
        // The first frames are read at once, so a buffer that cannot be shows before a task needs one.
        let wanted = Wanted::default();
        wanted.within(pixels::now()?, startup());
        let asked = wanted.clone();
        std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || {
                // Dropping the sender invalidates even a recent frame on disconnect.
                let _ = run(remote, node, tx, asked);
            })?;
        Ok(Self { frames, wanted })
    }

    /// Require a known visual effect when one is expected. Static content alone
    /// cannot distinguish a frozen stream from an idle desktop.
    pub async fn capture_matching(
        &mut self,
        matches: impl Fn(&Frame) -> bool + Send,
    ) -> io::Result<Frame> {
        let limit = startup() * 2 + max_age();
        self.wanted.within(pixels::now()?, limit);
        let frame = tokio::time::timeout(limit, async {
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
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no fresh matching screen frame"))?;
        self.wanted.within(pixels::now()?, LINGER);
        frame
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

fn run(remote: OwnedFd, node: u32, tx: watch::Sender<Option<Frame>>, wanted: Wanted) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    keep_streaming(&tx, RESTART, |dma| {
        listen(&main, &core, node, &tx, &wanted, dma)
    });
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
    wanted: &Wanted,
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
    let wanted = wanted.clone();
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
            if pixels::now().is_ok_and(|now| !wanted.at(now)) {
                alive.set(true);
                // What was copied before is no longer the newest.
                output.send_if_modified(|frame| frame.take().is_some());
                return;
            }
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
            .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(250)))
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
                let mut stream = ScreenStream {
                    frames,
                    wanted: Wanted::default(),
                };
                assert!(
                    !stream.wanted.at(pixels::now().unwrap()),
                    "nobody asked yet"
                );
                assert!(stream.capture().await.is_ok());
                let now = pixels::now().unwrap();
                assert!(stream.wanted.at(now) && !stream.wanted.at(now + LINGER * 2));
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
