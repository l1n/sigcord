//! The emoji picker's search: guild-core's [`guild_core::emoji::search`],
//! the one the desktop uses, so the phone ranks the same way.
//!
//! ```text
//! emoji.search {query, server?, limit?} → [{t: "custom", name, pack_id, pack_key, sticker_id, fallback}
//!   | {emoji, name, shortcode, category, files}]
//!   (the server's own first, only with `server`, as the picker shows them;
//!   then standard emoji; limit 400)
//! ```

use crate::refusal::no;
use super::Req;
use guild_core::word;
use guild_core::emoji::{cached_catalog, search, SEARCH_LIMIT};
use guild_core::{Client, HOME};
use serde_json::{to_value, Value};

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::EmojiSearch { query, server, limit } => {
            anyhow::ensure!(query.len() <= 200, no(word!("Search for something shorter.")));
            let custom = match server.filter(|s| !s.is_empty() && s != HOME) {
                Some(s) => c.emoji(&s),
                None => vec![],
            };
            to_value(search(&query, &custom, cached_catalog(), limit.unwrap_or(SEARCH_LIMIT).clamp(1, 2000)))?
        }
        _ => unreachable!("not an emoji search"),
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

    /// On the demo: the server's own first (as custom segments), only with
    /// a server; then standard ones, as catalog entries.
    #[test]
    fn the_core_search_through_the_ffi() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let server = servers.as_array().unwrap().iter().find(|s| s["id"] != "home").expect("the demo's server")["id"].clone();
        let emoji = ok(h, json!({"method": "emoji", "server": server}));
        let name = emoji.as_array().unwrap().first().expect("the demo's server has emoji")["name"].as_str().unwrap().to_string();

        let found = ok(h, json!({"method": "emoji.search", "query": format!(":{name}:"), "server": server}));
        assert_eq!(found[0]["t"], "custom");
        assert_eq!(found[0]["name"], name.as_str());
        for elsewhere in [json!({"method": "emoji.search", "query": name}), json!({"method": "emoji.search", "query": name, "server": "home"})] {
            assert!(ok(h, elsewhere).as_array().unwrap().iter().all(|e| e.get("t").is_none()), "none of the server's outside it");
        }

        let fire = ok(h, json!({"method": "emoji.search", "query": "fire", "limit": 3}));
        assert_eq!(fire.as_array().unwrap().len(), 3);
        assert_eq!(fire[0]["emoji"], "🔥");
        assert_eq!(fire[0]["shortcode"], "fire");
        assert_eq!(fire[0]["files"][0], "1f525.png");
        assert_eq!(ok(h, json!({"method": "emoji.search", "query": " :: "})), json!([]));
        assert_eq!(ok(h, json!({"method": "emoji.search", "query": "zzqxj"})), json!([]));
        let long: Value = serde_json::from_str(&call(h, &json!({"method": "emoji.search", "query": "x".repeat(300)}).to_string())).unwrap();
        assert!(long["err"].as_str().unwrap().contains("shorter"));
        stop(h);
    }
}
