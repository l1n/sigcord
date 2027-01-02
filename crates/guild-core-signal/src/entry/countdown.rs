//! How long a code still works, as shown and as said: the picture changes
//! every second, but a screen reader hears only when it matters.

use crate::fmt::clock;
use crate::lang::{bold, Line};
use crate::linking::codes::LIFETIME;
use crate::tr;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Left {
    /// "The code works for **1:08** more".
    pub line: Line,
    /// Of its whole life, 1 to 0, for the ring.
    pub part: f32,
    pub over: bool,
    /// For a screen reader: the same words for a good while, so a live
    /// region says it three times and not ninety.
    pub aloud: &'static str,
}

pub fn left(until: u64, now: u64) -> Left {
    let life = LIFETIME.as_millis() as u64;
    // A clock set back mustn't promise more than there can be.
    let ms = until.saturating_sub(now).min(life);
    // Up: at "0:01" there's still a second.
    let secs = ms.div_ceil(1000);
    Left {
        line: Line::marked(&tr!("The code works for {time} more", in "over a button: 1:08 is left", time = bold(&clock(secs * 1000)))),
        part: ms as f32 / life as f32,
        over: ms == 0,
        aloud: match secs {
            0 => tr!("The code has run out."),
            1..=20 => tr!("The code works for a few more seconds."),
            21..=45 => tr!("The code works for half a minute more."),
            _ => tr!("The code works for about a minute more."),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_down_and_ends() {
        let time = |l: &Left| l.line.0.iter().find(|s| s.bold).unwrap().text.clone();
        let l = left(90_000, 21_500);
        assert_eq!((time(&l).as_str(), l.over), ("1:09", false));
        assert_eq!(l.line.plain(), "The code works for 1:09 more");
        assert!((l.part - 0.761).abs() < 0.001);
        assert_eq!(time(&left(90_000, 89_999)), "0:01");
        let l = left(90_000, 90_000);
        assert_eq!((time(&l).as_str(), l.part, l.over), ("0:00", 0., true));
        // The phone's clock was put back an hour.
        assert_eq!(time(&left(3_690_000, 0)), "1:30");
    }

    #[test]
    fn a_screen_reader_hears_it_four_times_not_ninety() {
        let mut heard: Vec<&str> = (0..=90).map(|s| left(90_000, s * 1000).aloud).collect();
        heard.dedup();
        assert_eq!(heard.len(), 4, "{heard:?}");
    }
}
