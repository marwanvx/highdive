//! The local time, from the C library and so by the rules in `TZ` or `/etc/localtime`.
use crate::run::facts::Local;
use std::time::SystemTime;

unsafe extern "C" {
    safe fn tzset();
}

pub(crate) fn local(at: SystemTime) -> Option<Local> {
    let since = at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let at = libc::time_t::try_from(since.as_secs()).ok()?;
    // `localtime_r` need not look at the zone again, and the user may travel while we run.
    tzset();
    // SAFETY: `tm` is plain integers and a pointer, for which zeros are valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to locals that outlive the call, which keeps neither.
    if unsafe { libc::localtime_r(&at, &mut tm) }.is_null() {
        return None;
    }
    Some(Local {
        year: tm.tm_year + 1900,
        month: u32::try_from(tm.tm_mon).ok()? + 1,
        day: u32::try_from(tm.tm_mday).ok()?,
        weekday: u32::try_from(tm.tm_wday).ok()?,
        hour: u32::try_from(tm.tm_hour).ok()?,
        minute: u32::try_from(tm.tm_min).ok()?,
        offset: i32::try_from(tm.tm_gmtoff / 60).ok()?,
    })
}
