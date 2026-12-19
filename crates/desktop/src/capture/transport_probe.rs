//! Opt-in native transport diagnostic. This exercises the existing CPU imports,
//! not rendering/processing on a GPU. Never emit captured pixels or dispatch input.
use super::{Frame, ScreenStream, listen, pixels};
use crate::portal::{CaptureOnly, CaptureSource};
use pipewire::{self as pw, spa::buffer::DataType};
use std::{
    cell::RefCell,
    io,
    os::fd::OwnedFd,
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::sync::watch;

const SAMPLES: usize = 120;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Arm {
    Shm,
    LinearDma,
}

impl Arm {
    fn parse(value: &str) -> io::Result<Self> {
        match value {
            "shm" => Ok(Self::Shm),
            "linear-dma" => Ok(Self::LinearDma),
            _ => Err(io::Error::other(
                "set HIGHDIVE_CAPTURE_TRANSPORT=shm or linear-dma",
            )),
        }
    }

    fn accepts(self, kind: DataType) -> bool {
        match self {
            Self::Shm => matches!(kind, DataType::MemFd | DataType::MemPtr),
            Self::LinearDma => kind == DataType::DmaBuf,
        }
    }
}

struct Stats {
    mem_fd: u64,
    mem_ptr: u64,
    dma_buf: u64,
    imports: Vec<Duration>,
}

pub(super) struct Probe(Arm, RefCell<Stats>);

impl Probe {
    fn new(arm: Arm) -> Self {
        Self(
            arm,
            RefCell::new(Stats {
                mem_fd: 0,
                mem_ptr: 0,
                dma_buf: 0,
                imports: Vec::with_capacity(SAMPLES),
            }),
        )
    }

    pub(super) fn dma_only(&self) -> bool {
        self.0 == Arm::LinearDma
    }

    pub(super) fn record(&self, kind: DataType, elapsed: Duration) -> bool {
        // Successful imports of the wrong buffer type are not observations of this arm.
        if !self.0.accepts(kind) {
            return false;
        }
        let mut stats = self.1.borrow_mut();
        match kind {
            DataType::MemFd => stats.mem_fd += 1,
            DataType::MemPtr => stats.mem_ptr += 1,
            DataType::DmaBuf => stats.dma_buf += 1,
            _ => unreachable!(),
        }
        if stats.imports.len() < SAMPLES {
            stats.imports.push(elapsed);
        }
        true
    }
}

fn probe_stream(
    remote: OwnedFd,
    node: u32,
    tx: watch::Sender<Option<Frame>>,
    arm: Arm,
) -> io::Result<Stats> {
    let run = || -> super::Result<Stats> {
        pw::init();
        let main = pw::main_loop::MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&main, None)?;
        let core = context.connect_fd_rc(remote, None)?;
        let probe = Rc::new(Probe::new(arm));
        // One negotiation only. The normal stream's fallback/restart logic is
        // deliberately not called: fallback is not a successful DMA run.
        listen(
            &main,
            &core,
            node,
            &tx,
            probe.dma_only(),
            None,
            None,
            Some(probe.clone()),
        )?;
        let probe =
            Rc::try_unwrap(probe).map_err(|_| io::Error::other("capture callback was retained"))?;
        Ok(probe.1.into_inner())
    };
    run().map_err(|err| io::Error::other(format!("{arm:?} unavailable: {err}")))
}

fn quantiles(mut values: Vec<Duration>) -> (Duration, Duration) {
    values.sort_unstable();
    let n = values.len();
    (values[(n - 1) / 2], values[(95 * n).div_ceil(100) - 1])
}

