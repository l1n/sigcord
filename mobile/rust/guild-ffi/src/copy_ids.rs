//! Developer Mode and what each menu offers to copy: see
//! `guild_core::engine::copy_ids` and DESIGN.md, Developer Mode. Every
//! long-press sheet asks `copy_items` for what it's about and draws the
//! answer; the text only goes to the phone's clipboard.
//!
//! ```text
//! developer_mode → bool
//! set_developer_mode {on: bool}
//! copy_items {target} → [{label, text, id}]
//!   target: {kind: "server", server} | {kind: "category", server, category}
//!         | {kind: "channel", group} | {kind: "thread", group, thread}
//!         | {kind: "message", group, author, sent_at} | {kind: "user", aci}
//!         | {kind: "role", server, role}
//!         | {kind: "emoji", name, pack_id, sticker_id}
//!         | {kind: "sticker_pack", pack_id}
//!   (a message's Copy Text first, id false; the ids only with Developer
//!   Mode on)
//! ```

use super::{to_value, Req};
use guild_core::Client;
use serde_json::Value;

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::DeveloperMode => Value::Bool(c.developer_mode()),
        Req::SetDeveloperMode { on } => {
            c.set_developer_mode(on);
            Value::Null
        }
        Req::CopyItems { target } => to_value(c.copy_items(&target))?,
        _ => unreachable!("not a copy request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// Off at first: a channel has nothing to copy. On: its ids, as
    /// {label, text, id}, and the server's; a target that isn't one is
    /// refused.
    #[test]
    fn developer_mode_and_a_channels_ids() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap()).find(|c| c["name"] == "general").unwrap().clone();
        let target = json!({"kind": "channel", "group": general["group"]});
        assert_eq!(ok(h, json!({"method": "developer_mode"})), json!(false));
        assert_eq!(ok(h, json!({"method": "copy_items", "target": target})), json!([]));
        ok(h, json!({"method": "set_developer_mode", "on": true}));
        assert_eq!(ok(h, json!({"method": "developer_mode"})), json!(true));
        assert_eq!(
            ok(h, json!({"method": "copy_items", "target": target})),
            json!([
                {"key": "channel", "label": "Copy Channel ID", "text": general["id"], "id": true},
                {"key": "group", "label": "Copy Signal Group ID", "text": general["group"], "id": true},
            ])
        );
        let server = ok(h, json!({"method": "copy_items", "target": {"kind": "server", "server": sid}}));
        assert_eq!(server[0], json!({"key": "server", "label": "Copy Server ID", "text": sid, "id": true}));
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "copy_items", "target": {"kind": "planet"}}).to_string())).unwrap();
        assert!(bad.get("err").is_some(), "{bad}");
    }
}
