//! Times and dates as people read them where they are. Pure: each moment
//! comes with the UTC offset its place had then ([`Local`]), so a July
//! message read in December keeps its summer hour, and a day's name
//! follows a daylight-saving change as it happens. The apps ask their OS
//! for the offset at each moment (the desktop through chrono, the phone
//! through Dart's DateTime), and whether it shows a 24-hour clock.
//!
//! The words are Discord's ("Today at 2:05 PM", "Yesterday at …"), with
//! the month named after that ("Mon, Dec 15 at 2:05 PM"): a named month
//! can't be misread the way 12/1 and 1/12 can.

use serde::{Deserialize, Serialize};

/// A moment, and the UTC offset (seconds east) where it's read, then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Local {
    pub ms: u64,
    pub offset: i32,
}

impl Local {
    pub fn new(ms: u64, offset: i32) -> Self {
        Local { ms, offset }
    }

    /// Seconds since 1970 on the local clock.
    fn secs(self) -> i64 {
        (self.ms / 1000) as i64 + i64::from(self.offset)
    }

    /// Days since 1970-01-01, local.
    pub fn day(self) -> i64 {
        self.secs().div_euclid(86_400)
    }

    /// Seconds into the local day.
    fn time(self) -> i64 {
        self.secs().rem_euclid(86_400)
    }

    /// (year, month, day), local.
    pub fn date(self) -> (i64, u32, u32) {
        civil(self.day())
    }
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian
/// (Howard Hinnant's civil_from_days).
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// (year, month, day) to days since 1970-01-01: [`civil`]'s inverse.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "2:05 PM", or "14:05" on a 24-hour clock.
pub fn time_of_day(at: Local, clock24: bool) -> String {
    let t = at.time();
    let (h, m) = (t / 3600, t % 3600 / 60);
    if clock24 {
        format!("{h:02}:{m:02}")
    } else {
        format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    }
}

/// "Mon, Dec 15", with the year when it isn't `now`'s ("Mon, Dec 15, 2025").
fn day_name(at: Local, now: Local) -> String {
    let (y, m, d) = at.date();
    let year = if y == now.date().0 { String::new() } else { format!(", {y}") };
    format!("{}, {} {d}{year}", DAYS[(at.day() + 4).rem_euclid(7) as usize], MONTHS[m as usize - 1])
}

/// When something was or will be: "Today at 2:05 PM", "Yesterday at …",
/// "Tomorrow at …", else "Mon, Dec 15 at 2:05 PM". A message's header,
/// a search hit, a timeout's end, an event, an invite's expiry.
pub fn when_label(at: Local, now: Local, clock24: bool) -> String {
    let t = time_of_day(at, clock24);
    match at.day() - now.day() {
        0 => format!("Today at {t}"),
        -1 => format!("Yesterday at {t}"),
        1 => format!("Tomorrow at {t}"),
        _ => format!("{} at {t}", day_name(at, now)),
    }
}

/// [`when_label`] without "Today at " for today: "until 11:00 PM", but
/// "until Tomorrow at 1:00 AM" (an event's end).
pub fn when_short(at: Local, now: Local, clock24: bool) -> String {
    if at.day() == now.day() {
        time_of_day(at, clock24)
    } else {
        when_label(at, now, clock24)
    }
}

/// Since when, mid-sentence: "10:15 PM" today, "yesterday at 10:15 PM",
/// else "Dec 13 at 10:15 PM" (", 2025" when it isn't this year).
pub fn since_label(at: Local, now: Local, clock24: bool) -> String {
    let t = time_of_day(at, clock24);
    match at.day() - now.day() {
        0 => t,
        -1 => format!("yesterday at {t}"),
        _ => {
            let (y, m, d) = at.date();
            let year = if y == now.date().0 { String::new() } else { format!(", {y}") };
            format!("{} {d}{year} at {t}", MONTHS[m as usize - 1])
        }
    }
}

/// The bar over the first unread message: "4 new messages since 10:15 PM",
/// "50+ new messages since …" when core stopped counting.
pub fn unread_bar(count: usize, more: bool, at: Local, now: Local, clock24: bool) -> String {
    let n = match (count, more) {
        (c, true) => format!("{c}+ new messages"),
        (1, false) => "1 new message".into(),
        (c, false) => format!("{c} new messages"),
    };
    format!("{n} since {}", since_label(at, now, clock24))
}

/// "20261215-191402-123", local: a file we name (a pasted picture). It
/// sorts, and two in the same second don't share a name.
pub fn file_stamp(at: Local) -> String {
    let (y, m, d) = at.date();
    let t = at.time();
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}-{:03}", t / 3600, t % 3600 / 60, t % 60, at.ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-20 14:05 UTC.
    const NOW: u64 = 1_797_775_500_000;
    const H: u64 = 3_600_000;
    const DAY: u64 = 24 * H;

