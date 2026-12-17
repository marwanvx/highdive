use highdive_core::capture_stats::record;
use std::{
    fmt, io,
    time::{Duration, Instant},
};

#[derive(Debug)]
struct Denial(&'static str);

impl fmt::Display for Denial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Denial {}

pub(super) fn denied(code: &'static str) -> io::Error {
    record(code, Duration::ZERO);
    io::Error::other(Denial(code))
}

pub fn reason(error: &io::Error) -> &'static str {
    error
        .get_ref()
        .and_then(|e| e.downcast_ref::<Denial>())
        .map_or("unavailable", |e| e.0)
}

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
