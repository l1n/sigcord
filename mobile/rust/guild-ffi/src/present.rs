//! Jump to Present and the messages kept around a jump
//! (`guild_core::present`) for the phone.
//!
//! ```text
//! present_label {from_newest, view, unseen} → "4 new messages", "You're viewing older messages", or null
//! jump_limit {depth, limit}                  → messages to read so one depth back shows with context
//! held {count, read}                         → [from, to]: which messages a list keeps, reading the one at `read`
//! present_at_newest                          → 40.0: logical pixels from the newest that count as there
//! notice_bottom {rest, composer_top, bar_top} → where a notice's bottom edge goes: rest, or just above the
//!                                              composer and Jump to Present's bar (how far up each reaches;
//!                                              null: none, or not shown)
//! ```

use guild_core::present as p;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    PresentLabel { from_newest: f32, view: f32, unseen: usize },
    JumpLimit { depth: usize, limit: usize },
    Held { count: usize, read: usize },
    PresentAtNewest,
    NoticeBottom { rest: f32, #[serde(default)] composer_top: Option<f32>, #[serde(default)] bar_top: Option<f32> },
}

pub(crate) const METHODS: [&str; 5] = ["present_label", "jump_limit", "held", "present_at_newest", "notice_bottom"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::PresentLabel { from_newest, view, unseen } => json!(p::present_label(from_newest, view, unseen)),
        Req::JumpLimit { depth, limit } => json!(p::limit_for(depth, limit)),
        Req::Held { count, read } => json!(p::held(count, read)),
        Req::PresentAtNewest => json!(p::AT_NEWEST),
        Req::NoticeBottom { rest, composer_top, bar_top } => json!(p::notice_bottom(rest, composer_top, bar_top)),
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
        assert_eq!(ask(json!({"method": "present_label", "from_newest": 900.0, "view": 600.0, "unseen": 1}))["ok"], "1 new message");
        assert_eq!(ask(json!({"method": "present_label", "from_newest": 10.0, "view": 600.0, "unseen": 1}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "jump_limit", "depth": 45, "limit": 50}))["ok"], 65);
        assert_eq!(ask(json!({"method": "held", "count": 800, "read": 120}))["ok"], json!([0, 400]));
        assert_eq!(ask(json!({"method": "present_at_newest"}))["ok"], 40.0);
        assert_eq!(ask(json!({"method": "notice_bottom", "rest": 0.0, "bar_top": 70.0}))["ok"], 78.0);
        assert_eq!(ask(json!({"method": "notice_bottom", "rest": 88.0, "bar_top": null}))["ok"], 88.0);
        assert_eq!(ask(json!({"method": "notice_bottom", "rest": 0.0, "composer_top": 64.0}))["ok"], 72.0);
    }
}
