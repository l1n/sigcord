//! The GIF picker, and GIF search's setting with its GIPHY key (`gif_words`
//! has the favourites' and what's said while there's no key). In the
//! setting the phone's explanation won, as it says where the key stays; the
//! computer's said no more than where to get one. The computer's answers
//! did, which say what was done: the phone said only "GIF search is on."

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    search_tab: Word = word!("Search", in "a tab of the GIF picker, beside Favourites: finds GIFs"),
    send: Word = word!("Send", in "a button: a GIF, to the chat"),
    favourite: Word = word!("Favourite GIF", in "what a screen reader says for one of the GIFs kept to send again"),
    remove: Word = word!("Remove", in "a button: a GIF, from the favourites"),
    not_saved: Word = word!("Couldn't save it", in "a GIF, among your favourites; why is after it"),
    not_removed: Word = word!("Couldn't remove it", in "a GIF, from your favourites; why is after it"),
    load_more: Word = word!("Load more", in "a button: more GIFs, where the last ones didn't load"),
    searching: Word = word!("Searching…", in "for GIFs"),
    none: Word = word!("No GIFs found. Try another word."),
    try_again: Word = word!("Try Again", in "a button: a search for GIFs failed"),
    /// GIPHY's terms ask for it, in these words.
    // For translators: the GIPHY company asks for these words: leave them in English unless it has its own in your language.
    powered: Word = word!("Powered by GIPHY"),
    /// Under the button to the settings, where there's no key yet.
    privacy: Word = word!("Searches go straight to GIPHY, which sees your IP address and what you search for."),

    // The setting.
    heading: Heading = Heading(word!("GIF search", in "a heading in Settings")),
    title: Word = crate::gif_words::SEARCH_OFF,
    page: Word = word!("GIF search", in "the heading of a page"),
    on: Word = word!("On, with your GIPHY API key", in "GIF search"),
    off: Word = word!("Off", in "GIF search"),
    on_mark: Heading = Heading(word!("On", in "a small mark beside a setting")),
    off_mark: Heading = Heading(word!("Off", in "a small mark beside a setting")),
    key: Word = word!("Your GIPHY API key", in "a box"),
    replace: Word = word!("A key is saved; paste a new one to replace it.", in "by the box for a GIPHY API key"),
    show_key: Word = word!("Show key", in "a button: a GIPHY API key that's drawn as dots"),
    hide_key: Word = word!("Hide key", in "a button: a GIPHY API key that's shown"),
    remove_key: Word = word!("Remove key", in "a button: a GIPHY API key, so GIF search is off"),
    is_on: Word = word!("Saved. GIF search is on."),
    is_off: Word = word!("Removed. GIF search is off."),
    proxy: Word = word!("Signal's apps send them through Signal's proxy instead.", in "after: Searches go straight to GIPHY"),
}

/// Where a key is made, for the link in [`about`].
pub const SITE: &str = "developers.giphy.com";

/// What the key is, with the site bold (`lang::bold`): a link on the
/// computer.
pub fn about() -> String {
    lang::sentences([
        tr!("GIF search uses your own free GIPHY API key. Make one at {site} and paste its key here.", site = lang::bold(SITE)).as_str(),
        tr!("It stays on this device.", in "after: Make a GIPHY API key and paste it here"),
    ])
}

/// What GIPHY sees, and that Signal's own apps do it another way.
pub fn privacy_whole() -> String {
    lang::sentences([WORDS.privacy.text(), WORDS.proxy.text()])
}

/// Over what a search for `query` found.
pub fn results(query: &str) -> String {
    lang::capitals(&tr!("Results for \"{query}\"", in "a heading over the GIFs a search found")).into()
}

/// One of the phone's, for a screen reader.
pub fn named(title: &str) -> String {
    match title.trim() {
        "" => tr!("GIF", in "what a screen reader says for one without a title").into(),
        title => tr!("GIF: {title}", in "what a screen reader says for one that was found"),
    }
}

/// A GIF that was found, by its title: a press sends it.
pub fn send_named(title: &str) -> String {
    match title.trim() {
        "" => WORDS.send.text().into(),
        title => tr!("Send “{title}”", in "a button: the GIF of that title, to the chat"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!(results("owl"), "RESULTS FOR \"OWL\"");
        assert_eq!((send_named(" "), send_named("Owl nod")), ("Send".into(), "Send “Owl nod”".into()));
        assert_eq!((named(""), named("Owl nod")), ("GIF".into(), "GIF: Owl nod".into()));
        assert_eq!(lang::Line::marked(&about()).plain(), "GIF search uses your own free GIPHY API key. Make one at developers.giphy.com and paste its key here. It stays on this device.");
        assert!(privacy_whole().ends_with("what you search for. Signal's apps send them through Signal's proxy instead."));
    }
}
