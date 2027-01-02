//! The quick switcher for the phone (guild_core::switcher): core ranks,
//! and core keeps what was opened lately, so the phone's list and the
//! desktop's ⌘K agree, threads included.
//!
//! ```text
//! note_visit {key}                   → null  (a chat's group, or a thread's id, was opened)
//! quick_switch {query, open?, limit?} → [SwitchItem]
//!   (best first; with nothing typed, what was opened lately first, leaving
//!   out `open`, what's on screen now; limit defaults to switcher::SHOWN)
//! ```

use crate::refusal::{bad_request, err_json, no};
use super::Session;
use guild_core::word;
use guild_core::switcher;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum SwitchReq {
    NoteVisit { key: String },
    QuickSwitch { query: String, #[serde(default)] open: Vec<String>, #[serde(default)] limit: Option<usize> },
}

/// A switcher request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "note_visit" | "quick_switch") {
        return None;
    }
    let out = serde_json::from_value::<SwitchReq>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: SwitchReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        SwitchReq::NoteVisit { key } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(key.len() <= 200, "not a chat or thread");
            c.note_visit(&key);
            Value::Null
        }
        SwitchReq::QuickSwitch { query, open, limit } => {
            anyhow::ensure!(query.len() <= 200, no(word!("Search for something shorter.")));
            let open: Vec<&str> = open.iter().map(String::as_str).collect();
            serde_json::to_value(c.quick_switch(&query, &open, limit.unwrap_or(switcher::SHOWN).clamp(1, 100)))?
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

    /// The demo's server id, #general's group and another text channel's.
    fn demo() -> (u64, String, String, String) {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let chans: Vec<Value> = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).collect();
        let group = |c: &Value| c["group"].as_str().unwrap().to_string();
        let general = chans.iter().find(|c| c["name"] == "general").unwrap();
        let other = chans.iter().find(|c| c["name"] != "general" && c["kind"] == "text").unwrap();
        (h, sid, group(general), group(other))
    }

    /// Prefixes narrow it; core remembers what was opened, and leaves out
    /// what's open now.
    #[test]
    fn ranks_and_remembers_visits() {
        let (h, sid, general, other) = demo();
        let gen = ok(h, json!({"method": "quick_switch", "query": "#general"}));
        assert_eq!((gen[0]["kind"].as_str(), gen[0]["name"].as_str()), (Some("channel"), Some("general")));
        assert!(gen.as_array().unwrap().iter().any(|x| x["group"] == general.as_str() && x["server"] == sid.as_str()));
        let owls = ok(h, json!({"method": "quick_switch", "query": "*", "limit": 5}));
        assert!(owls.as_array().unwrap().iter().all(|x| x["kind"] == "server"));
        assert!(ok(h, json!({"method": "quick_switch", "query": "#"})).as_array().unwrap().len() <= guild_core::switcher::SHOWN);

        ok(h, json!({"method": "note_visit", "key": other}));
        ok(h, json!({"method": "note_visit", "key": general}));
        let groups = |v: &Value| v.as_array().unwrap().iter().map(|x| x["group"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        let back = groups(&ok(h, json!({"method": "quick_switch", "query": ""})));
        assert!(back[..2].contains(&general) && back[..2].contains(&other), "both visits first: {back:?}");
        // General on screen (and read): the top is where we were before it.
        let open = groups(&ok(h, json!({"method": "quick_switch", "query": "", "open": [general]})));
        assert_eq!(open[0], other, "{open:?}");
        assert!(!open.contains(&general), "{open:?}");
        assert!(err(h, json!({"method": "quick_switch", "query": "x".repeat(300)})).contains("shorter"));
        assert!(err(h, json!({"method": "note_visit"})).contains("bad request"));
        stop(h);
    }
}
