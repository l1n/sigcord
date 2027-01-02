//! AutoMod: its page, and what stands over a message it flagged. The
//! mention limit's row is `automod_mentions`', the time out's lengths
//! `choices`', and what's said once it's saved `automod_notice`'s.
//!
//! The phone's first lines won (the computer's "hidden until clicked"
//! isn't a phone's), and the computer's explanations of each part.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub intro: Word,

    pub blocked: Word,
    pub blocked_heading: Heading,
    pub blocked_hint: Word,
    pub wildcards: Word,
    /// Before that, in the phone's box of all of them.
    pub one_per_line: Word,
    pub add: Word,
    pub no_words: Word,
    pub off: Word,

    pub lists_heading: Heading,
    pub allowed: Word,
    pub allowed_heading: Heading,
    pub allowed_none: Word,
    pub allowed_hint: Word,
    pub allowed_note: Word,

    pub spam_heading: Heading,
    pub spam: Word,
    pub spam_note: Word,

    pub exempt_heading: Heading,
    pub exempt_note: Word,

    pub mentions_heading: Heading,
    pub fewer: Word,
    pub more: Word,

    // What it does about one that came all the same.
    pub flagged_heading: Heading,
    pub flagged_note: Word,
    pub alerts: Word,
    pub alerts_heading: Heading,
    pub no_alerts: Word,
    pub time_out: Word,
    pub time_out_heading: Heading,
    pub responder: Word,
    pub responder_heading: Heading,
    pub responder_note: Word,

    // Over a flagged message, which shows when it's pressed.
    pub click_to_show: Word,
    pub tap_to_show: Word,
    /// Under why a message of ours wasn't sent.
    pub back_in_box: Word,
    pub only_you: Word,
    pub dismiss: Word,
}

pub const WORDS: Words = Words {
    intro: word!("Messages with these words aren't sent from sigcord, and copies that reach the server from other Signal apps are covered for everyone using it."),

    blocked: word!("Blocked words", in "a box"),
    blocked_heading: Heading(word!("Blocked words", in "a box")),
    blocked_hint: word!("Add words or phrases, separated by commas", in "an empty box"),
    wildcards: word!("Whole words, any case. A * at either end is a wildcard (owl* catches owlet); phrases work too."),
    one_per_line: word!("One per line.", in "words in a box"),
    add: super::emoji::WORDS.add,
    no_words: word!("No words of your own yet."),
    off: word!("No words yet, so AutoMod is off."),

    lists_heading: Heading(word!("Commonly flagged words", in "a heading over lists of words to tick")),
    allowed: word!("Allowed words", in "a box: words AutoMod lets through"),
    allowed_heading: Heading(word!("Allowed words", in "a box: words AutoMod lets through")),
    allowed_none: word!("None: the lists catch every word on them.", in "words AutoMod lets through"),
    allowed_hint: word!("Add words or phrases, separated by commas", in "an empty box"),
    allowed_note: word!("The lists above let these through. Your own blocked words still apply."),

    spam_heading: Heading(word!("Spam", in "a heading")),
    spam: word!("Block suspected spam", in "a switch"),
    spam_note: word!("Flooding, the same message in several channels, and links from people who joined in the last 10 minutes", in "under Block suspected spam"),

    exempt_heading: Heading(word!("Exempt roles", in "a heading: AutoMod leaves their members alone")),
    exempt_note: word!("People who manage the server are always exempt."),

    mentions_heading: Heading(word!("Mention spam", in "a heading: too many mentions in one message")),
    fewer: word!("Fewer", in "a button: how many people a message may mention"),
    more: word!("More", in "a button: how many people a message may mention"),

    // What it does about one that came all the same.
    flagged_heading: Heading(word!("When a message is flagged", in "a heading")),
    flagged_note: word!("For messages sent from Signal's own apps, which can't be stopped before they're sent."),
    alerts: word!("Send alerts to", in "a box: which channel hears of flagged messages"),
    alerts_heading: Heading(word!("Send alerts to", in "a box: which channel hears of flagged messages")),
    no_alerts: word!("No alerts", in "a choice: which channel hears of flagged messages"),
    time_out: word!("Time out the sender for", in "a box: how long"),
    time_out_heading: Heading(word!("Time out the sender for", in "a box: how long")),
    responder: word!("Whose app acts", in "a box: on flagged messages"),
    responder_heading: Heading(word!("Whose app acts", in "a box: on flagged messages")),
    responder_note: word!("Whose app posts alerts and times people out when a flagged message arrives from Signal's own app (this app never sends one). Pick an account running guild-admind: it's always on."),

    // Over a flagged message, which shows when it's pressed.
    click_to_show: word!("Flagged by AutoMod, click to show", in "a button over a message"),
    tap_to_show: word!("Flagged by AutoMod, tap to show", in "a button over a message, on a phone"),
    back_in_box: word!("It's back in the box so you can change it.", in "a message AutoMod stopped"),
    only_you: word!("Only you can see this", in "a notice among a chat's messages"),
    dismiss: word!("Dismiss", in "a button: takes a notice away"),
};

/// One of the lists of words, and how many are on it.
pub fn word_list(label: &str, words: usize) -> String {
    lang::facts([label.to_string(), list_size(words)])
}

pub fn list_size(words: usize) -> String {
    tr_n!(n = words, "1 word or phrase", "{n} words and phrases")
}

/// The server's owner, whose app acts where nobody else's was picked.
pub fn owner_acts(name: &str) -> String {
    tr!("{name} (owner, default)", in "a choice: whose app acts on flagged messages")
}

/// Somebody whose app runs all the time.
pub fn suggested(name: &str) -> String {
    lang::facts([name, tr!("guild-admind, suggested", in "after somebody's name: their app is always on")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(word_list("Profanity", 120), "Profanity · 120 words and phrases");
        assert_eq!(owner_acts("Ada"), "Ada (owner, default)");
        assert_eq!(suggested("Robo"), "Robo · guild-admind, suggested");
    }
}
