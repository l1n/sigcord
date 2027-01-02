//! A server's admin views for the phone (guild_core::admin_view): the same
//! answers the desktop draws, from core.
//!
//! ```text
//! member_actions {server, member}       → {aci, me, nickname, kick, ban, timeout, untimeout, transfer,
//!                                          roles: [{id, name, color, emoji, has, toggle}],
//!                                          introduce, blocked, invite_to: [{id, name, icon_emoji}],
//!                                          rows: [{key, label, danger, first}]}
//!   (what we may do to them; their card shows `roles`: theirs, and any we
//!   could give them; `rows`: their menu, in a server or outside one with
//!   server "home": guild_core::person_menu)
//! role_editor {server, role?}           → {editable, permissions: [{key, label, on, can_change}],
//!                                          delete: {holders, orphaned, warning} | null}
//!   (a new role without `role`: its defaults ticked)
//! invite_candidates {server, query?}    → [{aci, label, number}]
//!   (contacts not in the server nor banned, in the invite list's order,
//!   matching the query by name or number)
//! ```
//!
//! What we may do across the server (`can`), its settings pages (`caps`),
//! invite status lines, badges, the member list's Offline section and the
//! audit log's words ride on `channels`, `servers`, `members` and
//! `audit_log`; the small pure helpers are `sg_pure`'s (pure.rs).