async fn paced_samples(
    remote: OwnedFd,
    node: u32,
    arm: Arm,
    grant: &CaptureOnly,
) -> io::Result<String> {
    if node == u32::MAX {
        return Err(io::Error::other("a concrete portal stream is required"));
    }
    let (tx, frames) = watch::channel(None);
    let ready = Instant::now();
    let worker = std::thread::Builder::new()
        .name("native-capture-transport-probe".into())
        .spawn(move || probe_stream(remote, node, tx, arm))?;
    let mut stream = ScreenStream {
        frames,
        demand: None,
    };
    let result = tokio::select! {
        biased;
        closed = grant.closed() => closed.and(Err(io::Error::other("capture permission was closed"))),
        result = tokio::time::timeout(Duration::from_secs(30), async {
            let first = stream.capture_matching(|_| true).await?;
            let first_wait = ready.elapsed();
            let geometry = (first.width, first.height);
            let mut last_pts = first.timestamp;
            let mut ages = Vec::with_capacity(SAMPLES);
            for _ in 0..SAMPLES {
                let frame = stream.capture_matching(|frame| frame.timestamp > last_pts).await?;
                if (frame.width, frame.height) != geometry {
                    return Err(io::Error::other("capture geometry changed; restart this arm"));
                }
                last_pts = frame.timestamp;
                ages.push(pixels::now()?.saturating_sub(last_pts));
            }
            Ok((geometry, first_wait, ages, ready.elapsed()))
        }) => result.unwrap_or_else(|_| Err(io::Error::other("too few fresh frames in 30 s; transport not measured"))),
    };
    // Closing the only watch receiver ends the PipeWire loop; its idle poll is 25 ms.
    drop(stream);
    let stats = worker
        .join()
        .map_err(|_| io::Error::other("capture worker panicked"))??;
    let ((width, height), first_wait, ages, capture_span) = result?;
    let (age_p50, age_p95) = quantiles(ages);
    let (import_p50, import_p95) = quantiles(stats.imports);
    Ok(format!(
        "{arm:?} {width}x{height} accepted_after_first={SAMPLES} imported MemFd={} MemPtr={} DmaBuf={} connect_to_first={first_wait:?} capture_span={capture_span:?} PTS_to_acquisition p50={age_p50:?} p95={age_p95:?} CPU_import_wall p50={import_p50:?} p95={import_p95:?}",
        stats.mem_fd, stats.mem_ptr, stats.dma_buf
    ))
}

#[test]
fn transport_arms_require_the_observed_buffer_kind() {
    assert!(Arm::Shm.accepts(DataType::MemFd));
    assert!(Arm::Shm.accepts(DataType::MemPtr));
    assert!(!Arm::Shm.accepts(DataType::DmaBuf));
    assert!(Arm::LinearDma.accepts(DataType::DmaBuf));
    assert!(!Arm::LinearDma.accepts(DataType::MemFd));
    assert!(!Arm::LinearDma.accepts(DataType::MemPtr));
    assert!(Arm::parse("gpu").is_err());
    let dma_probe = Probe::new(Arm::LinearDma);
    assert!(!dma_probe.record(DataType::MemFd, Duration::ZERO));
    assert!(dma_probe.record(DataType::DmaBuf, Duration::from_millis(1)));
    let stats = dma_probe.1.into_inner();
    assert_eq!((stats.mem_fd, stats.mem_ptr, stats.dma_buf), (0, 0, 1));
    assert_eq!(stats.imports, [Duration::from_millis(1)]);
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires a user-initiated, ephemeral ScreenCast grant on a native session"]
async fn native_capture_transport() -> io::Result<()> {
    if std::env::var("HIGHDIVE_LIVE_PORTAL").as_deref() != Ok("1") {
        return Err(io::Error::other(
            "set HIGHDIVE_LIVE_PORTAL=1 only in an isolated native session",
        ));
    }
    let arm = Arm::parse(&std::env::var("HIGHDIVE_CAPTURE_TRANSPORT").unwrap_or_default())?;
    let grant = CaptureOnly::open(CaptureSource::Monitor).await?;
    let result = async {
        let (remote, node) = grant.pipewire().await?;
        paced_samples(remote, node, arm, &grant).await
    }
    .await;
    let closed = grant.close().await;
    let report = result?;
    closed?;
    println!("{report}");
    Ok(())
}
