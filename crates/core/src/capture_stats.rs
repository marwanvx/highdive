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
