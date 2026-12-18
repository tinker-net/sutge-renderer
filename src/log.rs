//! One line per event on stderr, with local time to the millisecond so it can be
//! matched against Audirvāna's log. Under systemd the journal adds its own time.

use std::ffi::{c_char, c_int, c_long};
use std::fmt::Arguments;
use std::time::{SystemTime, UNIX_EPOCH};

#[repr(C)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

extern "C" {
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
}

pub fn line(args: Arguments) {
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        eprintln!("{args}");
        return;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = now.as_secs() as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 0, mon: 0, year: 0, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: localtime_r only writes into `tm`.
    unsafe { localtime_r(&secs, &mut tm) };
    eprintln!("{:02}:{:02}:{:02}.{:03} {args}", tm.hour, tm.min, tm.sec, now.subsec_millis());
}

macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(format_args!($($t)*)) };
}
