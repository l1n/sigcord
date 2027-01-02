//! Times as this computer shows them: core's words (guild_core::when), with
//! the UTC offset the time zone had at each moment, and the clock the
//! person chose (12- or 24-hour: System Settings on a Mac, the locale on
//! Linux, Region settings on Windows). The offset is asked per
//! moment, not once a run, so a July message read in December keeps its
//! summer hour, and times stay right across a daylight-saving change.

use chrono::{Local as Tz, Offset, TimeZone};
use guild_core::when::{self, Local};

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Here, for what core works out with no app to ask (a notification
/// profile's schedule). C's clock, core's own way, can't say on Windows or
/// in a browser.
pub fn zone() -> guild_core::local_clock::Zone {
    guild_core::local_clock::Zone::new(offset_at)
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

/// Linux: the time format of the person's locale (LC_TIME, else LANG):
/// "%r" or "%I…%p" is a 12-hour clock, "%T" or "%H:%M" a 24-hour one. A
/// locale of its own (newlocale), so the process's stays as it is.
#[cfg(target_os = "linux")]
fn ask_clock24() -> bool {
    // SAFETY: newlocale reads the environment's locale names; the format
    // string it gives is read before the locale is freed.
    unsafe {
        let loc = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if loc.is_null() {
            return false;
        }
        let fmt = libc::nl_langinfo_l(libc::T_FMT, loc);
        let on = !fmt.is_null() && clock24_format(&std::ffi::CStr::from_ptr(fmt).to_string_lossy());
        libc::freelocale(loc);
        on
    }
}

/// Whether a strftime time format is a 24-hour clock.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn clock24_format(fmt: &str) -> bool {
    !(fmt.contains("%r") || fmt.contains("%I") || fmt.contains("%l") || fmt.contains("%p") || fmt.contains("%P"))
}

/// Windows: the person's time format (Region settings), "h:mm tt" on a
/// 12-hour clock, "HH:mm" on a 24-hour one.
#[cfg(windows)]
fn ask_clock24() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, len: i32) -> i32;
    }
    const LOCALE_STIMEFORMAT: u32 = 0x1003;
    let mut buf = [0u16; 80];
    // SAFETY: the user's default locale (null) and a buffer of the length given.
    let n = unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_STIMEFORMAT, buf.as_mut_ptr(), buf.len() as i32) };
    n > 0 && String::from_utf16_lossy(&buf[..n as usize]).contains('H')
}

/// A browser: how its language writes one in the afternoon.
#[cfg(target_arch = "wasm32")]
fn ask_clock24() -> bool {
    let language = web_sys::window().and_then(|w| w.navigator().language()).unwrap_or_else(|| "en".into());
    let one = js_sys::Date::new_with_year_month_day_hr(2026, 0, 1, 13);
    one.to_locale_time_string(&language).as_string().is_some_and(|t| t.contains("13"))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows, target_arch = "wasm32")))]
fn ask_clock24() -> bool {
    false
}

/// "2:05 PM" (a grouped message's hover time).
pub fn time_of_day(ms: u64) -> String {
    when::time_of_day(local(ms), clock24())
}

/// "December", "December 2025": over a month's photos.
pub fn month_label(ms: u64) -> String {
    when::month_label(local(ms), local(now_ms()))
}

/// "Today at 2:05 PM", "Yesterday at …", "Mon, Dec 15 at …".
pub fn when_label(ms: u64) -> String {
    when::when_label(local(ms), local(now_ms()), clock24())
}

/// "Until …": under a time out in the audit log.
pub fn audit_until(until: u64) -> String {
    guild_core::admin_view::audit_until(local(until), local(now_ms()), clock24())
}

/// "Timed out until …" for a timeout ending at `until`, or None once it's
/// over: core's words and check (`menu_words::timed_out_line`).
pub fn timed_out_line(until: u64) -> Option<String> {
    guild_core::menu_words::timed_out_line(local(until), local(now_ms()), clock24())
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

    #[test]
    fn locale_clocks() {
        // glibc's en_US, de_DE, C and en_GB time formats.
        assert!(!clock24_format("%r"));
        assert!(!clock24_format("%I:%M:%S %p"));
        assert!(clock24_format("%T"));
        assert!(clock24_format("%H:%M:%S"));
    }
}
