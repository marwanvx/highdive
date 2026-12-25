use crate::capture::filter::denied;
use highdive_core::capture_stats::record;
use std::{io, time::Instant};

pub(super) async fn timed<T>(
    stage: &'static str,
    deadline: tokio::time::Instant,
    timeout: &'static str,
    work: impl Future<Output = io::Result<T>>,
) -> io::Result<T> {
    let start = Instant::now();
    let result = tokio::time::timeout_at(deadline, work).await;
    record(stage, start.elapsed());
    match result {
        Ok(value) if tokio::time::Instant::now() < deadline => value,
        _ => Err(denied(timeout)),
    }
}
