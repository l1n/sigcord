//! Recent emoji and quick reactions (see DESIGN.md, Recent emoji and quick
//! reactions). Reactions to messages and texts sent count by themselves.
//!
//! ```text
//! recent_emoji {server?, limit?} → [{t: "unicode", emoji, files, shortcode}
//!   | {t: "custom", name, pack_id, pack_key, sticker_id, fallback}]
//!   (Frequently Used, best first: standard emoji anywhere, the server's
//!   own in it only; limit core's PICKER_RECENT)
//! quick_reactions → {emoji: [6], source: "signal" | "here" | "default"}
//! set_quick_reactions {emoji: [6]} → null  (kept on this device only)
//! reset_quick_reactions → null  (Signal's again, or its defaults)
//! call_reactions → [emoji]  (the quick ones, less soundboard sounds)
//! note_reaction_used {emoji: {t, v}, server?} → null
//!   (a reaction sent where the core doesn't see it, a story's)
//! ```

use super::Req;
use guild_core::{Client, ServerId};
use serde_json::{to_value, Value};

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    let server = |s: Option<String>| s.filter(|s| !s.is_empty()).map(ServerId);
    Ok(match req {
        Req::RecentEmoji { server: sv, limit } => to_value(c.recent_emoji(limit.unwrap_or(guild_core::emoji_use::PICKER_RECENT), server(sv).as_ref()))?,
        Req::QuickReactions => to_value(c.quick_reaction_info())?,
        Req::SetQuickReactions { emoji } => {
            c.set_quick_reactions(emoji)?;
            Value::Null
        }
        Req::ResetQuickReactions => {
            c.reset_quick_reactions()?;
            Value::Null
        }
        Req::CallReactions => to_value(c.call_reactions())?,
        Req::NoteReactionUsed { emoji, server: sv } => {
            c.note_reaction_used(&emoji, server(sv).as_ref());
            Value::Null
        }
        _ => unreachable!("not an emoji-use request"),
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

    /// On the demo: the quick reactions are Signal's defaults; reacting
    /// and sending fill Frequently Used (the server's emoji in it only);
    /// choosing and resetting the quick reactions.
    #[test]
    fn recent_emoji_and_quick_reactions_through_the_ffi() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let quick = ok(h, json!({"method": "quick_reactions"}));
        assert_eq!(quick, json!({"emoji": ["❤️", "👍", "👎", "😂", "😮", "😢"], "source": "default"}));
        assert_eq!(ok(h, json!({"method": "recent_emoji"})), json!([]));

        let servers = ok(h, json!({"method": "servers"}));
        let server = servers.as_array().unwrap().iter().find(|s| s["id"] != "home").expect("the demo's server")["id"].clone();
        let emoji = ok(h, json!({"method": "emoji", "server": server}));
        let name = emoji.as_array().unwrap().first().expect("the demo's server has emoji")["name"].clone();
        let channels = ok(h, json!({"method": "channels", "server": server}));
        let all: Vec<&Value> = channels["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap()).collect();
        let group = all.iter().find(|c| c["can_send"] == true && c["kind"] == "text").expect("a channel to send in")["group"].clone();

        ok(h, json!({"method": "start_text", "group": group, "text": format!("🦉 :{}:", name.as_str().unwrap())}));
        ok(h, json!({"method": "note_reaction_used", "emoji": {"t": "unicode", "v": "🎉"}}));
        // A quick one doesn't count.
        ok(h, json!({"method": "note_reaction_used", "emoji": {"t": "unicode", "v": "❤️"}}));
        let here = ok(h, json!({"method": "recent_emoji", "server": server}));
        let ts: Vec<&str> = here.as_array().unwrap().iter().map(|e| e["t"].as_str().unwrap()).collect();
        assert_eq!(ts, ["unicode", "unicode", "custom"], "{here}");
        assert_eq!((here[0]["emoji"].as_str(), here[1]["emoji"].as_str(), here[2]["name"].clone()), (Some("🎉"), Some("🦉"), name), "{here}");
        assert_eq!(here[0]["shortcode"], "tada");
        assert!(here[2]["pack_id"].is_string() && here[2]["sticker_id"].is_u64(), "drawn as a segment: {here}");
        assert_eq!(ok(h, json!({"method": "recent_emoji", "limit": 5})).as_array().unwrap().len(), 2, "outside the server, no custom");

        let mine = json!(["🦉", "✨", "❤️", "😂", "🙏", "🎉"]);
        ok(h, json!({"method": "set_quick_reactions", "emoji": mine}));
        assert_eq!(ok(h, json!({"method": "quick_reactions"})), json!({"emoji": mine, "source": "here"}));
        assert_eq!(ok(h, json!({"method": "call_reactions"})), json!(["🦉", "❤️", "😂", "🙏", "🎉"]), "✨ is a sound");
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "set_quick_reactions", "emoji": ["🦉"]}).to_string())).unwrap();
        assert!(bad["err"].is_string(), "{bad}");
        ok(h, json!({"method": "reset_quick_reactions"}));
        assert_eq!(ok(h, json!({"method": "quick_reactions"}))["source"], "default");
        stop(h);
    }
}
