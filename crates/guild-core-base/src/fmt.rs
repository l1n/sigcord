//! Numbers and short words both apps show the same way: sizes, clocks,
//! durations, an avatar's colour and letters, presence. Pure, so the
//! desktop calls them directly and the phone through `sg_pure`, and each
//! has golden vectors (crates/guild-core/tests/vectors/; see
//! docs/design/shared-logic.md). Times of day and dates are in `when`.

use crate::lang::tenths;
use crate::{tr, tr_n};

/// A size as people read it: "820 B", "2.1 KB", "15 KB", "3.4 MB".
///
/// Counted in thousands, as Finder, the iPhone's Files and Android's
/// (since 8.0) count them, so a file reads the same size here as where it
/// was picked. A decimal only under 10, so there are always two or three
/// figures and never a "15.0 MB"; and none when it's ".0".
pub fn size_text(bytes: u64) -> String {
    let b = u128::from(bytes);
    if b < 1000 {
        return tr!("{b} B");
    }
    let mut unit: u128 = 1000;
    for u in 0.. {
        let t = (b * 10 + unit / 2) / unit;
        let whole = (b + unit / 2) / unit;
        // Rounding up to 1000 of these is 1 of the next.
        if whole < 1000 || u == PB {
            let n = if t < 100 && t % 10 != 0 { tenths(t) } else { whole.to_string() };
            return match u {
                0 => tr!("{n} KB"),
                1 => tr!("{n} MB"),
                2 => tr!("{n} GB"),
                3 => tr!("{n} TB"),
                _ => tr!("{n} PB"),
            };
        }
        unit *= 1000;
    }
    unreachable!("the last unit always answers")
}

/// The last of its units, counted from KB.
const PB: i32 = 4;

/// "0:07", "1:15", "1:02:03": a length, or how far into one: a video, a
/// voice message, a call's timer. To the nearest second, as Signal's
/// posters show a video's length.
pub fn clock(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A week, a day, an hour, a minute and a second.
const UNITS: [u64; 5] = [604_800, 86_400, 3_600, 60, 1];

/// The two largest parts of `secs`, as (count, unit index).
fn parts(secs: u64) -> Vec<(u64, usize)> {
    // A whole number of its largest unit is said as one: "5m", not "300s".
    let mut out = vec![];
    let mut left = secs;
    for (i, n) in UNITS.iter().enumerate() {
        if left >= *n {
            out.push((left / n, i));
            left %= n;
        }
        if out.len() == 2 || left == 0 {
            break;
        }
    }
    out
}

/// "5m": `n` of the unit `i`, short.
fn short_part((n, i): (u64, usize)) -> String {
    match i {
        0 => tr!("{n}w", in "weeks, short: 2w"),
        1 => tr!("{n}d", in "days, short: 3d"),
        2 => tr!("{n}h", in "hours, short: 8h"),
        3 => tr!("{n}m", in "minutes, short: 5m"),
        _ => tr!("{n}s", in "seconds, short: 30s"),
    }
}

/// "5 minutes".
fn long_part((n, i): (u64, usize)) -> String {
    match i {
        0 => tr_n!(n, "1 week", "{n} weeks"),
        1 => tr_n!(n, "1 day", "{n} days"),
        2 => tr_n!(n, "1 hour", "{n} hours"),
        3 => tr_n!(n, "1 minute", "{n} minutes"),
        _ => tr_n!(n, "1 second", "{n} seconds"),
    }
}

/// The parts of a length of time as one: none of them is no seconds.
fn both(secs: u64, part: fn((u64, usize)) -> String) -> String {
    match parts(secs)[..] {
        [] => part((0, UNITS.len() - 1)),
        [one] => part(one),
        [a, b, ..] => tr!("{longer} {shorter}", in "a length of time in two parts: 1m 30s, 1 hour 5 minutes", longer = part(a), shorter = part(b)),
    }
}

/// "30s", "5m", "1m 30s", "8h", "1d", "1w": a duration, short (a
/// disappearing timer, Signal's way; how long slowmode holds you). The two
/// largest parts; "0s" for none.
pub fn short_duration(secs: u64) -> String {
    both(secs, short_part)
}

/// "1 week", "8 hours", "1 minute 30 seconds": a duration in words
/// (tooltips, settings, menus). The two largest parts.
pub fn long_duration(secs: u64) -> String {
    both(secs, long_part)
}

/// "now", "45s", "5m", "2h", "3d", "1w": what's left, in its largest unit
/// only, for a label that ticks (a disappearing message's countdown).
pub fn countdown(secs: u64) -> String {
    match parts(secs).first() {
        None => tr!("now", in "a countdown that's over").into(),
        Some(p) => short_part(*p),
    }
}

/// A disappearing message's tooltip: how long it has left once its timer
/// runs (`expires_at`, ms), or how long it will have once seen
/// (`expires_in`, seconds). "Seen", as Signal says it.
pub fn expiry_tip(expires_at: Option<u64>, expires_in: Option<u32>, now_ms: u64) -> String {
    match (expires_at, expires_in) {
        (Some(at), _) => match at.saturating_sub(now_ms) / 1000 {
            0 => tr!("Disappearing now").into(),
            left => tr!("Disappears in {time}", time = short_duration(left)),
        },
        (None, Some(secs)) => tr!("Disappears {time} after it's seen", time = long_duration(u64::from(secs))),
        (None, None) => String::new(),
    }
}

/// How many colours [`avatar_index`] picks from. The colours themselves
/// are the theme's (`AVATAR_COLORS` in the desktop's theme.rs and
/// `avatarColors` in the phone's theme.dart, checked alike).
pub const AVATAR_COLORS: usize = 6;

/// Which of the avatar colours someone gets when they have no picture or
/// role colour, from a seed that stays theirs (their ACI): the same on
/// every device.
pub fn avatar_index(seed: &str) -> usize {
    let h = seed.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
    h as usize % AVATAR_COLORS
}

/// The letters on an avatar with no picture: the first letter or digit of
/// each of the first two words that have one ("Ada Lovelace" is "AL",
/// "Ada (on call)" "AO", "😀 Party" "P"); else the emoji a name starts
/// with ("🦉"); else "?" (people Signal knows only by number have no name).
pub fn initials(name: &str) -> String {
    let letters: String = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase();
    if !letters.is_empty() {
        return letters;
    }
    use unicode_segmentation::UnicodeSegmentation;
    match name.trim().graphemes(true).next() {
        Some(g) if crate::emoji::is_emoji_grapheme(g) => g.to_string(),
        _ => "?".into(),
    }
}

/// A presence state's name ("online", "idle", "dnd", "offline"), as
/// Discord says it: our own "offline" is "Invisible" (we chose to look
/// offline); someone else's, "Offline". Empty for no state.
pub fn presence_label(state: &str, me: bool) -> &'static str {
    match state {
        "online" => tr!("Online"),
        "idle" => tr!("Idle"),
        "dnd" => tr!("Do Not Disturb"),
        "offline" if me => tr!("Invisible"),
        "offline" => tr!("Offline"),
        _ => "",
    }
}

