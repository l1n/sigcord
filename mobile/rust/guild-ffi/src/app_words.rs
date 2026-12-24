//! Words both apps draw (`guild_core::app_words`) for the phone: the
//! composer's placeholder and the menus' Mark As Read and Mark Unread.
//!
//! ```text
//! composer_placeholder {kind, name, note_to_self?} → "Message #general", "Message @Ada"
//!   (kind: a channel view's, or "thread")
//! app_words                          → {mark_read, mark_unread}
//! ```

use guild_core::app_words;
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
}

pub(crate) const METHODS: [&str; 2] = ["composer_placeholder", "app_words"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ComposerPlaceholder { kind, name, note_to_self } => json!(app_words::placeholder(&kind, &name, note_to_self)),
        Req::AppWords => json!(app_words::words()),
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
        assert!(ask(json!({"method": "composer_placeholder", "kind": "text"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
