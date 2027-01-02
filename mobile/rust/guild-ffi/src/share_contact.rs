//! Sending a contact card from the phone (docs/design/contact-cards.md):
//! core's people, draft, rows and words (`guild_core::share_contact`). The
//! phone keeps the draft, changes a tick or a typed line in it, and draws
//! what `share_contact_view` says of it.
//!
//! ```text
//! shareable_people {query?}      → [{aci, name, number?, me: false}]
//! contact_draft {aci}            → Draft {name, fields: [{kind, value, label, on}], number, email}
//! share_contact {group, draft, reply_to?} | {group, server, thread, draft, reply_to?}
//!                                → its timestamp, queued
//! ```
//! and through the pure door:
//! ```text
//! share_contact_words            → Words
//! share_contact_view {draft}     → View {rows: [{kind, title, note, on}], preview, photo, refused}
//! share_contact_picked {card}    → a Draft of what the phone's own picker gave
//! ```

use crate::refusal::bad_request;
use super::{group_id, parse_aci, refusal, replied, RefJson, Session};
use guild_core::ids::ServerId;
use guild_core::share_contact::{self, Draft};
use guild_core::special::ContactCard;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum ShareReq {
    ShareablePeople {
        #[serde(default)]
        query: String,
    },
    ContactDraft {
        aci: String,
    },
    ShareContact {
        group: String,
        server: Option<String>,
        thread: Option<String>,
        draft: Draft,
        #[serde(default)]
        reply_to: Option<RefJson>,
    },
}

const SESSION: [&str; 3] = ["shareable_people", "contact_draft", "share_contact"];

/// One of these, answered; None for every other method.
pub(crate) fn session_route(s: &Arc<Session>, request: &str) -> Option<String> {
    if !SESSION.iter().any(|m| request.contains(m)) {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    if !SESSION.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    let out = serde_json::from_value::<ShareReq>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: ShareReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        ShareReq::ShareablePeople { query } => json!(s.rt.block_on(c.shareable_people(&query))),
        ShareReq::ContactDraft { aci } => json!(s.rt.block_on(c.contact_draft(&parse_aci(&aci)?))),
        ShareReq::ShareContact { group, server, thread, draft, reply_to } => {
            let g = group_id(&group)?;
            let r = replied(g, reply_to)?;
            json!(match (server, thread) {
                (Some(server), Some(thread)) => s.rt.block_on(c.share_contact_in_thread(&ServerId(server), &thread, &draft, r.as_ref()))?,
                _ => s.rt.block_on(c.share_contact(&g, &draft, r.as_ref()))?,
            })
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ShareContactWords,
    ShareContactView { draft: Draft },
    ShareContactPicked { card: ContactCard },
}

pub(crate) const METHODS: [&str; 3] = ["share_contact_words", "share_contact_view", "share_contact_picked"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ShareContactWords => json!(share_contact::words()),
        Req::ShareContactView { draft } => json!(share_contact::view(&draft)),
        Req::ShareContactPicked { card } => json!(Draft::of_picked(&card)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn pure(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    /// Picked from the list, ticked, sent, and there in the chat; on the
    /// demo.
    #[test]
    fn from_the_phone() {
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let ask = |req: Value| -> Value { serde_json::from_str(&crate::call(h, &req.to_string())).unwrap() };
        let ok = |req: Value| {
            let out = ask(req.clone());
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let people = ok(json!({"method": "shareable_people"}));
        let who = people.as_array().unwrap().iter().find(|p| p["number"].is_string()).expect("someone whose number we have").clone();
        assert_eq!(ok(json!({"method": "shareable_people", "query": who["name"]}))[0]["aci"], who["aci"]);
        let mut draft = ok(json!({"method": "contact_draft", "aci": who["aci"]}));
        let v = pure(json!({"method": "share_contact_view", "draft": draft}))["ok"].clone();
        assert_eq!((&v["rows"][0]["kind"], &v["rows"][0]["on"]), (&json!("account"), &json!(false)));
        assert!(v["refused"].is_string(), "{v}");
        let group = guild_core::ids::dm_group(&guild_core::ids::Aci(who["aci"].as_str().unwrap().into())).unwrap().to_base64();
        assert!(ask(json!({"method": "share_contact", "group": group, "draft": draft}))["err"].is_string());
        let n = v["rows"].as_array().unwrap().iter().position(|r| r["kind"] == "number").unwrap();
        draft["fields"][n]["on"] = json!(true);
        assert!(pure(json!({"method": "share_contact_view", "draft": draft}))["ok"]["refused"].is_null());
        let at = ok(json!({"method": "share_contact", "group": group, "draft": draft}));
        let msgs = ok(json!({"method": "messages", "group": group, "limit": 20}));
        let m = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at).expect("it's in the chat").clone();
        assert_eq!(m["special"]["contacts"][0]["numbers"][0]["value"], who["number"]);
        assert!(ask(json!({"method": "share_contact", "group": group, "server": "none", "thread": "none", "draft": draft}))["err"].is_string());
        // While replying, it's that reply; to one that has been sent.
        let t = std::time::Instant::now();
        while !ok(json!({"method": "messages", "group": group, "limit": 20})).as_array().unwrap().iter().any(|m| m["sent_at"] == at && m["sending"].is_null()) {
            assert!(t.elapsed().as_secs() < 20, "never sent");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let reply_to = json!({"author": m["author"], "sent_at": at});
        let at = ok(json!({"method": "share_contact", "group": group, "draft": draft, "reply_to": reply_to}));
        let msgs = ok(json!({"method": "messages", "group": group, "limit": 20}));
        let m = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at).expect("it's in the chat").clone();
        assert_eq!(m["quote"]["sent_at"], reply_to["sent_at"], "{m}");
        crate::stop(h);
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(pure(json!({"method": "share_contact_words"}))["ok"]["send"], "Send contact");
        let card = json!({"name": "Bo", "numbers": [{"value": "555-0100", "label": "Mobile"}]});
        let d = pure(json!({"method": "share_contact_picked", "card": card}))["ok"].clone();
        assert_eq!(d["fields"][0], json!({"kind": "number", "value": "555-0100", "label": "Mobile", "on": false}));
        // A form just opened: nothing in it.
        assert!(pure(json!({"method": "share_contact_view", "draft": {}}))["ok"]["refused"].is_string());
        assert!(super::route(r#"{"method":"share_contact","draft":{}}"#).is_none());
    }
}
