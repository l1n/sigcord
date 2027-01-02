//! Reporting: see `guild_core::report` and DESIGN.md, Reporting.
//!
//! ```text
//! spam_target {group} → null | {who, name, messages, group, text}
//!   (Signal's Report spam in this chat: who, and what Signal would get)
//! report_spam {group, block?} → {reported, blocked, text}
//! report_message_audience {group, author, sent_at} →
//!   {moderators: [names], official_only, text, can_send, reasons: [{id, label}],
//!    minor_safety, self_harm, member_name, quote?}
//! report_member_audience {server, member} → the same, without quote
//! report_message {group, author, sent_at, reason, note?} → {moderators, text}
//! report_member {server, member, reason, note?} → {moderators, text}
//! reports {server} → {moderator, open, reports: [ReportView]}
//! act_on_report {server, id, action, timeout_secs?, reason?} → null
//!   (action: deleted, timed_out, kicked, banned or dismissed; reason, what
//!   was typed in its confirm's Reason field, goes to the audit log with a
//!   time out, kick or ban, as the member menu's does)
//! ```
//!
//! Changes: `{"type":"reports","server":…}` when a server's reports come
//! or are dealt with.

use super::{parse_aci, Req, Session};
use guild_core::client::group_id;
use guild_core::report::{Action, Reason};
use guild_core::{Client, MessageRef, ServerId};
use serde_json::{json, Value};
use std::sync::Arc;

