//! Home's list of chats, and a 1:1 chat's own settings (`chats::home`,
//! `dm_words` and `choices` have the rest). Of a chat's disappearing
//! messages the phone's words won, which say when they go; the computer's
//! said that it applies to both of you.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    find: Word = word!("Find or start a conversation", in "a button: with somebody on Signal"),
    direct: Word = word!("Direct messages", in "a heading, and the button on the phone that leads to them"),
    direct_heading: Heading = Heading(word!("Direct messages", in "a heading, and the button on the phone that leads to them")),
    none: Word = word!("No direct messages yet."),
    blocked: Word = word!("Blocked", in "under the name of a chat: you blocked them"),
    request: Word = word!("Message request", in "under the name of a chat: they wrote to you first, and you haven't accepted"),
    pinned: Word = word!("Pinned in Signal", in "what a pin beside a chat's name means"),
    muted: Word = word!("Muted", in "what a crossed bell beside a chat's name means"),
    options: Word = word!("Chat options", in "a button: what can be done with a chat"),
    /// What Home is called where its tree has no name.
    signal: Word = word!("Signal", in "the heading over your Signal chats that are in no server"),

    // Plain chats, hidden; and the archive.
    show_them: Word = word!("Show them", in "a button: the plain Signal chats that are hidden"),
    archived: Word = word!("Archived chats", in "a heading, and a button back from them"),
    stay_muted: Word = word!("Plain chats stay muted.", in "plain Signal chats that are shown for now, and hidden otherwise"),
    hide: Word = word!("Hide", in "a button: the plain Signal chats again"),
    plain_heading: Heading = Heading(word!("Signal chats", in "a heading in Settings")),
    plain_title: Word = word!("Hide and mute plain Signal chats"),
    plain_note: Word = word!("Direct messages and groups that aren't servers leave Home, never notify, and never count towards a badge. Only on this computer: Signal and your phone don't change.", in "under: Hide and mute plain Signal chats"),

    // A 1:1 chat.
    disappearing: Word = word!("Disappearing messages", in "a setting of a chat"),
    disappearing_heading: Heading = Heading(word!("Disappearing messages", in "a setting of a chat")),
    disappearing_note: Word = word!("New messages in this chat disappear for both of you this long after they’re seen.", in "over the times to choose from"),
    safety_view: Word = word!("View", in "a button: somebody's safety number, after it changed"),
    safety_dismiss: Word = word!("Dismiss", in "a button: the notice that somebody's safety number changed"),
    no_safety: Word = word!("No safety number yet.", in "the number two people compare to know that nobody listens in"),
    delete_note: Word = word!("Removes it and its history from this device", in "under: Delete Chat"),
    block_note: Word = word!("Nothing from them shows, in any chat", in "under: Block"),

    // Everyone we've blocked.
    blocked_title: Word = word!("Blocked", in "a heading: the people you've blocked"),
    no_blocked: Word = word!("No one is blocked. People you block can’t message or call you, and nothing from them shows."),
    blocked_note: Word = word!("Nothing from these people shows, in any chat or server.", in "over the people you've blocked"),
}

/// The timer's button over a 1:1 chat; `secs` None or 0: none is set.
pub fn disappearing_tip(secs: Option<u32>) -> String {
    match secs.filter(|s| *s > 0) {
        Some(s) => tr!("Disappearing messages: {time}", in "a button over a chat, and how long messages stay there after they're seen", time = crate::fmt::long_duration(s as u64)),
        None => WORDS.disappearing.text().into(),
    }
}

/// On the phone, under a chat's name: its timer, as short as can be.
pub fn disappearing_short(secs: u32) -> String {
    lang::facts([tr!("Disappearing", in "under a chat's name, before how long its messages stay after they're seen"), &crate::fmt::short_duration(secs as u64)])
}

pub fn slowmode_short(secs: u32) -> String {
    lang::facts([tr!("Slowmode", in "under a channel's name, before how long people wait between two messages"), &crate::fmt::short_duration(secs as u64)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((disappearing_tip(None), disappearing_tip(Some(0))), ("Disappearing messages".into(), "Disappearing messages".into()));
        assert_eq!(disappearing_tip(Some(3600)), "Disappearing messages: 1 hour");
        assert_eq!((disappearing_short(3600), slowmode_short(10)), ("Disappearing · 1h".into(), "Slowmode · 10s".into()));
        assert_eq!(WORDS.direct_heading.text(), "DIRECT MESSAGES");
    }
}
