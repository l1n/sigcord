//! Mark Unread and how the open chat reads, for the phone: see
//! guild-core's `engine/mark_unread.rs` (DESIGN.md, Navigation: Mark
//! Unread). Nothing here is sent to Signal.
//!
//! ```text
//! mark_unread {group, author, sent_at} → null
//!   (someone else's message, where its actions' can_mark_unread says: it
//!   and what follows are unread again; take unread_marker again after it)
//! mark_chat_unread {group} → null
//!   (a chat's menu, where its can_mark_unread says: marked, Signal's way)
//! open_chat {group} → {author, sent_at, count, more, depth, acted} or null
//!   (a chat is opened, the open one again too: a new visit, so a mark no
//!   longer holds; its NEW line, as unread_marker, before read_open reads it)
//! read_open {group, at_newest?} → "read", "waits" or "held"
//!   (the open chat shows its messages: read them, unless marked unread
//!   during this visit (held). waits: the setting below is on and its
//!   newest message isn't in view (at_newest): say so when it is.
//!   mark_read reads it whatever)
//! back_to_chat {group} → a NEW line, as open_chat's, or null
//!   (in front again with this chat open: the line for what came
//!   meanwhile, before read_open reads it. Not a new visit)
//! notified_thread {group, ours?} → {thread, author, sent_at} or null
//!   (a tap on the chat's notification: its newest message is in this
//!   thread, which opens over the chat; core's engine/arrive.rs. ours: our
//!   message sent then, for one about reactions to it)
//! read_at_newest → bool; set_read_at_newest {on} → null
//!   (the setting; core's engine/read_at_newest.rs)
//! ```

use super::{parse_aci, Session};
use guild_core::client::group_id;
use guild_core::MessageRef;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum MarkReq {
    MarkUnread { group: String, author: String, sent_at: u64 },
    MarkChatUnread { group: String },
    OpenChat { group: String },
    ReadOpen {
        group: String,
        #[serde(default)]
        at_newest: bool,
    },
    BackToChat { group: String },
    NotifiedThread {
        group: String,
        #[serde(default)]
        ours: Option<u64>,
    },
    ReadAtNewest,
    SetReadAtNewest { on: bool },
}

/// A Mark Unread request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "mark_unread" | "mark_chat_unread" | "open_chat" | "read_open" | "back_to_chat" | "notified_thread" | "read_at_newest" | "set_read_at_newest") {
        return None;
    }
    let out = serde_json::from_value::<MarkReq>(head).map_err(|e| anyhow::anyhow!("bad request: {e}")).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

