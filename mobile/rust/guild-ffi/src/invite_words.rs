//! An invite link's words (`guild_core::invite_words`), for the phone:
//! pure, answered through `sg_pure` as pure.rs's are, in their own door
//! as choices.rs's are.
//!
//! ```text
//! invite_words                       → {looking_up, lookup_failed, unnamed, joining, asked, link_off, link_coming}
//! invite_facts {member_count, server, approval} → "3 members · Signal group · …"
//! invite_resolving {name}            → "Asking nightowls.01 for its invite link… …"
//! invite_joined {server}             → "You're in. It shows in your server list."
//! invite_spent_advice {can_set}      → "Pick new limits to turn the link back on."
//! ```

use crate::refusal::bad_request;
use guild_core::invite_words as w;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    InviteWords,
    InviteFacts {
        member_count: u32,
        #[serde(default)]
        server: bool,
        #[serde(default)]
        approval: bool,
    },
    InviteResolving {
        name: String,
    },
    InviteJoined {
        server: bool,
    },
    InviteSpentAdvice {
        can_set: bool,
    },
    #[serde(other)]
    Other,
}

/// The methods answered here.
pub(crate) const METHODS: [&str; 5] = ["invite_words", "invite_facts", "invite_resolving", "invite_joined", "invite_spent_advice"];

/// One of ours, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let out: Value = match serde_json::from_str::<Req>(request) {
        Ok(Req::InviteWords) => json!({"ok": w::WORDS}),
        Ok(Req::InviteFacts { member_count, server, approval }) => json!({"ok": w::preview_facts(member_count, server, approval)}),
        Ok(Req::InviteResolving { name }) => json!({"ok": w::resolving(&name)}),
        Ok(Req::InviteJoined { server }) => json!({"ok": w::joined(server)}),
        Ok(Req::InviteSpentAdvice { can_set }) => json!({"ok": w::spent_advice(can_set)}),
        Ok(Req::Other) => return None,
        Err(e) => {
            let head: Value = serde_json::from_str(request).ok()?;
            if !METHODS.contains(&head.get("method")?.as_str()?) {
                return None;
            }
            json!({"err": bad_request(e).to_string()})
        }
    };
    Some(out.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "invite_facts", "member_count": 3, "server": false, "approval": true}))["ok"], "3 members · Signal group · An admin approves new members");
        assert_eq!(ask(json!({"method": "invite_words"}))["ok"]["link_off"], "The invite link is off.");
        assert!(ask(json!({"method": "invite_resolving", "name": "owls.01"}))["ok"].as_str().unwrap().contains("owls.01"));
        assert_eq!(ask(json!({"method": "invite_joined", "server": false}))["ok"], "You're in. It shows with your chats.");
        assert_eq!(ask(json!({"method": "invite_spent_advice", "can_set": false}))["ok"], "Ask an admin for a new link.");
        assert!(ask(json!({"method": "invite_facts"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(super::route(r#"{"method":"invite_choices"}"#).is_none(), "pure.rs's");
    }
}
