//! Stories for the apps (guild_core::stories; see DESIGN.md, Stories).
//!
//! Requests go through `sg_call` like any other, handled here before
//! lib.rs's `Req`:
//!
//! ```text
//! stories                     → StoriesView {on, mine, rows, hidden, unviewed, view_receipts}
//! story_destinations          → [{id, name, detail, is_group}]   (My Story first, then groups)
//! story_backgrounds           (pure.rs, which needs no session)
//! story_view {author, sent_at}             (shown: the first time, the viewed
//!                                           sync and, with story view receipts
//!                                           on, a receipt; else nothing)
//! story_reply {author, sent_at, text}      → sent_at  (to their chat or the group)
//! story_react {author, sent_at, emoji}     → sent_at
//! story_post {draft, to: [destination id]} → [sent_at]
//!   draft: {kind:"text", text, style, color?, text_background?, preview?,
//!           background: {kind:"color", color} | {kind:"gradient", colors, positions, angle}}
//!        | {kind:"file", path, caption}
//! story_delete {sent_at}                   (ours, for everyone)
//! stories_on {on}                          (Signal's "Turn off stories", here)
//! story_hide {chat, hidden}                (a person's 1:1 chat id, or a group's)
//! ```
//!
//! `{"type":"stories"}` comes with the changes when any of it changes.

use super::{parse_aci, Session};
use guild_core::client::group_id;
use guild_core::stories::{Draft, StoryRef};
use guild_core::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum StoryReq {
    Stories,
    StoryDestinations,
    StoryView { author: String, sent_at: u64 },
    StoryReply { author: String, sent_at: u64, text: String },
    StoryReact { author: String, sent_at: u64, emoji: String },
    StoryPost { draft: Draft, to: Vec<String> },
    StoryDelete { sent_at: u64 },
    StoriesOn { on: bool },
    StoryHide { chat: String, hidden: bool },
}

/// A story request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    let m = head.get("method")?.as_str()?;
    if !(m == "stories" || m.starts_with("story_") || m.starts_with("stories_")) {
        return None;
    }
    let out = serde_json::from_value::<StoryReq>(head).map_err(|e| anyhow::anyhow!("bad request: {e}")).and_then(|r| s.client().and_then(|c| handle(s, &c, r)));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

fn story(author: &str, sent_at: u64) -> anyhow::Result<StoryRef> {
    Ok(StoryRef { author: parse_aci(author)?, sent_at })
}

fn handle(s: &Arc<Session>, c: &Client, r: StoryReq) -> anyhow::Result<Value> {
    let rt = &s.rt;
    Ok(match r {
        StoryReq::Stories => serde_json::to_value(c.stories())?,
        StoryReq::StoryDestinations => serde_json::to_value(c.story_destinations())?,
        StoryReq::StoryView { author, sent_at } => {
            c.view_story(&story(&author, sent_at)?);
            Value::Null
        }
        StoryReq::StoryReply { author, sent_at, text } => json!(rt.block_on(c.reply_to_story(&story(&author, sent_at)?, &text))?),
        StoryReq::StoryReact { author, sent_at, emoji } => json!(rt.block_on(c.react_to_story(&story(&author, sent_at)?, &emoji))?),
        StoryReq::StoryPost { draft, to } => json!(rt.block_on(c.post_story(draft, &to))?),
        StoryReq::StoryDelete { sent_at } => {
            rt.block_on(c.delete_story(sent_at))?;
            Value::Null
        }
        StoryReq::StoriesOn { on } => {
            c.set_stories_on(on);
            Value::Null
        }
        StoryReq::StoryHide { chat, hidden } => {
            c.hide_stories(&group_id(&chat)?, hidden);
            Value::Null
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

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !f() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The demo's stories list, view, answer, post, delete and hide over
    /// the C ABI's JSON.
    #[test]
    fn the_demos_stories_over_json() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        until("the demo's stories", || ok(h, json!({"method": "stories"}))["rows"].as_array().is_some_and(|r| r.len() == 3));
        until("Ada and Grace saw ours", || ok(h, json!({"method": "stories"}))["mine"][0]["views"]["count"] == 2);
        let v = ok(h, json!({"method": "stories"}));
        let names: Vec<&str> = v["rows"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
        // Not yet viewed first, newest first; Family's, viewed on our phone, last.
        assert_eq!(names, ["Grace", "Ada", "Family"]);
        assert_eq!(v["unviewed"], 2);
        let mine = &v["mine"][0];
        assert_eq!((mine["what"].as_str(), mine["views"]["count"].as_u64()), (Some("Photo"), Some(2)));
        assert_eq!(ok(h, json!({"method": "story_backgrounds"})).as_array().unwrap().len(), 8);
        assert_eq!(ok(h, json!({"method": "story_destinations"}))[0]["name"], "My Story");

        // Ada's text story: view it, then answer.
        let ada = v["rows"][1]["stories"][0].clone();
        assert_eq!(ada["text"]["family"], "sans");
        ok(h, json!({"method": "story_view", "author": ada["author"], "sent_at": ada["sent_at"]}));
        assert_eq!(ok(h, json!({"method": "stories"}))["rows"][1]["stories"][0]["viewed"], true);
        let at = ok(h, json!({"method": "story_reply", "author": ada["author"], "sent_at": ada["sent_at"], "text": "count me in"}));
        assert!(at.as_u64().is_some());
        ok(h, json!({"method": "story_react", "author": ada["author"], "sent_at": ada["sent_at"], "emoji": "❤️"}));
        until("two replies counted", || ok(h, json!({"method": "stories"}))["rows"].as_array().unwrap().iter().any(|r| r["stories"][0]["replies"] == 2));

        // Post a text story, then delete it.
        let draft = json!({"kind": "text", "text": "hello", "style": "bold", "background": {"kind": "color", "color": 0xFF688BD4u32}});
        let times = ok(h, json!({"method": "story_post", "draft": draft, "to": ["00000000-0000-0000-0000-000000000000"]}));
        let t = times[0].as_u64().unwrap();
        assert!(ok(h, json!({"method": "stories"}))["mine"].as_array().unwrap().iter().any(|s| s["sent_at"] == t));
        ok(h, json!({"method": "story_delete", "sent_at": t}));
        assert!(!ok(h, json!({"method": "stories"}))["mine"].as_array().unwrap().iter().any(|s| s["sent_at"] == t));

        // Hide Grace's; then turn stories off.
        let grace = v["rows"][0]["chat"].clone();
        ok(h, json!({"method": "story_hide", "chat": grace, "hidden": true}));
        assert_eq!(ok(h, json!({"method": "stories"}))["hidden"][0]["name"], "Grace");
        ok(h, json!({"method": "stories_on", "on": false}));
        let off = ok(h, json!({"method": "stories"}));
        assert_eq!((off["on"].as_bool(), off["rows"].as_array().map(|r| r.len())), (Some(false), Some(0)));
        stop(h);
    }
}
