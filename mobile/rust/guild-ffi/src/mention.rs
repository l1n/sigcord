//! @mentions for the phone's composer (guild_core::mention): the same list
//! and the same encoding as the desktop's, from core.
//!
//! ```text
//! mention_candidates {group, query, limit?}  → [{kind, aci, name, color, detail}]
//!   (best first; kind "person" | "everyone" | "here" | "role"; aci is
//!   empty but for a person; limit defaults to 9)
//! emoji_suggestions {group, query}           → [{label, insert, picture}]
//!   (what the composer's :query offers: guild_core::emoji::complete;
//!   picture is an emoji or custom segment)
//! mention_encode {text, mentions: [{start, len, aci}]} → string
//!   (the text with each picked mention, a range of it in UTF-16 code
//!   units as Dart counts, written as <@aci> for start_text, edit and
//!   send_attachment; a range that doesn't fit stays as typed)
//! ```

use super::Session;
use guild_core::client::group_id;
use guild_core::emoji::complete::SUGGESTIONS;
use guild_core::ids::Aci;
use guild_core::mention::{encode_mentions, utf16_range};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum MentionReq {
    MentionCandidates { group: String, #[serde(default)] query: String, #[serde(default)] limit: Option<usize> },
    EmojiSuggestions { group: String, query: String },
    MentionEncode { text: String, #[serde(default)] mentions: Vec<Picked> },
}

/// A picked mention: where it is in the text, in UTF-16 code units.
#[derive(Deserialize)]
struct Picked {
    start: usize,
    len: usize,
    aci: String,
}

/// A mention request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    let method = head.get("method")?.as_str()?;
    if !method.starts_with("mention_") && method != "emoji_suggestions" {
        return None;
    }
    let out = serde_json::from_value::<MentionReq>(head).map_err(|e| anyhow::anyhow!("bad request: {e}")).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

fn handle(s: &Arc<Session>, r: MentionReq) -> anyhow::Result<Value> {
    Ok(match r {
        MentionReq::MentionCandidates { group, query, limit } => serde_json::to_value(s.client()?.mention_candidates(&group_id(&group)?, &query, limit.unwrap_or(9)))?,
        MentionReq::EmojiSuggestions { group, query } => serde_json::to_value(s.client()?.emoji_suggestions(&group_id(&group)?, &query, SUGGESTIONS))?,
        MentionReq::MentionEncode { text, mentions } => {
            let picks: Vec<_> = mentions.into_iter().filter_map(|m| Some((utf16_range(&text, m.start, m.len)?, Aci(m.aci)))).collect();
            json!(encode_mentions(&text, &picks))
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

    /// The demo's #general.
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
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap();
        (h, general["group"].clone())
    }

    #[test]
    fn candidates_come_from_core_people_first() {
        let (h, g) = demo();
        let all = ok(h, json!({"method": "mention_candidates", "group": g, "query": ""}));
        let all = all.as_array().unwrap();
        assert!(!all.is_empty() && all.len() <= 9, "{all:?}");
        assert_eq!(all[0]["kind"], "person");
        let first_group = all.iter().position(|c| c["kind"] != "person");
        assert!(first_group.is_none_or(|i| all[i..].iter().all(|c| c["kind"] != "person" && c["aci"] == "")), "groups after people: {all:?}");
        // Narrowed by the query, and every one a match.
        let name = all[0]["name"].as_str().unwrap().to_lowercase();
        let q = &name[..2.min(name.len())];
        let some = ok(h, json!({"method": "mention_candidates", "group": g, "query": q, "limit": 3}));
        assert!(some.as_array().unwrap().len() <= 3);
        assert!(some.as_array().unwrap().iter().all(|c| c["name"].as_str().unwrap().to_lowercase().contains(q)));
        assert!(ok(h, json!({"method": "mention_candidates", "group": g, "query": "zzzzqqq"})).as_array().unwrap().is_empty());
        stop(h);
    }

    #[test]
    fn encodes_picked_ranges_counted_as_dart_counts() {
        let (h, _) = demo();
        let ada = "a0000000-0000-4000-8000-000000000001";
        let sam = "50000000-0000-4000-8000-000000000002";
        // "🦉" is two UTF-16 code units: the ranges count it so.
        let text = "🦉 @Ada hi @Adam, @Sam";
        let out = ok(h, json!({"method": "mention_encode", "text": text, "mentions": [{"start": 3, "len": 4, "aci": ada}, {"start": 18, "len": 4, "aci": sam}]}));
        assert_eq!(out, format!("🦉 <@{ada}> hi @Adam, <@{sam}>"));
        // A range that doesn't fit the text stays as typed.
        let out = ok(h, json!({"method": "mention_encode", "text": "@Ada", "mentions": [{"start": 1, "len": 9, "aci": ada}]}));
        assert_eq!(out, "@Ada");
        assert_eq!(ok(h, json!({"method": "mention_encode", "text": "plain"})), "plain");
        stop(h);
    }
}