    fn utc(ms: u64) -> Local {
        Local::new(ms, 0)
    }

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(utc(NOW).date(), (2026, 12, 20));
        assert_eq!(civil(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        for z in [-800_000, -1, 0, 59, 10_957, 20_807, 2_932_896] {
            let (y, m, d) = civil(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn clocks() {
        assert_eq!(time_of_day(utc(NOW), false), "2:05 PM");
        assert_eq!(time_of_day(utc(NOW), true), "14:05");
        assert_eq!(time_of_day(utc(NOW - 14 * H), false), "12:05 AM");
        assert_eq!(time_of_day(utc(NOW - 2 * H), false), "12:05 PM");
        assert_eq!(time_of_day(utc(NOW - 14 * H), true), "00:05");
        // East and west of UTC.
        assert_eq!(time_of_day(Local::new(NOW, 5 * 3600 + 1800), true), "19:35");
        assert_eq!(time_of_day(Local::new(NOW, -8 * 3600), false), "6:05 AM");
    }

    #[test]
    fn whens() {
        let now = utc(NOW);
        assert_eq!(when_label(utc(NOW - H), now, false), "Today at 1:05 PM");
        assert_eq!(when_label(utc(NOW - DAY), now, false), "Yesterday at 2:05 PM");
        assert_eq!(when_label(utc(NOW + 12 * H), now, true), "Tomorrow at 02:05");
        assert_eq!(when_label(utc(NOW - 5 * DAY), now, false), "Tue, Dec 15 at 2:05 PM");
        assert_eq!(when_label(utc(NOW - 365 * DAY), now, false), "Sat, Dec 20, 2025 at 2:05 PM");
        assert_eq!(when_short(utc(NOW + H), now, false), "3:05 PM");
        assert_eq!(when_short(utc(NOW + 12 * H), now, false), "Tomorrow at 2:05 AM");
        assert_eq!(since_label(utc(NOW - H), now, false), "1:05 PM");
        assert_eq!(since_label(utc(NOW - DAY), now, false), "yesterday at 2:05 PM");
        assert_eq!(since_label(utc(NOW - 7 * DAY), now, false), "Dec 13 at 2:05 PM");
        assert_eq!(since_label(utc(NOW - 365 * DAY), now, false), "Dec 20, 2025 at 2:05 PM");
        assert_eq!(unread_bar(4, false, utc(NOW - H), now, false), "4 new messages since 1:05 PM");
        assert_eq!(unread_bar(1, false, utc(NOW - H), now, false), "1 new message since 1:05 PM");
        assert_eq!(unread_bar(50, true, utc(NOW - H), now, false), "50+ new messages since 1:05 PM");
    }

    /// The day turns where it's read, not in UTC: 23:30 in New York is
    /// already tomorrow in UTC, and 05:00 in Tokyo is still yesterday there.
    #[test]
    fn days_are_local() {
        let ny = -5 * 3600;
        let now = Local::new(NOW, ny);
        let late = Local::new(NOW + 14 * H + 30 * 60_000, ny); // 04:35 UTC on the 21st: 23:35 on the 20th in New York
        assert_eq!(when_label(late, now, false), "Today at 11:35 PM");
        let tokyo = 9 * 3600;
        let early = NOW - 18 * H - 5 * 60_000; // 20:00 UTC on the 19th: 05:00 on the 20th there
        assert_eq!(when_label(Local::new(early, tokyo), Local::new(NOW, tokyo), true), "Today at 05:00");
        assert_eq!(when_label(utc(early), utc(NOW), true), "Yesterday at 20:00");
    }

    /// A summer message read in winter keeps its summer offset: each
    /// moment brings its own.
    #[test]
    fn daylight_saving() {
        // 2026-07-04 16:00 UTC is 12:00 EDT (-4); now is 2026-12-20 (EST, -5).
        let july = 1_783_180_800_000;
        assert_eq!(when_label(Local::new(july, -4 * 3600), Local::new(NOW, -5 * 3600), false), "Sat, Jul 4 at 12:00 PM");
        // The night the clocks go back (2026-11-01 in New York): 1:30 AM twice.
        let first = 1_793_511_000_000; // 05:30 UTC = 1:30 EDT
        let second = first + H; // 06:30 UTC = 1:30 EST
        let next_day = Local::new(second + 10 * H, -5 * 3600);
        assert_eq!(when_label(Local::new(first, -4 * 3600), next_day, false), "Today at 1:30 AM");
        assert_eq!(when_label(Local::new(second, -5 * 3600), next_day, false), "Today at 1:30 AM");
    }

    #[test]
    fn stamps() {
        assert_eq!(file_stamp(Local::new(NOW + 123, 0)), "20261220-140500-123");
        assert_eq!(file_stamp(Local::new(NOW + 123, -15 * 3600)), "20261219-230500-123");
    }
}
