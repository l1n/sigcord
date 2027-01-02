//! What a phone says while sigcord starts, before there's an account or
//! while its files open, and what it says anywhere that something takes too
//! long (see DESIGN.md, Shared logic). The way in itself is entry.rs's; what
//! is in the way of opening the files, at_rest's.

use crate::lang::Word;
use crate::word;
use serde::Serialize;

/// The files are being opened: the computer's small window says it too.
pub const OPENING: Word = word!("Opening your messages…");
pub const STARTING_DEMO: Word = word!("Starting the demo…");

#[derive(Serialize)]
pub struct Words {
    pub opening: Word,
    pub starting_demo: Word,
    pub not_started: Word,
    pub try_again: Word,
    /// Something was shared to sigcord before anybody was linked; with the
    /// demo offered there too.
    pub share_waits: Word,
    pub share_waits_or_demo: Word,
    pub what_it_is: Word,
    pub about: Word,
    pub debug_log: Word,
    /// After what it's been doing for half a minute, and with a button that
    /// tries again.
    pub too_long: Word,
    pub too_long_or_again: Word,
    /// Something only the phone's own code does, and this build's doesn't.
    pub cant: Word,
    /// App lock gives no answer, so it stays locked.
    pub locked: Word,
    pub lock_silent: Word,
}

pub const WORDS: Words = Words {
    opening: OPENING,
    starting_demo: STARTING_DEMO,
    not_started: word!("sigcord didn’t start in time. Try again, or close sigcord and open it again. The debug log below says more."),
    try_again: word!("Try again", in "a button"),
    share_waits: word!("Start with Signal to share there. What you shared waits until then."),
    share_waits_or_demo: word!("Start with Signal (or look around) to share there. What you shared waits until then."),
    what_it_is: word!("Servers, channels, roles and custom emoji, on top of ordinary Signal groups. Everything stays end-to-end encrypted by Signal."),
    about: word!("About & licences", in "a small button on the first screen: who made sigcord, and under which licences"),
    debug_log: word!("Debug log"),
    too_long: word!("This is taking too long. Close sigcord and open it again."),
    too_long_or_again: word!("This is taking too long. Try again, or close sigcord and open it again."),
    cant: word!("This version of sigcord can’t do it."),
    locked: word!("sigcord is locked"),
    lock_silent: word!("App lock isn’t answering, so sigcord stays locked. Try again, or close sigcord and open it again."),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| serde_json::json!(WORDS)), 14);
    }
}
