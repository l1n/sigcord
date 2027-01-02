//! Texts from the composer (see DESIGN.md, Sending files): queued through
//! core's outbox, so one that fails stays in the chat to retry or delete.
//!
//! ```text
//! start_text {group, text, reply_to?: {author, sent_at}} → int (its timestamp, once queued)
//!   (refusals come at once, as send_text's: slowmode, timed_out, no_send,
//!   automod, …; past them the message shows with `sending`, and its
//!   failure shows there too. retry_send / discard_send work on it.)
//! start_in_thread {server, id, text, group?, reply_to?} → int
//!   (start_text for a thread's composer: a reply to `reply_to`, which
//!   `group` places, if it's in the thread, else to its root)
//! start_attachment_in_thread {server, id, path, caption?, group?, reply_to?} → int
//!   (send_attachment for a thread's composer, an absolute path: in the
//!   thread as start_in_thread's text is, the caption with it; it shows
//!   there at once, preparing and uploading, and fails there)
//! send_attachments {group, paths, caption?, reply_to?} → [int]
//!   (the files waiting above a chat's composer, absolute paths, at most
//!   ten: a message each, in order, the caption and the reply on the
//!   first (Client::start_attachments). Each is checked first, so a
//!   refusal queues none; their timestamps once all are queued)
//! start_attachments_in_thread {server, id, paths, caption?, group?, reply_to?} → [int]
//!   (send_attachments for a thread's composer: each in the thread, the
//!   first in reply to `reply_to` as start_in_thread's text is)
//! send_outcome {group, sent_at, wait_ms?} → "sent" | "sending"
//!   (waits, up to wait_ms (default and most 60 s), for a queued message
//!   to be done: "sent", or its failure as an error; "sending" if it's
//!   still going then. For a reply typed in a notification: call it with
//!   callApart, as it holds its thread)
//! demo_send_trouble {plan?: [[ms, fail], …], uploads?: n} → null
//!   (the demo only: our next texts each take ms, and fail if asked; the
//!   next n uploads stop halfway)
//! demo_chat {group} → string | null
//!   (the demo only: the chat in this world for one named by the last
//!   world's id, as a notification it posted names it (guild_core::demo::
//!   chats); itself if it's ours; null if there's none)
//! start_post {group, title, body?, tags?} → string (the post's thread id)
//!   (New Post: create_post's refusals at once; past them the post shows
//!   in `threads` at once, with `sending`, and opens by that id in
//!   `thread_messages`; its thread is made once it has gone. A failed one
//!   stays, with retry_send / discard_send on its root's {group,
//!   root_sent_at}; Delete takes the thread too. One whose message went
//!   but whose thread couldn't be made has `sending.posted`: retry_send
//!   makes the thread alone, discard_send deletes the message for everyone)
//! start_media_post {group, title, body?, tags?, path} → string
//!   (start_post for a picture or video, an absolute path: its tile's
//!   cover and its open thread's file show it preparing and uploading)
//! ```
//!
//! `send_text` stays as it was, for what needs to wait for the end.
//!
//! The demo's world is made anew at each start; what you were sending
//! when it closed comes back, failed, as on a real account
//! (`demo_set_aside`, `demo_carry`; guild_core::demo::carry_sends), and
//! its chats can be found again by the last world's ids (`demo_chat`).

