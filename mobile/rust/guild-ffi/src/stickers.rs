//! Stickers (see DESIGN.md, Stickers): sending one through the outbox, the
//! picker's shelf of packs, Recents, search, and managing packs.
//!
//! ```text
//! start_sticker {group, pack_id, pack_key, sticker_id, emoji?, reply_to?, server?, thread?} → int
//!   (its timestamp once queued: it shows at once with `sending`, as a
//!   text does, and quotes `reply_to` as one does; with `server` and
//!   `thread` it's in that thread, as start_in_thread's text is;
//!   retry_send / discard_send work on it. send_sticker stays, for what needs to wait
//!   for the end)
//! sticker_shelf {server?} → [{pack: {pack_id, pack_key}, title,
//!   source: "server" | "mine", installed, emoji, cover}]
//!   (in a server its packs first, then ours in our order; without one ours)
//! recent_stickers → [{pack, sticker_id, emoji}]  (newest first, at most 20)
//! search_stickers {server?, query} → [{pack, sticker_id, emoji}]
//!   (by emoji, an emoji's name, or a pack's title)
//! set_sticker_order {packs: [pack_id]} → null  (our installed packs' order)
//! remove_sticker_pack {server, pack_id} → null  (a pack added to a server)
//! move_sticker_pack {server, pack_id, to} → null
//! demo.sticker_chat {count?} → {group}
//!   (the demo only: an animated and a big still pack installed for you,
//!   and Grace sending `count` (24) stickers into #memes; once a run)
//! sticker_pack_view {pack_id, pack_key, server?, sticker_id?} →
//!   {pack, title, author, summary, stickers: [{pack, sticker_id, emoji}],
//!    marked?, cover, installed, in_server,
//!    actions: [{action: "install" | "remove" | "add_to_server", label,
//!               primary}],
//!    link, error?}
//!   (the pack view, DESIGN.md, Stickers: opened from a sticker in a
//!   message, `sticker_id` marked, or from a pack link; `server` is the
//!   open one, for Add to server. A pack that can't be read gives `error`)
//! sticker_pack_act {pack_id, pack_key, action, server?} → "what was done"
//!   (one of the view's actions; the words to show once it's done)
//! ```

use super::{replied, Req, Session};
use guild_core::client::group_id;
use guild_core::{Client, PackRef, ServerId, Sticker};
use serde_json::{json, to_value, Value};
use std::sync::{Arc, Mutex};

