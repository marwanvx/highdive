//! Raw, local observations. These frames still require isolation and masking before sharing.
mod demand;
#[cfg(test)]
mod event;
pub mod filter;
mod params;
mod pixels;
mod probe;
pub use probe::{CaptureProbe, CaptureProbeCounts};

use crate::portal::PortalSession;
use crate::{
    adapters::{Adapter, Capabilities, Capture},
    capture_experiment::CaptureExperiment,
};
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

const MAX_AGE: Duration = Duration::from_millis(100);
const STARTUP: Duration = Duration::from_secs(2);
const RESTART: Duration = Duration::from_millis(500);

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
    demand: Option<Arc<demand::Demand>>,
}

impl ScreenStream {
    /// Keep the granted combined session alive for the lifetime of the stream.
    pub async fn from_session(session: &PortalSession, index: usize) -> io::Result<Self> {
        let source = session
            .streams
            .get(index)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let fd = session.pipewire().await.map_err(io::Error::other)?;
        let demand = CaptureExperiment::from_env() == CaptureExperiment::Demand
            && source
                .source_type()
                .is_none_or(|kind| kind == ashpd::desktop::screencast::SourceType::MONITOR);
        Self::connect_mode(fd, source.pipe_wire_node_id(), demand, None)
    }

    /// The remote and node must belong to the same ScreenCast grant.
    pub fn connect(remote: OwnedFd, node: u32) -> io::Result<Self> {
        Self::connect_mode(remote, node, false, None)
    }

    /// Existing protected capture consumer with counters for a provider-free probe.
    /// Callers choose and validate their portal source before opening this stream;
    /// a Demand comparison is supported only with an equivalent monitor grant.
    pub fn connect_for_probe(
        remote: OwnedFd,
        node: u32,
        mode: CaptureExperiment,
    ) -> io::Result<(Self, CaptureProbe)> {
        let on_demand = match mode {
            CaptureExperiment::Latest => false,
            CaptureExperiment::Demand => true,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "probe compares latest or demand",
                ));
            }
        };
        let probe = CaptureProbe::default();
        let stream = Self::connect_mode(remote, node, on_demand, Some(probe.clone()))?;
        Ok((stream, probe))
    }

    fn connect_mode(
        remote: OwnedFd,
        node: u32,
        on_demand: bool,
        probe: Option<CaptureProbe>,
    ) -> io::Result<Self> {
        if node == u32::MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (tx, frames) = watch::channel(None);
        let tx = Arc::new(tx);
        let demand = on_demand.then(|| demand::Demand::new(&tx));
        let producer_demand = demand.clone();
        std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || {
                // Dropping the sender invalidates even a recent frame on disconnect.
                let _ = run(remote, node, &tx, producer_demand, probe);
            })?;
        Ok(Self { frames, demand })
    }

    /// Require a known visual effect when one is expected. Static content alone
    /// cannot distinguish a frozen stream from an idle desktop.
    pub async fn capture_matching(
        &mut self,
        matches: impl Fn(&Frame) -> bool + Send,
    ) -> io::Result<Frame> {
        let _lease = match &self.demand {
            Some(demand) => Some(demand.arm(pixels::now()?)?),
            None => None,
        };
        tokio::time::timeout(STARTUP * 2 + MAX_AGE, async {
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
    now.checked_sub(pts).is_some_and(|age| age < MAX_AGE)
}

impl Adapter for ScreenStream {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            capture: self.frames.has_changed().is_ok()
                && self.frames.borrow().as_ref().is_some_and(|frame| {
                    pixels::now().is_ok_and(|now| fresh(frame.timestamp, now))
                }),
            ..Default::default()
        }
    }
}

