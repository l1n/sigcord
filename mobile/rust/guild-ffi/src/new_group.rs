//! New Group and Introduce for the phone: core's list, words and checks,
//! as the computer's dialogs have them (see DESIGN.md, Plain Signal
//! groups, Starting one). Their words are `new_group_words` (dm_words.rs).
//!
//! ```text
//! new_group_key                          → a key for a form just opened
//! group_people {query?, without?}        → [{aci, name, me: false}]
//! find_group_person {query, without?}    → {person: {aci, name} | null, notice}
//! existing_group {members}               → {group, title, label}, or null
//! introduce_form {member, other}         → {key, title, name, message, note, existing}
//! create_plain_group {key, title?, photo?, members, message?, existing?}
//!                                        → {group, notice} (the same key again: the same group)
//! ```

use crate::refusal::bad_request;
use super::{parse_aci, refusal, Session};
use guild_core::ids::Aci;
use guild_core::new_group::NewGroupAsk;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum NewGroupReq {
    NewGroupKey,
    GroupPeople { #[serde(default)] query: String, #[serde(default)] without: Vec<String> },
    FindGroupPerson { query: String, #[serde(default)] without: Vec<String> },
    ExistingGroup { members: Vec<String> },
    IntroduceForm { member: String, other: String },
    CreatePlainGroup(NewGroupAsk),
}

const METHODS: [&str; 6] = ["new_group_key", "group_people", "find_group_person", "existing_group", "introduce_form", "create_plain_group"];

/// A request of ours, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    if !METHODS.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    let out = serde_json::from_value::<NewGroupReq>(head).map_err(bad_request).and_then(|r| handle(s, r));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    })
}

fn acis(list: &[String]) -> anyhow::Result<Vec<Aci>> {
    list.iter().map(|a| parse_aci(a)).collect()
}

fn handle(s: &Arc<Session>, r: NewGroupReq) -> anyhow::Result<Value> {
    let c = s.client()?;
    let rt = &s.rt;
    Ok(match r {
        NewGroupReq::NewGroupKey => json!(guild_core::new_group::new_key()),
        NewGroupReq::GroupPeople { query, without } => serde_json::to_value(rt.block_on(c.group_people(&query, &acis(&without)?)))?,
        NewGroupReq::FindGroupPerson { query, without } => serde_json::to_value(rt.block_on(c.find_group_person(&query, &acis(&without)?)))?,
        NewGroupReq::ExistingGroup { members } => serde_json::to_value(c.existing_group(&acis(&members)?))?,
        NewGroupReq::IntroduceForm { member, other } => serde_json::to_value(rt.block_on(c.introduce_form(&parse_aci(&member)?, &parse_aci(&other)?))?)?,
        NewGroupReq::CreatePlainGroup(ask) => {
            acis(&ask.members)?;
            serde_json::to_value(rt.block_on(c.create_plain_group(&ask))?)?
        }
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, start_session, stop};
    use serde_json::{json, Value};

    fn ask(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = ask(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn a_new_group_and_an_introduction() {
        let h = start_session(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let who = |name: &str| ok(h, json!({"method": "find_group_person", "query": name}))["person"]["aci"].clone();
        let linus = who("linus.42");
        assert!(linus.is_string(), "{linus}");
        let people = ok(h, json!({"method": "group_people", "without": [linus]}));
        let people = people.as_array().unwrap();
        assert!(!people.is_empty() && people.iter().all(|p| p["me"] == false && p["number"].is_null() && p["aci"] != linus), "{people:?}");
        let other = people[0]["aci"].clone();

        let made = ok(h, json!({"method": "create_plain_group", "key": ok(h, json!({"method": "new_group_key"})), "title": "Moths", "members": [linus]}));
        assert_eq!(ok(h, json!({"method": "plain_group", "group": made["group"]}))["title"], "Moths");

        let f = ok(h, json!({"method": "introduce_form", "member": linus, "other": other}));
        assert!(f["title"].as_str().unwrap().starts_with("Introduce Linus to "), "{f}");
        let go = json!({"method": "create_plain_group", "key": f["key"], "title": f["name"], "members": [linus, other], "message": f["message"]});
        let a = ok(h, go.clone());
        assert_eq!(ok(h, go), a, "asked twice: the same group");
        let there = ok(h, json!({"method": "existing_group", "members": [other, linus]}));
        assert_eq!((&there["group"], &there["title"]), (&a["group"], &f["name"]));

        // Core's refusals, in its words.
        let no = ask(h, json!({"method": "introduce_form", "member": linus, "other": linus}));
        assert!(no.to_string().contains("two different people"), "{no}");
        assert!(ask(h, json!({"method": "create_plain_group", "members": []}))["err"].as_str().unwrap().starts_with("bad request"));
        stop(h);
    }
}
