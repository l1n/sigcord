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

use serde::Serialize;

pub const END_STAGE: &str = "End Stage";
pub const MOVE_TO_AUDIENCE: &str = "Move to Audience";
pub const INVITE_TO_SPEAK: &str = "Invite to Speak";
/// A moderator in the audience, bringing themselves up.
pub const MOVE_TO_STAGE: &str = "Move to Stage";
/// A listener asking to speak: Discord's stage button (its hand, up).
pub const RAISE_HAND: &str = "Request to Speak";
pub const LOWER_HAND: &str = "Lower Hand";
/// The listener's mic, which only speakers have: the computer's tip on it,
/// the phone's line under the stage's title.
pub const AUDIENCE_NOTE: &str = "Only speakers can talk. Raise your hand to ask.";
/// Leaving a stage, as Discord's button says.
pub const LEAVE: &str = "Leave Quietly";
pub const OPTIONS: &str = "Stage Options";

/// "SPEAKERS — 2".
pub fn speakers_heading(n: usize) -> String {
    format!("SPEAKERS — {n}")
}

/// "AUDIENCE — 5", and how many hands are up ("AUDIENCE — 5 · 2 ✋").
pub fn audience_heading(n: usize, hands: usize) -> String {
    match hands {
        0 => format!("AUDIENCE — {n}"),
        h => format!("AUDIENCE — {n} · {h} ✋"),
    }
}

/// An empty stage, for a moderator (who can bring someone up) or not.
pub fn empty_stage(moderator: bool) -> &'static str {
    if moderator {
        "Nobody's on stage. Invite someone up from the audience."
    } else {
        "Nobody's on stage yet."
    }
}

/// Where someone is on the stage, under their name: "Speaker", "Hand
/// raised", "In the audience".
pub fn person_line(speaking: bool, hand: bool) -> &'static str {
    match (speaking, hand) {
        (true, _) => "Speaker",
        (false, true) => "Hand raised",
        _ => "In the audience",
    }
}

/// A moderator's choice for someone on a stage (`me`: ourselves).
pub fn move_label(speaking: bool, me: bool) -> &'static str {
    match (speaking, me) {
        (true, _) => MOVE_TO_AUDIENCE,
        (false, true) => MOVE_TO_STAGE,
        (false, false) => INVITE_TO_SPEAK,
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
    Words { end_stage: END_STAGE, raise_hand: RAISE_HAND, lower_hand: LOWER_HAND, audience_note: AUDIENCE_NOTE, leave: LEAVE, options: OPTIONS }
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
        (true, _) => "Open Call".to_string(),
        (false, "voice") => "Join Voice".into(),
        (false, "stage") => "Join Stage".into(),
        (false, _) if people > 0 => format!("Join Call · {people}"),
        _ => "Start Call".into(),
    };
    let tip = if here {
        "You're in this call".to_string()
    } else if busy {
        "You're in a call".to_string()
    } else if people > 0 || call {
        format!("Join the call in {name}")
    } else {
        format!("Start a call in {name}")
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
