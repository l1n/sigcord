//! A plain Signal group's settings, and built-in slash commands, for the
//! phone: the same answers the desktop draws, from core (see DESIGN.md,
//! Plain Signal groups).
//!
//! ```text
//! plain_group {group}                        → {group, title, description, photo, member_line,
//!                                               powers: {admin, edit_details, add},
//!                                               members: [{aci, name, admin, me, can_remove, can_make_admin,
//!                                                          can_remove_admin, remove?, remove_admin?}],
//!                                               invited: [..], requesting: [..],
//!                                               link: {on, approval, url, can_change, line, reset},
//!                                               permissions: [{key, title, description, value, label, can_change}],
//!                                               leave, leave_first}
//!   (questions (remove, remove_admin, reset, leave) are core's Confirm)
//! plain_group_candidates {group, query?}     → [{aci, label, number}]
//! add_to_group {group, members}              → "Added Ada and Bo to Family."
//! remove_from_group {group, member}          → null
//! set_group_admin {group, member, on}        → null
//! set_group_link {group, on}                 → null
//! set_group_link_approval {group, on}        → null
//! reset_group_link {group}                   → null
//! group_link {group}                         → "https://signal.group/#…"
//! answer_group_request {group, member, approve} → null
//! edit_group_details {group, title?, description?} → null
//! set_group_photo {group, path?}             → null (without a path: removed)
//! set_group_permission {group, permission, who} → null
//!   (permission: add_members | edit_details | send_messages; who: members | admins)
//! leave_plain_group {group}                  → null
//! group_photo {group}                        → base64 JPEG, or null
//! run_command {group, text, reply_to?, confirmed?, seen?, thread?} → {kind: "sent", sent_at}
//!   | {kind: "acted"} | {kind: "done", notice} | {kind: "confirm", confirm}
//!   | {kind: "open", open: {what: invite | chat {group} | thread {server, id} | gifs {query}}}
//!   (asked again with confirmed: true once the question is answered yes;
//!   for whatever typed_runs says yes to: "/" commands, +:emoji:, s/old/new.
//!   seen: the newest message on screen, {author, sent_at, deleted};
//!   thread: {server, id} from a thread's composer)
//! ```

