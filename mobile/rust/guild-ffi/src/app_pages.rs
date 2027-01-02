//! The words of the phone's own pages, those that aren't about a chat: the
//! start, backups, moving from the old Android app, updates, My Profile and
//! our status, and a moment's notices (`guild_core::start_words`,
//! `backup_words`, `move_words`, `update_words`, `profile_words`,
//! `notice_words`), through `sg_pure`.
//!
//! ```text
//! start_words                        → start_words::WORDS
//! backup_words                       → backup_words::WORDS
//! backup_in_storage {file}           → "Your backup is sigcord-2026-12-14.sgbackup, in this app’s storage, …"
//! backup_delete {file}               → Confirm
//! move_words                         → {old: move_words::OLD, new: NEW, stop, without_it (Confirm),
//!   keep: "Open the old one and tap “Stop this copy now”, …", use_again_first}
//! move_intro {version?}              → what the move screen begins with
//! move_no_room {size}                → the new app had no room for the copy
//! move_not_taken {size?}             → ... as the new app says it, or that it didn't arrive
//! move_wont_bring {why?}             → why the old app brings nothing over
//! move_not_opened {why}              → "The old sigcord: …"
//! update_words                       → {later, allow}
//! update_bar {phase, version, site?, why?} → {line, action?}
//! update_failed {what, name?, why?}  → what went wrong (what: install, download, open, allow, none)
//! profile_words                      → profile_words::WORDS
//! profile_not_loaded {why}           → "Couldn't load your profile: …"
//! status_clears {when}               → "Clears Today at 11:59 PM"
//! verify_not_shown {why}             → "Couldn’t show the check: …"
//! notice_words                       → notice_words::WORDS
//! notice_muted_you {name}            → "Ada muted you."
//! notice_following {channel}         → "Following: new posts here go to …"
//! notice_not_downloaded {file}       → "Couldn’t download owl.png"
//! ```

use guild_core::{backup_words as b, challenge, move_words as m, notice_words as n, profile_words as p, start_words, update_words as u};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    StartWords,
    BackupWords,
    BackupInStorage { file: String },
    BackupDelete { file: String },
    MoveWords,
    MoveIntro {
        #[serde(default)]
        version: Option<String>,
    },
    MoveNoRoom { size: String },
    MoveNotTaken {
        #[serde(default)]
        size: Option<String>,
    },
    MoveWontBring {
        #[serde(default)]
        why: Option<String>,
    },
    MoveNotOpened { why: String },
    UpdateWords,
    UpdateBar {
        phase: String,
        version: String,
        #[serde(default)]
        site: Option<String>,
        #[serde(default)]
        why: Option<String>,
    },
    UpdateFailed {
        what: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        why: Option<String>,
    },
    ProfileWords,
    ProfileNotLoaded { why: String },
    StatusClears { when: String },
    VerifyNotShown { why: String },
    NoticeWords,
    NoticeMutedYou { name: String },
    NoticeFollowing { channel: String },
    NoticeNotDownloaded { file: String },
}

pub(crate) const METHODS: [&str; 21] = [
    "start_words",
    "backup_words",
    "backup_in_storage",
    "backup_delete",
    "move_words",
    "move_intro",
    "move_no_room",
    "move_not_taken",
    "move_wont_bring",
    "move_not_opened",
    "update_words",
    "update_bar",
    "update_failed",
    "profile_words",
    "profile_not_loaded",
    "status_clears",
    "verify_not_shown",
    "notice_words",
    "notice_muted_you",
    "notice_following",
    "notice_not_downloaded",
];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::StartWords => json!(start_words::WORDS),
        Req::BackupWords => json!(b::WORDS),
        Req::BackupInStorage { file } => json!(b::in_storage(&file)),
        Req::BackupDelete { file } => json!(b::delete_confirm(&file)),
        Req::MoveWords => json!({
            "old": m::OLD,
            "new": m::NEW,
            "stop": m::stop_confirm(),
            "without_it": m::without_it_confirm(),
            "keep": m::how_to_keep(),
            "use_again_first": m::use_it_again_first(),
        }),
        Req::MoveIntro { version } => json!(m::intro(version.as_deref())),
        Req::MoveNoRoom { size } => json!(m::no_room_there(&size)),
        Req::MoveNotTaken { size } => json!(m::not_taken(size.as_deref())),
        Req::MoveWontBring { why } => json!(m::wont_bring(why.as_deref())),
        Req::MoveNotOpened { why } => json!(m::old_not_opened(&why)),
        Req::UpdateWords => json!({"later": u::LATER, "allow": u::ALLOW}),
        Req::UpdateBar { phase, version, site, why } => json!(u::bar(&phase, &version, site.as_deref(), why.as_deref())),
        Req::UpdateFailed { what, name, why } => json!(u::failed(&what, &name, why.as_deref())),
        Req::ProfileWords => json!(p::WORDS),
        Req::ProfileNotLoaded { why } => json!(p::not_loaded(&why)),
        Req::StatusClears { when } => json!(p::clears(&when)),
        Req::VerifyNotShown { why } => json!(challenge::not_shown(&why)),
        Req::NoticeWords => json!(n::WORDS),
        Req::NoticeMutedYou { name } => json!(n::muted_you(&name)),
        Req::NoticeFollowing { channel } => json!(n::following(&channel)),
        Req::NoticeNotDownloaded { file } => json!(n::not_downloaded(&file)),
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
        assert_eq!(ask(json!({"method": "start_words"}))["ok"]["opening"], "Opening your messages…");
        assert_eq!(ask(json!({"method": "backup_words"}))["ok"]["copy_key"], "Copy Key");
        assert_eq!(ask(json!({"method": "backup_delete", "file": "a.sgbackup"}))["ok"]["danger"], true);
        let m = ask(json!({"method": "move_words"}));
        assert_eq!((m["ok"]["old"]["link"].as_str(), m["ok"]["new"]["keep"].as_str(), m["ok"]["stop"]["action"].as_str()), (Some("Link it"), Some("Keep this one as it is"), Some("Stop this copy")));
        assert_eq!(ask(json!({"method": "move_not_taken"}))["ok"], "What the old sigcord sent didn’t arrive. Try again.");
        assert_eq!(ask(json!({"method": "update_bar", "phase": "idle", "version": "1.2"}))["ok"], json!({"line": "Update available: 1.2", "action": "Install"}));
        assert_eq!(ask(json!({"method": "update_bar", "phase": "checking", "version": "1.2"}))["ok"]["action"], Value::Null);
        assert_eq!(ask(json!({"method": "update_failed", "what": "install"}))["ok"], "Android didn’t install it.");
        assert_eq!(ask(json!({"method": "profile_words"}))["ok"]["change_photo"], "Change Photo");
        assert_eq!(ask(json!({"method": "status_clears", "when": "tonight"}))["ok"], "Clears tonight");
        assert_eq!(ask(json!({"method": "verify_not_shown", "why": "no web view"}))["ok"], "Couldn’t show the check: no web view.");
        assert_eq!(ask(json!({"method": "notice_words"}))["ok"]["someone"], "Someone");
        assert_eq!(ask(json!({"method": "notice_muted_you", "name": "Ada"}))["ok"], "Ada muted you.");
        assert_eq!(ask(json!({"method": "notice_not_downloaded", "file": "owl.png"}))["ok"], "Couldn’t download owl.png");
        // Every method here is one Req answers.
        for m in super::METHODS {
            let out = ask(json!({"method": m}));
            assert!(out.get("ok").is_some() || out["err"].as_str().unwrap().starts_with("bad request"), "{m}: {out}");
        }
    }
}
