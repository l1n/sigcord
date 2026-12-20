//! The share picker's chats (guild-core's `share.rs`): Signal's own
//! first, then each server's that take a plain message. Its search is
//! `sg_pure`'s `share_matching`.
//!
//! ```text
//! share_targets → [{group, name, server, server_name, kind, note_to_self}]
//!   (server null and server_name "Signal" for Signal's own chats)
//! ```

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

    /// On the demo: Signal's chats first, then the servers' channels we
    /// may post a message in, and the search through sg_pure.
    #[test]
    fn share_targets_on_the_demo() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let targets = ok(h, json!({"method": "share_targets"}));
        let list = targets.as_array().unwrap();
        assert!(!list.is_empty());
        let first_server = list.iter().position(|t| !t["server"].is_null()).expect("a server's channel");
        assert!(first_server > 0 && list[..first_server].iter().all(|t| t["server_name"] == "Signal"), "Signal's first: {list:?}");
        assert!(list[first_server..].iter().all(|t| !t["server"].is_null()), "then the servers'");
        assert!(list.iter().all(|t| ["text", "announcement", "dm", "group"].contains(&t["kind"].as_str().unwrap())), "{list:?}");
        let found = crate::pure::pure(&json!({"method": "share_matching", "targets": targets, "query": "night owls"}).to_string());
        let found: Value = serde_json::from_str(&found).unwrap();
        let found = found["ok"].as_array().unwrap().clone();
        assert!(!found.is_empty() && found.iter().all(|t| t["server_name"] == "Night Owls"), "{found:?}");
        stop(h);
    }
}
