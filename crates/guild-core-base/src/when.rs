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

use crate::lang::Word;
use crate::{tr, tr_n, word};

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

const DAYS: [Word; 7] = [
    word!("Sun", in "a weekday in a date, short"),
    word!("Mon", in "a weekday in a date, short"),
    word!("Tue", in "a weekday in a date, short"),
    word!("Wed", in "a weekday in a date, short"),
    word!("Thu", in "a weekday in a date, short"),
    word!("Fri", in "a weekday in a date, short"),
    word!("Sat", in "a weekday in a date, short"),
];
const MONTHS: [Word; 12] = [
    word!("Jan", in "a month in a date, short"),
    word!("Feb", in "a month in a date, short"),
    word!("Mar", in "a month in a date, short"),
    word!("Apr", in "a month in a date, short"),
    word!("May", in "a month in a date, short"),
    word!("Jun", in "a month in a date, short"),
    word!("Jul", in "a month in a date, short"),
    word!("Aug", in "a month in a date, short"),
    word!("Sep", in "a month in a date, short"),
    word!("Oct", in "a month in a date, short"),
    word!("Nov", in "a month in a date, short"),
    word!("Dec", in "a month in a date, short"),
];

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

static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Every label of a moment says 2:05 PM from now on: pictures of the demo
/// are compared with another run's (`demo::same_each_run`). Only the
/// words: what happens when still goes by the clock, and a time somebody
/// chose (an event's box, a schedule) stays itself.
pub fn stand_still() {
    STILL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// [`time_of_day`] of something that happened or will.
pub fn time_said(at: Local, clock24: bool) -> String {
    if STILL.load(std::sync::atomic::Ordering::Relaxed) {
        return time_of_day(Local::new((14 * 60 + 5) * 60_000, 0), clock24);
    }
    time_of_day(at, clock24)
}

/// "2:05 PM", or "14:05" on a 24-hour clock.
pub fn time_of_day(at: Local, clock24: bool) -> String {
    let t = at.time();
    let (h, m) = (t / 3600, t % 3600 / 60);
    let m = format!("{m:02}");
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    match (clock24, h < 12) {
        (true, _) => tr!("{h}:{m}", in "a time of day, on a 24-hour clock: 14:05", h = format!("{h:02}")),
        (false, true) => tr!("{h}:{m} AM", h = h12),
        (false, false) => tr!("{h}:{m} PM", h = h12),
    }
}

/// "Mon, Dec 15", with the year when it isn't `now`'s ("Mon, Dec 15, 2025").
fn day_name(at: Local, now: Local) -> String {
    let (year, m, day) = at.date();
    let (weekday, month) = (DAYS[(at.day() + 4).rem_euclid(7) as usize], MONTHS[m as usize - 1]);
    if year == now.date().0 {
        tr!("{weekday}, {month} {day}", in "a date: Mon, Dec 15")
    } else {
        tr!("{weekday}, {month} {day}, {year}", in "a date: Mon, Dec 15, 2025")
    }
}

/// When something was or will be: "Today at 2:05 PM", "Yesterday at …",
/// "Tomorrow at …", else "Mon, Dec 15 at 2:05 PM". A message's header,
/// a search hit, a timeout's end, an event, an invite's expiry.
pub fn when_label(at: Local, now: Local, clock24: bool) -> String {
    let time = time_said(at, clock24);
    match at.day() - now.day() {
        0 => tr!("Today at {time}"),
        -1 => tr!("Yesterday at {time}"),
        1 => tr!("Tomorrow at {time}"),
        _ => tr!("{date} at {time}", in "Mon, Dec 15 at 2:05 PM", date = day_name(at, now)),
    }
}

/// [`when_label`] without "Today at " for today: "until 11:00 PM", but
/// "until Tomorrow at 1:00 AM" (an event's end).
pub fn when_short(at: Local, now: Local, clock24: bool) -> String {
    if at.day() == now.day() {
        time_said(at, clock24)
    } else {
        when_label(at, now, clock24)
    }
}

/// Since when, mid-sentence: "10:15 PM" today, "yesterday at 10:15 PM",
/// else "Dec 13 at 10:15 PM" (", 2025" when it isn't this year).
pub fn since_label(at: Local, now: Local, clock24: bool) -> String {
    let time = time_said(at, clock24);
    match at.day() - now.day() {
        0 => time,
        -1 => tr!("yesterday at {time}", in "since when: 4 new messages since yesterday at 10:15 PM"),
        _ => {
            let (year, m, day) = at.date();
            let month = MONTHS[m as usize - 1];
            if year == now.date().0 {
                tr!("{month} {day} at {time}", in "since when: 4 new messages since Dec 13 at 10:15 PM")
            } else {
                tr!("{month} {day}, {year} at {time}", in "since when: 4 new messages since Dec 13, 2025 at 10:15 PM")
            }
        }
    }
}

/// Alone, a month can have another form than in a date.
const LONG_MONTHS: [Word; 12] = [
    word!("January", in "a month alone, as a heading"),
    word!("February", in "a month alone, as a heading"),
    word!("March", in "a month alone, as a heading"),
    word!("April", in "a month alone, as a heading"),
    word!("May", in "a month alone, as a heading"),
    word!("June", in "a month alone, as a heading"),
    word!("July", in "a month alone, as a heading"),
    word!("August", in "a month alone, as a heading"),
    word!("September", in "a month alone, as a heading"),
    word!("October", in "a month alone, as a heading"),
    word!("November", in "a month alone, as a heading"),
    word!("December", in "a month alone, as a heading"),
];

/// The heading over a month's photos: "December", or "December 2025" when
/// it isn't this year.
pub fn month_label(at: Local, now: Local) -> String {
    let (year, m, _) = at.date();
    if year == now.date().0 {
        LONG_MONTHS[m as usize - 1].text().into()
    } else {
        month_of_year(m, year)
    }
}

/// "December 2025"; `month` from 1.
pub fn month_of_year(month: u32, year: i64) -> String {
    let month = LONG_MONTHS[month.clamp(1, 12) as usize - 1];
    tr!("{month} {year}", in "a month as a heading: December 2025")
}

/// The bar over the first unread message: "4 new messages since 10:15 PM",
/// "50+ new messages since …" when core stopped counting.
pub fn unread_bar(count: usize, more: bool, at: Local, now: Local, clock24: bool) -> String {
    let when = since_label(at, now, clock24);
    if more {
        tr_n!(n = count, "{n}+ new messages since {when}")
    } else {
        tr_n!(n = count, "1 new message since {when}", "{n} new messages since {when}")
    }
}

/// "20261215-191402-123", local: a file we name (a pasted picture). It
/// sorts, and two in the same second don't share a name.
pub fn file_stamp(at: Local) -> String {
    let (y, m, d) = at.date();
    let t = at.time();
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}-{:03}", t / 3600, t % 3600 / 60, t % 60, at.ms % 1000)
}