use crate::refusal::{bad_request, err_json};
use super::Session;
use guild_core::{Aci, RoleId, ServerId};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum AdminReq {
    MemberActions { server: String, member: String },
    RoleEditor { server: String, #[serde(default)] role: Option<String> },
    InviteCandidates { server: String, #[serde(default)] query: String },
    /// Not one of ours: `sg_call`'s other handlers answer it.
    #[serde(other)]
    Other,
}

/// An admin view request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let out = match serde_json::from_str::<AdminReq>(request) {
        Ok(AdminReq::Other) => return None,
        Ok(r) => handle(s, r),
        Err(e) => {
            // One of ours with the wrong parameters; anything else isn't ours.
            let head: Value = serde_json::from_str(request).ok()?;
            let m = head.get("method")?.as_str()?;
            if matches!(serde_json::from_value::<AdminReq>(json!({"method": m})), Ok(AdminReq::Other)) {
                return None;
            }
            Err(bad_request(e))
        }
    };
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: AdminReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    Ok(match r {
        AdminReq::MemberActions { server, member } => serde_json::to_value(c.member_actions(&ServerId(server), &Aci(member)))?,
        AdminReq::RoleEditor { server, role } => serde_json::to_value(c.role_editor(&ServerId(server), role.map(RoleId).as_ref())?)?,
        // Contacts come from the local store: quick, as `contacts` is.
        AdminReq::InviteCandidates { server, query } => serde_json::to_value(s.rt.block_on(c.invite_candidates(&ServerId(server), &query))?)?,
        AdminReq::Other => Value::Null,
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ask(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = ask(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// An audit log entry's line, without what's drawn bold.
    fn plain(entry: &Value) -> String {
        entry["line"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect()
    }

    /// The demo, ready, and Night Owls' id.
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
        (h, sid)
    }

    #[test]
    fn member_actions_and_the_role_editor_come_from_core() {
        let (h, sid) = demo();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let me = ok(h, json!({"method": "me"}))["aci"].clone();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let people: Vec<&Value> = members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap()).collect();
        assert!(people.iter().all(|m| m["sub_line"].as_str().is_some_and(|l| !l.is_empty())), "every row has its line: {people:?}");
        // Ourselves: our own nickname, never a kick.
        let mine = ok(h, json!({"method": "member_actions", "server": sid, "member": me}));
        assert_eq!(mine["me"], true);
        assert_eq!(mine["nickname"], true);
        assert_eq!(mine["kick"], false);
        // Someone else: what core's rules give, and only with the permission.
        let other = people.iter().find(|m| m["aci"] != me && m["is_owner"] != true).expect("someone else in the demo");
        let theirs = ok(h, json!({"method": "member_actions", "server": sid, "member": other["aci"]}));
        if tree["can"]["kick"] != true {
            assert_eq!(theirs["kick"], false);
        }
        assert!(theirs["roles"].is_array());
        // Their menu's rows, in a server and outside one.
        let keys = |a: &Value| a["rows"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(keys(&theirs).starts_with(&["profile".into(), "message".into(), "introduce".into()]), "{theirs}");
        assert!(keys(&theirs).ends_with(&["report".into(), "block".into()]), "{theirs}");
        let home = ok(h, json!({"method": "member_actions", "server": "home", "member": other["aci"]}));
        assert!(!keys(&home).iter().any(|k| ["apps", "report", "kick", "timeout"].contains(&k.as_str())), "{home}");
        // The role editor: every permission, in core's words.
        let editor = ok(h, json!({"method": "role_editor", "server": sid}));
        let perms = editor["permissions"].as_array().unwrap();
        assert_eq!(perms.len(), 14);
        assert_eq!(perms.iter().find(|p| p["key"] == "moderate_members").unwrap()["label"], "Time Out Members");
        assert!(editor["delete"].is_null());
        // A role that's there: Delete's question comes with it, red.
        let role = members["roles"].as_array().unwrap().iter().find(|r| r["name"] != "@everyone").expect("a demo role")["id"].clone();
        let del = ok(h, json!({"method": "role_editor", "server": sid, "role": role}))["delete"]["confirm"].clone();
        assert_eq!((&del["title"], &del["action"], &del["danger"]), (&json!("Delete Role"), &json!("Delete Role"), &json!(true)), "{del}");
        // A role that isn't there; a request that's wrong.
        assert!(ask(h, json!({"method": "role_editor", "server": sid, "role": "nope"}))["err"].as_str().unwrap().contains("no such role"));
        assert!(ask(h, json!({"method": "member_actions", "server": sid}))["err"].as_str().unwrap().starts_with("bad request"));
        stop(h);
    }

    #[test]
    fn the_tree_carries_what_we_may_do() {
        let (h, sid) = demo();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        for k in ["invite", "kick", "ban", "timeout", "manage_roles", "manage_channels", "manage_server", "administrator"] {
            assert!(tree["can"][k].is_boolean(), "can.{k}: {}", tree["can"]);
        }
        for k in ["overview", "roles", "onboarding", "join_requests", "webhooks", "follows", "bans", "audit"] {
            assert!(tree["caps"][k].is_boolean(), "caps.{k}: {}", tree["caps"]);
        }
        // Owner or administrator: everything.
        if tree["is_owner"] == true {
            assert_eq!(tree["can"]["timeout"], true);
            assert_eq!(tree["caps"]["onboarding"], true);
        }
        let servers = ok(h, json!({"method": "servers"}));
        for s in servers.as_array().unwrap() {
            if let Some(b) = s["badge"].as_object() {
                assert!(["mention", "unread"].contains(&b["kind"].as_str().unwrap()), "{s}");
            }
        }
        // The audit log in words.
        let log = ok(h, json!({"method": "audit_log", "server": sid}));
        for e in log.as_array().unwrap() {
            assert!(!plain(e).is_empty() && !e["group"].as_str().unwrap().is_empty(), "{e}");
        }
        stop(h);
    }

    /// Discord's optional reason: Kick's and Ban's questions and Time
    /// Out ask for one with core's limit; `kick`, `ban` and
    /// `timeout_member` take it; the audit log ends the line with it. A
    /// call without one (as the app made before reasons) still works.
    #[test]
    fn moderation_reasons_go_through_to_the_audit_log() {
        let (h, sid) = demo();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let aci = |name: &str| {
            members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap()).find(|m| m["name"] == name).unwrap()["aci"].clone()
        };
        let (ada, linus) = (aci("Ada"), aci("Linus"));
        let can = ok(h, json!({"method": "member_actions", "server": sid, "member": linus}));
        assert_eq!(can["ban_confirm"]["reason"]["max"], 512, "{can}");
        assert_eq!(can["kick_confirm"]["reason"]["label"], "Reason");
        assert_eq!(can["timeout_reason"], can["ban_confirm"]["reason"]);
        ok(h, json!({"method": "timeout_member", "server": sid, "member": ada, "until": guild_core::ids::now_ms() + 3_600_000, "reason": " cool\noff "}));
        ok(h, json!({"method": "ban", "server": sid, "member": linus, "reason": "spamming"}));
        let log = ok(h, json!({"method": "audit_log", "server": sid}));
        let entry = |kind: &str| log.as_array().unwrap().iter().find(|e| e["kind"] == kind).cloned().unwrap();
        assert!(plain(&entry("member_ban")).ends_with(" banned Linus: spamming"), "{log}");
        assert!(plain(&entry("member_timeout")).ends_with(" timed out Ada: cool off"), "{log}");
        // Without one: as before.
        ok(h, json!({"method": "kick", "server": sid, "member": ada}));
        let log = ok(h, json!({"method": "audit_log", "server": sid}));
        let kick = log.as_array().unwrap().iter().find(|e| e["kind"] == "member_kick").unwrap();
        assert!(plain(kick).ends_with(" kicked Ada"), "{kick}");
        stop(h);
    }

    #[test]
    fn invite_candidates_leave_out_members() {
        let (h, sid) = demo();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let in_it: Vec<Value> = members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().iter().map(|m| m["aci"].clone())).collect();
        let all = ok(h, json!({"method": "invite_candidates", "server": sid}));
        let all = all.as_array().unwrap();
        assert!(all.iter().all(|c| !in_it.contains(&c["aci"]) && c["label"].is_string()), "{all:?}");
        if let Some(first) = all.first() {
            let q = first["label"].as_str().unwrap().to_lowercase();
            let found = ok(h, json!({"method": "invite_candidates", "server": sid, "query": q}));
            assert!(found.as_array().unwrap().iter().any(|c| c["aci"] == first["aci"]));
        }
        assert!(ok(h, json!({"method": "invite_candidates", "server": sid, "query": "zzzqqq"})).as_array().unwrap().is_empty());
        stop(h);
    }
}
