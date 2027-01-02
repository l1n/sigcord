//! Words both apps draw that belong to no other module (see DESIGN.md,
//! Shared logic). Each app wrote its own and they differed: the computer's
//! composer said only "Message" (and "Message the thread" until a thread
//! loaded), the phone's "Message #general"; Mark As Read was Discord's on
//! the computer and "Mark as read" on the phone, Mark Unread "Mark
//! unread", and the server menus, Jump To Present and Pinned Messages in
//! sentence case on the phone. Discord's words and casing.

use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// A chat's, channel's or server's menu item, and the unread bar's.
pub const MARK_READ: Word = word!("Mark As Read");

/// A message's, chat's or channel's menu item.
pub const MARK_UNREAD: Word = word!("Mark Unread");

/// The bar over a chat scrolled up from its newest (Discord's casing).
pub const JUMP_TO_PRESENT: Word = word!("Jump To Present", in "a button: to a chat's newest message");

/// Discord's: makes someone's phone buzz, on the friend map and a person's menu.
pub const BUZZ: Word = word!("Buzz", in "a button: makes a friend's phone buzz");

/// A chat header's pins button and the list it opens.
pub const PINNED_MESSAGES: Word = word!("Pinned Messages");

/// A chat header's button back to the channels (Home's: the chats), where a
/// computer's window has room for only one of the two.
pub const TO_CHANNELS: Word = word!("Back to the channels");

/// What sigcord is, in About.
pub const WHAT_IT_IS: Word = word!("Discord-style servers, channels, roles and custom emoji on ordinary Signal groups.");

/// The server menus' rows (the header's and the rail's), and the pages
/// they open.
pub const SERVER_SETTINGS: Word = word!("Server Settings");
pub const INVITE_PEOPLE: Word = word!("Invite People", in "to a server: a menu's row, and the page it opens");
pub const COPY_INVITE_LINK: Word = word!("Copy Invite Link");
pub const LEAVE_SERVER: Word = word!("Leave Server", in "a menu's row, and the button that does it");

/// The composer's placeholder in a chat of `kind` (a channel view's, or
/// "thread" for a thread's panel) named `name`, as Discord's: "Message
/// #general" in a server's text channels, "Message @Ada" in a 1:1 chat,
/// the name alone where there's no "#" (a thread, a voice channel's or
/// stage's chat, a plain Signal group). Note to Self is ours, not
/// someone's: no "@".
pub fn placeholder(kind: &str, name: &str, note_to_self: bool) -> String {
    match kind {
        "dm" if !note_to_self => tr!("Message @{name}", in "what the box to write in says while it's empty"),
        _ => tr!("Message {chat}", in "what the box to write in says while it's empty: Message #general, Message Family", chat = crate::place::chat_name(kind, name)),
    }
}

/// The words above, for the phone (`sg_pure`'s `app_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub mark_read: &'static str,
    pub mark_unread: &'static str,
    pub jump_to_present: &'static str,
    pub pinned_messages: &'static str,
    pub server_settings: &'static str,
    pub invite_people: &'static str,
    pub copy_invite_link: &'static str,
    pub leave_server: &'static str,
    pub what_it_is: &'static str,
}

pub fn words() -> Words {
    Words {
        mark_read: MARK_READ.text(),
        mark_unread: MARK_UNREAD.text(),
        jump_to_present: JUMP_TO_PRESENT.text(),
        pinned_messages: PINNED_MESSAGES.text(),
        server_settings: SERVER_SETTINGS.text(),
        invite_people: INVITE_PEOPLE.text(),
        copy_invite_link: COPY_INVITE_LINK.text(),
        leave_server: LEAVE_SERVER.text(),
        what_it_is: WHAT_IT_IS.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discords_placeholders() {
        assert_eq!(placeholder("text", "general", false), "Message #general");
        assert_eq!(placeholder("announcement", "news", false), "Message #news");
        assert_eq!(placeholder("forum", "help", false), "Message #help");
        assert_eq!(placeholder("dm", "Ada", false), "Message @Ada");
        assert_eq!(placeholder("dm", "Note to Self", true), "Message Note to Self");
        assert_eq!(placeholder("voice", "Lounge", false), "Message Lounge");
        assert_eq!(placeholder("stage", "Town Hall", false), "Message Town Hall");
        assert_eq!(placeholder("group", "Family", false), "Message Family");
        assert_eq!(placeholder("thread", "Movie night", false), "Message Movie night");
    }

    #[test]
    fn discords_casing() {
        let w = words();
        assert_eq!((w.mark_read, w.mark_unread, w.jump_to_present, w.pinned_messages), ("Mark As Read", "Mark Unread", "Jump To Present", "Pinned Messages"));
        assert_eq!(
            (w.server_settings, w.invite_people, w.copy_invite_link, w.leave_server),
            ("Server Settings", "Invite People", "Copy Invite Link", "Leave Server")
        );
    }
}
