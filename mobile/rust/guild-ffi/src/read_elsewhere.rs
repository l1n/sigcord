//! Chats read somewhere else than on their notification: see
//! docs/design/notifications.md, Read somewhere else. That a chat was read
//! comes among the changes, in order with the messages, as a
//! {"type":"notification"} whose `read` says how many are left unread; the
//! phone folds both alike (`notify_fold`).
//!
//! ```text
//! notes_at_start → [notification]
//!   (what a phone folds first as it starts: every chat with nothing unread,
//!   as such a `read`, since notifications may be up from before; and
//!   messages the last run ended before showing, those once)
//! demo_read_elsewhere {group, sent_at?} → how many
//!   (the demo's phone reads the chat, up to that message or all of it)
//! demo_post {group, text, thread?} → sent_at
//!   (Linus, in the demo's Family or Book Club; or Grace, in a server's thread)
//! demo_discord_posts {group} → [sent_at]
//!   (Ada's bridge in the demo: `guild_core::demo::DISCORD_POSTS`, for pictures)
//! demo_past {group, old, since} → null
//!   (Ada's bridge in the demo has copied its past: `guild_core::demo::past`)
//! demo_writes {who, text} → sent_at
//!   (Ada, Grace or Linus to us alone; any other name is someone new, who asks)
//! ```

