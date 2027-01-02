//! Viewed receipts: see `guild_core::engine::viewed` and DESIGN.md, Viewed
//! receipts. Our own view-once media and voice messages carry `viewed`
//! once someone has opened or played them.
//!
//! ```text
//! viewed {group, author, sent_at} → null
//!   (someone's voice message started playing here: the first time, our
//!   other devices are told, and its author too if the account sends read
//!   receipts; anything else, or a second play, is ignored)
//! message.viewed → {played, label: "Played by Ada", by: ["Ada"]}  (ours)
//! ```

use super::{parse_aci, Req};
use guild_core::client::group_id;
use guild_core::{Client, MessageRef};
use serde_json::Value;

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::Viewed { group, author, sent_at } => {
            c.viewed(&MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at });
            Value::Null
        }
        _ => unreachable!("not a viewed request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, session, start_session, stop};
    use guild_core::{Aci, MessageRef};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !f() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Playing Grace's voice message sends her a viewed receipt; Ada
    /// playing ours shows on it as "Played by Ada".
    #[test]
    fn a_voice_message_played_both_ways() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-viewed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        // The demo's bots post Grace's voice message if a clip is there.
        std::fs::write(dir.join("owl-hoot.m4a"), b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov").unwrap();
        ok(h, json!({"method": "demo.attachments", "dir": dir.to_string_lossy()}));
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap()["group"].clone();
        let voice = |h: u64, me: bool| {
            ok(h, json!({"method": "messages", "group": general, "limit": 100}))
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["is_me"] == me && m["attachments"][0]["voice"] == true)
                .cloned()
        };
        until("Grace's voice message", || voice(h, false).is_some());
        let theirs = voice(h, false).unwrap();
        assert!(theirs.get("viewed").is_none(), "{theirs}");
        let req = json!({"method": "viewed", "group": general, "author": theirs["author"], "sent_at": theirs["sent_at"]});
        assert_eq!(ok(h, req.clone()), Value::Null);
        ok(h, req);
        let (net, you, ada) = {
            let s = session(h).unwrap();
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().unwrap();
            (d.network.clone(), d.you.me(), d.bots[0].clone())
        };
        let grace = Aci(theirs["author"].as_str().unwrap().into());
        let at = theirs["sent_at"].as_u64().unwrap();
        // Ours alone (the demo's people have viewed our story: theirs too).
        let ours = || net.viewed_receipts().into_iter().filter(|r| r.0 == you).collect::<Vec<_>>();
        until("Grace gets one receipt", || ours() == vec![(you.clone(), grace.clone(), vec![at])]);

        // Ours, played by Ada.
        let clip = dir.join("voice-message.m4a");
        std::fs::write(&clip, b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov").unwrap();
        let mine = ok(h, json!({"method": "send_voice", "group": general, "path": clip.to_string_lossy()})).as_u64().unwrap();
        let g = guild_core::client::group_id(general.as_str().unwrap()).unwrap();
        until("Ada has it", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == mine));
        ada.viewed(&MessageRef { group: g, author: you.clone(), sent_at: mine });
        until("ours is played", || voice(h, true).is_some_and(|m| m["sent_at"] == mine && !m["viewed"].is_null()));
        assert_eq!(voice(h, true).unwrap()["viewed"], json!({"played": true, "label": "Played by Ada", "spoken": "Played by Ada", "by": ["Ada"], "people": [{"aci": ada.me(), "name": "Ada", "me": false}]}));
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
