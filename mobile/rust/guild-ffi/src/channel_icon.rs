//! Which icon a chat gets (`guild_core::channel_icon`), for the phone's
//! lists; lib/core_icons.dart maps the name to its glyph.
//!
//! ```text
//! channel_icon {kind, locked?} → "text", "locked", "announcement", "forum", "media",
//!                                "voice", "stage", "group", "dm", "thread"
//! ```

use guild_core::channel_icon;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ChannelIcon {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        locked: bool,
    },
}

pub(crate) const METHODS: [&str; 1] = ["channel_icon"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ChannelIcon { kind, locked } => json!(channel_icon::icon(&kind, locked)),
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
        assert_eq!(ask(json!({"method": "channel_icon", "kind": "stage"}))["ok"], "stage");
        assert_eq!(ask(json!({"method": "channel_icon", "kind": "text", "locked": true}))["ok"], "locked");
        assert_eq!(ask(json!({"method": "channel_icon"}))["ok"], "text");
    }
}
