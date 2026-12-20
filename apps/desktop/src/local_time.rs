//! Times as this Mac shows them: core's words (guild_core::when), with the
//! UTC offset the time zone had at each moment, and the clock the person
//! chose (12- or 24-hour, System Settings). The offset is asked per
//! moment, not once a run, so a July message read in December keeps its
//! summer hour, and times stay right across a daylight-saving change.

use chrono::{Local as Tz, Offset, TimeZone};
use guild_core::when::{self, Local};

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The local UTC offset (seconds east) at `ms`.
pub fn offset_at(ms: u64) -> i32 {
    Tz.timestamp_millis_opt(ms as i64).single().map_or(0, |t| t.offset().fix().local_minus_utc())
}

/// `ms`, with where we are then.
pub fn local(ms: u64) -> Local {
    Local::new(ms, offset_at(ms))
}

/// Local midnight-based seconds (days * 86400 + seconds into the day) to
/// UTC milliseconds, with the offset that local time has (DST included).
pub fn utc_of_local(local_secs: i64) -> Option<u64> {
    // The offset now is a guess; the offset at the guess is the answer
    // (one more step settles a guess on the other side of a change).
    let mut off = offset_at(now_ms());
    for _ in 0..2 {
        let guess = u64::try_from((local_secs - i64::from(off)) * 1000).ok()?;
        off = offset_at(guess);
    }
    u64::try_from((local_secs - i64::from(off)) * 1000).ok()
}

/// Whether this Mac shows a 24-hour clock (its region, or the 24-hour
/// switch in System Settings). Asked again every few seconds, so a change
/// shows soon without asking on every label drawn.
pub fn clock24() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static ASKED: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut a = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    match *a {
        Some((at, on)) if at.elapsed() < Duration::from_secs(5) => on,
        _ => {
            let on = ask_clock24();
            *a = Some((Instant::now(), on));
            on
        }
    }
}

#[cfg(target_os = "macos")]
fn ask_clock24() -> bool {
    use objc2_foundation::{NSDateFormatter, NSLocale, NSString};
    // "j" is the region's hour: "h a" on a 12-hour clock, "HH" on a 24-hour one.
    NSDateFormatter::dateFormatFromTemplate_options_locale(&NSString::from_str("j"), 0, Some(&NSLocale::autoupdatingCurrentLocale())).is_some_and(|f| !f.to_string().contains('a'))
}

#[cfg(not(target_os = "macos"))]
fn ask_clock24() -> bool {
    false
}

/// "2:05 PM" (a grouped message's hover time).
pub fn time_of_day(ms: u64) -> String {
    when::time_of_day(local(ms), clock24())
}

/// "Today at 2:05 PM", "Yesterday at …", "Mon, Dec 15 at …".
pub fn when_label(ms: u64) -> String {
    when::when_label(local(ms), local(now_ms()), clock24())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_per_moment() {
        // Whatever zone this runs in: the offset is the zone's at that
        // moment, and local time converts back.
        let july = 1_783_180_800_000;
        let dec = 1_797_775_500_000;
        let (a, b) = (offset_at(july), offset_at(dec));
        assert!(a.abs() <= 14 * 3600 && b.abs() <= 14 * 3600);
        assert_eq!(utc_of_local((dec / 1000) as i64 + i64::from(b)), Some(dec));
        assert_eq!(utc_of_local((july / 1000) as i64 + i64::from(a)), Some(july));
    }
}
