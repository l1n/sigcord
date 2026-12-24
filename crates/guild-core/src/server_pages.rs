//! The server settings' pages by name, and the audit log's own words (see
//! DESIGN.md, Shared logic). The computer's tabs had Discord's names
//! ("Rules Screening", "Server Template", "Join Requests", "Audit Log");
//! the phone, which opens each page from its server menu or settings,
//! named them its own way ("Rules", "Template", "Join requests", "Audit
//! log", "Invite link", "Slash commands", "Channel follows"). Its audit
//! log offered only the kinds with entries, under "All", and said
//! "Nothing here yet."; the computer's every kind, under "All Actions",
//! saying what shows up there; and the computer gave each entry's time as
//! "5 minutes ago" where the phone gave core's "Today at 2:05 PM", as
//! Discord's log does. One copy: Discord's names, and its log.

use serde::Serialize;

/// A settings page's key (as `ServerCaps` names them, with the
/// Integrations page's three parts) and its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub key: &'static str,
    pub label: &'static str,
}

/// Discord's names. Emoji and stickers share a page here; Webhooks, Slash
/// Commands and Channels Followed are the Integrations page's parts (the
/// phone opens each on its own).
pub const PAGES: [(&str, &str); 16] = [
    ("overview", "Overview"),
    ("roles", "Roles"),
    ("emoji", "Emoji & Stickers"),
    ("automod", "AutoMod"),
    ("rules", "Rules Screening"),
    ("onboarding", "Onboarding"),
    ("invites", "Invites"),
    ("join_requests", "Join Requests"),
    ("discovery", "Discovery"),
    ("integrations", "Integrations"),
    ("webhooks", "Webhooks"),
    ("commands", "Slash Commands"),
    ("follows", "Channels Followed"),
    ("bans", "Bans"),
    ("template", "Server Template"),
    ("audit", "Audit Log"),
];

/// A page's name, by its key ("" for none).
pub fn label(key: &str) -> &'static str {
    PAGES.iter().find(|p| p.0 == key).map(|p| p.1).unwrap_or("")
}

pub fn pages() -> Vec<Page> {
    PAGES.iter().map(|&(key, label)| Page { key, label }).collect()
}

/// The audit log's filter that shows every kind. Its others are
/// `admin_view::AUDIT_GROUPS`, all of them, as Discord lists every action.
pub const AUDIT_ALL: &str = "All Actions";

/// What an empty audit log says: nothing at all yet, or nothing of the
/// kind picked.
pub fn audit_empty(filtered: bool) -> &'static str {
    if filtered {
        "Nothing of that kind yet."
    } else {
        "Nothing yet. Changes to the server, its channels, roles and members show up here."
    }
}

/// The audit log's words, for the phone (`sg_pure`'s `audit_log_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditWords {
    pub title: &'static str,
    pub all: &'static str,
    pub empty: &'static str,
    pub empty_filtered: &'static str,
}

pub fn audit_words() -> AuditWords {
    AuditWords { title: label("audit"), all: AUDIT_ALL, empty: audit_empty(false), empty_filtered: audit_empty(true) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discords_names() {
        assert_eq!(label("rules"), "Rules Screening");
        assert_eq!(label("template"), "Server Template");
        assert_eq!(label("audit"), "Audit Log");
        assert_eq!(label("follows"), "Channels Followed");
        assert_eq!(label("nope"), "");
        assert_eq!(pages().len(), PAGES.len());
    }

    /// Every page the server's caps name has a name here.
    #[test]
    fn each_settings_page_is_named() {
        let caps = serde_json::to_value(crate::admin_view::ServerCaps::default()).unwrap();
        for key in caps.as_object().unwrap().keys().filter(|k| !["settings", "channels", "delete"].contains(&k.as_str())) {
            assert!(!label(key).is_empty(), "{key} has no name");
        }
    }

    #[test]
    fn the_audit_logs_words() {
        let w = audit_words();
        assert_eq!((w.title, w.all), ("Audit Log", "All Actions"));
        assert_ne!(w.empty, w.empty_filtered);
    }
}
