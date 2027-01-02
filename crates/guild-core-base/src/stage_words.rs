//! A stage's words and a chat's call button, once for both apps (see
//! docs/design/shared-logic.md, and docs/design/calls.md). Each app wrote
//! its own and they differed: the phone wrote the stage's in sentence case
//! ("End stage", "Move to audience", "Invite to speak", "Raise hand"),
//! asked a moderator in the audience to "Become a speaker" where the
//! computer said "Move to Stage", headed its parts "Speakers · 2" where
//! the computer said "SPEAKERS — 2", and said an empty stage and a
//! listener's mic differently. A group chat's call button said "Start
//! call" or "Join call" on the computer and "Join call · 3" or "Open call"
//! on the phone, with tips of their own. Discord's words and casing.

use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

pub const END_STAGE: Word = word!("End Stage", in "a button: it's over for everyone");
pub const MOVE_TO_AUDIENCE: Word = word!("Move to Audience", in "a button: somebody down from the stage");
pub const INVITE_TO_SPEAK: Word = word!("Invite to Speak", in "a button: somebody in a stage's audience");
/// A moderator in the audience, bringing themselves up.
pub const MOVE_TO_STAGE: Word = word!("Move to Stage", in "a button: yourself, up from the audience");
/// A listener asking to speak: Discord's stage button (its hand, up).
pub const RAISE_HAND: Word = word!("Request to Speak", in "a button, in a stage's audience");
pub const LOWER_HAND: Word = word!("Lower Hand", in "a button: you don't want to speak any more");
/// The listener's mic, which only speakers have: the computer's tip on it,
/// the phone's line under the stage's title.
pub const AUDIENCE_NOTE: Word = word!("Only speakers can talk. Raise your hand to ask.", in "in a stage's audience");
/// Leaving a stage, as Discord's button says.
pub const LEAVE: Word = word!("Leave Quietly", in "a button: a stage, without anybody hearing of it");
/// The call we're in: a chat's button, and the computer's panel.
pub const OPEN_CALL: Word = word!("Open Call", in "a button: shows the call you're in");
/// Why a chat's call button rests.
pub const BUSY: Word = word!("You're in a call", in "another than this chat's: why its button does nothing");
pub const OPTIONS: Word = word!("Stage Options", in "a button: opens a menu");

/// "SPEAKERS — 2".
pub fn speakers_heading(n: usize) -> String {
    lang::headed(tr!("SPEAKERS", in "a heading: who's on a stage"), n)
}

/// "AUDIENCE — 5", and how many hands are up ("AUDIENCE — 5 · 2 ✋").
pub fn audience_heading(n: usize, hands: usize) -> String {
    let audience = lang::headed(tr!("AUDIENCE", in "a heading: who listens to a stage"), n);
    // Not translated: a number and a hand.
    lang::facts([audience, if hands == 0 { String::new() } else { format!("{hands} ✋") }])
}

/// An empty stage, for a moderator (who can bring someone up) or not.
pub fn empty_stage(moderator: bool) -> &'static str {
    if moderator {
        tr!("Nobody's on stage. Invite someone up from the audience.")
    } else {
        tr!("Nobody's on stage yet.")
    }
}

/// Where someone is on the stage, under their name: "Speaker", "Hand
/// raised", "In the audience".
pub fn person_line(speaking: bool, hand: bool) -> &'static str {
    match (speaking, hand) {
        (true, _) => tr!("Speaker", in "where somebody is in a stage: one who speaks"),
        (false, true) => tr!("Hand raised", in "where somebody is in a stage: in the audience, and asks to speak"),
        _ => tr!("In the audience", in "where somebody is in a stage"),
    }
}

/// A moderator's choice for someone on a stage (`me`: ourselves).
pub fn move_label(speaking: bool, me: bool) -> &'static str {
    match (speaking, me) {
        (true, _) => MOVE_TO_AUDIENCE.text(),
        (false, true) => MOVE_TO_STAGE.text(),
        (false, false) => INVITE_TO_SPEAK.text(),
    }
}

/// The words above that take nothing, for the phone (`sg_pure`'s
/// `stage_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub end_stage: &'static str,
    pub raise_hand: &'static str,
    pub lower_hand: &'static str,
    pub audience_note: &'static str,
    pub leave: &'static str,
    pub options: &'static str,
}

