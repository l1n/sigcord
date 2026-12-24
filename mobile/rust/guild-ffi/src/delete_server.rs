//! Delete Server, the owner's alone: see `guild_core::client` and
//! DESIGN.md, Deleting a server. The phone asks its question with
//! `delete_server_confirm` and checks the typed name with `typed_matches`
//! (pure.rs) first.
//!
//! ```text
//! delete_server {server} → {finished: bool}
//!   (the server is gone from the list at once; finished: false when its
//!   groups couldn't all be emptied yet, which a notice says and which
//!   carries on by itself)
//! ```

use super::{Req, Session};
use guild_core::{Client, ServerId};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::DeleteServer { server } => json!({"finished": s.rt.block_on(c.delete_server(&ServerId(server)))?}),
        _ => unreachable!("not a delete-server request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn answer(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    /// On the demo we own Night Owls: deleting it takes it off the list,
    /// for good. Asking for a server we don't own (or know) is refused.
    #[test]
    fn deleting_the_demo_server() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = answer(h, json!({"method": "servers"}))["ok"].clone();
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        assert!(answer(h, json!({"method": "delete_server", "server": "nope"}))["err"].as_str().unwrap().contains("unknown server"));
        let out = answer(h, json!({"method": "delete_server", "server": sid}));
        assert_eq!(out["ok"]["finished"], true, "{out}");
        assert!(!answer(h, json!({"method": "servers"}))["ok"].to_string().contains("Night Owls"));
        crate::stop(h);
    }
}