/// Its parts as one line, the empty ones left out. The apps' "·" between
/// parts is read out as "middle dot".
pub fn spoken_line(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().map(|p| p.replace(" · ", ", ")).filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In another language each is one whole phrase, nothing of it bare.
    #[test]
    fn made_up() {
        use crate::lang;
        lang::with(lang::MADE_UP, || {
            let all = [size_text(2_100), size_text(820), short_duration(90), long_duration(90), long_duration(604_800), countdown(0), countdown(300), expiry_tip(Some(400_000), None, 1_000), expiry_tip(None, Some(3_600), 0), presence_label("dnd", false).into(), presence_label("offline", true).into()];
            for s in &all {
                assert!(s.starts_with('[') && s.ends_with(']'), "{s}");
            }
            // Counted by this language's own rule, whatever English has.
            assert_ne!(long_duration(1), long_duration(2));
            assert_eq!(clock(62_003), "1:02");
        });
        assert_eq!(lang::with(lang::MADE_UP, || lang::english(|| size_text(2_100))), "2.1 KB");
    }

    #[test]
    fn sizes() {
        for (b, s) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1 KB"),
            (1536, "1.5 KB"),
            (2100, "2.1 KB"),
            (9_949, "9.9 KB"),
            (9_950, "10 KB"),
            (15_000, "15 KB"),
            (999_499, "999 KB"),
            (999_500, "1 MB"),
            (1_200_000, "1.2 MB"),
            (15_000_000, "15 MB"),
            (2_500_000_000, "2.5 GB"),
            (u64::MAX, "18447 PB"),
        ] {
            assert_eq!(size_text(b), s, "{b}");
        }
    }

    #[test]
    fn clocks() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(4_600), "0:05", "to the nearest second");
        assert_eq!(clock(75_000), "1:15");
        assert_eq!(clock(3_700_000), "1:01:40");
    }

    #[test]
    fn durations() {
        for (s, short, long) in [
            (0, "0s", "0 seconds"),
            (1, "1s", "1 second"),
            (30, "30s", "30 seconds"),
            (90, "1m 30s", "1 minute 30 seconds"),
            (300, "5m", "5 minutes"),
            (3_601, "1h 1s", "1 hour 1 second"),
            (5_400, "1h 30m", "1 hour 30 minutes"),
            (8 * 3_600, "8h", "8 hours"),
            (90_000, "1d 1h", "1 day 1 hour"),
            (604_800, "1w", "1 week"),
            (4 * 604_800, "4w", "4 weeks"),
            (604_800 + 59, "1w 59s", "1 week 59 seconds"),
        ] {
            assert_eq!(short_duration(s), short, "{s}");
            assert_eq!(long_duration(s), long, "{s}");
        }
        assert_eq!(countdown(0), "now");
        assert_eq!(countdown(45), "45s");
        assert_eq!(countdown(359), "5m");
        assert_eq!(countdown(90_000), "1d");
        assert_eq!(expiry_tip(None, Some(3600), 0), "Disappears 1 hour after it's seen");
        assert_eq!(expiry_tip(Some(1_000), Some(3600), 1_500), "Disappearing now");
        assert_eq!(expiry_tip(Some(91_000), None, 500), "Disappears in 1m 30s");
        assert_eq!(expiry_tip(None, None, 0), "");
    }

    #[test]
    fn avatars() {
        assert_eq!(avatar_index(""), 0);
        assert_eq!(avatar_index("Bob"), 5);
        assert_eq!(avatar_index("Zoë"), 3, "UTF-8 bytes, so the phone and desktop agree");
        assert_eq!(initials("Ada Lovelace"), "AL");
        assert_eq!(initials("ada"), "A");
        assert_eq!(initials("(Ada)"), "A");
        assert_eq!(initials("Ada (on call)"), "AO");
        assert_eq!(initials("😀 Party"), "P");
        assert_eq!(initials("🦉"), "🦉");
        assert_eq!(initials("  "), "?");
        assert_eq!(initials("(…)"), "?");
    }

    #[test]
    fn presence() {
        assert_eq!(presence_label("offline", true), "Invisible");
        assert_eq!(presence_label("offline", false), "Offline");
        assert_eq!(presence_label("dnd", false), "Do Not Disturb");
        assert_eq!(presence_label("", false), "");
    }
}
