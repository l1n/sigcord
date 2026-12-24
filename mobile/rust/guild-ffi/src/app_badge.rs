//! The number on the app's icon: see `guild_core::engine::app_badge` and
//! DESIGN.md, The app badge. The same count as the desktop's Dock, read
//! from what core holds, so it's quick and sends nothing.
//!
//! ```text
//! app_badge {group?} → {count, chat?}
//!   (count: the icon's number, iOS's badge; chat: that chat's share of
//!   it, which its notification carries for Android's launchers)
//! ```

use super::Req;
use guild_core::client::group_id;
use guild_core::Client;
use serde_json::{json, Value};

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::AppBadge { group } => {
            let mut v = json!({"count": c.app_badge()});
            if let Some(g) = group {
                v["chat"] = c.chat_badge(&group_id(&g)?).into();
            }
            v
        }
        _ => unreachable!("not an app badge request"),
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

    /// The demo's badge is Home's unread and the servers' mentions, as the
    /// rail's; a Home chat's share is its unread.
    #[test]
    fn the_demo_badges_its_unread() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        let servers = || ok(h, json!({"method": "servers"}));
        while start.elapsed() < crate::test_wait::WAIT && servers()[0]["unread"].as_u64().unwrap_or(0) == 0 {
            next_change(h, Duration::from_millis(100));
        }
        let s = servers();
        let rail: u64 = s.as_array().unwrap().iter().map(|s| if s["id"] == "home" { s["unread"].as_u64().unwrap() } else { s["mentions"].as_u64().unwrap() }).sum();
        let b = ok(h, json!({"method": "app_badge"}));
        assert!(rail > 0);
        assert_eq!(b, json!({"count": rail}));
        let home = ok(h, json!({"method": "channels", "server": "home"}));
        let chat = home["categories"].as_array().unwrap().iter().flat_map(|k| k["channels"].as_array().unwrap().clone()).find(|c| c["unread"].as_u64().unwrap_or(0) > 0).unwrap();
        let b = ok(h, json!({"method": "app_badge", "group": chat["group"]}));
        assert_eq!(b["chat"], chat["unread"], "{b}");
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "app_badge", "group": "not base64!"}).to_string())).unwrap();
        assert!(bad.get("err").is_some());
        crate::stop(h);
    }
}
