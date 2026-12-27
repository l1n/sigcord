//! Jump to Present and the messages kept around a jump, once for both
//! apps (see DESIGN.md, Shared logic). Both apps had the same rule, each
//! its own copy: read messages kept above the NEW line or a message jumped
//! to; when the bar shows and what it says. Discord's.

/// Read messages kept above the first unread one, and above a message
/// jumped to, so there's something to scroll up to.
pub const CONTEXT: usize = 20;

/// Within this many logical pixels of the newest counts as at the newest.
pub const AT_NEWEST: f32 = 40.;

/// How many messages to read so the one `depth` back shows with its
/// [`CONTEXT`] above it, given `limit` read now.
pub fn limit_for(depth: usize, limit: usize) -> usize {
    limit.max(depth + CONTEXT)
}

/// A list lets go of messages past this many.
pub const HELD_MOST: usize = 3 * crate::limits::MESSAGE_PAGE;

/// Which of the `count` messages a list holds, oldest first, it keeps
/// (from, to) as the one at `read` is read: all of them, up to
/// [`HELD_MOST`]; past that a page either side of it, or two on the one
/// side where the other ends. Every message held is made again at each
/// change in the chat, so scrolling up for long made each of them slower
/// (docs/design/navigation.md, Keeping your place). What's let go comes
/// back a page at a time ([`crate::Client::newer_than`]).
pub fn held(count: usize, read: usize) -> (usize, usize) {
    let page = crate::limits::MESSAGE_PAGE;
    if count <= HELD_MOST {
        return (0, count);
    }
    let from = read.saturating_sub(page).min(count - 2 * page);
    (from, from + 2 * page)
}

/// What the Jump to Present bar says, if it shows: scrolled up more than
/// a screen, or newer messages came in below. `from_newest`: how far the
/// view is from the newest message; `view`: the view's height; `unseen`:
/// messages from others that came in below.
pub fn present_label(from_newest: f32, view: f32, unseen: usize) -> Option<String> {
    if from_newest < AT_NEWEST {
        return None;
    }
    match unseen {
        0 if from_newest > view => Some("You're viewing older messages".into()),
        0 => None,
        1 => Some("1 new message".into()),
        n => Some(format!("{n} new messages")),
    }
}

/// Logical pixels kept between a notice and the composer or Jump to
/// Present's bar under it.
pub const NOTICE_GAP: f32 = 8.;

/// Where a notice floating over the bottom of the chat goes (the desktop's
/// toasts, the phone's SnackBars): how far its bottom edge sits above the
/// bottom of what it floats in. `rest`: the lowest it goes; `composer_top`:
/// how far up the composer (and whatever else sits under the messages)
/// reaches, measured the same way, where the chat has one; `bar_top`: how
/// far up Jump to Present's bar reaches, while the bar shows. Above both,
/// never over what we type or the bar's words and button: the desktop's
/// toasts had covered "Jump To Present", and the phone's SnackBars sat
/// over the composer, where Flutter puts them.
pub fn notice_bottom(rest: f32, composer_top: Option<f32>, bar_top: Option<f32>) -> f32 {
    composer_top.into_iter().chain(bar_top).map(|top| top + NOTICE_GAP).fold(rest, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_floats_above_the_bar_never_over_it() {
        assert_eq!(notice_bottom(88., None, None), 88., "no bar: where it rests");
        assert_eq!(notice_bottom(88., None, Some(118.)), 126., "just above the bar");
        assert_eq!(notice_bottom(0., None, Some(70.)), 78.);
        assert_eq!(notice_bottom(200., None, Some(118.)), 200., "already above it: stays");
    }

    #[test]
    fn a_notice_rests_above_the_composer() {
        assert_eq!(notice_bottom(0., Some(64.), None), 72., "the phone's, over no composer no more");
        assert_eq!(notice_bottom(88., Some(64.), None), 88., "the desktop's rest is above it already");
        assert_eq!(notice_bottom(88., Some(150.), None), 158., "a taller composer lifts it");
        assert_eq!(notice_bottom(0., Some(64.), Some(108.)), 116., "the bar, over the composer, wins");
    }

    #[test]
    fn the_bar_shows_a_screen_up_or_when_newer_messages_wait_below() {
        assert_eq!(present_label(0., 600., 0), None, "at the newest");
        assert_eq!(present_label(30., 600., 3), None, "near enough: they're in view");
        assert_eq!(present_label(300., 600., 0), None, "less than a screen up");
        assert_eq!(present_label(900., 600., 0).as_deref(), Some("You're viewing older messages"));
        assert_eq!(present_label(300., 600., 1).as_deref(), Some("1 new message"));
        assert_eq!(present_label(900., 600., 4).as_deref(), Some("4 new messages"));
    }

    #[test]
    fn a_list_lets_go_of_its_far_end() {
        let page = crate::limits::MESSAGE_PAGE;
        assert_eq!(held(3 * page, 0), (0, 3 * page), "room for all");
        assert_eq!(held(4 * page, page), (0, 2 * page), "read near the oldest: the newest go");
        assert_eq!(held(4 * page, 4 * page - 1), (2 * page, 4 * page), "near the newest: the oldest go");
        assert_eq!(held(9 * page, 5 * page), (4 * page, 6 * page), "between: both");
        for count in [0, 1, 3 * page + 1, 5 * page] {
            for read in [0, count / 2, count.saturating_sub(1)] {
                let (from, to) = held(count, read);
                assert!(to <= count && (count == 0 || (from..to).contains(&read)), "{count}, {read}");
                // A page to scroll before the next is needed, where there is one.
                assert!((from == 0 || read - from >= page) && (to == count || to - read >= page), "{count}, {read}");
            }
        }
    }

    #[test]
    fn a_jump_reads_far_enough() {
        assert_eq!(limit_for(5, 50), 50);
        assert_eq!(limit_for(45, 50), 65);
    }
}