pub fn words() -> Words {
    Words { end_stage: END_STAGE.text(), raise_hand: RAISE_HAND.text(), lower_hand: LOWER_HAND.text(), audience_note: AUDIENCE_NOTE.text(), leave: LEAVE.text(), options: OPTIONS.text() }
}

/// A stage's headings and what an empty one says, together (`sg_pure`'s
/// `stage_lines`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Lines {
    pub speakers: String,
    pub audience: String,
    pub empty: &'static str,
}

pub fn lines(speakers: usize, audience: usize, hands: usize, moderator: bool) -> Lines {
    Lines { speakers: speakers_heading(speakers), audience: audience_heading(audience, hands), empty: empty_stage(moderator) }
}

/// Someone on a stage: where they are, and a moderator's choice for them
/// (`sg_pure`'s `stage_person`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    pub line: &'static str,
    #[serde(rename = "move")]
    pub move_: &'static str,
}

pub fn person(speaking: bool, hand: bool, me: bool) -> Person {
    Person { line: person_line(speaking, hand), move_: move_label(speaking, me) }
}

/// A chat's call button: what it says, its tip, whether it's green (a
/// call to join), and what it does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CallButton {
    pub label: String,
    pub tip: String,
    pub green: bool,
    /// "start" (a group chat's new call, which may ring), "join", "open"
    /// (the call we're in), or "none" (we're in another call).
    pub action: &'static str,
}

/// The call button of a chat of `kind` ("group", "voice" or "stage")
/// named `name`: `here`, we're in its call; `people`, how many are in it
/// that we know of; `busy`, we're in another call.
pub fn call_button(kind: &str, name: &str, here: bool, people: usize, busy: bool) -> CallButton {
    let call = matches!(kind, "voice" | "stage");
    let label = match (here, kind) {
        (true, _) => OPEN_CALL.text().to_string(),
        (false, "voice") => tr!("Join Voice", in "a button: a voice channel's call").into(),
        (false, "stage") => tr!("Join Stage", in "a button").into(),
        (false, _) if people > 0 => lang::facts([tr!("Join Call", in "a button, and after it how many are in the call").to_string(), people.to_string()]),
        _ => tr!("Start Call", in "a button: a group's call, which nobody is in yet").into(),
    };
    let tip = if here {
        tr!("You're in this call").to_string()
    } else if busy {
        BUSY.text().to_string()
    } else if people > 0 || call {
        tr!("Join the call in {name}", in "a chat or a channel, by its name")
    } else {
        tr!("Start a call in {name}", in "a chat or a channel, by its name")
    };
    let action = if here {
        "open"
    } else if busy {
        "none"
    } else if people > 0 || call {
        "join"
    } else {
        "start"
    };
    CallButton { label, tip, green: !here && (people > 0 || call), action }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stages_words() {
        assert_eq!(speakers_heading(2), "SPEAKERS — 2");
        assert_eq!(audience_heading(5, 0), "AUDIENCE — 5");
        assert_eq!(audience_heading(5, 2), "AUDIENCE — 5 · 2 ✋");
        assert_eq!(empty_stage(true), "Nobody's on stage. Invite someone up from the audience.");
        assert_eq!(person_line(false, true), "Hand raised");
        assert_eq!((move_label(true, false), move_label(false, true), move_label(false, false)), ("Move to Audience", "Move to Stage", "Invite to Speak"));
    }

    #[test]
    fn the_call_button() {
        let b = call_button("group", "Family", false, 0, false);
        assert_eq!((b.label.as_str(), b.tip.as_str(), b.green, b.action), ("Start Call", "Start a call in Family", false, "start"));
        let b = call_button("group", "Family", false, 3, false);
        assert_eq!((b.label.as_str(), b.tip.as_str(), b.green, b.action), ("Join Call · 3", "Join the call in Family", true, "join"));
        let b = call_button("group", "Family", true, 3, true);
        assert_eq!((b.label.as_str(), b.tip.as_str(), b.green, b.action), ("Open Call", "You're in this call", false, "open"));
        let b = call_button("voice", "Lounge", false, 0, true);
        assert_eq!((b.label.as_str(), b.tip.as_str(), b.green, b.action), ("Join Voice", "You're in a call", true, "none"));
        assert_eq!(call_button("stage", "Town Hall", false, 0, false).label, "Join Stage");
    }
}
