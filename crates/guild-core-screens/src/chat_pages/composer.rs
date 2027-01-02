//! The box to write in, and what's over it: a reply, an edit, what waits
//! to be sent (`chat_words`, `attach_menu` and `composer_note` have the
//! rest).

use crate::lang::{self, Line, Word};
use crate::{tr, word};
use super::Heading;

words! {
    empty: Word = word!("Message", in "in the empty box to write in, until a chat is open"),
    /// On the computer's window where files are picked.
    upload: Word = word!("Upload", in "a button: the files picked, to be sent"),
    caption: Word = crate::chat_words::ADD_CAPTION,
    send: Word = word!("Send", in "a button: what was written"),
    send_message: Word = word!("Send Message", in "a button: what was written"),
    dismiss: Word = word!("Dismiss", in "a button: a notice over the box to write in"),
    lists_keys: Word = word!("↑↓ to choose • tab or enter to pick • esc to close", in "keys, under a list of people and channels to mention"),
    paste_image: Word = word!("Paste image", in "a row beside Paste in the phone's menu: a picture that was copied"),

    // Editing.
    editing: Word = word!("Editing message", in "over the box to write in"),
    cancel_edit: Word = word!("Cancel edit", in "a button: a message stays as it was"),
    save_edit: Word = word!("Save edit", in "a button: a message you changed"),

    // What can't be sent.
    may_not: Word = word!("You don't have permission to send messages in this channel."),
    // When a message is sent later.
    date: Heading = Heading(word!("Date", in "over a box")),
    time: Heading = Heading(word!("Time", in "over a box: of day")),
    no_folders: Word = word!("Folders can't be sent: drop the files in them instead"),
}

/// Over the box while we reply, the name bold.
pub fn replying(name: &str) -> Line {
    Line::marked(&tr!("Replying to {name}", name = lang::bold(name)))
}

/// The same with the start of what they said.
pub fn replying_to(name: &str, text: &str) -> String {
    tr!("Replying to {name}: {text}", in "{text} is what their message says", name = crate::bidi::apart(name))
}

/// Under the computer's edit box: what its two keys do, each bold word a
/// button.
pub fn edit_keys() -> [Line; 2] {
    [
        Line::of(tr!("escape to **cancel**", in "the key that leaves a message as it was; the word in stars is a button")),
        Line::of(tr!("enter to **save**", in "the key that keeps what was changed in a message; the word in stars is a button")),
    ]
}

/// A copied picture, pasted to be sent; `why` if it's known.
pub fn not_pasted(why: Option<&str>) -> String {
    let what = tr!("Couldn't paste that picture");
    match why {
        Some(why) => lang::because(what, why),
        None => lang::ended(what),
    }
}

/// Why a pasted picture can't wait where pictures do (on Linux).
pub fn folder_is_a_link() -> &'static str {
    tr!("the folder it would wait in is a link", in "why a pasted picture can't be sent")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!(replying("Ada").plain(), "Replying to Ada");
        assert_eq!(edit_keys().map(|l| l.plain()), ["escape to cancel", "enter to save"]);
        assert_eq!((not_pasted(None), not_pasted(Some("it's too big"))), ("Couldn't paste that picture.".into(), "Couldn't paste that picture: it's too big".into()));
    }
}
