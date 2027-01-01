//! How big a computer's window draws what's in it (docs/design/zoom.md): the
//! steps ⌘+ and ⌘− go through, Discord's, and the words. The app only
//! applies it. The phones have none: they follow the system's text size.

use crate::lang::Word;
use crate::{tr, word};

/// In percent of actual size, smallest first.
pub const STEPS: [u16; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

pub const ACTUAL_SIZE: u16 = 100;

/// What a key or a menu's item does to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    In,
    Out,
    Actual,
}

impl Turn {
    pub const ALL: [Turn; 3] = [Turn::In, Turn::Out, Turn::Actual];

    /// The step it goes to from `now`: the next one, and at the last one
    /// it stays there.
    pub fn from(self, now: u16) -> u16 {
        match self {
            Turn::In => STEPS.into_iter().find(|s| *s > now).unwrap_or(STEPS[STEPS.len() - 1]),
            Turn::Out => STEPS.into_iter().rev().find(|s| *s < now).unwrap_or(STEPS[0]),
            Turn::Actual => ACTUAL_SIZE,
        }
    }

    /// The View menu's items, in the words Mac apps use.
    pub fn label(self) -> &'static str {
        match self {
            Turn::In => tr!("Zoom In"),
            Turn::Out => tr!("Zoom Out"),
            Turn::Actual => tr!("Actual Size"),
        }
    }
}

/// The step for a kept value, which another version (or a person) may have
/// written: the nearest one, and of two as near the one nearer actual size.
/// Actual size for what's no number.
pub fn nearest(percent: f64) -> u16 {
    if percent.is_nan() {
        return ACTUAL_SIZE;
    }
    let far = |s: u16| (f64::from(s) - percent.clamp(0., 1e6)).abs();
    let from_actual = |s: u16| s.abs_diff(ACTUAL_SIZE);
    STEPS.into_iter().min_by(|a, b| far(*a).total_cmp(&far(*b)).then(from_actual(*a).cmp(&from_actual(*b)))).unwrap_or(ACTUAL_SIZE)
}

/// How many times its size everything is drawn.
pub fn factor(percent: u16) -> f32 {
    f32::from(percent) / 100.
}

/// "125%": the choice in Settings, and the note over the window as it
/// changes.
pub fn label(percent: u16) -> String {
    format!("{percent}%")
}

/// What a screen reader says as it changes.
pub fn spoken(percent: u16) -> String {
    tr!("Zoom {percent}", percent = label(percent))
}

/// Settings, under Appearance.
pub const TITLE: Word = word!("Zoom level");
pub const ABOUT: Word = word!("How big everything in the window is. Only on this computer.");

/// The shortcut list's two lines.
pub const SHORTCUT: Word = word!("Make everything bigger or smaller");
pub const SHORTCUT_ACTUAL: Word = word!("Everything at its actual size");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_and_out_go_through_every_step_and_stop_at_the_ends() {
        let go = |turn: Turn, from: u16| {
            let mut at = vec![from];
            for _ in 0..STEPS.len() + 2 {
                at.push(turn.from(at[at.len() - 1]));
            }
            at.dedup();
            at
        };
        let mut down = STEPS;
        down.reverse();
        assert_eq!(go(Turn::In, 50), STEPS);
        assert_eq!(go(Turn::Out, 200), down);
        assert_eq!((Turn::In.from(200), Turn::Out.from(50)), (200, 50));
        assert!(STEPS.is_sorted_by(|a, b| a < b) && STEPS.contains(&ACTUAL_SIZE));
        assert!(STEPS.iter().all(|s| Turn::Actual.from(*s) == 100));
        // Discord's own.
        assert_eq!(STEPS, [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200]);
    }

    #[test]
    fn between_steps_goes_to_the_next_one_that_way() {
        assert_eq!((Turn::In.from(120), Turn::Out.from(120)), (125, 110));
        assert_eq!((Turn::In.from(10), Turn::Out.from(10)), (50, 50));
        assert_eq!((Turn::In.from(900), Turn::Out.from(900)), (200, 200));
    }

    #[test]
    fn a_kept_value_is_the_nearest_step() {
        assert!(STEPS.iter().all(|s| nearest(f64::from(*s)) == *s));
        assert_eq!([130., 140., 60., 98.6].map(nearest), [125, 150, 67, 100]);
        // As near to both: towards actual size.
        assert_eq!([105., 95., 137.5, 58.5].map(nearest), [100, 100, 125, 67]);
        assert_eq!([0., -5., 1e300, f64::INFINITY, f64::NEG_INFINITY].map(nearest), [50, 50, 200, 200, 50]);
        assert_eq!(nearest(f64::NAN), 100);
    }

    #[test]
    fn the_words() {
        assert_eq!((label(125), spoken(67)), ("125%".into(), "Zoom 67%".into()));
        assert_eq!(Turn::ALL.map(Turn::label), ["Zoom In", "Zoom Out", "Actual Size"]);
        assert_eq!((factor(100), factor(125), factor(50)), (1., 1.25, 0.5));
    }
}