use super::{parse_aci, Req, Session};
use guild_core::client::group_id;
use guild_core::{Client, MessageRef, ServerId};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::StartText { group, text, reply_to } => {
            let g = group_id(&group)?;
            let r = match reply_to {
                Some(r) => Some(MessageRef { group: g, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                None => None,
            };
            json!(s.rt.block_on(c.start_text(&g, &text, r.as_ref()))?)
        }
        Req::StartInThread { server, id, text, group, reply_to } => {
            let r = match (group, reply_to) {
                (Some(g), Some(r)) => Some(MessageRef { group: group_id(&g)?, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                _ => None,
            };
            json!(s.rt.block_on(c.start_in_thread(&ServerId(server), &id, &text, r.as_ref()))?)
        }
        Req::StartAttachmentInThread { server, id, path, caption, group, reply_to } => {
            super::check_attachment_path(&path)?;
            let r = match (group, reply_to) {
                (Some(g), Some(r)) => Some(MessageRef { group: group_id(&g)?, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                _ => None,
            };
            json!(s.rt.block_on(c.start_attachment_in_thread(&ServerId(server), &id, &path, &caption, r.as_ref()))?)
        }
        Req::SendAttachments { group, paths, caption, reply_to, photos } => {
            let g = group_id(&group)?;
            for p in &paths {
                super::check_attachment_path(p)?;
            }
            let r = match reply_to {
                Some(r) => Some(MessageRef { group: g, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                None => None,
            };
            json!(s.rt.block_on(c.start_attachments_at(&g, &paths, &caption, r.as_ref(), photos))?)
        }
        Req::StartAttachmentsInThread { server, id, paths, caption, group, reply_to, photos } => {
            for p in &paths {
                super::check_attachment_path(p)?;
            }
            let r = match (group, reply_to) {
                (Some(g), Some(r)) => Some(MessageRef { group: group_id(&g)?, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                _ => None,
            };
            json!(s.rt.block_on(c.start_attachments_in_thread_at(&ServerId(server), &id, &paths, &caption, r.as_ref(), photos))?)
        }
        Req::SendOutcome { group, sent_at, wait_ms } => {
            let g = group_id(&group)?;
            let wait = Duration::from_millis(wait_ms.unwrap_or(60_000).min(60_000));
            match s.rt.block_on(async { tokio::time::timeout(wait, c.send_outcome(&g, sent_at)).await }) {
                Ok(r) => {
                    r?;
                    json!("sent")
                }
                Err(_) => json!("sending"),
            }
        }
        Req::DemoChat { group } => {
            let d = s.demo.lock().unwrap();
            // Not translated: the demo.
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has other worlds"))?;
            json!(guild_core::demo::chats::same_chat(c, &d.last_places, &group_id(&group)?).map(|g| g.to_base64()))
        }
        Req::StartPost { group, title, body, tags } => json!(s.rt.block_on(c.start_post(&group_id(&group)?, &title, &body, &tags))?),
        Req::StartMediaPost { group, title, body, tags, path } => {
            let g = group_id(&group)?;
            super::check_attachment_path(&path)?;
            json!(s.rt.block_on(c.start_media_post(&g, &title, &body, &tags, &path))?)
        }
        Req::DemoSendTrouble { plan, uploads } => {
            let d = s.demo.lock().unwrap();
            // Not translated: the demo.
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo can make sends fail"))?;
            let plan: Vec<_> = plan.into_iter().take(20).map(|(ms, fail)| (Duration::from_millis(ms.min(60_000)), fail)).collect();
            d.network.trouble_sends(&d.you.me(), &plan);
            if uploads > 0 {
                d.network.fail_uploads(uploads.min(20));
            }
            Value::Null
        }
        _ => unreachable!("not a sending request"),
    })
}

/// Before the demo's folder is wiped: move it aside, so what was still
/// being sent in it can come back. Where it went, if anywhere.
pub(crate) fn demo_set_aside(dir: &Path) -> Option<PathBuf> {
    if !guild_core::files::exists(dir.join("messages.redb")) {
        return None;
    }
    let last = dir.with_file_name("sg-demo-last");
    let _ = std::fs::remove_dir_all(&last);
    std::fs::rename(dir, &last).ok()?;
    Some(last)
}

/// Into the new world: the last one's unsent messages and the names of its
/// chats, then its folder goes.
pub(crate) fn demo_carry(demo: &mut guild_core::demo::Demo, last: Option<PathBuf>) {
    let Some(last) = last else { return };
    demo.last_places = guild_core::demo::chats::last_places(&last);
    let n = guild_core::demo::carry_sends(&demo.you, &last);
    if n > 0 {
        tracing::info!("{n} unsent message(s) from the last demo");
    }
    let _ = std::fs::remove_dir_all(&last);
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

    fn demo() -> (u64, Value) {
        demo_in(None)
    }

    /// The demo, keeping "your" data in `dir` (as the phones do).
    fn demo_in(dir: Option<&std::path::Path>) -> (u64, Value) {
        let config = match dir {
            Some(d) => json!({"mode": "demo", "live": false, "data_dir": d}),
            None => json!({"mode": "demo", "live": false}),
        };
        let h = start_session(&config.to_string()).unwrap();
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

    fn server(h: u64) -> Value {
        let servers = ok(h, json!({"method": "servers"}));
        servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone()
    }

    /// Our row for `at`, from `messages`.
    fn row(h: u64, g: &Value, at: &Value) -> Option<Value> {
        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
        msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == *at && m["is_me"] == true).cloned()
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !f() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Queued at once, shown as sending, then sent under its timestamp.
    #[test]
    fn start_text_shows_then_sends() {
        let (h, g) = demo();
        ok(h, json!({"method": "demo_send_trouble", "plan": [[300, false]]}));
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "hoo :owl_eyes:"}));
        assert!(at.as_u64().is_some(), "{at}");
        let m = row(h, &g, &at).expect("it shows at once");
        assert!(m["sending"].is_object(), "{m}");
        assert_ne!(m["sending"]["stage"], "failed");
        wait_for("sent", || row(h, &g, &at).is_some_and(|m| m.get("sending").is_none()));
        stop(h);
    }

    /// A failure stays, with its reason; retry sends it under the same
    /// timestamp; and a refusal is an error at once, queuing nothing.
    #[test]
    fn a_failed_text_stays_to_retry() {
        let (h, g) = demo();
        ok(h, json!({"method": "demo_send_trouble", "plan": [[0, true]]}));
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "will it go?"}));
        wait_for("it fails", || row(h, &g, &at).is_some_and(|m| m["sending"]["stage"] == "failed"));
        let m = row(h, &g, &at).unwrap();
        assert!(m["sending"]["error"].as_str().unwrap().contains("connection lost"), "{m}");
        ok(h, json!({"method": "retry_send", "group": g, "sent_at": at}));
        wait_for("sent on retry", || row(h, &g, &at).is_some_and(|m| m.get("sending").is_none()));

        let empty: Value = serde_json::from_str(&call(h, &json!({"method": "start_text", "group": g, "text": "   "}).to_string())).unwrap();
        assert!(empty.get("err").is_some(), "{empty}");
        stop(h);
    }

    /// A notification's reply waits for the end: "sent", or why it failed
    /// (the row stays, failed); "sending" if it's still going.
    #[test]
    fn send_outcome_says_how_it_ended() {
        let (h, g) = demo();
        ok(h, json!({"method": "demo_send_trouble", "plan": [[200, false], [0, true], [3000, false]]}));
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "on my way"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": at})), "sent");
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "lost"}));
        let out: Value = serde_json::from_str(&call(h, &json!({"method": "send_outcome", "group": g, "sent_at": at}).to_string())).unwrap();
        assert!(out["err"].as_str().unwrap().contains("connection lost"), "{out}");
        assert_eq!(row(h, &g, &at).unwrap()["sending"]["stage"], "failed");
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "slow"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": at, "wait_ms": 50})), "sending");
        stop(h);
    }

    /// A thread's composer goes through the outbox: the reply shows in the
    /// thread at once, a failure stays there (not in the channel), and
    /// Retry sends it.
    #[test]
    fn a_thread_reply_that_fails_stays_in_the_thread() {
        let (h, g) = demo();
        let sid = server(h);
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let root = ok(h, json!({"method": "send_text", "group": g, "text": "thread me"}));
        let tid = ok(h, json!({"method": "create_thread", "group": g, "author": me, "sent_at": root, "name": "ideas"}));
        ok(h, json!({"method": "demo_send_trouble", "plan": [[0, true]]}));
        let at = ok(h, json!({"method": "start_in_thread", "server": sid, "id": tid, "text": "first!"}));
        let in_thread = |h| {
            let t = ok(h, json!({"method": "thread_messages", "server": sid, "id": tid}));
            t.as_array().unwrap().iter().find(|m| m["sent_at"] == at).cloned()
        };
        wait_for("it fails, in the thread", || in_thread(h).is_some_and(|m| m["sending"]["stage"] == "failed"));
        assert!(row(h, &g, &at).is_none(), "not in the channel");
        ok(h, json!({"method": "retry_send", "group": g, "sent_at": at}));
        wait_for("sent in the thread", || in_thread(h).is_some_and(|m| m.get("sending").is_none() && m["body"] == "first!"));
        assert!(row(h, &g, &at).is_none());
        stop(h);
    }

    /// The phone's thread composer sends files too: a picture with its
    /// caption, as a reply in the thread, shows there at once (our copy,
    /// preparing or uploading) and goes, never in the channel. A path that
    /// isn't a file is refused at once.
    #[test]
    fn a_picture_sent_in_a_thread_goes_in_the_thread() {
        let (h, g) = demo();
        let sid = server(h);
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let root = ok(h, json!({"method": "send_text", "group": g, "text": "pictures here"}));
        let tid = ok(h, json!({"method": "create_thread", "group": g, "author": me, "sent_at": root, "name": "owls"}));
        let reply = ok(h, json!({"method": "start_in_thread", "server": sid, "id": tid, "text": "which owl?"}));
        let find = |h, at: &Value| {
            let t = ok(h, json!({"method": "thread_messages", "server": sid, "id": tid}));
            t.as_array().unwrap().iter().find(|m| m["sent_at"] == *at).cloned()
        };
        wait_for("the reply it answers, sent", || find(h, &reply).is_some_and(|m| m.get("sending").is_none()));
        let dir = std::env::temp_dir().join(format!("sg-ffi-thread-file-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let owl = dir.join("pasted-owl.png");
        std::fs::write(&owl, guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Star)).unwrap();

        let at = ok(h, json!({"method": "start_attachment_in_thread", "server": sid, "id": tid, "path": owl, "caption": "this one",
            "group": g, "reply_to": {"author": me, "sent_at": reply}}));
        let in_thread = |h| find(h, &at);
        let m = in_thread(h).expect("it shows in the thread at once");
        assert!(m["attachments"][0]["id"].as_str().is_some_and(|id| id.starts_with("sending:")), "{m}");
        wait_for("sent in the thread", || in_thread(h).is_some_and(|m| m.get("sending").is_none()));
        let m = in_thread(h).unwrap();
        assert_eq!(m["body"], "this one");
        assert_eq!(m["quote"]["sent_at"], reply, "the reply it answers, in the thread: {m}");
        assert!(row(h, &g, &at).is_none(), "not in the channel");

        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "start_attachment_in_thread", "server": sid, "id": tid, "path": dir}).to_string())).unwrap();
        assert!(bad["err"].as_str().is_some_and(|e| e.contains("not a regular file")), "{bad}");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Several files staged on the phone go as the desktop sends them, a
    /// message each: the caption and the reply on the first, in a thread
    /// every one in it. One bad path refuses them all before any is queued.
    #[test]
    fn several_files_go_together() {
        let (h, g) = demo();
        let sid = server(h);
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let dir = std::env::temp_dir().join(format!("sg-ffi-files-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let pics: Vec<String> = (0..3)
            .map(|i| {
                let p = dir.join(format!("owl{i}.png"));
                std::fs::write(&p, guild_core::png::draw_emoji(32, 0x3D5AFE, guild_core::png::Face::Star)).unwrap();
                p.to_string_lossy().into_owned()
            })
            .collect();
        let hers = ok(h, json!({"method": "send_text", "group": g, "text": "owls?"}));
        let at = ok(h, json!({"method": "send_attachments", "group": g, "paths": pics, "caption": "three owls",
            "reply_to": {"author": me, "sent_at": hers}}));
        let at: Vec<u64> = serde_json::from_value(at).unwrap();
        assert_eq!(at.len(), 3);
        for (i, t) in at.iter().enumerate() {
            let t = json!(t);
            wait_for("sent", || row(h, &g, &t).is_some_and(|m| m.get("sending").is_none()));
            let m = row(h, &g, &t).unwrap();
            assert_eq!(m["attachments"].as_array().map(Vec::len), Some(1), "{m}");
            assert_eq!(m["body"], if i == 0 { "three owls" } else { "" }, "{m}");
            assert_eq!(m["quote"]["sent_at"], if i == 0 { json!(hers) } else { Value::Null }, "{m}");
        }

        let root = ok(h, json!({"method": "send_text", "group": g, "text": "thread of owls"}));
        let tid = ok(h, json!({"method": "create_thread", "group": g, "author": me, "sent_at": root, "name": "owls"}));
        let tat = ok(h, json!({"method": "start_attachments_in_thread", "server": sid, "id": tid, "paths": &pics[..2], "caption": "two"}));
        let thread = ok(h, json!({"method": "thread_messages", "server": sid, "id": tid}));
        for t in tat.as_array().unwrap() {
            assert!(thread.as_array().unwrap().iter().any(|m| m["sent_at"] == *t), "{t} in the thread");
            assert!(row(h, &g, t).is_none(), "not in the channel");
        }

        let before = ok(h, json!({"method": "messages", "group": g, "limit": 200})).as_array().unwrap().len();
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "send_attachments", "group": g, "paths": [pics[0].clone(), dir.to_string_lossy()]}).to_string())).unwrap();
        assert!(bad["err"].as_str().is_some_and(|e| e.contains("not a regular file")), "{bad}");
        assert_eq!(ok(h, json!({"method": "messages", "group": g, "limit": 200})).as_array().unwrap().len(), before, "none queued");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// New Post through the outbox: the post shows at once in `threads`
    /// and opens; one that fails stays there, with its reason; Retry sends
    /// it under the same timestamp and makes its thread; Delete takes the
    /// thread too.
    #[test]
    fn a_new_post_that_fails_stays_to_retry() {
        let (h, _) = demo();
        let sid = server(h);
        ok(h, json!({"method": "create_channel", "server": sid, "name": "help", "forum": true, "tags": ["bug", "idea"]}));
        let tree = || ok(h, json!({"method": "channels", "server": sid}));
        let help = |t: Value| t["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "help");
        wait_for("the forum, joined", || help(tree()).is_some_and(|c| c["joined"] == true));
        let g = help(tree()).unwrap()["group"].clone();
        let post = |id: &Value| ok(h, json!({"method": "threads", "group": g})).as_array().unwrap().iter().find(|t| t["id"] == *id).cloned();

        ok(h, json!({"method": "demo_send_trouble", "plan": [[0, true]]}));
        let id = ok(h, json!({"method": "start_post", "group": g, "title": "Build fails", "body": "on step 3", "tags": ["bug"]}));
        let t = post(&id).expect("it shows at once");
        assert_eq!((t["name"].as_str(), t["tags"].clone()), (Some("Build fails"), json!(["bug"])));
        wait_for("it fails", || post(&id).is_some_and(|t| t["sending"]["stage"] == "failed"));
        let at = post(&id).unwrap()["root_sent_at"].clone();
        let root = ok(h, json!({"method": "thread_messages", "server": sid, "id": id}));
        assert_eq!(root[0]["sent_at"], at);
        assert_eq!(root[0]["sending"]["stage"], "failed");

        ok(h, json!({"method": "retry_send", "group": g, "sent_at": at}));
        wait_for("sent", || post(&id).is_some_and(|t| t.get("sending").is_none() && t["root_sent_at"] == at));

        ok(h, json!({"method": "demo_send_trouble", "plan": [[0, true]]}));
        let other = ok(h, json!({"method": "start_post", "group": g, "title": "Never mind"}));
        wait_for("it fails", || post(&other).is_some_and(|t| t["sending"]["stage"] == "failed"));
        let at = post(&other).unwrap()["root_sent_at"].clone();
        ok(h, json!({"method": "discard_send", "group": g, "sent_at": at}));
        assert!(post(&other).is_none(), "its thread went with it");
        assert!(post(&id).is_some());
        stop(h);
    }

    /// A media post through the outbox: it shows at once, its picture the
    /// cover; an upload that stops leaves it failed, and Retry sends it
    /// under the same timestamp.
    #[test]
    fn a_new_media_post_that_fails_stays_to_retry() {
        let (h, _) = demo();
        let sid = server(h);
        ok(h, json!({"method": "create_channel", "server": sid, "name": "help", "forum": true, "tags": ["bug", "idea"]}));
        let tree = || ok(h, json!({"method": "channels", "server": sid}));
        let help = |t: Value| t["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "help");
        wait_for("the forum, joined", || help(tree()).is_some_and(|c| c["joined"] == true));
        let g = help(tree()).unwrap()["group"].clone();
        let post = |id: &Value| ok(h, json!({"method": "threads", "group": g})).as_array().unwrap().iter().find(|t| t["id"] == *id).cloned();
        let dir = std::env::temp_dir().join(format!("sg-ffi-media-post-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let owl = dir.join("owl.png");
        std::fs::write(&owl, guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Star)).unwrap();

        ok(h, json!({"method": "demo_send_trouble", "uploads": 1}));
        let id = ok(h, json!({"method": "start_media_post", "group": g, "title": "Owl", "body": "first try", "tags": ["bug"], "path": owl}));
        let t = post(&id).expect("it shows at once");
        assert!(t["cover"]["id"].as_str().is_some_and(|c| c.starts_with("sending:")), "{t}");
        wait_for("it fails", || post(&id).is_some_and(|t| t["sending"]["stage"] == "failed"));
        let at = post(&id).unwrap()["root_sent_at"].clone();
        ok(h, json!({"method": "retry_send", "group": g, "sent_at": at}));
        wait_for("sent", || post(&id).is_some_and(|t| t.get("sending").is_none() && t["root_sent_at"] == at));
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The demo is made anew at each start, but a text that hadn't gone
    /// when it closed comes back in the same chat, failed, with Retry.
    #[test]
    fn the_demo_keeps_what_was_still_being_sent() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-outbox-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let (h, g) = demo_in(Some(&dir));
        ok(h, json!({"method": "demo_send_trouble", "plan": [[0, true]]}));
        let at = ok(h, json!({"method": "start_text", "group": g, "text": "still here?"}));
        wait_for("it fails", || row(h, &g, &at).is_some_and(|m| m["sending"]["stage"] == "failed"));
        stop(h);

        let (h, g2) = demo_in(Some(&dir));
        assert_ne!(g, g2, "a new world");
        let msgs = ok(h, json!({"method": "messages", "group": g2, "limit": 50}));
        let m = msgs.as_array().unwrap().iter().find(|m| m["body"] == "still here?").cloned().expect("back in #general");
        assert_eq!(m["sending"]["stage"], "failed");
        assert_eq!(msgs.as_array().unwrap().last().unwrap()["body"], "still here?", "at the end of the new world's chat");
        let at = m["sent_at"].clone();
        ok(h, json!({"method": "retry_send", "group": g2, "sent_at": at}));
        wait_for("sent", || row(h, &g2, &at).is_some_and(|m| m.get("sending").is_none()));
        assert!(!dir.join("sg-demo-last").exists());
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A notification's Mark read or Reply, pressed after the app was
    /// restarted (a new demo world), names #general by the last world's id:
    /// `demo_chat` finds this world's #general, where the reply then goes.
    #[test]
    fn a_press_from_the_last_demo_finds_its_chat() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-chats-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let (h, g) = demo_in(Some(&dir));
        // Its chats are kept in its folder within moments.
        wait_for("places kept", || std::fs::read_to_string(dir.join("sg-demo/places.json")).is_ok_and(|t| t.contains("Night Owls/general")));
        assert_eq!(ok(h, json!({"method": "demo_chat", "group": g})), g, "its own chat is itself");
        stop(h);

        let (h, g2) = demo_in(Some(&dir));
        assert_ne!(g, g2, "a new world");
        assert_eq!(ok(h, json!({"method": "demo_chat", "group": g})), g2);
        let nowhere = guild_core::ids::GroupId([9; 32]).to_base64();
        assert_eq!(ok(h, json!({"method": "demo_chat", "group": nowhere})), Value::Null);
        let at = ok(h, json!({"method": "start_text", "group": g2, "text": "from the notification"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g2, "sent_at": at})), "sent");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file sent while replying quotes the message, as the desktop's
    /// does, and its caption is made as a text is (:shortcodes: expanded).
    #[test]
    fn a_file_sent_in_reply_quotes_it() {
        let (h, g) = demo();
        let asked = ok(h, json!({"method": "start_text", "group": g, "text": "photos from last night?"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": asked})), "sent");
        let me = row(h, &g, &asked).unwrap()["author"].clone();
        let file = std::env::temp_dir().join(format!("sg-ffi-reply-{}-{}.txt", std::process::id(), guild_core::ids::now_ms()));
        std::fs::write(&file, b"the owl cam").unwrap();
        let at = ok(h, json!({"method": "send_attachment", "group": g, "path": file.to_string_lossy(), "caption": "here :white_check_mark:",
            "reply_to": {"author": me, "sent_at": asked}}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": at})), "sent");
        let m = row(h, &g, &at).unwrap();
        assert_eq!((m["quote"]["sent_at"].clone(), m["quote"]["text"].as_str()), (asked, Some("photos from last night?")), "{m}");
        assert_eq!(m["body"], "here ✅");
        stop(h);
        let _ = std::fs::remove_file(&file);
    }

    /// So does a voice message, whose file is core's once it's queued. The
    /// phones showed the reply and sent none.
    #[test]
    fn a_voice_message_sent_in_reply_quotes_it() {
        let (h, g) = demo();
        let asked = ok(h, json!({"method": "start_text", "group": g, "text": "how was the owl walk?"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": asked})), "sent");
        let me = row(h, &g, &asked).unwrap()["author"].clone();
        let dir = std::env::temp_dir().join(format!("sg-ffi-voice-reply-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("voice-message.m4a");
        let send = |reply: Option<&Value>| {
            std::fs::write(&file, b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov").unwrap();
            let mut req = json!({"method": "send_voice", "group": g, "path": file.to_string_lossy()});
            if let Some(at) = reply {
                req["reply_to"] = json!({"author": me, "sent_at": at});
            }
            let at = ok(h, req);
            assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": at})), "sent");
            wait_for("the recording is gone", || !file.exists());
            let m = row(h, &g, &at).unwrap();
            assert_eq!(m["attachments"][0]["voice"], true, "{m}");
            m["quote"].clone()
        };
        let quote = send(Some(&asked));
        assert_eq!((quote["sent_at"].clone(), quote["text"].as_str()), (asked, Some("how was the owl walk?")), "{quote}");
        assert_eq!(send(None), Value::Null);
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With a server and one of its threads, it goes there.
    #[test]
    fn a_voice_message_goes_in_a_thread() {
        let (h, g) = demo();
        let sid = server(h);
        let asked = ok(h, json!({"method": "start_text", "group": g, "text": "owl calls, one each"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": asked})), "sent");
        let me = row(h, &g, &asked).unwrap()["author"].clone();
        let id = ok(h, json!({"method": "create_thread", "group": g, "author": me, "sent_at": asked, "name": "Calls"}));
        let dir = std::env::temp_dir().join(format!("sg-ffi-voice-thread-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("voice-message.m4a");
        std::fs::write(&file, b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov").unwrap();
        let at = ok(h, json!({"method": "send_voice", "group": g, "server": sid, "thread": id, "path": file.to_string_lossy()}));
        let there = ok(h, json!({"method": "thread_messages", "server": sid, "id": id}));
        let m = there.as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap_or_else(|| panic!("{there}"));
        assert_eq!(m["attachments"][0]["voice"], true, "{m}");
        assert!(row(h, &g, &at).is_none(), "not in the channel");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// And a sticker, a favourite GIF and one found by search.
    #[test]
    fn stickers_and_gifs_sent_in_reply_quote_it() {
        let (h, g) = demo();
        let asked = ok(h, json!({"method": "start_text", "group": g, "text": "owl or moth?"}));
        assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": asked})), "sent");
        let me = row(h, &g, &asked).unwrap()["author"].clone();
        ok(h, json!({"method": "demo.sticker_chat", "count": 1}));
        let shelf = ok(h, json!({"method": "sticker_shelf"}));
        let pack = shelf.as_array().unwrap().iter().find(|p| p["title"] == "Bouncy").unwrap()["pack"].clone();
        let found = ok(h, json!({"method": "search_gifs"}))[0].clone();
        let saved = ok(h, json!({"method": "save_found_gif", "gif": found}))["id"].clone();
        for (what, req) in [
            ("sticker", json!({"method": "start_sticker", "pack_id": pack["pack_id"], "pack_key": pack["pack_key"], "sticker_id": 2, "emoji": "😀"})),
            ("gif", json!({"method": "send_gif", "id": saved})),
            ("gif", json!({"method": "send_found_gif", "gif": found})),
        ] {
            for reply in [true, false] {
                let mut req = req.clone();
                req["group"] = g.clone();
                if reply {
                    req["reply_to"] = json!({"author": me, "sent_at": asked});
                }
                let at = ok(h, req.clone());
                assert_eq!(ok(h, json!({"method": "send_outcome", "group": g, "sent_at": at})), "sent", "{req}");
                let m = row(h, &g, &at).unwrap();
                assert!(if what == "gif" { m["attachments"][0]["gif"] == true } else { m["sticker"]["sticker_id"] == 2 }, "{m}");
                assert_eq!(m["quote"]["sent_at"], if reply { asked.clone() } else { Value::Null }, "{m}");
            }
        }
        // With a server and one of its threads, each goes there.
        let sid = server(h);
        let id = ok(h, json!({"method": "create_thread", "group": g, "author": me, "sent_at": asked, "name": "Moths"}));
        for (what, mut req) in [
            ("sticker", json!({"method": "start_sticker", "pack_id": pack["pack_id"], "pack_key": pack["pack_key"], "sticker_id": 2, "emoji": "😀"})),
            ("gif", json!({"method": "send_gif", "id": saved})),
            ("gif", json!({"method": "send_found_gif", "gif": found})),
        ] {
            req["group"] = g.clone();
            req["server"] = sid.clone();
            req["thread"] = id.clone();
            let at = ok(h, req.clone());
            let there = ok(h, json!({"method": "thread_messages", "server": sid, "id": id}));
            let m = there.as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap_or_else(|| panic!("{req}: {there}"));
            assert!(if what == "gif" { m["attachments"][0]["gif"] == true } else { m["sticker"]["sticker_id"] == 2 }, "{m}");
            assert!(row(h, &g, &at).is_none(), "{req}: not in the channel");
        }
        stop(h);
    }
}
