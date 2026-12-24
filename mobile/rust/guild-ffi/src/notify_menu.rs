//! A menu's mute and notification entries (`guild_core::notify_menu`), for
//! the phone's sheets: which rows, their words and order, and the pages
//! they open, as the computer's menus draw them.
//!
//! ```text
//! notify_menu {place, level, muted, until?, now, clock24} → [Entry {kind, label, note,
//!   lengths, levels, footnote}] (place: {kind, name?, note_to_self?, in_category?};
//!   kind: "mute" opens its lengths, "unmute" unmutes, "levels" opens the levels)
//! category_target {server, category} → a category's notification settings' key
//! ```
//!
//! Times (until, now) are `{ms, offset}`, as pure.rs's (guild_core::when);
//! `until` null while muted: until turned back on.

use guild_core::notify_menu::{self, Place};
use guild_core::views::NotifyLevel;
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    NotifyMenu {
        place: Place,
        #[serde(default)]
        level: NotifyLevel,
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        until: Option<Local>,
        now: Local,
        #[serde(default)]
        clock24: bool,
    },
    CategoryTarget {
        server: String,
        category: String,
    },
}

pub(crate) const METHODS: [&str; 2] = ["notify_menu", "category_target"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::NotifyMenu { place, level, muted, until, now, clock24 } => json!(notify_menu::entries(&place, level, muted, until, now, clock24)),
        Req::CategoryTarget { server, category } => json!(notify_menu::category_target(&server, &category)),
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
        let now = json!({"ms": 1_765_810_800_000u64, "offset": 0});
        let m = ask(json!({"method": "notify_menu", "place": {"kind": "server"}, "level": "default", "muted": false, "now": now}));
        let rows: Vec<&str> = m["ok"].as_array().unwrap().iter().map(|e| e["label"].as_str().unwrap()).collect();
        assert_eq!(rows, ["Mute Server", "Notification Settings"], "{m}");
        assert_eq!(m["ok"][0]["kind"], "mute");
        assert_eq!(m["ok"][0]["lengths"][0], json!({"secs": 900, "label": "For 15 Minutes"}));
        assert_eq!(m["ok"][1]["kind"], "levels");
        let dm = ask(json!({"method": "notify_menu", "place": {"kind": "dm", "name": "Ada"}, "muted": true, "now": now}));
        assert_eq!(dm["ok"][0]["label"], "Unmute @Ada", "{dm}");
        assert_eq!(dm["ok"][0]["note"], "Muted until you turn it back on");
        assert_eq!(ask(json!({"method": "category_target", "server": "s", "category": "c"}))["ok"], "category:s:c");
        assert!(ask(json!({"method": "notify_menu", "place": {"kind": "server"}}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(super::route(r#"{"method":"notify_buttons"}"#).is_none());
    }
}
