//! Words both apps draw (`guild_core::app_words`) for the phone: the
//! composer's placeholder and the menus' Mark As Read and Mark Unread.
//!
//! ```text
//! composer_placeholder {kind, name, note_to_self?} → "Message #general", "Message @Ada"
//!   (kind: a channel view's, or "thread")
//! app_words                          → {mark_read, mark_unread}
//! button_words                       → {cancel, close, save, save_changes, back, done}
//! emoji_categories                   → {people: "People", nature: "Nature", …}: what
//!   each of the catalog's is called
//! begun {text}, ended {text}         → text with a capital first, or with a full
//!   stop unless it has one: what went wrong, as a sentence (guild_core::lang)
//! capitals {text}                    → a heading in capitals, where the language has them
//! in_a_row {way, parts}              → "Ada, Bo and Cy": whole phrases, one after the other
//!   (way: list, commas, said, facts, sentences; guild_core::lang::Row)
//! headed {heading, n}                → "Roles — 3"
//! independence                       → {short, full} (sigcord isn't Signal's:
//!   the first screen's line, and About's; guild_core::independence)
//! link_words                         → {open, copy, copied} (a link whose words
//!   aren't its address; guild_core::discord)
//! flavour {name, release}            → {updates, demo}
//!   (what a store's build shows and leaves out; guild_core::flavour)
//! ```

use guild_core::{app_words, button_words, lang};
use guild_core::emoji::{category_name, CATEGORIES};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ComposerPlaceholder {
        kind: String,
        name: String,
        #[serde(default)]
        note_to_self: bool,
    },
    AppWords,
    ButtonWords,
    EmojiCategories,
    Begun { text: String },
    Ended { text: String },
    Capitals { text: String },
    InARow { way: lang::Row, parts: Vec<String> },
    Headed { heading: String, n: usize },
    Independence,
    LinkWords,
    Flavour {
        name: String,
        release: bool,
    },
}

pub(crate) const METHODS: [&str; 12] =
    ["composer_placeholder", "app_words", "button_words", "emoji_categories", "begun", "ended", "capitals", "in_a_row", "headed", "independence", "link_words", "flavour"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ComposerPlaceholder { kind, name, note_to_self } => json!(app_words::placeholder(&kind, &name, note_to_self)),
        Req::AppWords => json!(app_words::words()),
        Req::ButtonWords => json!(button_words::WORDS),
        Req::EmojiCategories => json!(CATEGORIES.iter().map(|key| (*key, category_name(key))).collect::<std::collections::BTreeMap<_, _>>()),
        Req::Begun { text } => json!(lang::begun(&text)),
        Req::Ended { text } => json!(lang::ended(&text)),
        Req::Capitals { text } => json!(lang::capitals(&text)),
        Req::InARow { way, parts } => json!(lang::in_a_row(way, parts)),
        Req::Headed { heading, n } => json!(lang::headed(&heading, n)),
        Req::Independence => json!(guild_core::independence::words()),
        Req::LinkWords => json!(guild_core::discord::link_words()),
        Req::Flavour { name, release } => json!(guild_core::flavour::Flavour::parse(&name).shows(release)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "composer_placeholder", "kind": "dm", "name": "Ada"}))["ok"], "Message @Ada");
        assert_eq!(ask(json!({"method": "composer_placeholder", "kind": "voice", "name": "Lounge"}))["ok"], "Message Lounge");
        assert_eq!(ask(json!({"method": "app_words"}))["ok"]["mark_read"], "Mark As Read");
        assert_eq!(ask(json!({"method": "emoji_categories"}))["ok"]["flags"], "Flags");
        assert_eq!(ask(json!({"method": "link_words"}))["ok"]["open"], "Open link");
        assert_eq!(ask(json!({"method": "begun", "text": "no such thing"}))["ok"], "No such thing");
        assert_eq!(ask(json!({"method": "ended", "text": "no such thing"}))["ok"], "no such thing.");
        assert_eq!(ask(json!({"method": "capitals", "text": "Padding"}))["ok"], "PADDING");
        assert!(ask(json!({"method": "composer_placeholder", "kind": "text"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
