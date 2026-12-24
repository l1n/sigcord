//! AutoMod's mention limit (`guild_core::automod_mentions`) for the phone.
//!
//! ```text
//! automod_mention_limit {limit?}  → MentionLimit {title, summary, min, max, value}
//! automod_mention_clamp {n}       → n kept to 1..=50
//! ```

use guild_core::automod_mentions as m;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    AutomodMentionLimit {
        #[serde(default)]
        limit: Option<u32>,
    },
    AutomodMentionClamp {
        n: i64,
    },
}

pub(crate) const METHODS: [&str; 2] = ["automod_mention_limit", "automod_mention_clamp"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::AutomodMentionLimit { limit } => json!(m::mention_limit(limit)),
        Req::AutomodMentionClamp { n } => json!(m::clamp(n)),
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
        assert_eq!(ask(json!({"method": "automod_mention_limit"}))["ok"]["summary"], "Off");
        assert_eq!(ask(json!({"method": "automod_mention_limit", "limit": 3}))["ok"]["value"], 3);
        assert_eq!(ask(json!({"method": "automod_mention_clamp", "n": 80}))["ok"], 50);
    }
}