use crate::Session;
use crate::refusal::{bad_request, err_json};
use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::client::group_id;
use guild_core::ids::dm_group;
use guild_core::Aci;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum ReadReq {
    NotesAtStart,
    DemoReadElsewhere { group: String, #[serde(default)] sent_at: Option<u64> },
    DemoPost { group: String, text: String, #[serde(default)] thread: Option<String> },
    DemoDiscordPosts { group: String },
    DemoPast { group: String, old: usize, since: usize },
    DemoWrites { who: String, text: String },
}

/// One of these requests, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "notes_at_start" | "demo_read_elsewhere" | "demo_post" | "demo_discord_posts" | "demo_past" | "demo_writes") {
        return None;
    }
    let out = serde_json::from_value::<ReadReq>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: ReadReq) -> anyhow::Result<Value> {
    if let ReadReq::NotesAtStart = r {
        return Ok(serde_json::to_value(s.client()?.notes_at_start())?);
    }
    let (you, linus, ada, grace, server, net) = {
        let d = s.demo.lock().unwrap();
        // Not translated: the demo.
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has others to act"))?;
        (d.you.clone(), d.vanilla.clone(), d.bots[0].clone(), d.bots[1].clone(), d.server.clone(), d.network.clone())
    };
    Ok(match r {
        ReadReq::NotesAtStart => unreachable!("answered above"),
        ReadReq::DemoReadElsewhere { group, sent_at } => {
            let theirs = you.messages(&group_id(&group)?, 200, None).into_iter().filter(|m| m.author != you.me().0 && sent_at.is_none_or(|t| m.sent_at <= t));
            let read: Vec<(Aci, u64)> = theirs.map(|m| (Aci(m.author), m.sent_at)).collect();
            net.read_sync(&you.me(), &read);
            json!(read.len())
        }
        ReadReq::DemoPost { text, thread: Some(id), .. } => json!(s.rt.block_on(grace.send_in_thread(&server, &id, &text, None))?),
        ReadReq::DemoPost { group, text, .. } => json!(s.rt.block_on(linus.send(&group_id(&group)?, OutgoingMessage { body: text, ..Default::default() }))?),
        ReadReq::DemoDiscordPosts { group } => {
            let group = group_id(&group)?;
            let post = |(name, text)| s.rt.block_on(ada.bridge_post(&group, name, text, vec![], None));
            json!(guild_core::demo::DISCORD_POSTS.into_iter().map(post).collect::<Result<Vec<_>, _>>()?)
        }
        ReadReq::DemoPast { group, old, since } => json!(s.rt.block_on(guild_core::demo::past::copied(&ada, &server, &group_id(&group)?, old, since))?),
        ReadReq::DemoWrites { who, text } => {
            // Not translated: the demo.
            let us = dm_group(&you.me()).ok_or_else(|| anyhow::anyhow!("bad account id"))?;
            let m = OutgoingMessage { body: text.clone(), ..Default::default() };
            json!(match who.as_str() {
                "Ada" => s.rt.block_on(ada.send_text(&us, &text, None))?,
                "Grace" => s.rt.block_on(grace.send_text(&us, &text, None))?,
                "Linus" => s.rt.block_on(linus.send(&us, m))?,
                new => s.rt.block_on(net.account(new).send(&us, m))?,
            })
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// The next notification of `group` among the changes.
    fn note(h: u64, group: &Value) -> Value {
        let start = Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            let Some(c) = next_change(h, Duration::from_millis(100)) else { continue };
            let c: Value = serde_json::from_str(&c).unwrap();
            if c["type"] == "notification" && c["group"] == *group {
                return c;
            }
        }
        panic!("no notification of {group}");
    }

    /// Whoever writes to us is on Home's button: the newest first, and
    /// someone whose message request waits without their photo. Linus
    /// waits from the start too, with his: for what he wrote in a group.
    #[test]
    fn who_writes_is_on_homes_button() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let faces = || -> Vec<(String, bool)> {
            let home = ok(h, json!({"method": "servers"}))[0].clone();
            home["waiting"]["faces"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap().into(), f["photo"].as_bool().unwrap())).collect()
        };
        for (who, photo) in [("Linus", false), ("Ada", true), ("Rin", false)] {
            ok(h, json!({"method": "demo_writes", "who": who, "text": "are you there?"}));
            let start = Instant::now();
            while faces().first() != Some(&(who.to_string(), photo)) {
                assert!(start.elapsed() < crate::test_wait::WAIT, "{who} isn't first: {:?}", faces());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // Grace waited from the start, and Linus twice: a face each.
        let names: Vec<String> = faces().into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["Rin", "Ada", "Linus", "Grace"]);
        stop(h);
    }

    /// What the phone hears as its chat is read on another device, folded
    /// as it folds it: down goes the chat's, in part first.
    #[test]
    fn a_chat_read_on_another_device_comes_with_the_notifications() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = Instant::now();
        let family = || {
            let home = ok(h, json!({"method": "channels", "server": "home"}));
            home["categories"].as_array().unwrap().iter().flat_map(|k| k["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "Family")
        };
        while start.elapsed() < crate::test_wait::WAIT && family().is_none_or(|f| f["unread"] == 0) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let g = family().unwrap()["group"].clone();
        while next_change(h, Duration::from_millis(200)).is_some() {}
        ok(h, json!({"method": "demo_read_elsewhere", "group": g}));
        let n = note(h, &g);
        assert_eq!(n["read"], 0, "{n}");
        assert!(ok(h, json!({"method": "notes_at_start"})).as_array().unwrap().iter().any(|n| n["group"] == g && n["read"] == 0));

        let first = ok(h, json!({"method": "demo_post", "group": g, "text": "dinner?"}));
        ok(h, json!({"method": "demo_post", "group": g, "text": "or lunch"}));
        let (a, b) = (note(h, &g), note(h, &g));
        assert!(a.get("read").is_none() && a["body"] == "dinner?" && b["body"] == "or lunch", "{a} {b}");
        assert!(!ok(h, json!({"method": "notes_at_start"})).as_array().unwrap().iter().any(|n| n["group"] == g));
        ok(h, json!({"method": "demo_read_elsewhere", "group": g, "sent_at": first}));
        let half = note(h, &g);
        ok(h, json!({"method": "demo_read_elsewhere", "group": g}));
        let all = note(h, &g);
        assert_eq!((&half["read"], &all["read"]), (&json!(1), &json!(0)));

        // The phone was in use, so both wait five seconds first.
        assert!(a["wait"] == true && b["wait"] == true, "{a} {b}");
        let fold = |batch: Value, state: &Value, now: u64| ok(h, json!({"method": "notify_fold", "batch": batch, "state": state, "now": now}));
        let f = fold(json!([a, b]), &json!({}), 1_000_000);
        assert_eq!((&f["shown"], &f["wake_at"]), (&json!([]), &json!(1_005_000)));
        let f = fold(json!([]), &f["state"], 1_005_000);
        assert_eq!(f["shown"][0]["body"], "Linus: or lunch (+1 more)");
        let f = fold(json!([half]), &f["state"], 1_006_000);
        assert_eq!((&f["gone"], &f["shown"][0]["body"], &f["shown"][0]["quiet"]), (&json!([]), &json!("Linus: or lunch"), &json!(true)));
        let f = fold(json!([all]), &f["state"], 1_007_000);
        assert_eq!((&f["gone"], &f["shown"]), (&json!([g]), &json!([])));
        stop(h);
    }
}
