//! A 1:1 chat's own words, on both apps (see DESIGN.md, Shared logic): what
//! stands in for the composer in a message request or with someone
//! blocked, the chat menu's Block and Delete Chat, and the safety number's.
//! Each app wrote its own and they differed: the phone's request said
//! "Ada wants to message you" over "Block & delete" and "Report spam", the
//! computer's "Message request from Ada" over "Block & Delete"; the phone's
//! menu said "Block Ada" and "Delete chat", the computer's "Block" and
//! "Delete Chat"; the phone's "Safety number" row was the computer's "View
//! safety number", and each explained the number its own way.
//!
//! Requests, blocking and safety numbers are Signal's, so their sentences
//! are Signal's; the menus' rows are cased as the questions they ask
//! (`asks`: Block & Delete, Report Spam, Delete Chat).

use serde::Serialize;

/// Block and Unblock: a chat's and a member's menus (no name: the menu is
/// already theirs, as Discord's and Signal's).
pub fn block_label(blocked: bool) -> &'static str {
    if blocked {
        UNBLOCK
    } else {
        BLOCK
    }
}

pub const BLOCK: &str = "Block";
pub const UNBLOCK: &str = "Unblock";
/// A 1:1 chat's menu row (its question is `asks::delete_chat_confirm`).
pub const DELETE_CHAT: &str = "Delete Chat";
/// Where the safety number opens from: a chat's menu, the header, a
/// profile, a member's sheet (Signal's words).
pub const VIEW_SAFETY_NUMBER: &str = "View safety number";
/// The safety number's own page or dialog.
pub const SAFETY_NUMBER: &str = "Safety number";

/// What stands in for the composer: its title and line, and its buttons by
/// what they do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gate {
    pub title: String,
    pub body: String,
    pub buttons: Vec<GateButton>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GateButton {
    /// "accept", "block", "delete", "block_and_delete" (a request's
    /// answers, as `answer_request` takes them), "report_spam" (where the
    /// chat's `can_report_spam` says) or "unblock".
    pub id: &'static str,
    pub label: &'static str,
}

fn button(id: &'static str, label: &'static str) -> GateButton {
    GateButton { id, label }
}

/// A message request from `name`. Signal's sentence: accepting is what
/// shares our name and photo, and what tells them we've read it.
pub fn request_gate(name: &str) -> Gate {
    Gate {
        title: format!("Message request from {name}"),
        body: format!("Let {name} message you and share your name and photo with them? They won't know you've seen their messages until you accept."),
        buttons: vec![
            button("accept", "Accept"),
            button("block", BLOCK),
            button("delete", "Delete"),
            button("block_and_delete", "Block & Delete"),
            button("report_spam", "Report Spam"),
        ],
    }
}

/// A chat with `name`, whom we blocked.
pub fn blocked_gate(name: &str) -> Gate {
    Gate {
        title: format!("You blocked {name}"),
        body: "You won't get their messages or calls. Unblock them to talk again.".into(),
        buttons: vec![button("unblock", UNBLOCK)],
    }
}

/// Under the safety number with `name`: how to use it (Signal's, without
/// the QR code we don't draw).
pub fn safety_compare(name: &str) -> String {
    format!("To verify the security of your end-to-end encryption with {name}, compare the numbers above with their device.")
}

/// Over a 1:1 chat whose safety number with `name` changed.
pub fn safety_changed(name: &str) -> String {
    format!("Your safety number with {name} has changed. This could mean they reinstalled Signal or changed devices.")
}

/// The words above, for the phone (`sg_pure`'s `dm_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub block: &'static str,
    pub unblock: &'static str,
    pub delete_chat: &'static str,
    pub view_safety_number: &'static str,
    pub safety_number: &'static str,
}

pub fn words() -> Words {
    Words { block: BLOCK, unblock: UNBLOCK, delete_chat: DELETE_CHAT, view_safety_number: VIEW_SAFETY_NUMBER, safety_number: SAFETY_NUMBER }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_answers_as_the_questions_do() {
        let g = request_gate("Ada");
        assert_eq!(g.title, "Message request from Ada");
        assert!(g.body.starts_with("Let Ada message you"), "{}", g.body);
        let ids: Vec<_> = g.buttons.iter().map(|b| b.id).collect();
        assert_eq!(ids, ["accept", "block", "delete", "block_and_delete", "report_spam"]);
        // The words its questions act on (asks.rs).
        let label = |id| g.buttons.iter().find(|b| b.id == id).unwrap().label;
        assert_eq!(label("block_and_delete"), crate::asks::request_confirm(crate::RequestAnswer::BlockAndDelete, "Ada").unwrap().action);
        assert_eq!(label("block"), crate::asks::block_confirm("Ada").action);
        assert_eq!(label("report_spam"), "Report Spam");
    }

    #[test]
    fn blocked_and_the_menu() {
        let g = blocked_gate("Bo");
        assert_eq!((g.title.as_str(), g.buttons.len(), g.buttons[0].id, g.buttons[0].label), ("You blocked Bo", 1, "unblock", "Unblock"));
        assert_eq!((block_label(false), block_label(true)), ("Block", "Unblock"));
        assert_eq!(words().delete_chat, "Delete Chat");
        assert!(safety_compare("Ada").contains("with Ada"));
        assert!(safety_changed("Ada").starts_with("Your safety number with Ada has changed."));
    }
}