/// Midnight tonight by `now`'s offset: right unless the clocks change
/// before it.
fn midnight_guess(now: Local) -> u64 {
    (((now.day() + 1) * 86_400 - i64::from(now.offset)).max(0) as u64) * 1000
}

/// The moments whose offsets [`next_midnight`] needs: midnight tonight by
/// today's offset, and the second before. The apps ask their OS for the
/// offset at each, as for any moment, and hand them back as [`Local`]s.
pub fn midnight_probes(now: Local) -> [u64; 2] {
    let m = midnight_guess(now);
    [m.saturating_sub(1000), m]
}

/// When the next local day starts: the moment the clock here reads 00:00
/// tomorrow, in ms. Today's offset was taken to hold at midnight, so on a
/// night the clocks change before it (a change at 2 AM, read just after
/// midnight; a zone that changes at midnight) "until tomorrow" was an hour
/// off. `probes` are [`midnight_probes`]' moments with their offsets;
/// without them (an older caller) today's offset is still assumed.
pub fn next_midnight(now: Local, probes: &[Local]) -> u64 {
    let guess = midnight_guess(now);
    let offset_at = |ms: u64| probes.iter().find(|p| p.ms == ms).map(|p| p.offset);
    let Some(there) = offset_at(guess) else { return guess };
    let by = |off: i32| ((((now.day() + 1) * 86_400) - i64::from(off)).max(0) as u64) * 1000;
    if there <= now.offset {
        // No change before midnight, or the clocks went back: midnight by
        // the offset it has (later than the guess, so past the change).
        return by(there);
    }
    // The clocks went forward before midnight. If they did at the guess
    // itself (a zone that changes at 24:00), midnight is skipped and the
    // day starts at the change; otherwise midnight by the new offset.
    match offset_at(guess.saturating_sub(1000)) {
        Some(before) if before == now.offset => guess,
        _ => by(there),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In another language: a whole phrase each, with the time a part of
    /// it, for a language to put where it belongs.
    #[test]
    fn made_up() {
        use crate::lang;
        const DAY: u64 = 86_400_000;
        let now = Local::new(1_797_000_000_000, 0);
        lang::with(lang::MADE_UP, || {
            for ago in [0, 1, 2, 30, 400] {
                let at = Local::new(now.ms - ago * DAY, 0);
                for clock24 in [false, true] {
                    for s in [when_label(at, now, clock24), unread_bar(3, false, at, now, clock24), unread_bar(50, true, at, now, clock24), month_label(at, now)] {
                        // "{month} {year}" has no letters of its own to mark.
                        assert!(s.starts_with('[') && s.ends_with(|c: char| c == ']' || c.is_ascii_digit()), "{s}");
                        let bare = |w: &str| w.chars().filter(|c| c.is_ascii_alphabetic()).count() > 1;
                        assert!(!s.split(' ').any(bare), "{s}");
                    }
                }
            }
            assert_eq!(time_of_day(now, true).matches('[').count(), 0);
        });
    }

    /// A zone whose offset changes from `before` to `after` at `change`
    /// (UTC ms), as an app's OS would answer.
    fn zone(change: u64, before: i32, after: i32) -> impl Fn(u64) -> Local {
        move |ms| Local::new(ms, if ms < change { before } else { after })
    }

    fn midnight_in(z: &impl Fn(u64) -> Local, now: u64) -> u64 {
        let now = z(now);
        next_midnight(now, &midnight_probes(now).map(z))
    }

    /// Across daylight-saving changes: Berlin's (at 01:00 UTC, 2 AM or
    /// 3 AM local) read just after midnight, and the evening before; and a
    /// zone that changes at 24:00 (Santiago's), where midnight is skipped.
    #[test]
    fn the_next_midnight_across_a_change() {
        const S: u64 = 1000;
        let day = |y, m, d| days_from_civil(y, m, d) as u64 * 86_400 * S;
        // Berlin springs forward: 2026-03-29 01:00 UTC, +1h to +2h.
        let berlin = zone(day(2026, 3, 29) + 3600 * S, 3600, 7200);
        // Sunday 00:30 CET: tonight's midnight is Monday 00:00 CEST, 22:00 UTC.
        let now = day(2026, 3, 28) + 23 * 3600 * S + 1800 * S;
        assert_eq!(midnight_in(&berlin, now), day(2026, 3, 29) + 22 * 3600 * S);
        assert_eq!(midnight_guess(berlin(now)), day(2026, 3, 29) + 23 * 3600 * S, "by today's offset: an hour late");
        // Saturday 20:00 CET: midnight comes before the change.
        assert_eq!(midnight_in(&berlin, day(2026, 3, 28) + 19 * 3600 * S), day(2026, 3, 28) + 23 * 3600 * S);
        // After the change, the day's own offset holds.
        assert_eq!(midnight_in(&berlin, day(2026, 3, 29) + 10 * 3600 * S), day(2026, 3, 29) + 22 * 3600 * S);

        // Berlin falls back: 2026-10-25 01:00 UTC, +2h to +1h. Sunday 00:30
        // CEST: Monday 00:00 CET is 23:00 UTC, not 22:00 (an hour early).
        let autumn = zone(day(2026, 10, 25) + 3600 * S, 7200, 3600);
        assert_eq!(midnight_in(&autumn, day(2026, 10, 24) + 22 * 3600 * S + 1800 * S), day(2026, 10, 25) + 23 * 3600 * S);
        assert_eq!(midnight_in(&autumn, day(2026, 10, 24) + 12 * 3600 * S), day(2026, 10, 24) + 22 * 3600 * S, "before: CEST's");

        // Santiago springs forward at Saturday 24:00 (-4h to -3h), 04:00
        // UTC Sunday: no 00:00 that night, so the day starts at the change
        // (01:00 by the new clock).
        let santiago = zone(day(2026, 9, 6) + 4 * 3600 * S, -4 * 3600, -3 * 3600);
        assert_eq!(midnight_in(&santiago, day(2026, 9, 6)), day(2026, 9, 6) + 4 * 3600 * S);
        // And falls back at Saturday 24:00 (-3h to -4h): midnight comes
        // once more an hour later, at 04:00 UTC.
        let back = zone(day(2026, 4, 5) + 3 * 3600 * S, -3 * 3600, -4 * 3600);
        assert_eq!(midnight_in(&back, day(2026, 4, 4) + 23 * 3600 * S), day(2026, 4, 5) + 4 * 3600 * S);

        // No probes (an older caller): today's offset, as before.
        let now = Local::new(day(2026, 3, 28) + 23 * 3600 * S + 1800 * S, 3600);
        assert_eq!(next_midnight(now, &[]), day(2026, 3, 29) + 23 * 3600 * S);
    }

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

    /// For the whole program, so it's another copy of this one that does.
    #[test]
    fn labels_stand_still_when_asked() {
        let me = std::env::current_exe().expect("this program");
        let ran = std::process::Command::new(me).args(["--ignored", "--exact", "--nocapture", "when::tests::still"]).output().expect("it runs");
        assert!(ran.status.success(), "{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    }

    #[test]
    #[ignore = "every label of this program stands still: labels_stand_still_when_asked runs it in one of its own"]
    fn still() {
        stand_still();
        let (earlier, now) = (utc(NOW - 2 * H - 7 * 60_000), utc(NOW));
        assert_eq!(when_label(earlier, now, false), "Today at 2:05 PM");
        assert_eq!(when_label(earlier, now, true), "Today at 14:05");
        assert_eq!(when_short(earlier, now, false), "2:05 PM");
        assert_eq!(when_label(utc(NOW - 20 * H), now, false), "Yesterday at 2:05 PM", "the day stays itself");
        assert_eq!(time_of_day(earlier, false), "11:58 AM", "and so does a time somebody chose");
    }
}
