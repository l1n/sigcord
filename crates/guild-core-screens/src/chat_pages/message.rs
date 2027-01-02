//! What a chat says around its messages: over them, on one, in its card for
//! a contact, and the pins. (`chat_words` has a message's own actions,
//! `inbox_words::preview` what stands for one without text.) The phone said
//! of a channel without pins how to pin; Discord's words won.

use super::Heading;
use crate::lang::Word;
use crate::{tr, tr_n, word};

words! {
    // Over the messages.
    shared_before: Word = word!("Earlier messages, shared from before you joined", in "a line in a chat: those above it"),
    asking_older: Word = word!("Asking for earlier messages…"),
    older_to_come: Word = word!("There may be earlier messages that haven't come yet", in "above a chat's first message here"),
    all_shared: Word = word!("That's everything shared so far", in "a chat's earlier messages"),
    not_in_thread: Word = word!("That message isn't in the thread any more."),
    original_deleted: Word = word!("Original message was deleted", in "where a reply leads"),
    no_chat: Word = word!("No chat open", in "a heading, until a chat is picked"),
    no_channel: Word = word!("No channel selected", in "a heading, until a channel is picked"),
    pick_channel: Word = word!("Pick a channel", in "where a server's chat will be, until a channel is picked"),

    // A message.
    deleted: Word = crate::inbox_words::DELETED,
    pinned: Word = word!("Pinned", in "of a message"),
    spoiler: Word = word!("Spoiler, tap to reveal", in "what a screen reader says for words that are hidden"),
    edited: Word = word!("(edited)", in "after a message that was changed since it was sent"),
    new: Heading = Heading(word!("New", in "the red mark over the first message you haven't read")),
    poll: Heading = Heading(word!("Poll", in "over a poll in a chat")),
    live: Heading = Heading(word!("Live", in "a mark: one of the server's events is on now")),
    show_profile: Word = word!("Show profile", in "on somebody's name in a message"),
    only_you: Word = word!("Only you can see this", in "a notice among a chat's messages"),
    dismiss: Word = word!("Dismiss message", in "a button: a bot's answer that only you can see"),
    join_call: Word = word!("Join", in "a button: a group's call that's on"),
    attachment: Word = word!("(attachment or sticker)", in "in place of what a message says, where it's asked whether to delete it"),
    reading: Heading = Heading(word!("Reading", in "a heading in Settings: when a chat counts as read")),
    notifications: Heading = Heading(word!("Notifications", in "a heading in Settings")),

    // Reactions.
    react: Word = word!("React", in "a button: with an emoji that isn't in the list"),
    super_short: Word = word!("Super", in "a switch beside the emoji to react with: the reaction glows"),
    super_reaction: Word = word!("Super reaction", in "a reaction that glows"),
    super_on: Word = word!("Super reaction: on. Pick an emoji to send one."),
    super_note: Word = word!("Super reaction: it glows for everyone"),
    reaction_failed: Word = word!("That reaction couldn't be shown.", in "a reaction of your own over your video"),

    // A contact somebody sent.
    message_them: Word = word!("Message", in "a button: writes to the person on a contact card"),
    copy_number: Word = word!("Copy number", in "a button: a phone number"),
    copied: Word = word!("Copied", in "in place of Copy number, once it was pressed"),
    number_copied: Word = word!("Number copied", in "a phone number"),

    // The pins.
    no_pins: Word = word!("This channel doesn't have any pinned messages... yet."),
    jump: Word = word!("Jump", in "a button: to where a message in a list is"),
    unpin: Word = word!("Unpin", in "a button: a message"),

    /// Over the servers and groups you share with somebody.
    in_common: Heading = Heading(word!("In common", in "a heading: the servers and groups you share with somebody")),
}

/// How many pins there are; nothing of none, which the list says.
pub fn pinned(n: usize) -> String {
    match n {
        0 => String::new(),
        n => tr_n!(n, "1 pinned", "{n} pinned", in "messages"),
    }
}

/// Somebody's name in a server, where it's another than their own.
pub fn named_there(name: &str) -> String {
    tr!("as {name}", in "after a server's name: what somebody is called there")
}

/// The computer's trash can over a message.
pub fn delete_tip() -> String {
    tr!("{action} (shift-click skips the question)", in "{action} is: Delete Message", action = crate::chat_words::DELETE_MESSAGE.text())
}

/// A link in a message, which nothing on the phone opens.
pub fn not_opened(link: &str) -> String {
    tr!("Couldn’t open {link}", in "{link} is a web address")
}

/// Opens the profile of whose app posts for a webhook.
pub fn view_host(name: &str) -> String {
    tr!("View {name}", in "a link: to somebody's profile")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((pinned(0), pinned(1), pinned(3)), (String::new(), "1 pinned".into(), "3 pinned".into()));
        assert_eq!(delete_tip(), "Delete Message (shift-click skips the question)");
        assert_eq!(WORDS.in_common.text(), "IN COMMON");
    }
}
