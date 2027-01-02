//! The box to write in, and what's over it: a reply, an edit, what waits
//! to be sent (`chat_words`, `attach_menu` and `composer_note` have the
//! rest).

use crate::bidi;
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

/// How much of a message stands over the box.
const START: usize = 200;

/// Over the box while we reply: to whom, bold, and the start of what stands
/// for their message (`MessageView::in_a_line`), if anything does. The phone
/// gave only the name.
pub fn replying(name: &str, text: &str) -> Line {
    let name = lang::bold(&bidi::apart(name));
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = match flat.char_indices().nth(START) {
        Some((end, _)) => format!("{}…", flat[..end].trim_end()),
        None => flat,
    };
    Line::marked(&match start.is_empty() {
        true => tr!("Replying to {name}"),
        false => tr!("Replying to {name}: {text}", in "{text} is what their message says", text = bidi::apart(&lang::not_bold(&start))),
    })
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
    fn who_and_what_is_answered() {
        let of = |name: &str, text: &str| replying(name, text).0.into_iter().map(|s| (s.text, s.bold)).collect::<Vec<_>>();
        let part = |text: &str, bold| (text.to_string(), bold);
        assert_eq!(of("Ada", ""), [part("Replying to ", false), part("Ada", true)]);
        assert_eq!(of("Ada", " \n"), of("Ada", ""));
        assert_eq!(of("Ada", "me,\nunfortunately"), [part("Replying to ", false), part("Ada", true), part(": me, unfortunately", false)], "on one line");
        assert_eq!(of("Li**nus", "**2** \u{FDD0}owls\u{FDD1}"), [part("Replying to ", false), part("Li**nus", true), part(": **2** owls", false)], "only the name is bold");
        // Each reads its own way, and neither turns the other round.
        assert_eq!(replying("דנה", "שלום!").plain(), "Replying to \u{2068}דנה\u{2069}: \u{2068}שלום!\u{2069}");
        let long = replying("Ada", &"owl ".repeat(100)).plain();
        assert!(long.ends_with("owl…") && long.chars().count() < 220, "{long}");
    }

    #[test]
    fn its_lines() {
        assert_eq!(edit_keys().map(|l| l.plain()), ["escape to cancel", "enter to save"]);
        assert_eq!((not_pasted(None), not_pasted(Some("it's too big"))), ("Couldn't paste that picture.".into(), "Couldn't paste that picture: it's too big".into()));
    }
}
