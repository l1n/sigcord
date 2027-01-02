//! What a screen reader says (`guild_core::spoken`), where a view can't
//! carry it: a message's line needs the phone's clock, and buttons that
//! show only a picture need a name.
//!
//! ```text
//! spoken_message {who, said, at, now, clock24} → "Ada, 8:55 PM, are you coming?, 2 reactions, 👍 2"
//!   (who, said: a message view's `spoken`)
//! spoken_reaction {label, count, mine} → "👍, 2 reactions, yours"
//! spoken_unread {name, n}              → "Mentions, 3 unread", "Mentions"
//! spoken_color {rgb}                   → "dark teal"
//! spoken_in_call {person: {name, talking, hand, presenting, video, muted, deafened}}
//!                                      → "Ada, talking, muted"
//! spoken_emoji {name}                  → "party parrot emoji"
//! spoken_news {was, now: [{key, ours?}]} → [key]: the open chat's messages to say as they come
//!   (`was`: its newest a moment ago; `now`: newest first)
//! spoken_does {what, to}               → "React with 👍", "Profile of Ada" (`what`: react_with, take_back,
//!   open_link, profile_of, about_emoji, remove, background)
//! spoken_words                         → {servers, back_to_chat, show_picture, …}
//! ```

use guild_core::spoken;
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    SpokenMessage { who: String, said: String, at: Local, now: Local, clock24: bool },
    SpokenReaction { label: String, count: u32, #[serde(default)] mine: bool },
    SpokenEmoji { name: String },
    SpokenColor { rgb: u32 },
    SpokenInCall { person: spoken::InCall },
    SpokenUnread { name: String, n: u32 },
    SpokenNews { was: String, now: Vec<spoken::Shown> },
    SpokenDoes { what: spoken::Does, to: String },
    SpokenWords,
}

pub(crate) const METHODS: [&str; 9] = ["spoken_does", "spoken_news", "spoken_color", "spoken_in_call", "spoken_unread", "spoken_message", "spoken_reaction", "spoken_emoji", "spoken_words"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::SpokenMessage { who, said, at, now, clock24 } => json!(spoken::message_line(&who, at, now, clock24, &said)),
        Req::SpokenReaction { label, count, mine } => json!(spoken::reaction(&label, count, mine)),
        Req::SpokenEmoji { name } => json!(spoken::emoji_name(&name)),
        Req::SpokenUnread { name, n } => json!(spoken::unread(&name, n)),
        Req::SpokenColor { rgb } => json!(spoken::color(rgb)),
        Req::SpokenInCall { person } => json!(spoken::in_call(&person)),
        Req::SpokenNews { was, now } => json!(spoken::news(&was, &now)),
        Req::SpokenDoes { what, to } => json!(spoken::does(what, &to)),
        Req::SpokenWords => json!(spoken::words()),
    })
}
