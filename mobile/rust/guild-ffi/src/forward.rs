//! Forwarding a message, for the phone: core's checks, files and sending
//! (guild-core's `client/forward.rs`), as the computer's picker has them.
//! The chats are `share_targets`, a search in them `share_matching`, and
//! the picker's words `chat_words`' `forward`.
//!
//! ```text
//! forward_message {group, author, sent_at, to: [group], note?, key}
//!                        → "Forwarded to Ada" (queued in each of `to`)
//! cancel_forward {key}   → null: the picker closed, so that one doesn't go
//! ```
//!
//! While its files are fetched, changes come as `{"type": "forwarding",
//! done, total, text}`.

use crate::refusal::bad_request;
use super::{refusal, Session};
use guild_core::ids::{Aci, GroupId, MessageRef};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum ForwardReq {
    ForwardMessage {
        group: String,
        author: String,
        sent_at: u64,
        to: Vec<String>,
        #[serde(default)]
        note: String,
        #[serde(default)]
        key: String,
    },
    CancelForward { key: String },
}

/// One of these, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    if !request.contains("forward") {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "forward_message" | "cancel_forward") {
        return None;
    }
    let out = serde_json::from_value::<ForwardReq>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: ForwardReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        ForwardReq::ForwardMessage { group, author, sent_at, to, note, key } => {
            // Not translated: the app's own mistake.
            let gid = |g: &str| GroupId::from_base64(g).map_err(|e| anyhow::anyhow!("bad group id: {e}"));
            let r = MessageRef { group: gid(&group)?, author: Aci(author), sent_at };
            let to = to.iter().map(|g| gid(g)).collect::<anyhow::Result<Vec<_>>>()?;
            json!(s.rt.block_on(c.forward(&r, &to, &note, &key))?)
        }
        ForwardReq::CancelForward { key } => {
            c.cancel_forward(&key);
            Value::Null
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ask(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = ask(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn a_message_goes_to_the_chats_picked() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let targets = ok(h, json!({"method": "share_targets"}));
        let chat = |name: &str| targets.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("{name} in {targets}"))["group"].clone();
        let (from, to) = (chat("general"), chat("Family"));
        let all = ok(h, json!({"method": "messages", "group": from, "limit": 50}));
        let m = all.as_array().unwrap().iter().rev().find(|m| m["actions"]["can_forward"] == true && m["body"] != "").unwrap().clone();
        let mut req = json!({"method": "forward_message", "group": from, "author": m["author"], "sent_at": m["sent_at"], "to": [to], "note": "look", "key": "k"});
        assert_eq!(ok(h, req.clone()), "Forwarded to Family");
        let there = ok(h, json!({"method": "messages", "group": to, "limit": 50}));
        let bodies: Vec<&Value> = there.as_array().unwrap().iter().map(|m| &m["body"]).collect();
        assert_eq!(bodies[bodies.len() - 2..], [&m["body"], &json!("look")]);

        // Closed before its call began.
        ok(h, json!({"method": "cancel_forward", "key": "early"}));
        req["key"] = json!("early");
        assert!(ask(h, req.clone()).get("err").is_some());
        // Core's words for why not.
        req["key"] = json!("again");
        req["to"] = json!([]);
        assert_eq!(ask(h, req)["err"], "Pick up to 5 chats");
        stop(h);
    }
}