impl Capture for ScreenStream {
    type Frame = Frame;
    async fn capture(&mut self) -> io::Result<Frame> {
        self.capture_matching(|_| true).await
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(
    remote: OwnedFd,
    node: u32,
    tx: &watch::Sender<Option<Frame>>,
    demand: Option<Arc<demand::Demand>>,
    probe: Option<CaptureProbe>,
) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    keep_streaming(tx, RESTART, |dma| {
        listen(
            &main,
            &core,
            node,
            tx,
            dma,
            demand.clone(),
            probe.clone(),
            #[cfg(test)]
            None,
        )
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
    !heard && elapsed >= STARTUP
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

#[cfg_attr(
    test,
    allow(
        clippy::too_many_arguments,
        reason = "the strict transport observer is test-only"
    )
)]
fn listen(
    main: &pw::main_loop::MainLoopRc,
    core: &pw::core::Core,
    node: u32,
    tx: &watch::Sender<Option<Frame>>,
    allow_dma: bool,
    demand: Option<Arc<demand::Demand>>,
    probe: Option<CaptureProbe>,
    #[cfg(test)] transport: Option<Rc<transport_probe::Probe>>,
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
    #[cfg(test)]
    let dma_only = transport.as_ref().is_some_and(|probe| probe.dma_only());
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
            if let Some(probe) = &probe {
                probe.dequeued();
            }
            let Some(format) = *format else {
                if let Some(probe) = &probe {
                    probe.invalid();
                }
                return;
            };
            #[cfg(test)]
            let transport_sample = transport.as_ref().and_then(|_| {
                let [plane] = buf.datas_mut() else {
                    return None;
                };
                Some((plane.type_(), Instant::now()))
            });
            let ticket = demand.as_deref().and_then(demand::Demand::ticket);
            let sample = pixels::read(&mut buf, format, previous, |pts| {
                demand.is_none() || demand::Demand::wants(ticket, pts)
            });
            if demand.is_some() {
                // This arm never transfers a producer lifetime to the protected consumer.
                drop(buf);
            }
            let frame = match sample {
                Ok(pixels::Sample::Skipped(pts)) => {
                    if let Some(probe) = &probe {
                        probe.skipped();
                    }
                    alive.set(true);
                    previous = pts;
                    return;
                }
                Ok(pixels::Sample::Captured(frame)) => {
                    #[cfg(test)]
                    if let Some(transport) = &transport
                        && !transport_sample
                            .is_some_and(|(kind, start)| transport.record(kind, start.elapsed()))
                    {
                        import.set(true);
                        return;
                    }
                    if let Some(probe) = &probe {
                        probe.owned(frame.pixels.len());
                    }
                    alive.set(true);
                    previous = frame.timestamp;
                    Some(frame)
                }
                Ok(pixels::Sample::Invalid) => {
                    if let Some(probe) = &probe {
                        probe.invalid();
                    }
                    alive.set(true);
                    None
                }
                Err(_) => {
                    if let Some(probe) = &probe {
                        probe.import_error();
                    }
                    import.set(true);
                    return;
                }
            };
            if let Some(demand) = &demand {
                let has_pixels = frame.is_some();
                if !demand.complete(ticket, frame)
                    && has_pixels
                    && let Some(probe) = &probe
                {
                    probe.late_discarded();
                }
            } else {
                output.send_replace(frame);
            }
        })
        .register()?;
    let shm = params::format(false)?;
    let dma = params::format(true)?;
    #[cfg(not(test))]
    let mut offers = vec![params::pod(&shm)?];
    #[cfg(test)]
    let mut offers = if dma_only {
        Vec::new()
    } else {
        vec![params::pod(&shm)?]
    };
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
mod transport_probe;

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
        assert!(!fresh(now - MAX_AGE, now));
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
        assert!(!silent(STARTUP * 2, true), "black frames are a live stream");
        assert!(!silent(STARTUP / 2, false));
        assert!(silent(STARTUP, false));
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
                    demand: None,
                };
                assert!(stream.capture().await.is_ok());
                let expected_blue = stream.capture_matching(|frame| frame.pixels[0] == 255);
                assert!(
                    tokio::time::timeout(Duration::from_millis(10), expected_blue)
                        .await
                        .is_err()
                );
                tx.send_replace(Some(red()));
                drop(tx);
                assert!(!stream.capabilities().capture);
                assert_eq!(
                    stream.capture().await.err().unwrap().kind(),
                    io::ErrorKind::BrokenPipe
                );
            });
    }
}
