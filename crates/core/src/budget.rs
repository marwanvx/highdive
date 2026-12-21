//! Time limits that follow the machine. A millisecond count tuned on one computer denies every
//! frame on a slower or busier one, and that failure is invisible on the fast machine. A base
//! limit is multiplied by a factor measured at first use (a short CPU probe, so a loaded machine
//! counts too), kept between 1 and [`CEILING`]. A limit that still fires gets one retry at the
//! ceiling before the caller refuses, and a retry that succeeds raises the factor for later calls.
//! Every refusal stays a refusal: this only gives honest work enough time to finish.
//! `HIGHDIVE_TIME_FACTOR` (1 to 4) overrides the measurement.
use std::{
    future::Future,
    hint::black_box,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

/// The most any limit is stretched.
pub const CEILING: f64 = 4.0;
/// What the probe takes on the slowest class the base limits were set for (a 2011 desktop CPU, optimized build).
const REFERENCE: Duration = Duration::from_micros(2000);

/// Bit pattern of the factor, or 0 before it was measured.
static FACTOR: AtomicU64 = AtomicU64::new(0);

/// A debug build runs the probe about this much slower than an optimized one; the reference is optimized.
#[cfg(debug_assertions)]
const UNOPTIMIZED: f64 = 2.3;
#[cfg(not(debug_assertions))]
const UNOPTIMIZED: f64 = 1.0;

fn probe() -> Duration {
    (0..3)
        .map(|_| {
            let start = Instant::now();
            let mut x = 0x9E37_79B9_7F4A_7C15_u64;
            for _ in 0..400_000 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x = black_box(x.wrapping_mul(0x2545_F491_4F6C_DD1D));
            }
            black_box(x);
            start.elapsed()
        })
        .min()
        .unwrap_or(REFERENCE)
}

fn clamp(factor: f64) -> f64 {
    if factor.is_finite() {
        factor.clamp(1.0, CEILING)
    } else {
        1.0
    }
}

/// How many times longer than its base a limit may run on this machine.
pub fn factor() -> f64 {
    let known = f64::from_bits(FACTOR.load(Ordering::Relaxed));
    if known >= 1.0 {
        return known;
    }
    let measured = std::env::var("HIGHDIVE_TIME_FACTOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| probe().as_secs_f64() / REFERENCE.as_secs_f64() / UNOPTIMIZED);
    let factor = clamp(measured);
    FACTOR.store(factor.to_bits(), Ordering::Relaxed);
    factor
}

/// `base` stretched for this machine.
pub fn scaled(base: Duration) -> Duration {
    base.mul_f64(factor())
}

/// The longest `base` ever runs.
pub fn ceiling(base: Duration) -> Duration {
    base.mul_f64(CEILING)
}

/// Run `attempt` within the scaled limit; if it times out, run it once more within the ceiling.
/// `None` means both timed out: the caller refuses. Only for work that is safe to repeat.
pub async fn retried<T, F: Future<Output = T>>(
    base: Duration,
    mut attempt: impl FnMut() -> F,
) -> Option<T> {
    if let Ok(done) = tokio::time::timeout(scaled(base), attempt()).await {
        return Some(done);
    }
    let done = tokio::time::timeout(ceiling(base), attempt()).await.ok()?;
    let raised = clamp(factor() * 1.5);
    FACTOR.store(raised.to_bits(), Ordering::Relaxed);
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_factor_stays_between_one_and_the_ceiling() {
        assert!((1.0..=CEILING).contains(&factor()));
        assert_eq!(clamp(0.2), 1.0);
        assert_eq!(clamp(90.0), CEILING);
        assert_eq!(clamp(f64::NAN), 1.0);
        assert!(scaled(Duration::from_millis(100)) >= Duration::from_millis(100));
        assert_eq!(
            ceiling(Duration::from_millis(100)),
            Duration::from_millis(400)
        );
    }

    #[tokio::test]
    async fn a_slow_first_try_gets_one_longer_retry_and_a_hopeless_one_none() {
        let base = Duration::from_millis(20);
        let mut tries = 0;
        let slow_once = retried(base, || {
            tries += 1;
            let first = tries == 1;
            async move {
                // Longer than the scaled limit of the first try, shorter than the ceiling.
                if first {
                    tokio::time::sleep(scaled(base) * 2).await;
                }
                7
            }
        })
        .await;
        assert_eq!((slow_once, tries), (Some(7), 2));
        let mut tries = 0;
        let hopeless = retried(base, || {
            tries += 1;
            tokio::time::sleep(Duration::from_secs(60))
        })
        .await;
        assert_eq!((hopeless, tries), (None, 2));
    }
}
