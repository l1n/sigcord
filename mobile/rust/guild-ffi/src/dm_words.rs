//! A 1:1 chat's, New Message's and a plain group's words
//! (`guild_core::dm_words`, `new_message`, `plain_group`) for the phone,
//! the computer's too.
//!
//! ```text
//! dm_words                  → {block, unblock, delete_chat, view_safety_number, safety_number}
//! request_gate {name}       → {title, body, buttons: [{id, label}]}
//!   (ids: accept, block, delete, block_and_delete, report_spam)
//! blocked_gate {name}       → {title, body, buttons: [{id: "unblock", label}]}
//! safety_compare {name}     → under the safety number: how to check it
//! safety_changed {name}     → the banner over a chat whose number changed
//! new_message_words         → {open, title, intro, search, empty, not_in_contacts,
//!                              username, hint, find, finding}
//! plain_group_words         → {invite_people, copy_group_link, group_settings}
//! new_group_words           → New Group's and Introduce's (guild_core::new_group::Words)
//! introduce_title {name}    → "Introduce Ada to…", while picking whom to
//! ```
//!
//! New Message's username search is `find_person` (find_person.rs): it
//! needs the session.

use guild_core::{dm_words, new_group, new_message, plain_group};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    DmWords,
    RequestGate { name: String },
    BlockedGate { name: String },
    SafetyCompare { name: String },
    SafetyChanged { name: String },
    NewMessageWords,
    PlainGroupWords,
    NewGroupWords,
    IntroduceTitle { name: String },
}

pub(crate) const METHODS: [&str; 9] =
    ["dm_words", "request_gate", "blocked_gate", "safety_compare", "safety_changed", "new_message_words", "plain_group_words", "new_group_words", "introduce_title"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::DmWords => json!(dm_words::words()),
        Req::RequestGate { name } => json!(dm_words::request_gate(&name)),
        Req::BlockedGate { name } => json!(dm_words::blocked_gate(&name)),
        Req::SafetyCompare { name } => json!(dm_words::safety_compare(&name)),
        Req::SafetyChanged { name } => json!(dm_words::safety_changed(&name)),
        Req::NewMessageWords => json!(new_message::words()),
        Req::PlainGroupWords => json!(plain_group::words()),
        Req::NewGroupWords => json!(new_group::words()),
        Req::IntroduceTitle { name } => json!(new_group::introduce_title(&name, None)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "dm_words"}))["ok"]["delete_chat"], "Delete Chat");
        let g = ask(json!({"method": "request_gate", "name": "Ada"}))["ok"].clone();
        assert_eq!(g["title"], "Message request from Ada");
        assert_eq!(g["buttons"][3], json!({"id": "block_and_delete", "label": "Block & Delete"}));
        assert_eq!(ask(json!({"method": "blocked_gate", "name": "Bo"}))["ok"]["title"], "You blocked Bo");
        assert!(ask(json!({"method": "safety_changed", "name": "Ada"}))["ok"].as_str().unwrap().contains("with Ada"));
        assert_eq!(ask(json!({"method": "new_message_words"}))["ok"]["title"], "Select a Friend");
        assert_eq!(ask(json!({"method": "plain_group_words"}))["ok"]["group_settings"], "Group settings");
        assert!(ask(json!({"method": "request_gate"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