use crate::refusal::bad_request;
use super::{parse_aci, refusal, RefJson, Session};
use base64::Engine as _;
use guild_core::backend::WhoMay;
use guild_core::client::{group_id, Seen, TypedIn};
use guild_core::plain_group::Permission;
use guild_core::{MessageRef, ServerId};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum PlainReq {
    PlainGroup { group: String },
    PlainGroupCandidates { group: String, #[serde(default)] query: String },
    AddToGroup { group: String, members: Vec<String> },
    RemoveFromGroup { group: String, member: String },
    SetGroupAdmin { group: String, member: String, on: bool },
    SetGroupLink { group: String, on: bool },
    SetGroupLinkApproval { group: String, on: bool },
    ResetGroupLink { group: String },
    GroupLink { group: String },
    AnswerGroupRequest { group: String, member: String, approve: bool },
    EditGroupDetails { group: String, #[serde(default)] title: Option<String>, #[serde(default)] description: Option<String> },
    SetGroupPhoto { group: String, #[serde(default)] path: Option<String> },
    SetGroupPermission { group: String, permission: Permission, who: WhoMay },
    LeavePlainGroup { group: String },
    GroupPhoto { group: String },
    RunCommand { group: String, text: String, #[serde(default)] reply_to: Option<RefJson>, #[serde(default)] confirmed: bool, #[serde(default)] seen: Option<Seen>, #[serde(default)] thread: Option<ThreadJson> },
    /// Not one of ours: `sg_call`'s other handlers answer it.
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct ThreadJson {
    server: String,
    id: String,
}

/// A plain-group or slash-command request, answered; None for every other
/// method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let out = match serde_json::from_str::<PlainReq>(request) {
        Ok(PlainReq::Other) => return None,
        Ok(r) => handle(s, r),
        Err(e) => {
            // One of ours with the wrong parameters; anything else isn't ours.
            let head: Value = serde_json::from_str(request).ok()?;
            let m = head.get("method")?.as_str()?;
            if matches!(serde_json::from_value::<PlainReq>(json!({"method": m})), Ok(PlainReq::Other)) {
                return None;
            }
            Err(bad_request(e))
        }
    };
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    })
}

fn handle(s: &Arc<Session>, r: PlainReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    let rt = &s.rt;
    Ok(match r {
        PlainReq::PlainGroup { group } => serde_json::to_value(c.plain_group(&group_id(&group)?)?)?,
        // Contacts come from the local store: quick, as `contacts` is.
        PlainReq::PlainGroupCandidates { group, query } => serde_json::to_value(rt.block_on(c.plain_group_candidates(&group_id(&group)?, &query))?)?,
        PlainReq::AddToGroup { group, members } => {
            let who = members.iter().map(|m| parse_aci(m)).collect::<anyhow::Result<Vec<_>>>()?;
            json!(rt.block_on(c.add_to_group(&group_id(&group)?, &who))?)
        }
        PlainReq::RemoveFromGroup { group, member } => unit(rt.block_on(c.remove_from_group(&group_id(&group)?, &parse_aci(&member)?))?),
        PlainReq::SetGroupAdmin { group, member, on } => unit(rt.block_on(c.set_group_admin(&group_id(&group)?, &parse_aci(&member)?, on))?),
        PlainReq::SetGroupLink { group, on } => unit(rt.block_on(c.set_group_link(&group_id(&group)?, on))?),
        PlainReq::SetGroupLinkApproval { group, on } => unit(rt.block_on(c.set_group_link_approval(&group_id(&group)?, on))?),
        PlainReq::ResetGroupLink { group } => unit(rt.block_on(c.reset_group_link(&group_id(&group)?))?),
        PlainReq::GroupLink { group } => json!(c.group_link(&group_id(&group)?)?),
        PlainReq::AnswerGroupRequest { group, member, approve } => unit(rt.block_on(c.answer_group_request(&group_id(&group)?, &parse_aci(&member)?, approve))?),
        PlainReq::EditGroupDetails { group, title, description } => {
            unit(rt.block_on(c.edit_group_details(&group_id(&group)?, title.as_deref(), description.as_deref()))?)
        }
        PlainReq::SetGroupPhoto { group, path } => unit(rt.block_on(c.set_group_photo(&group_id(&group)?, path.as_deref()))?),
        PlainReq::SetGroupPermission { group, permission, who } => unit(rt.block_on(c.set_group_permission(&group_id(&group)?, permission, who))?),
        PlainReq::LeavePlainGroup { group } => unit(rt.block_on(c.leave_plain_group(&group_id(&group)?))?),
        PlainReq::GroupPhoto { group } => match rt.block_on(c.group_photo(&group_id(&group)?)) {
            Some(b) => json!(base64::engine::general_purpose::STANDARD.encode(b.as_slice())),
            None => Value::Null,
        },
        PlainReq::RunCommand { group, text, reply_to, confirmed, seen, thread } => {
            let g = group_id(&group)?;
            let reply = match reply_to {
                Some(r) => Some(MessageRef { group: g, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                None => None,
            };
            let at = TypedIn { group: g, thread: thread.map(|t| (ServerId(t.server), t.id)), seen };
            serde_json::to_value(rt.block_on(c.run_typed(&at, &text, reply.as_ref(), confirmed))?)?
        }
        PlainReq::Other => Value::Null,
    })
}

fn unit(_: ()) -> Value {
    Value::Null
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

    fn demo() -> u64 {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        h
    }

    /// The demo's Family group, which we're an admin of: its settings, a
    /// change, the questions, and the slash popup's built-in commands.
    #[test]
    fn a_plain_groups_settings_and_built_in_commands() {
        let h = demo();
        let start = std::time::Instant::now();
        let chats = || ok(h, json!({"method": "home"}))["chats"].as_array().unwrap().clone();
        let family = loop {
            if let Some(f) = chats().iter().find(|c| c["name"] == "Family") {
                break f["group"].clone();
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "the demo's Family");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut v = ok(h, json!({"method": "plain_group", "group": family}));
        while v["powers"]["admin"] != true && start.elapsed() < crate::test_wait::WAIT {
            std::thread::sleep(Duration::from_millis(20));
            v = ok(h, json!({"method": "plain_group", "group": family}));
        }
        assert_eq!((&v["title"], &v["powers"]["admin"]), (&json!("Family"), &json!(true)), "{v}");
        assert_eq!(v["members"][0]["me"], true);
        let other = v["members"].as_array().unwrap().iter().find(|m| m["me"] != true).unwrap().clone();
        assert_eq!(other["remove"]["action"], "Remove", "{other}");
        assert_eq!(v["link"]["reset"]["title"], "Reset the group link?");
        assert_eq!(v["permissions"].as_array().unwrap().len(), 3);

        ok(h, json!({"method": "set_group_link", "group": family, "on": true}));
        let v = ok(h, json!({"method": "plain_group", "group": family}));
        assert_eq!((&v["link"]["on"], &v["link"]["approval"]), (&json!(true), &json!(false)));
        assert_eq!(ok(h, json!({"method": "group_link", "group": family})), v["link"]["url"]);
        ok(h, json!({"method": "set_group_permission", "group": family, "permission": "add_members", "who": "members"}));
        let v = ok(h, json!({"method": "plain_group", "group": family}));
        assert_eq!(v["permissions"][0]["label"], "All members", "{}", v["permissions"]);

        // A wrong parameter is ours to refuse; a 1:1 has no group settings.
        assert!(ask(h, json!({"method": "set_group_link", "group": family}))["err"].as_str().unwrap().starts_with("bad request"));
        let dm = chats().iter().find(|c| c["kind"] == "dm").map(|c| c["group"].clone());
        if let Some(dm) = dm {
            assert!(ask(h, json!({"method": "plain_group", "group": dm}))["err"].is_string());
        }

        // Built-in commands in the popup, and run.
        let cmds = ok(h, json!({"method": "commands", "server": "", "group": family, "prefix": "sh"}));
        assert_eq!((&cmds[0]["name"], &cmds[0]["builtin"], &cmds[0]["bot_name"]), (&json!("shrug"), &json!(true), &json!("Built-in")), "{cmds}");
        let hint = ok(h, json!({"method": "command_hint", "group": family, "text": "/kick "}));
        assert_eq!(hint["builtin"], true, "{hint}");
        let out = ok(h, json!({"method": "run_command", "group": family, "text": format!("/kick {}", other["name"].as_str().unwrap())}));
        assert_eq!((&out["kind"], &out["confirm"]["action"]), (&json!("confirm"), &json!("Remove")), "{out}");
        let out = ok(h, json!({"method": "run_command", "group": family, "text": "/shrug ok"}));
        assert_eq!(out["kind"], "sent");
        // A typed shortcut, on what was newest on screen.
        let newest = |h| ok(h, json!({"method": "messages", "group": family, "limit": 50})).as_array().unwrap().last().unwrap().clone();
        let start = std::time::Instant::now();
        while !newest(h)["sending"].is_null() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "the shrug never went");
            std::thread::sleep(Duration::from_millis(10));
        }
        let m = newest(h);
        let seen = json!({"author": m["author"], "sent_at": m["sent_at"], "deleted": false});
        let list = ok(h, json!({"method": "emoji_suggestions", "group": family, "query": "tada"}));
        assert_eq!((&list[0]["label"], &list[0]["insert"], &list[0]["picture"]["t"]), (&json!(":tada:"), &json!("🎉 "), &json!("emoji")), "{list}");
        let out = ok(h, json!({"method": "run_command", "group": family, "text": "s/ok/fine", "seen": seen}));
        assert_eq!(out, json!({"kind": "acted"}));
        assert!(newest(h)["body"].as_str().unwrap().starts_with("fine"), "{}", newest(h));
        let out = call(h, &json!({"method": "run_command", "group": family, "text": "s/nope/x", "seen": seen}).to_string());
        assert!(out.contains("nothing was changed"), "core's words: {out}");
        let out = ok(h, json!({"method": "run_command", "group": family, "text": "/invite"}));
        assert_eq!(out, json!({"kind": "open", "open": {"what": "invite"}}));
        stop(h);
    }
}