// Not translated: the app's own mistake.
fn reason(s: &str) -> anyhow::Result<Reason> {
    Reason::parse(s).ok_or_else(|| anyhow::anyhow!("unknown reason {s:?}"))
}

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    let rt = &s.rt;
    let msg = |group: &str, author: &str, sent_at: u64| -> anyhow::Result<MessageRef> {
        Ok(MessageRef { group: group_id(group)?, author: parse_aci(author)?, sent_at })
    };
    Ok(match req {
        Req::SpamTarget { group } => serde_json::to_value(rt.block_on(c.spam_target(&group_id(&group)?))?)?,
        Req::ReportSpam { group, block } => serde_json::to_value(rt.block_on(c.report_spam(&group_id(&group)?, block))?)?,
        Req::ReportMessageAudience { group, author, sent_at } => serde_json::to_value(c.report_message_audience(&msg(&group, &author, sent_at)?)?)?,
        Req::ReportMemberAudience { server, member } => serde_json::to_value(c.report_member_audience(&ServerId(server), &parse_aci(&member)?)?)?,
        Req::ReportMessage { group, author, sent_at, reason: r, note } => {
            serde_json::to_value(rt.block_on(c.report_message(&msg(&group, &author, sent_at)?, reason(&r)?, &note))?)?
        }
        Req::ReportMember { server, member, reason: r, note } => {
            serde_json::to_value(rt.block_on(c.report_member(&ServerId(server), &parse_aci(&member)?, reason(&r)?, &note))?)?
        }
        Req::Reports { server } => {
            let sid = ServerId(server);
            json!({"moderator": c.is_moderator(&sid), "open": c.open_reports(&sid), "reports": c.reports(&sid)})
        }
        Req::ActOnReport { server, id, action, timeout_secs, reason } => {
            // Not translated: the app's own mistake.
            let a = Action::parse(&action).ok_or_else(|| anyhow::anyhow!("unknown action {action:?}"))?;
            rt.block_on(c.act_on_report_with_reason(&ServerId(server), &id, a, timeout_secs, &reason))?;
            Value::Null
        }
        _ => unreachable!("not a reporting request"),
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

    /// The demo: two reports wait in Night Owls (we're its owner), and
    /// Linus's request can be reported as spam and blocked.
    #[test]
    fn the_demo_reports_over_the_ffi() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let r = ok(h, json!({"method": "reports", "server": sid}));
        assert_eq!((r["moderator"].as_bool(), r["open"].as_u64()), (Some(true), Some(2)), "{r}");
        let spam = r["reports"].as_array().unwrap().iter().find(|v| v["reason"] == "spam").unwrap().clone();
        assert_eq!(spam["channel"], "#general");
        assert!(spam["quote"].as_str().unwrap().contains("unfortunately"));
        let acts = spam["actions"].as_array().unwrap();
        let act = |id: &str| acts.iter().find(|a| a["id"] == id).unwrap_or_else(|| panic!("no {id}: {spam}")).clone();
        assert_eq!(act("deleted")["label"], "Delete message");
        // Core's questions, with its Reason field where the change carries one.
        assert_eq!(act("banned")["confirm"]["reason"]["label"], "Reason");
        assert_eq!(act("timed_out")["confirm"]["reason"]["max"], 512);
        assert!(act("deleted")["confirm"]["reason"].is_null() && act("dismissed").get("confirm").is_none());
        // Which buttons are red: Delete, Kick and Ban; not Time Out.
        let red: Vec<bool> = ["deleted", "kicked", "banned", "timed_out"].iter().map(|a| act(a)["confirm"]["danger"] == true).collect();
        assert_eq!(red, [true, true, true, false]);
        // Dismissed: one left.
        ok(h, json!({"method": "act_on_report", "server": sid, "id": spam["id"], "action": "dismissed"}));
        let r = ok(h, json!({"method": "reports", "server": sid}));
        assert_eq!(r["open"], 1);
        assert!(r["reports"][1]["status"].as_str().unwrap().starts_with("Dismissed by"), "{r}");
        let bad: Value = serde_json::from_str(&call(h, &json!({"method": "act_on_report", "server": sid, "id": spam["id"], "action": "explode"}).to_string())).unwrap();
        assert!(bad.get("err").is_some());
        // The other, timed out with a reason: it reaches the audit log.
        let other = r["reports"].as_array().unwrap().iter().find(|v| v["status"].is_null()).unwrap().clone();
        ok(h, json!({"method": "act_on_report", "server": sid, "id": other["id"], "action": "timed_out", "reason": " cool\noff "}));
        let log = ok(h, json!({"method": "audit_log", "server": sid}));
        assert!(log.as_array().unwrap().iter().any(|e| e["kind"] == "member_timeout" && e["line"].as_array().unwrap().last().unwrap()["text"] == ": cool off"), "{log}");

        // Report Ada's message in #general: goes to us (the owner) alone.
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap()["group"].clone();
        let msgs = ok(h, json!({"method": "messages", "group": general, "limit": 50}));
        let grace = msgs.as_array().unwrap().iter().find(|m| m["author_name"] == "Grace").unwrap().clone();
        let aud = ok(h, json!({"method": "report_message_audience", "group": general, "author": grace["author"], "sent_at": grace["sent_at"]}));
        assert_eq!(aud["can_send"], true, "{aud}");
        assert_eq!(aud["reasons"].as_array().unwrap().len(), 7);
        assert!(aud["minor_safety"].as_str().unwrap().contains("report.cybertip.org"));

        // Linus's request (the demo's extras send it).
        ok(h, json!({"method": "demo.extras", "wait": true}));
        let home = ok(h, json!({"method": "channels", "server": "home"}));
        let req = home["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["request"] == true).unwrap();
        assert_eq!(req["can_report_spam"], true, "a 1:1 chat's menu has it");
        // The rest of its menu, from core: Block, a safety number and
        // Delete, but no timer until it's accepted.
        assert_eq!((&req["can_block"], &req["has_safety_number"], &req["can_delete_chat"], &req["can_set_timer"]), (&json!(true), &json!(true), &json!(true), &json!(false)));
        assert!(tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).all(|c| c["can_report_spam"] == false));
        let t = ok(h, json!({"method": "spam_target", "group": req["group"]}));
        assert_eq!(t["name"], "Linus", "{t}");
        assert!(t["messages"].as_u64().is_some_and(|n| (1..=3).contains(&n)), "{t}");
        // The question, on that answer as the phone passes it on.
        let q = ok(h, json!({"method": "report_spam_confirm", "target": t}));
        assert_eq!((&q["title"], &q["report"], &q["report_and_block"], &q["danger"]), (&json!("Report Linus as spam?"), &json!("Report Spam"), &json!("Report Spam and Block"), &json!(true)), "{q}");
        assert!(q["body"].as_str().unwrap().starts_with(t["text"].as_str().unwrap()), "{q}");
        let done = ok(h, json!({"method": "report_spam", "group": req["group"], "block": true}));
        assert_eq!(done["text"], "Reported as spam and blocked");
        stop(h);
    }
}
