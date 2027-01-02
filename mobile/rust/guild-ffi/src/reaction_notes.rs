//! Where reactions to our messages notify, for the phone's setting: see
//! guild-core's `engine/reaction_notes.rs`. On this device only.
//!
//! ```text
//! reaction_notify → {title, note, choices: [{id, label, on}]}
//! set_reaction_notify {to: "everywhere", "plain" or "never"} → null
//! demo_react {group, sent_at, emoji, who: "ada" or "linus", add} → null
//!   (the demo's people react to our message, or take it back)
//! demo_ours {group, sent_at?} → int
//!   (the demo's: `sent_at` if we wrote that here, else a question of ours
//!   in Book Club with a screen of answers under it, asked if it isn't
//!   there. The demo's world is made anew at each start, so a notification
//!   of the last one's names a message this one hasn't, as `demo_chat`)
//! ```

use crate::refusal::{bad_request, err_json};
use super::Session;
use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::client::group_id;
use guild_core::control::ReactionEmoji;
use guild_core::engine::reaction_notes::{ReactionNotify, NOTE, TITLE};
use guild_core::MessageRef;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ReactionNotify,
    SetReactionNotify { to: ReactionNotify },
    DemoReact { group: String, sent_at: u64, emoji: String, who: Demo, add: bool },
    DemoOurs { group: String, #[serde(default)] sent_at: Option<u64> },
}

/// What we ask in the demo's Book Club, to be reacted to.
// Not translated: the demo's own.
const QUESTION: &str = "who has chapter 3?";

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Demo {
    Ada,
    Linus,
}

/// One of these, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "reaction_notify" | "set_reaction_notify" | "demo_react" | "demo_ours") {
        return None;
    }
    let out = serde_json::from_value::<Req>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: Req) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        Req::ReactionNotify => json!({"title": TITLE, "note": NOTE, "choices": c.reaction_notify_choices()}),
        Req::SetReactionNotify { to } => {
            c.set_reaction_notify(to);
            Value::Null
        }
        Req::DemoReact { group, sent_at, emoji, who, add } => {
            let (ada, linus) = {
                let d = s.demo.lock().unwrap();
                // Not translated: the demo.
                let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has others to act"))?;
                (d.bots[0].clone(), d.vanilla.clone())
            };
            let r = MessageRef { group: group_id(&group)?, author: c.me(), sent_at };
            match who {
                Demo::Ada => s.rt.block_on(ada.react(&r, ReactionEmoji::Unicode(emoji), add))?,
                Demo::Linus => drop(s.rt.block_on(linus.react(&r.group, &r, &emoji, !add))?),
            }
            Value::Null
        }
        Req::DemoOurs { group, sent_at } => {
            // Not translated: the demo.
            let linus = s.demo.lock().unwrap().as_ref().map(|d| d.vanilla.clone()).ok_or_else(|| anyhow::anyhow!("only the demo has other worlds"))?;
            let (g, me) = (group_id(&group)?, c.me().0);
            let ours: Vec<_> = c.messages(&g, 200, None).into_iter().filter(|m| m.author == me).collect();
            if let Some(at) = sent_at.filter(|at| ours.iter().any(|m| m.sent_at == *at)) {
                return Ok(json!(at));
            }
            if let Some(m) = ours.iter().find(|m| m.body == QUESTION) {
                return Ok(json!(m.sent_at));
            }
            // Not translated: the demo.
            anyhow::ensure!(c.plain_group(&g).is_ok_and(|b| b.title == "Book Club"), "it's asked in Book Club");
            s.rt.block_on(async {
                let at = c.send_text(&g, QUESTION, None).await?;
                for i in 1..=30 {
                    // Not translated: the demo's own.
                    linus.send(&g, OutgoingMessage { body: format!("not me {i}"), ..Default::default() }).await?;
                }
                Ok::<_, anyhow::Error>(json!(at))
            })?
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    #[test]
    fn the_setting_and_its_words() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let ask = |req: Value| serde_json::from_str::<Value>(&call(h, &req.to_string())).unwrap();
        let on = || -> Vec<String> {
            let v = ask(json!({"method": "reaction_notify"}))["ok"].clone();
            assert!(v["title"].is_string() && v["note"].is_string() && v["choices"].as_array().unwrap().len() == 3);
            v["choices"].as_array().unwrap().iter().filter(|c| c["on"] == true).map(|c| format!("{} {}", c["id"].as_str().unwrap(), c["label"].as_str().unwrap())).collect()
        };
        assert_eq!(on(), ["plain Direct messages and groups"]);
        assert_eq!(ask(json!({"method": "set_reaction_notify", "to": "everywhere"}))["ok"], Value::Null);
        assert_eq!(on(), ["everywhere Everywhere"]);
        assert!(ask(json!({"method": "set_reaction_notify", "to": "sometimes"}))["err"].is_string());
        stop(h);
    }

    /// Ada and Linus react to what we wrote in Book Club: one that both are
    /// in, then only Linus's.
    #[test]
    fn the_demos_people_react() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let ask = |req: Value| serde_json::from_str::<Value>(&call(h, &req.to_string())).unwrap();
        let start = std::time::Instant::now();
        let mut wait = |what: &str| {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        };
        let books = loop {
            let home = ask(json!({"method": "channels", "server": "home"}))["ok"].clone();
            let chats = home["categories"].as_array().into_iter().flatten().flat_map(|k| k["channels"].as_array().cloned().unwrap_or_default());
            match chats.into_iter().find(|c| c["name"] == "Book Club") {
                Some(c) => break c["group"].clone(),
                None => wait("Book Club"),
            }
        };
        let at = ask(json!({"method": "demo_ours", "group": books}))["ok"].clone();
        assert!(at.is_u64());
        assert_eq!(ask(json!({"method": "demo_ours", "group": books, "sent_at": at}))["ok"], at);
        assert_eq!(ask(json!({"method": "demo_ours", "group": books, "sent_at": 1000}))["ok"], at, "another world's: this one's question");
        let mut react = |who: &str, emoji: &str, add: bool| {
            // Ada's app has the message in a moment.
            while ask(json!({"method": "demo_react", "group": books, "sent_at": at, "who": who, "emoji": emoji, "add": add})).get("err").is_some() {
                wait("her app to have it");
            }
            loop {
                let c = next_change(h, Duration::from_millis(100)).map(|c| serde_json::from_str::<Value>(&c).unwrap());
                match c {
                    Some(c) if c["type"] == "notification" && !c["reacted"].is_null() => return c["body"].as_str().unwrap().to_string(),
                    _ => wait("its notification"),
                }
            }
        };
        assert_eq!(react("ada", "👍", true), "Ada reacted 👍 to “who has chapter 3?”");
        let both = react("linus", "❤️", true);
        assert!(both.starts_with("Ada and Linus reacted 👍 ❤") && both.ends_with("to “who has chapter 3?”"), "{both}");
        assert!(react("ada", "👍", false).starts_with("Linus reacted ❤"));
        stop(h);
    }
}
