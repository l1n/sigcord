//! Discord's inbox of recent mentions: see `guild_core::engine::inbox`.
//!
//! ```text
//! inbox {limit?: int (core's inbox_words::SHOWN; at most 200)} → [{message: MessageView,
//!   kind: "me"|"role"|"everyone"|"reply", server, server_name, chat,
//!   chat_kind, thread, thread_name, unread, place, why, preview}], newest first
//!   (place, why, preview: core's words, guild_core::inbox_words)
//! mark_inbox_read → int (the chats read; each sends {"type":"servers"})
//! ```

use super::{to_value, Req, Session};
use guild_core::Client;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) fn default_limit() -> usize {
    guild_core::inbox_words::SHOWN
}

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::Inbox { limit } => to_value(s.rt.block_on(c.inbox(limit.clamp(1, 200))))?,
        Req::MarkInboxRead => json!(s.rt.block_on(c.mark_inbox_read())),
        _ => unreachable!("not an inbox request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// The demo bots' mention of us is listed with where it was, as the
    /// badges count it; Mark all read reads it.
    #[test]
    fn the_demo_inbox_lists_mentions_and_reads_them() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let badges = |h: u64| ok(h, json!({"method": "servers"})).as_array().unwrap().iter().map(|s| s["mentions"].as_u64().unwrap_or(0)).sum::<u64>();
        // The demo starts with Dee's reply to us, bridged from Discord:
        // hers, with her picture, not her host Ada's.
        let first = ok(h, json!({"method": "inbox"}));
        let first = first.as_array().unwrap();
        assert_eq!(first.len(), 1, "only Dee's reply so far: {first:?}");
        let dee = &first[0]["message"];
        assert_eq!((first[0]["kind"].as_str(), dee["webhook"].as_str(), dee["bridged_from"].as_str()), (Some("reply"), Some("Dee"), Some("Discord")), "{dee}");
        assert!(dee["webhook_avatar"]["id"].is_string(), "{dee}");
        ok(h, json!({"method": "demo.extras", "wait": true}));
        let inbox_len = |h: u64| ok(h, json!({"method": "inbox"})).as_array().unwrap().len();
        let start = std::time::Instant::now();
        while inbox_len(h) < 2 && start.elapsed() < crate::test_wait::WAIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        let items = ok(h, json!({"method": "inbox"}));
        let items = items.as_array().unwrap();
        assert_eq!(items.len(), 2, "Ada's heads up, then Dee's reply: {items:?}");
        let i = &items[0];
        assert_eq!((i["kind"].as_str(), i["chat"].as_str(), i["chat_kind"].as_str(), i["server_name"].as_str()), (Some("me"), Some("general"), Some("text"), Some("Night Owls")));
        assert!(i["message"]["body"].as_str().unwrap().starts_with("heads up"), "{i}");
        // Core's words for it, which the phone draws.
        assert_eq!((i["place"].as_str(), i["why"].as_str()), (Some("#general · Night Owls"), None), "{i}");
        assert_eq!(items[1]["why"].as_str(), Some("replied to you"), "{}", items[1]);
        let unread = items.iter().filter(|i| i["unread"] == true).count() as u64;
        assert_eq!(unread, badges(h), "{items:?}");
        let times: Vec<u64> = items.iter().map(|i| i["message"]["sent_at"].as_u64().unwrap()).collect();
        assert!(times.windows(2).all(|w| w[0] >= w[1]), "newest first");
        for i in items {
            assert!(["me", "role", "everyone", "reply"].contains(&i["kind"].as_str().unwrap()), "{i}");
            assert!(!i["chat"].as_str().unwrap().is_empty());
            assert_eq!(i["server"].is_null(), i["server_name"].is_null());
        }
        assert_eq!(ok(h, json!({"method": "inbox", "limit": 1})).as_array().unwrap().len(), 1);

        let read = ok(h, json!({"method": "mark_inbox_read"})).as_u64().unwrap();
        assert_eq!(read > 0, unread > 0);
        assert_eq!(badges(h), 0);
        assert!(ok(h, json!({"method": "inbox"})).as_array().unwrap().iter().all(|i| i["unread"] == false));
        stop(h);
    }
}
