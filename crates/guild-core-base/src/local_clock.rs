//! The wall clock where the device is, asked while no app is there to say:
//! a notification profile's schedule (`notify_profiles.rs`) is looked at as
//! each message comes, with the phone in a pocket too. For what's drawn the
//! apps still bring the offset with each moment ([`crate::when::Local`]).

use std::sync::Arc;

/// The UTC offset (seconds east) the device's place has at a moment (ms).
#[derive(Clone)]
pub struct Zone(Arc<dyn Fn(u64) -> i32 + Send + Sync>);

impl Zone {
    pub fn new(offset_at: impl Fn(u64) -> i32 + Send + Sync + 'static) -> Zone {
        Zone(Arc::new(offset_at))
    }

    /// One that never changes its clocks.
    pub fn fixed(offset: i32) -> Zone {
        Zone::new(move |_| offset)
    }

    pub fn offset(&self, ms: u64) -> i32 {
        (self.0)(ms)
    }

    pub fn at(&self, ms: u64) -> crate::when::Local {
        crate::when::Local::new(ms, self.offset(ms))
    }
}

/// The system's own, whichever it is by then: a phone that lands somewhere
/// else follows. Where C's clock can't say (Windows, a browser), UTC, and
/// the desktop gives its own (`ClientOptions::zone`).
impl Default for Zone {
    fn default() -> Zone {
        Zone::new(system_offset)
    }
}

// Not translated: for us.
impl std::fmt::Debug for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Zone({}s now)", self.offset(crate::ids::now_ms()))
    }
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn system_offset(ms: u64) -> i32 {
    extern "C" {
        // Not in the libc crate for every system we build for.
        fn tzset();
    }
    let t = (ms / 1000) as libc::time_t;
    // SAFETY: an all-zero `tm` is one, and it's ours to write. `tzset` first,
    // as `localtime_r` needn't look whether the zone has changed.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tzset();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i32
    }
}

#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
fn system_offset(_: u64) -> i32 {
    0
}

/// The moment (ms) a local day (since 1970) first shows `minute` (into the
/// day; 1440 is the next midnight). Skipped as the clocks go forward: when
/// they do. Shown twice as they go back: the first time.
pub fn moment(zone: &Zone, day: i64, minute: u32) -> u64 {
    let wall = (day * 86_400 + i64::from(minute) * 60) * 1000;
    let by = |offset: i32| (wall - i64::from(offset) * 1000).max(0) as u64;
    // The offsets on either side: clocks don't change twice in two days.
    let day_ms = 86_400_000;
    let (before, after) = (zone.offset(by(0).saturating_sub(day_ms)), zone.offset(by(0) + day_ms));
    let (a, b) = (by(before), by(after));
    if zone.offset(a) == before {
        return a;
    }
    if zone.offset(b) == after {
        return b;
    }
    // Between the two: the change itself.
    let (mut lo, mut hi) = (a.min(b), a.max(b));
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if zone.offset(mid) == before {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::days_from_civil;

    const H: u64 = 3_600_000;

    fn day(y: i64, m: u32, d: u32) -> i64 {
        days_from_civil(y, m, d)
    }

    /// Berlin's 2026: +1h, +2h from March 29 01:00 UTC to October 25 01:00.
    pub(crate) fn berlin() -> Zone {
        let (spring, autumn) = (day(2026, 3, 29) as u64 * 24 * H + H, day(2026, 10, 25) as u64 * 24 * H + H);
        Zone::new(move |t| if t >= spring && t < autumn { 7200 } else { 3600 })
    }

    #[test]
    fn a_time_on_a_day() {
        let z = berlin();
        let utc = |d: i64, h: f64| (d as u64) * 24 * H + (h * H as f64) as u64;
        assert_eq!(moment(&z, day(2026, 1, 10), 9 * 60), utc(day(2026, 1, 10), 8.));
        assert_eq!(moment(&z, day(2026, 7, 10), 9 * 60), utc(day(2026, 7, 10), 7.));
        // The day it changes, on both sides of it.
        assert_eq!(moment(&z, day(2026, 3, 29), 60), utc(day(2026, 3, 29), 0.));
        assert_eq!(moment(&z, day(2026, 3, 29), 4 * 60), utc(day(2026, 3, 29), 2.));
        assert_eq!(moment(&z, day(2026, 3, 28), 1440), utc(day(2026, 3, 28), 23.), "midnight, as the day's end");
        // 2:30 is skipped: when the clocks go from 2:00 to 3:00.
        assert_eq!(moment(&z, day(2026, 3, 29), 150), utc(day(2026, 3, 29), 1.));
        // 2:30 comes twice: the first.
        assert_eq!(moment(&z, day(2026, 10, 25), 150), utc(day(2026, 10, 25), 0.5));
        assert_eq!(moment(&z, day(2026, 10, 25), 180), utc(day(2026, 10, 25), 2.));
        // West of Greenwich, and a quarter of an hour's zone.
        assert_eq!(moment(&Zone::fixed(-8 * 3600), day(2026, 1, 10), 20 * 60), utc(day(2026, 1, 11), 4.));
        assert_eq!(moment(&Zone::fixed(20_700), day(2026, 1, 10), 0), utc(day(2026, 1, 9), 18.25));
    }

    /// The system's own answers something a clock could have, and goes with
    /// what `date` says of now.
    #[cfg(unix)]
    #[test]
    fn the_systems_own() {
        let now = crate::ids::now_ms();
        let said = std::process::Command::new("date").arg("+%z").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap();
        let n: i32 = said.parse().expect("like +0100");
        assert_eq!(Zone::default().offset(now), (n / 100) * 3600 + (n % 100) * 60, "{said}");
    }
}
