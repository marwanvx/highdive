//! Experimental raw-source comparison. No input grant, provider, pixels in output, or saved token.
use super::{Closable, CloseOnDrop};
use crate::{
    capture::{CaptureProbeCounts, ScreenStream},
    capture_experiment::CaptureExperiment,
};
use ashpd::desktop::{
    PersistMode, Session,
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
};
use futures_util::StreamExt;
use rustix::time::{ClockId, clock_gettime};
use std::{
    io::{self, ErrorKind},
    os::fd::OwnedFd,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Monitor,
    Window,
}

impl CaptureSource {
    fn kind(self) -> SourceType {
        match self {
            Self::Monitor => SourceType::MONITOR,
            Self::Window => SourceType::WINDOW,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Monitor => "monitor",
            Self::Window => "window",
        }
    }

    fn options(self) -> SelectSourcesOptions {
        SelectSourcesOptions::default()
            .set_sources(self.kind())
            .set_multiple(false)
            .set_cursor_mode(CursorMode::EMBEDDED)
            .set_persist_mode(PersistMode::DoNot)
    }

    fn node(self, streams: impl IntoIterator<Item = (Option<SourceType>, u32)>) -> io::Result<u32> {
        let mut streams = streams.into_iter();
        match (streams.next(), streams.next()) {
            (Some((Some(kind), node)), None) if kind == self.kind() && node != u32::MAX => Ok(node),
            _ => Err(io::Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "Expected exactly one explicitly identified {} stream; nothing was captured.",
                    self.name()
                ),
            )),
        }
    }
}

impl Closable for Session<Screencast> {
    async fn close(self) -> ashpd::Result<()> {
        Session::close(&self).await
    }
}

/// A single source chosen by the user, only for local capture diagnostics. The public portal
/// provides no compositor window identity: never use this grant to infer where input would land.
pub struct CaptureOnly {
    cast: Screencast,
    session: CloseOnDrop<Session<Screencast>>,
    node: u32,
}

impl CaptureOnly {
    pub async fn open(source: CaptureSource) -> io::Result<Self> {
        let cast = Screencast::new().await.map_err(io::Error::other)?;
        if !cast
            .available_source_types()
            .await
            .map_err(io::Error::other)?
            .contains(source.kind())
        {
            return Err(io::Error::new(
                ErrorKind::Unsupported,
                format!(
                    "The desktop portal does not offer {} capture.",
                    source.name()
                ),
            ));
        }
        let session = CloseOnDrop::new(
            cast.create_session(Default::default())
                .await
                .map_err(io::Error::other)?,
        );
        let selected = async {
            cast.select_sources(&*session, source.options())
                .await
                .map_err(io::Error::other)?
                .response()
                .map_err(io::Error::other)?;
            let result = cast
                .start(&*session, None, Default::default())
                .await
                .map_err(io::Error::other)?
                .response()
                .map_err(io::Error::other)?;
            source.node(
                result
                    .streams()
                    .iter()
                    .map(|s| (s.source_type(), s.pipe_wire_node_id())),
            )
        }
        .await;
        match selected {
            Ok(node) => Ok(Self {
                cast,
                session,
                node,
            }),
            Err(err) => {
                let _ = session.close().await;
                Err(err)
            }
        }
    }

    pub async fn pipewire(&self) -> io::Result<(OwnedFd, u32)> {
        let fd = self
            .cast
            .open_pipe_wire_remote(&*self.session, Default::default())
            .await
            .map_err(io::Error::other)?;
        Ok((fd, self.node))
    }

    pub async fn closed(&self) -> io::Result<()> {
        let signal = self
            .session
            .receive_closed()
            .await
            .map_err(io::Error::other)?;
        futures_util::pin_mut!(signal);
        signal
            .next()
            .await
            .map(drop)
            .ok_or_else(|| ErrorKind::BrokenPipe.into())
    }

    pub async fn close(self) -> io::Result<()> {
        self.session.close().await.map_err(io::Error::other)
    }
}