fn handle(s: &Arc<Session>, r: MarkReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        MarkReq::MarkUnread { group, author, sent_at } => {
            c.mark_unread(&MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at })?;
            Value::Null
        }
        MarkReq::MarkChatUnread { group } => {
            c.mark_chat_unread(&group_id(&group)?)?;
            Value::Null
        }
        MarkReq::OpenChat { group } => serde_json::to_value(c.open_chat(&group_id(&group)?))?,
        MarkReq::ReadOpen { group, at_newest } => serde_json::to_value(c.read_open(&group_id(&group)?, at_newest))?,
        MarkReq::BackToChat { group } => serde_json::to_value(c.back_to_chat(&group_id(&group)?))?,
        MarkReq::NotifiedThread { group, ours } => serde_json::to_value(c.notified_thread(&group_id(&group)?, ours))?,
        MarkReq::ReadAtNewest => Value::Bool(c.read_at_newest()),
        MarkReq::SetReadAtNewest { on } => {
            c.set_read_at_newest(on);
            Value::Null
        }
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

    fn err(h: u64, req: Value) -> String {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        out["err"].as_str().unwrap_or_else(|| panic!("{req} -> {out}")).to_string()
    }

    /// The demo, ready: its handle and Night Owls' id.
    fn demo() -> (u64, Value) {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        (h, sid)
    }

    fn chan(h: u64, server: &Value, name: &str) -> Value {
        let tree = ok(h, json!({"method": "channels", "server": server}));
        tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == name).unwrap()
    }

    /// #general opened and read, Mark Unread on someone else's message:
    /// unread from there, held while it stays open, read when opened again.
    #[test]
    fn a_message_marked_unread_stays_unread_until_the_chat_is_opened_again() {
        let (h, sid) = demo();
        let g = chan(h, &sid, "general")["group"].clone();
        ok(h, json!({"method": "open_chat", "group": g}));
        ok(h, json!({"method": "read_open", "group": g}));
        assert_eq!(chan(h, &sid, "general")["unread"], 0);

        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
        let msgs = msgs.as_array().unwrap();
        let theirs = msgs.iter().rev().find(|m| m["is_me"] == false && m["actions"]["can_mark_unread"] == true).expect("someone else's message");
        let ours = msgs.iter().find(|m| m["is_me"] == true);
        if let Some(m) = ours {
            assert_eq!(m["actions"]["can_mark_unread"], false, "ours never count as unread");
        }
        ok(h, json!({"method": "mark_unread", "group": g, "author": theirs["author"], "sent_at": theirs["sent_at"]}));
        assert!(chan(h, &sid, "general")["unread"].as_u64().unwrap() >= 1);
        let m = ok(h, json!({"method": "unread_marker", "group": g}));
        assert_eq!((m["author"].clone(), m["sent_at"].clone()), (theirs["author"].clone(), theirs["sent_at"].clone()));

        // The open chat's reading leaves it.
        ok(h, json!({"method": "read_open", "group": g}));
        assert!(chan(h, &sid, "general")["unread"].as_u64().unwrap() >= 1, "still unread while it's open");
        // Opened again: its line is there, then it's read.
        let m = ok(h, json!({"method": "open_chat", "group": g}));
        assert_eq!(m["sent_at"], theirs["sent_at"]);
        ok(h, json!({"method": "read_open", "group": g}));
        assert_eq!(chan(h, &sid, "general")["unread"], 0);

        assert!(err(h, json!({"method": "mark_unread", "group": g, "author": theirs["author"], "sent_at": 1})).contains("can't be marked unread"));
        stop(h);
    }

    /// The setting: an open chat waits for its newest message, then is
    /// read; and the line for what came while the app was away.
    #[test]
    fn reading_waits_for_the_newest_message() {
        let (h, sid) = demo();
        let g = chan(h, &sid, "general")["group"].clone();
        ok(h, json!({"method": "open_chat", "group": g}));
        assert_eq!(ok(h, json!({"method": "read_open", "group": g})), "read", "off: on screen is enough");
        assert_eq!(ok(h, json!({"method": "back_to_chat", "group": g})), Value::Null);
        assert_eq!(ok(h, json!({"method": "read_at_newest"})), false);
        ok(h, json!({"method": "set_read_at_newest", "on": true}));
        assert_eq!(ok(h, json!({"method": "read_at_newest"})), true);
        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
        let theirs = msgs.as_array().unwrap().iter().rev().find(|m| m["actions"]["can_mark_unread"] == true).unwrap().clone();
        ok(h, json!({"method": "mark_unread", "group": g, "author": theirs["author"], "sent_at": theirs["sent_at"]}));
        assert_eq!(ok(h, json!({"method": "read_open", "group": g, "at_newest": true})), "held");
        ok(h, json!({"method": "open_chat", "group": g}));
        assert_eq!(ok(h, json!({"method": "read_open", "group": g})), "waits");
        assert_eq!(ok(h, json!({"method": "back_to_chat", "group": g}))["sent_at"], theirs["sent_at"]);
        assert!(chan(h, &sid, "general")["unread"].as_u64().unwrap() >= 1);
        assert_eq!(ok(h, json!({"method": "read_open", "group": g, "at_newest": true})), "read");
        assert_eq!(chan(h, &sid, "general")["unread"], 0);
        stop(h);
    }

    /// A chat's menu offers Mark Unread where Mark as read isn't; marked,
    /// it shows as marked unread and offers Mark as read, until read.
    #[test]
    fn a_whole_chat_marked_unread() {
        let (h, sid) = demo();
        let g = chan(h, &sid, "general")["group"].clone();
        ok(h, json!({"method": "mark_read", "group": g}));
        let c = chan(h, &sid, "general");
        assert_eq!((c["can_mark_read"].clone(), c["can_mark_unread"].clone()), (json!(false), json!(true)));
        ok(h, json!({"method": "mark_chat_unread", "group": g}));
        let c = chan(h, &sid, "general");
        assert_eq!((c["marked_unread"].clone(), c["can_mark_read"].clone(), c["can_mark_unread"].clone()), (json!(true), json!(true), json!(false)));
        ok(h, json!({"method": "mark_read", "group": g}));
        assert_eq!(chan(h, &sid, "general")["marked_unread"], false);
        stop(h);
    }
}
