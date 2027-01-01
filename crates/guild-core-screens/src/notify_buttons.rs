//! A chat notification's buttons, on every system's notifications (see
//! docs/design/notifications.md). Each app named them itself: Android's and
//! iOS's said "Mark read", the Mac's own center "Mark as Read", the other
//! desktops' "Mark As Read". The menus' Mark As Read is Discord's
//! (`app_words`), so the button is too. Reply, Send and the reply box's
//! "Message" all apps already agreed on.
//!
//! The phones' native code registers these before Dart runs (iOS's
//! categories at launch), so it asks core itself: Swift through `sg_pure`,
//! Kotlin through its JNI door (guild-ffi's notify_buttons.rs).
//!
//! The desktops' notifications (macOS, Linux, Windows) take their buttons
//! in this order, and what a press asks for, from [`chat`] and [`press`].

use crate::notify_fold::tag_chat;
use crate::lang::Word;
use crate::word;
use serde::Serialize;

/// Reply, typed in the notification.
pub const REPLY: Word = word!("Reply");
/// The typed reply's send button.
pub const SEND: Word = word!("Send");
/// The reply box's placeholder.
pub const REPLY_PLACEHOLDER: Word = word!("Message", in "an empty box to type a message in");
/// A click on the notification itself, where a desktop lists it with the
/// buttons (some of Linux's do).
pub const OPEN: Word = word!("Open", in "a button: opens what the notification is about");

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Buttons {
    pub mark_read: &'static str,
    pub reply: &'static str,
    pub send: &'static str,
    pub reply_placeholder: &'static str,
}

pub fn buttons() -> Buttons {
    Buttons { mark_read: crate::app_words::MARK_READ.text(), reply: REPLY.text(), send: SEND.text(), reply_placeholder: REPLY_PLACEHOLDER.text() }
}

/// What Android's own settings call the channels messages and reactions
/// come in (Notify.kt).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Channels {
    pub messages: Word,
    pub messages_about: Word,
    pub reactions: Word,
}

pub fn channels() -> Channels {
    Channels { messages: word!("Messages"), messages_about: word!("New messages and mentions"), reactions: word!("Reactions to your messages") }
}

/// The buttons' ids, as a desktop's system hands them back.
pub const MARK_READ_ID: &str = "read";
pub const REPLY_ID: &str = "reply";

/// A chat's buttons, in order (their ids and words): Mark As Read, then
/// Reply where we can post.
pub fn chat(reply: bool) -> Vec<(&'static str, &'static str)> {
    let b = buttons();
    let mut v = vec![(MARK_READ_ID, b.mark_read)];
    if reply {
        v.push((REPLY_ID, b.reply));
    }
    v
}

/// What a press on a desktop's notification asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// The notification itself: open what it's about.
    Open(String),
    /// Mark As Read on a chat's: read it, without bringing the app up.
    MarkRead(String),
    /// Reply on a chat's, with nothing typed: open it, ready to type.
    Reply(String),
    /// A reply typed in a chat's: send it there, without bringing the app
    /// up.
    Send { group: String, text: String },
}

/// `tag` is the notification's, core's: its chat's is the chat's group, a
/// failed reply's names the chat too (`notify_fold::tag_chat` reads it);
/// `action` the button, if one was pressed; `typed` what was typed in
/// Reply's field.
pub fn press(tag: &str, action: Option<&str>, typed: Option<String>) -> Press {
    match (action, tag_chat(tag)) {
        (Some(MARK_READ_ID), Some(chat)) => Press::MarkRead(chat.to_string()),
        (Some(REPLY_ID), Some(chat)) => match typed {
            Some(text) if !text.trim().is_empty() => Press::Send { group: chat.to_string(), text },
            _ => Press::Reply(chat.to_string()),
        },
        _ => Press::Open(tag.to_string()),
    }
}

/// A notification's title or body for a system that doesn't cut it itself:
/// Windows refuses a toast over 5 KB, and some Linux servers draw all of
/// it. Control characters go too (other people write this, and neither
/// D-Bus nor XML can carry some of them); line breaks stay.
pub fn fit(text: &str, max_chars: usize) -> String {
    let clean = || text.chars().filter(|c| matches!(c, '\n' | '\t') || !(c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}')));
    if clean().nth(max_chars).is_none() {
        return clean().collect();
    }
    let mut cut: String = clean().take(max_chars.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chats_buttons_in_order() {
        assert_eq!(chat(true), [("read", "Mark As Read"), ("reply", "Reply")]);
        assert_eq!(chat(false), [("read", "Mark As Read")]);
    }

    #[test]
    fn presses_read_reply_send_or_open() {
        assert_eq!(press("g1", None, None), Press::Open("g1".into()));
        assert_eq!(press("g1", Some(MARK_READ_ID), None), Press::MarkRead("g1".into()));
        assert_eq!(press("g1", Some(REPLY_ID), None), Press::Reply("g1".into()));
        assert_eq!(press("g1", Some(REPLY_ID), Some(" \n".into())), Press::Reply("g1".into()), "nothing typed");
        assert_eq!(press("g1", Some(REPLY_ID), Some("on my way".into())), Press::Send { group: "g1".into(), text: "on my way".into() });
        // Only a chat's (or its failed reply's) has buttons.
        assert_eq!(press("reply-failed:g1", Some(MARK_READ_ID), None), Press::MarkRead("g1".into()));
        assert_eq!(press("summary", Some(MARK_READ_ID), None), Press::Open("summary".into()));
        assert_eq!(press("event:e1", Some(REPLY_ID), Some("hi".into())), Press::Open("event:e1".into()));
    }

    #[test]
    fn text_a_system_can_carry() {
        assert_eq!(fit("Ada: hi\nthere 👋", 50), "Ada: hi\nthere 👋");
        assert_eq!(fit("a\0b\u{1b}[31mc\u{FFFF}", 50), "ab[31mc");
        assert_eq!(fit("one two three", 9), "one two…");
        assert_eq!(fit("👋👋👋", 3), "👋👋👋");
        assert_eq!(fit("👋👋👋👋", 3), "👋👋…");
        assert_eq!(fit("", 3), "");
    }

    #[test]
    fn the_menus_mark_as_read() {
        let b = buttons();
        assert_eq!(b.mark_read, crate::app_words::MARK_READ.text());
        assert_eq!((b.mark_read, b.reply, b.send, b.reply_placeholder), ("Mark As Read", "Reply", "Send", "Message"));
    }
}