pub const PROBE_INTERVAL: Duration = Duration::from_millis(50);
const PROBE_LIMIT: Duration = Duration::from_secs(12);

#[derive(Debug)]
pub struct CaptureProbe {
    pub dimensions: (u32, u32),
    pub requested: usize,
    pub frames: usize,
    pub first_wait: Option<Duration>,
    pub p95_frame_age: Option<Duration>,
    pub p95_request_wait: Option<Duration>,
    /// Bytes in frames actually sampled, not every producer copy.
    pub sampled_bgrx_bytes: u64,
    pub elapsed: Duration,
    /// The probe process only, not GNOME or PipeWire.
    pub process_cpu: Duration,
    /// Counts from the actual producer, not estimates from frame dimensions.
    pub producer: CaptureProbeCounts,
    pub failure: Option<io::Error>,
}

fn clock(id: ClockId) -> Duration {
    let t = clock_gettime(id);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

fn p95(mut values: Vec<Duration>) -> Option<Duration> {
    values.sort_unstable();
    let rank = (values.len() * 95).div_ceil(100);
    rank.checked_sub(1).map(|i| values[i])
}

fn transport_mode(source: CaptureSource, mode: CaptureExperiment) -> io::Result<CaptureExperiment> {
    use CaptureExperiment::{Demand, Latest, Window};
    match (source, mode) {
        (CaptureSource::Monitor, Latest | Demand) => Ok(mode),
        (CaptureSource::Window, Window) => Ok(Latest),
        _ => Err(io::Error::new(
            ErrorKind::InvalidInput,
            "That mode cannot measure this capture source.",
        )),
    }
}

fn sample_timeout() -> io::Error {
    io::Error::new(
        ErrorKind::TimedOut,
        "The 12-second capture limit was reached.",
    )
}

async fn measure(
    grant: &CaptureOnly,
    mode: CaptureExperiment,
    frames: usize,
) -> io::Result<CaptureProbe> {
    use tokio::time::{Instant as TokioInstant, sleep_until, timeout_at};
    let limit = TokioInstant::now() + PROBE_LIMIT;
    let (fd, node) = timeout_at(limit, grant.pipewire())
        .await
        .map_err(|_| sample_timeout())??;
    let began = Instant::now();
    let cpu = clock(ClockId::ProcessCPUTime);
    let (mut stream, tally) = ScreenStream::connect_for_probe(fd, node, mode)?;
    let mut last = Duration::ZERO;
    let mut ages = Vec::with_capacity(frames);
    let mut waits = Vec::with_capacity(frames);
    let mut size = (0, 0);
    let mut bytes = 0;
    let mut first_wait = None;
    let mut failure = None;
    let mut paced = None;
    let closed = grant.closed();
    tokio::pin!(closed);
    for i in 0..frames {
        let next = tokio::select! {
            biased;
            closed = &mut closed => {
                Err(closed.err().unwrap_or_else(|| io::Error::new(ErrorKind::BrokenPipe, "The capture grant was closed.")))
            }
            _ = sleep_until(limit) => Err(sample_timeout()),
            frame = async {
                if let Some(anchor) = paced {
                    sleep_until(anchor + PROBE_INTERVAL * i as u32).await;
                }
                let requested = Instant::now();
                let earliest = clock(ClockId::Monotonic);
                stream.capture_matching(|f| f.timestamp > last && f.timestamp >= earliest)
                    .await.map(|frame| (frame, requested.elapsed()))
            } => frame
        };
        let (frame, waited) = match next {
            Ok(observed) => observed,
            Err(err) => {
                failure = Some(err);
                break;
            }
        };
        let now = clock(ClockId::Monotonic);
        let dimensions = (frame.width, frame.height);
        if i == 0 {
            first_wait = Some(began.elapsed());
            paced = Some(TokioInstant::now());
            size = dimensions;
        } else if dimensions != size {
            failure = Some(io::Error::new(
                ErrorKind::InvalidData,
                "The capture dimensions changed; restart with a fixed-size fixture.",
            ));
            break;
        }
        ages.push(now.saturating_sub(frame.timestamp));
        waits.push(waited);
        last = frame.timestamp;
        bytes += frame.pixels.len() as u64;
    }
    Ok(CaptureProbe {
        dimensions: size,
        requested: frames,
        frames: ages.len(),
        first_wait,
        p95_frame_age: p95(ages),
        p95_request_wait: p95(waits),
        sampled_bgrx_bytes: bytes,
        elapsed: began.elapsed(),
        process_cpu: clock(ClockId::ProcessCPUTime).saturating_sub(cpu),
        producer: tally.snapshot(),
        failure,
    })
}

/// Bound local sampling after the chooser; no pixels or source identity leave this process.
pub async fn probe_capture(
    source: CaptureSource,
    mode: CaptureExperiment,
    frames: usize,
) -> io::Result<CaptureProbe> {
    let mode = transport_mode(source, mode)?;
    if !(1..=120).contains(&frames) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Use 1 to 120 capture samples.",
        ));
    }
    let grant = CaptureOnly::open(source).await?;
    let result = measure(&grant, mode, frames).await;
    let closed = grant.close().await;
    let mut report = result?;
    if report.failure.is_none() {
        report.failure = closed.err();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opts_into_only_the_requested_source_with_no_persistence() {
        use std::collections::HashMap;
        use zbus::{
            OwnedVariant,
            wire::{LE, serialized::Context, to_bytes},
        };
        for source in [CaptureSource::Window, CaptureSource::Monitor] {
            let encoded = to_bytes(Context::new(LE, 0), &source.options()).unwrap();
            let (options, _): (HashMap<String, OwnedVariant>, _) = encoded.deserialize().unwrap();
            assert_eq!(
                u32::try_from(&options["types"]).unwrap(),
                source.kind().bits()
            );
            assert!(!bool::try_from(&options["multiple"]).unwrap());
            assert_eq!(
                u32::try_from(&options["cursor_mode"]).unwrap(),
                CursorMode::EMBEDDED.bits()
            );
            assert_eq!(u32::try_from(&options["persist_mode"]).unwrap(), 0);
            assert!(!options.contains_key("restore_token"));
        }
    }

    #[test]
    fn another_source_or_ambiguous_response_never_falls_back() {
        let window = CaptureSource::Window;
        let actual = (Some(SourceType::WINDOW), 14);
        assert_eq!(window.node([actual]).unwrap(), 14);
        assert!(window.node([]).is_err());
        assert!(window.node([actual, actual]).is_err());
        assert!(window.node([(Some(SourceType::MONITOR), 14)]).is_err());
        assert!(
            window
                .node([(Some(SourceType::WINDOW | SourceType::MONITOR), 14)])
                .is_err()
        );
        assert!(window.node([(Some(SourceType::WINDOW), u32::MAX)]).is_err());
        assert!(window.node([(None, 14)]).is_err());
    }

    #[test]
    fn rejects_mixed_scope_and_mode_before_requesting_permissions() {
        use CaptureExperiment::{Demand, Latest, Window};
        assert_eq!(
            transport_mode(CaptureSource::Window, Window).unwrap(),
            Latest
        );
        assert_eq!(
            transport_mode(CaptureSource::Monitor, Demand).unwrap(),
            Demand
        );
        assert_eq!(
            transport_mode(CaptureSource::Monitor, Latest).unwrap(),
            Latest
        );
        assert!(transport_mode(CaptureSource::Window, Demand).is_err());
        assert!(transport_mode(CaptureSource::Window, Latest).is_err());
        assert!(transport_mode(CaptureSource::Monitor, Window).is_err());
    }

    #[test]
    fn nearest_rank_age_keeps_the_tail() {
        assert_eq!(p95(vec![]), None);
        assert_eq!(
            p95((1..=30).rev().map(Duration::from_millis).collect()),
            Some(Duration::from_millis(29))
        );
    }
}
