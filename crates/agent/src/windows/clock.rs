//! The local time, by the zone Windows has now, with its daylight saving rule.
use crate::run::facts::Local;
use ::windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime},
};
use std::time::SystemTime;

/// Windows counts 100 ns ticks from 1601.
const EPOCH: u64 = 11_644_473_600;
const TICKS: u64 = 10_000_000;

pub(crate) fn local(at: SystemTime) -> Option<Local> {
    let since = at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    // Whole minutes are all that is told, so the offset comes out exact.
    let ticks = (since.as_secs() / 60 * 60 + EPOCH).checked_mul(TICKS)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut shifted = FILETIME::default();
    // SAFETY: every pointer is to a local that outlives its call; no zone means the current one.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        SystemTimeToFileTime(&local, &mut shifted).ok()?;
    }
    let shifted = u64::from(shifted.dwHighDateTime) << 32 | u64::from(shifted.dwLowDateTime);
    let offset = (i64::try_from(shifted).ok()? - i64::try_from(ticks).ok()?) / (60 * TICKS as i64);
    Some(Local {
        year: local.wYear.into(),
        month: local.wMonth.into(),
        day: local.wDay.into(),
        weekday: local.wDayOfWeek.into(),
        hour: local.wHour.into(),
        minute: local.wMinute.into(),
        offset: i32::try_from(offset).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::System::SystemInformation::GetLocalTime;

    #[test]
    fn the_clock_agrees_with_windows_own_local_time() {
        let read = || {
            // SAFETY: the call takes nothing and returns the time by value.
            let t = unsafe { GetLocalTime() };
            (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
        };
        let before = read();
        let t = local(SystemTime::now()).unwrap();
        let after = read();
        let told = [t.month, t.day, t.hour, t.minute].map(|v| v as u16);
        let told = (t.year as u16, told[0], told[1], told[2], told[3]);
        assert!(
            before <= told && told <= after,
            "{before:?} {told:?} {after:?}"
        );
    }
}
