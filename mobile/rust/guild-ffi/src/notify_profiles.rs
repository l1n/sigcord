//! Notification profiles (`guild_core::notify_profiles`), for the phone.
//! `{"type":"notify_profiles"}` says to read them again: another is on, or
//! none, or one was changed. What can be pressed carries its `op`.
//!
//! ```text
//! notify_profiles {clock24?} → {title, intro, rows: [row], new, notes}
//!          row: {id, name, emoji, color, on, line, from?, toggle: op, quick: [{label, op}], spoken}
//! notify_profile_on {clock24?} → {id, name, emoji, color, line, spoken}, or null: none is
//! notify_profile {id, clock24?} → one's page (`page::Page`), or null when it's gone
//! notify_profile_naming {id?} → the box for a name (`page::Naming`)
//! notify_profile_places {id, query?} → [{place: {name, kind, under, server?, peer?, group?}, on, op}]
//! change_notify_profile {op} → the profile it made, or null
//! call_rings {group} → whether a call from there rings now
//! ```

use crate::Session;
use guild_core::client::group_id;
use guild_core::notify_profiles::Op;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    NotifyProfiles { #[serde(default)] clock24: bool },
    NotifyProfileOn { #[serde(default)] clock24: bool },
    NotifyProfile { id: String, #[serde(default)] clock24: bool },
    NotifyProfileNaming { #[serde(default)] id: Option<String> },
    NotifyProfilePlaces { id: String, #[serde(default)] query: String },
    ChangeNotifyProfile { op: Op },
    CallRings { group: String },
}

const METHODS: [&str; 7] = ["notify_profiles", "notify_profile_on", "notify_profile", "notify_profile_naming", "notify_profile_places", "change_notify_profile", "call_rings"];

/// One of these requests, answered; None for every other method.
pub(crate) fn session_route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !METHODS.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    Some(match serde_json::from_value(head).map_err(anyhow::Error::from).and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => crate::refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, req: Req) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match req {
        Req::NotifyProfiles { clock24 } => json!(c.notify_profiles(clock24)),
        Req::NotifyProfileOn { clock24 } => json!(c.notify_profile_on(clock24)),
        Req::NotifyProfile { id, clock24 } => json!(c.notify_profile(&id, clock24)),
        Req::NotifyProfileNaming { id } => json!(c.notify_profile_naming(id.as_deref())),
        Req::NotifyProfilePlaces { id, query } => json!(c.notify_profile_places(&id, &query)),
        Req::ChangeNotifyProfile { op } => json!(c.change_notify_profile(&op)?),
        Req::CallRings { group } => json!(c.call_rings(&group_id(&group)?)),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    /// The phone's way through it on the demo: Signal's own profile is
    /// there, one is made, turned on and filled, and off again.
    #[test]
    fn a_profile_from_the_phone() {
        let h = start_session(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let ask = |req: Value| serde_json::from_str::<Value>(&call(h, &req.to_string())).unwrap();
        let ok = |req: Value| {
            let out = ask(req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let rows = || ok(json!({"method": "notify_profiles"}))["rows"].as_array().unwrap().clone();
        let start = std::time::Instant::now();
        while rows().is_empty() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for Signal's profile");
            std::thread::sleep(Duration::from_millis(20));
        }
        let sleep = rows().remove(0);
        assert_eq!((&sleep["name"], &sleep["from"], &sleep["on"]), (&json!("Sleep"), &json!("From Signal"), &json!(false)));
        assert_eq!(ok(json!({"method": "notify_profile", "id": sleep["id"]}))["can_edit"], false);
        assert_eq!(ok(json!({"method": "notify_profile_on"})), Value::Null);

        assert_eq!(ok(json!({"method": "notify_profile_naming"}))["suggested"][0], json!({"emoji": "💪", "name": "Work"}));
        let id = ok(json!({"method": "change_notify_profile", "op": {"op": "look", "name": "Work", "emoji": "💪"}}));
        let taken = ask(json!({"method": "change_notify_profile", "op": {"op": "look", "name": "Work"}}));
        assert!(taken["err"].as_str().unwrap().contains("already exists"), "{taken}");
        let found = ok(json!({"method": "notify_profile_places", "id": id, "query": "family"}));
        assert_eq!((&found[0]["place"]["name"], &found[0]["on"]), (&json!("Family"), &json!(false)));
        ok(json!({"method": "change_notify_profile", "op": found[0]["op"]}));
        let page = ok(json!({"method": "notify_profile", "id": id, "clock24": true}));
        assert_eq!((&page["allowed"][0]["place"]["name"], &page["times"]["start"]["text"]), (&json!("Family"), &json!("09:00")));
        while next_change(h, Duration::ZERO).is_some() {}
        ok(json!({"method": "change_notify_profile", "op": page["calls"]["op"]}));
        ok(json!({"method": "change_notify_profile", "op": page["row"]["toggle"]}));
        let start = std::time::Instant::now();
        while next_change(h, Duration::from_millis(100)).is_none_or(|c| c != r#"{"type":"notify_profiles"}"#) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for word of it");
        }
        let on = ok(json!({"method": "notify_profile_on"}));
        assert_eq!((&on["name"], &on["line"]), (&json!("Work"), &json!("On")));
        let family = found[0]["place"]["group"].clone();
        assert_eq!(ok(json!({"method": "call_rings", "group": family})), true);
        let other = ok(json!({"method": "notify_profile_places", "id": id, "query": "book club"}))[0]["place"]["group"].clone();
        assert_eq!(ok(json!({"method": "call_rings", "group": other})), false);
        ok(json!({"method": "change_notify_profile", "op": {"op": "off"}}));
        assert_eq!(ok(json!({"method": "notify_profile_on"})), Value::Null);
        ok(json!({"method": "change_notify_profile", "op": {"op": "delete", "id": id}}));
        assert_eq!(ok(json!({"method": "notify_profile", "id": id})), Value::Null);
        stop(h);
    }
}
