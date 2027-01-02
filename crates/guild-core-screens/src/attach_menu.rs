//! A composer's attach menu (the computer's ⊕, the phone's +), a chat's or a
//! thread's: which rows it has there, and what's sent from it, or waits, that
//! goes without the reply being written ([`no_reply`]). Each app had its own
//! list: the computer's thread had no ⊕ at all, and the phone's offered a
//! contact there while its button said "Attach a file".
//!
//! A thread's messages are Signal replies to its first one, which is what
//! puts them in it, and Signal has polls and view-once media carry no reply:
//! - a poll: Android's `OutgoingMessage.pollMessage` and Desktop's
//!   `enqueuePollCreateForSend` make one with no quote, the reply staying in
//!   the box, and Android drops the quote of a poll that has one
//!   (`DataMessageProcessor.handlePollCreate`), so it would land in the
//!   channel for whoever's there;
//! - view-once media: Android sends it with none, and Desktop refuses one
//!   that has (docs/design/view-once.md).
//!
//! So a thread takes neither, and in a chat they go beside the reply, which
//! waits for the next message. That's said before they're sent.

use crate::lang::Word;
use crate::{chat_words, share_contact, tr, word};
use serde::{Deserialize, Serialize};

/// The menu, above its button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Menu {
    /// The button's name and tooltip: what the menu can do now.
    pub tip: String,
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    /// "photo", "upload", "poll" or "contact".
    pub id: &'static str,
    pub label: &'static str,
    /// Under the label where there's room, and always when it's off: why.
    pub note: String,
    /// Shown, and can't be picked.
    pub off: bool,
}

const POLL_IN_THREAD: Word = word!("Signal's polls can't be replies, so they can't go in a thread.");

/// The menu of a chat's composer, or a thread's. `now`: a message may go now
/// (slowmode holds a poll and a contact, which go at once, but not a file,
/// which waits for Send). `photos`: the system has a picker for photos of
/// its own (the phones').
pub fn menu(thread: bool, now: bool, photos: bool) -> Menu {
    let row = |id, label, note: String| Row { id, label, note, off: false };
    let mut rows = vec![];
    if photos {
        rows.push(row("photo", tr!("Photo", in "a row in a menu: sends photos"), tr!("From your photos, one or several").into()));
    }
    rows.push(row("upload", chat_words::UPLOAD_FILE.text(), chat_words::upload_note()));
    if now {
        rows.push(if thread {
            Row { off: true, ..row("poll", chat_words::CREATE_POLL.text(), POLL_IN_THREAD.text().into()) }
        } else {
            row("poll", chat_words::CREATE_POLL.text(), chat_words::poll_note())
        });
        let contact = share_contact::words();
        rows.push(row("contact", contact.menu, contact.menu_note.into()));
    }
    let tip = match (now, thread) {
        (false, _) => chat_words::UPLOAD_FILE.text(),
        (true, false) => tr!("Upload a File, Create a Poll or Send a Contact"),
        (true, true) => tr!("Upload a File or Send a Contact"),
    };
    Menu { tip: tip.into(), title: tr!("Attach", in "the heading of a menu: what can be sent"), rows }
}

/// What goes without the reply being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alone {
    Poll,
    ViewOnce,
}

/// Said before it's sent, while replying to `who`: in Create Poll, and in
/// place of "Replying to" while view-once is on.
pub fn no_reply(what: Alone, who: &str) -> String {
    match what {
        Alone::Poll => tr!("A Signal poll can't be a reply. Your reply to {name} waits for your next message.", name = who),
        Alone::ViewOnce => tr!("View-once media can't be a reply. Your reply to {name} waits for your next message.", name = who),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(m: &Menu, off: bool) -> Vec<&'static str> {
        m.rows.iter().filter(|r| r.off == off).map(|r| r.id).collect()
    }

    #[test]
    fn a_threads_menu_is_the_chats_but_for_what_cant_be_a_reply() {
        let chat = menu(false, true, true);
        assert_eq!((ids(&chat, false), ids(&chat, true)), (vec!["photo", "upload", "poll", "contact"], vec![]));
        let thread = menu(true, true, true);
        assert_eq!((ids(&thread, false), ids(&thread, true)), (vec!["photo", "upload", "contact"], vec!["poll"]));
        assert_eq!(thread.rows[2].note, POLL_IN_THREAD.text(), "and says why");
        assert!(!thread.tip.contains("Poll"));
        assert_eq!(ids(&menu(true, true, false), false), ["upload", "contact"], "the computer has one picker for both");
    }

    #[test]
    fn slowmode_holds_what_goes_at_once() {
        for thread in [false, true] {
            let m = menu(thread, false, true);
            assert_eq!((ids(&m, false), ids(&m, true)), (vec!["photo", "upload"], vec![]));
            assert_eq!(m.tip, "Upload a File");
        }
    }

    #[test]
    fn the_reply_that_stays() {
        assert_eq!(no_reply(Alone::Poll, "Ada"), "A Signal poll can't be a reply. Your reply to Ada waits for your next message.");
        assert_eq!(no_reply(Alone::ViewOnce, "Ada"), "View-once media can't be a reply. Your reply to Ada waits for your next message.");
    }
}
