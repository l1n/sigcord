//! Core's limits, together for the apps' boxes, counters and buttons (see
//! DESIGN.md, Shared logic). Core checks each where it takes the value;
//! the apps used to write the same numbers again (a profile's 26 and 140,
//! a listing's 300 and 5, a poll's 2 to 10), so a change in core would
//! have left a box allowing what core refuses. The desktop reads the
//! constants; the phone asks `sg_pure` for [`limits`]. Some only the phone
//! kept (a server's 25 rules, a nickname's 32 characters, a custom
//! status's 128), so the computer's boxes took more than the phone's;
//! and the apps paged older messages by different counts.

use serde::Serialize;

/// A poll's options: Signal's least and most.
pub const POLL_MIN_OPTIONS: usize = 2;
pub const POLL_MAX_OPTIONS: usize = 10;

/// The most tags a forum offers, as Discord allows.
pub const MAX_FORUM_TAGS: usize = 20;

/// A server's rules: at most this many.
pub const MAX_RULES: usize = 25;

/// One rule, in characters, as Discord's Rules Screening allows. Core
/// refuses a longer one only when we set the rules: a server's rules
/// that come to us longer still show (an older app or a bot wrote them).
pub const MAX_RULE_CHARS: usize = 300;

/// A server nickname, in characters, as Discord allows.
pub const MAX_NICKNAME: usize = 32;

/// A custom status's text, in characters, as Discord allows.
pub const MAX_CUSTOM_STATUS: usize = 128;

/// How many more messages scrolling to the top of a chat shows: the most
/// members share in one page of older history, so the page that comes
/// fits whole. The computer paged by 200 and the phone by 100 (yet made
/// room for 200 when it asked members).
pub const MESSAGE_PAGE: usize = crate::history::MAX_ITEMS;

/// How long to wait for older history asked of members before saying
/// that's everything (the computer waited 6 s, the phone 5).
pub const HISTORY_WAIT_SECS: u64 = 6;

/// Every limit an app's form draws.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Limits {
    /// Our profile's name and about, in characters as people see them.
    pub profile_name: usize,
    pub profile_about: usize,
    /// A report's note to the moderators.
    pub report_note: usize,
    /// GIFs per page of a search: a shorter page is the last.
    pub gif_page: u32,
    /// A Discovery listing's description and tags.
    pub listing_chars: usize,
    pub listing_tags: usize,
    /// A bot form's box with no limit of its own.
    pub form_value: usize,
    /// A webhook's name.
    pub webhook_name: usize,
    pub poll_min_options: usize,
    pub poll_max_options: usize,
    pub forum_tags: usize,
    pub onboarding_questions: usize,
    pub onboarding_options: usize,
    pub rules: usize,
    /// One rule's characters.
    pub rule_chars: usize,
    pub nickname: usize,
    pub custom_status: usize,
    /// Older messages: how many a page is, and how long to wait for
    /// members' (seconds).
    pub message_page: usize,
    pub history_wait_secs: u64,
    /// A video fetched for its poster without asking, up to this many bytes.
    pub auto_fetch: u64,
    /// Starting a group chat's call rings up to this many members.
    pub ring_members: usize,
    /// Quick reactions until the account has its own.
    pub quick_reactions: Vec<&'static str>,
}

pub fn limits() -> Limits {
    Limits {
        profile_name: crate::my_profile::NAME_MAX_CHARS,
        profile_about: crate::my_profile::ABOUT_MAX_CHARS,
        report_note: crate::report::MAX_NOTE,
        gif_page: crate::gifsearch::LIMIT,
        listing_chars: crate::manifest::MAX_LISTING,
        listing_tags: crate::manifest::MAX_LISTING_TAGS,
        form_value: crate::modal::MAX_VALUE,
        webhook_name: crate::webhook::MAX_NAME,
        poll_min_options: POLL_MIN_OPTIONS,
        poll_max_options: POLL_MAX_OPTIONS,
        forum_tags: MAX_FORUM_TAGS,
        onboarding_questions: crate::manifest::ONBOARDING_MAX_QUESTIONS,
        onboarding_options: crate::manifest::ONBOARDING_MAX_OPTIONS,
        rules: MAX_RULES,
        rule_chars: MAX_RULE_CHARS,
        nickname: MAX_NICKNAME,
        custom_status: MAX_CUSTOM_STATUS,
        message_page: MESSAGE_PAGE,
        history_wait_secs: HISTORY_WAIT_SECS,
        auto_fetch: crate::media::AUTO_FETCH_BYTES,
        ring_members: crate::calls::RING_MAX_MEMBERS,
        quick_reactions: crate::emoji_use::DEFAULT_REACTIONS.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_core_checks() {
        let l = limits();
        assert_eq!((l.profile_name, l.profile_about, l.report_note, l.gif_page), (26, 140, 500, 24));
        assert_eq!((l.listing_chars, l.listing_tags, l.form_value, l.webhook_name), (300, 5, 4000, 80));
        assert_eq!((l.poll_min_options, l.poll_max_options, l.forum_tags), (2, 10, 20));
        assert_eq!((l.onboarding_questions, l.onboarding_options), (15, 50));
        assert_eq!((l.rules, l.rule_chars, l.nickname, l.custom_status), (25, 300, 32, 128));
        assert_eq!((l.message_page, l.history_wait_secs), (200, 6));
        assert_eq!((l.auto_fetch, l.ring_members), (25 << 20, 16));
        assert!(!crate::calls::rings_members(1) && crate::calls::rings_members(2) && crate::calls::rings_members(16) && !crate::calls::rings_members(17));
        assert_eq!(l.quick_reactions.len(), 6);
    }
}