/// The demo's sticker chat, made once per session: (the session, its
/// server, the group).
static DEMO_CHAT: Mutex<Option<(usize, String, String)>> = Mutex::new(None);

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    let server = |s: Option<String>| s.filter(|s| !s.is_empty()).map(ServerId);
    Ok(match req {
        Req::StartSticker { group, pack_id, pack_key, sticker_id, emoji, reply_to, server: sv, thread } => {
            let g = group_id(&group)?;
            let st = Sticker { pack: PackRef { pack_id, pack_key }, sticker_id, emoji };
            let r = replied(g, reply_to)?;
            json!(match (sv, thread) {
                (Some(sv), Some(t)) => s.rt.block_on(c.start_sticker_in_thread(&ServerId(sv), &t, st, r.as_ref()))?,
                _ => s.rt.block_on(c.start_sticker_reply(&g, st, r.as_ref()))?,
            })
        }
        Req::StickerShelf { server: sv } => to_value(s.rt.block_on(c.sticker_shelf(server(sv).as_ref())))?,
        Req::RecentStickers => to_value(c.recent_stickers())?,
        Req::SearchStickers { server: sv, query } => to_value(s.rt.block_on(c.search_stickers(server(sv).as_ref(), &query)))?,
        Req::SetStickerOrder { packs } => {
            c.set_sticker_order(packs)?;
            Value::Null
        }
        Req::RemoveStickerPack { server, pack_id } => {
            s.rt.block_on(c.remove_sticker_pack(&ServerId(server), &pack_id))?;
            Value::Null
        }
        Req::MoveStickerPack { server, pack_id, to } => {
            s.rt.block_on(c.move_sticker_pack(&ServerId(server), &pack_id, to))?;
            Value::Null
        }
        Req::DemoStickerChat { count } => {
            let (grace, sid) = {
                let d = s.demo.lock().unwrap();
                // Not translated: the demo.
                let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
                (d.bots[1].clone(), d.server.clone())
            };
            let me = Arc::as_ptr(s) as usize;
            if let Some((_, _, g)) = DEMO_CHAT.lock().unwrap().clone().filter(|(at, made_in, _)| (*at, made_in) == (me, &sid.0)) {
                return Ok(json!({ "group": g }));
            }
            let g = s.rt.block_on(guild_core::demo::sticker_chat(c, &grace, &sid, "memes", count.unwrap_or(24).min(200)))?.to_base64();
            *DEMO_CHAT.lock().unwrap() = Some((me, sid.0.clone(), g.clone()));
            json!({ "group": g })
        }
        Req::StickerPackView { pack_id, pack_key, server: sv, sticker_id } => {
            to_value(s.rt.block_on(c.sticker_pack_view(&PackRef { pack_id, pack_key }, server(sv).as_ref(), sticker_id)))?
        }
        Req::StickerPackAct { pack_id, pack_key, action, server: sv } => json!(s.rt.block_on(c.act_on_sticker_pack(&PackRef { pack_id, pack_key }, action, server(sv).as_ref()))?),
        _ => unreachable!("not a sticker request"),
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

    /// The demo's chat of stickers, then the picker's calls: the shelf
    /// (installed packs, covers), one tap queues a sticker that shows at
    /// once and lands in Recents, search, reordering, and the bytes.
    #[test]
    fn the_sticker_picker_through_the_ffi() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let g = ok(h, json!({"method": "demo.sticker_chat", "count": 4}))["group"].clone();
        assert_eq!(ok(h, json!({"method": "demo.sticker_chat"}))["group"], g, "made once");
        let stickers = |h: u64| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().iter().filter(|m| m["sticker"].is_object()).count();
        let start = std::time::Instant::now();
        while stickers(h) < 4 {
            assert!(start.elapsed() < crate::test_wait::WAIT, "Grace's 4 stickers arrive: {}", stickers(h));
            std::thread::sleep(Duration::from_millis(20));
        }

        let shelf = ok(h, json!({"method": "sticker_shelf"}));
        let titles: Vec<&str> = shelf.as_array().unwrap().iter().filter_map(|p| p["title"].as_str()).collect();
        assert!(titles.contains(&"Bouncy") && titles.contains(&"Doodles"), "{shelf}");
        let bouncy = shelf.as_array().unwrap().iter().find(|p| p["title"] == "Bouncy").unwrap().clone();
        assert_eq!((bouncy["source"].as_str(), bouncy["installed"].as_bool(), bouncy["cover"].as_u64()), (Some("mine"), Some(true), Some(0)), "{bouncy}");

        let (pack_id, pack_key) = (bouncy["pack"]["pack_id"].clone(), bouncy["pack"]["pack_key"].clone());
        ok(h, json!({"method": "demo_send_trouble", "plan": [[300, false]]}));
        let at = ok(h, json!({"method": "start_sticker", "group": g, "pack_id": pack_id, "pack_key": pack_key, "sticker_id": 2, "emoji": "😀"}));
        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
        let mine = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at && m["is_me"] == true).expect("it shows at once").clone();
        assert!(mine["sending"].is_object() && mine["sticker"]["sticker_id"] == 2, "{mine}");
        let recent = ok(h, json!({"method": "recent_stickers"}));
        assert_eq!((recent[0]["pack"]["pack_id"].clone(), recent[0]["sticker_id"].as_u64()), (pack_id.clone(), Some(2)), "{recent}");

        let found = ok(h, json!({"method": "search_stickers", "query": "bouncy"}));
        assert!(!found.as_array().unwrap().is_empty() && found.as_array().unwrap().iter().all(|s| s["pack"]["pack_id"] == pack_id), "{found}");

        let doodles = shelf.as_array().unwrap().iter().find(|p| p["title"] == "Doodles").unwrap()["pack"]["pack_id"].clone();
        ok(h, json!({"method": "set_sticker_order", "packs": [doodles, pack_id]}));
        let shelf = ok(h, json!({"method": "sticker_shelf"}));
        let mine: Vec<&str> = shelf.as_array().unwrap().iter().filter(|p| p["source"] == "mine").filter_map(|p| p["title"].as_str()).collect();
        assert_eq!(&mine[..2], ["Doodles", "Bouncy"], "{shelf}");

        let img = ok(h, json!({"method": "sticker_image", "pack_id": pack_id, "pack_key": pack_key, "sticker_id": 0}));
        assert!(img.as_str().is_some_and(|b| b.len() > 100), "the bytes, base64");
        stop(h);
    }

    /// A sticker Grace sent opens her pack: its view with that sticker
    /// marked, Add (ours, the demo's owner) and Add to the server, each
    /// done through `sticker_pack_act` with the words to show.
    #[test]
    fn a_sticker_opens_its_pack_through_the_ffi() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let st = ok(h, json!({"method": "demo.stickers"}));
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let (pack_id, pack_key) = (st["pack_id"].clone(), st["pack_key"].clone());
        let view = |sticker: Value| ok(h, json!({"method": "sticker_pack_view", "pack_id": pack_id, "pack_key": pack_key, "server": sid, "sticker_id": sticker}));
        let v = view(json!(1));
        assert_eq!(v["stickers"].as_array().map(Vec::len), Some(3), "{v}");
        assert_eq!((v["marked"].as_u64(), v["cover"].as_u64(), v["installed"].as_bool(), v["in_server"].as_bool()), (Some(1), Some(1), Some(false), Some(false)), "{v}");
        assert!(v["summary"].as_str().is_some_and(|s| s.starts_with("3 stickers")), "{v}");
        assert!(v["link"].as_str().is_some_and(|l| l.starts_with("https://signal.art/addstickers/#pack_id=")));
        assert!(v.get("error").is_none());
        let actions: Vec<(&str, &str)> = v["actions"].as_array().unwrap().iter().map(|a| (a["action"].as_str().unwrap(), a["label"].as_str().unwrap())).collect();
        assert_eq!(actions, [("install", "Add to my stickers"), ("add_to_server", "Add to Night Owls")]);
        let act = |action: &str| ok(h, json!({"method": "sticker_pack_act", "pack_id": pack_id, "pack_key": pack_key, "action": action, "server": sid}));
        let title = v["title"].as_str().unwrap().to_string();
        assert_eq!(act("install"), json!(format!("Added {title} to your stickers.")));
        assert_eq!(view(Value::Null)["actions"][0]["action"], "remove");
        assert_eq!(act("add_to_server"), json!(format!("Added {title} to Night Owls.")));
        let v = view(Value::Null);
        assert_eq!((v["in_server"].as_bool(), v["actions"].as_array().map(Vec::len)), (Some(true), Some(1)), "{v}");
        assert_eq!(act("remove"), json!(format!("Removed {title} from your stickers.")));
        // An action it doesn't know is refused as a bad request.
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "sticker_pack_act", "pack_id": pack_id, "pack_key": pack_key, "action": "steal"}).to_string())).unwrap();
        assert!(bad.get("err").is_some());
        stop(h);
    }
}
