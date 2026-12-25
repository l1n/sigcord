//! What clicking one of a message's reaction chips does. Whether we may is
//! core's: the message's `actions.can_react` (DESIGN.md, The message
//! view). A timeout holds taking ours back as well as adding, and core
//! refuses both, so a chip we can't use does nothing, as on the phone.

use guild_core::views::ReactionView;

/// A chip's click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChipClick {
    /// Add ours (true) or take it back (false).
    Toggle(bool),
    /// Take back our super reaction: the only one of ours on this chip.
    TakeBackSuper,
}

/// What clicking `r` does, if anything, where the message allows
/// reacting or not (`can_react`).
pub(super) fn chip_click(r: &ReactionView, can_react: bool) -> Option<ChipClick> {
    if !can_react {
        return None;
    }
    Some(if r.me_burst && !r.me { ChipClick::TakeBackSuper } else { ChipClick::Toggle(!r.me) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip(me: bool, me_burst: bool) -> ReactionView {
        ReactionView {
            emoji: guild_core::ReactionEmoji::Unicode("👍".into()),
            label: "👍".into(),
            custom: None,
            twemoji: vec![],
            fallback: "👍".into(),
            count: 1,
            me,
            users: vec![],
            people: vec![],
            burst_count: u32::from(me_burst),
            me_burst,
            burst_users: vec![],
            burst_people: vec![],
        }
    }

    #[test]
    fn a_chip_does_nothing_where_we_may_not_react() {
        // Timed out: not even taking ours back (core refuses that too).
        for (me, burst) in [(true, false), (false, true), (false, false), (true, true)] {
            assert_eq!(chip_click(&chip(me, burst), false), None, "me {me}, super {burst}");
        }
    }

    #[test]
    fn a_chip_adds_ours_or_takes_it_back() {
        assert_eq!(chip_click(&chip(false, false), true), Some(ChipClick::Toggle(true)));
        assert_eq!(chip_click(&chip(true, false), true), Some(ChipClick::Toggle(false)));
        assert_eq!(chip_click(&chip(true, true), true), Some(ChipClick::Toggle(false)));
        assert_eq!(chip_click(&chip(false, true), true), Some(ChipClick::TakeBackSuper));
    }
}
