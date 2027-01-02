//! Why we aren't in a channel's Signal group, once for both apps (see
//! docs/design/shared-logic.md): `ChannelView::join_note`, the tip on a
//! channel we can't open and what tapping it says. The apps wrote their
//! own: the computer's tip said "Not in this channel's Signal group yet",
//! the phone's notice "You are not in this channel's Signal group yet; an
//! admin's client adds you.", and the two said a follow that's waiting
//! with "the" and "its".

use crate::tr;

/// Why a channel can't be opened yet, or None when we're in its group:
/// it's opt-in and we may follow it (`can_follow`), we follow it and wait
/// for an admin's device (`waiting`), or we wait to be added.
pub fn join_note(joined: bool, can_follow: bool, waiting: bool) -> Option<String> {
    if joined {
        return None;
    }
    Some(
        if can_follow {
            tr!("Opt-in channel: follow it to be added to its Signal group.")
        } else if waiting {
            tr!("Following: waiting for an admin's device to add you to its Signal group.")
        } else {
            tr!("You're not in this channel's Signal group yet; an admin's device adds you.")
        }
        .into(),
    )
}

/// The view with its `join_note`, from its own fields.
pub fn with_note(mut c: crate::views::ChannelView) -> crate::views::ChannelView {
    c.join_note = join_note(c.joined, c.can_follow, c.follow_waiting);
    c
}

#[cfg(test)]
mod tests {
    use super::join_note;

    #[test]
    fn why_not_yet() {
        assert_eq!(join_note(true, true, false), None);
        assert_eq!(join_note(false, true, false).as_deref(), Some("Opt-in channel: follow it to be added to its Signal group."));
        assert_eq!(join_note(false, false, true).as_deref(), Some("Following: waiting for an admin's device to add you to its Signal group."));
        assert_eq!(join_note(false, false, false).as_deref(), Some("You're not in this channel's Signal group yet; an admin's device adds you."));
    }
}
