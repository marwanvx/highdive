//! Raw, local observations. These frames still require isolation and masking before sharing.
pub mod filter;
mod params;
mod pixels;

use crate::adapters::{Adapter, Capabilities, Capture};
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

const MAX_AGE: Duration = Duration::from_millis(100);
const STARTUP: Duration = Duration::from_secs(2);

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

fn run(remote: OwnedFd, node: u32, tx: watch::Sender<Option<Frame>>) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    with_fallback(&tx, |dma| listen(&main, &core, node, &tx, dma))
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
                    previous = frame.timestamp;
                    output.send_replace(Some(frame));
                }
                Ok(None) => {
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
    let mut received = false;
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
        received |= tx.borrow().is_some();
        if !received && start.elapsed() >= STARTUP {
            return Err("no usable frame".into());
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
        assert!(!fresh(now - MAX_AGE, now));
        assert!(!fresh(now + Duration::from_nanos(1), now));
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
                assert!(!stream.capabilities().capture);
                assert_eq!(
                    stream.capture().await.err().unwrap().kind(),
                    io::ErrorKind::BrokenPipe
                );
            });
    }
}
