//! Process-local capture diagnostics. Only fixed stage names and durations cross the socket.
use std::{collections::BTreeMap, sync::Mutex, time::Duration};

static STATS: Mutex<BTreeMap<&'static str, (u64, u128)>> = Mutex::new(BTreeMap::new());

pub fn record(stage: &'static str, elapsed: Duration) {
    let mut stats = STATS.lock().unwrap();
    let (count, total) = stats.entry(stage).or_default();
    *count += 1;
    *total += elapsed.as_micros();
}

pub fn summary() -> String {
    let stats = STATS.lock().unwrap();
    stats
        .iter()
        .map(|(stage, (count, total))| format!("{stage}={count}/{total}us"))
        .collect::<Vec<_>>()
        .join(" ")
}

static UNVERIFIED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// A check that only makes a frame or an action safer ran out of time twice. The work goes on
/// without it, and the next tool result says so (`take_unverified`): a slow machine must not
/// lose the frame, and the model must not take the unchecked part for checked.
pub fn unverified(what: &'static str) {
    let mut open = UNVERIFIED.lock().unwrap();
    if !open.contains(&what) {
        open.push(what);
    }
}

/// The note for what `unverified` collected since the last call.
pub fn take_unverified() -> Option<String> {
    let taken = std::mem::take(&mut *UNVERIFIED.lock().unwrap());
    (!taken.is_empty()).then(|| {
        format!(
            "skipped because it did not finish in time: {}",
            taken.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_slow_check_leaves_one_note_for_the_next_result() {
        super::unverified("the password-field scan");
        super::unverified("the password-field scan");
        super::unverified("the terminal check");
        assert_eq!(
            super::take_unverified().as_deref(),
            Some(
                "skipped because it did not finish in time: the password-field scan, the terminal check"
            )
        );
        assert_eq!(super::take_unverified(), None);
    }
}
