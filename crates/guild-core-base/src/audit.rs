//! A server's audit log (Discord's), read off the manifest: each accepted
//! change, by whom, in words. Every client keeps its own from what it has
//! seen, so it starts when the client joined (or upgraded).

use crate::ids::{Aci, ChannelId, RoleId};
use crate::manifest::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One logged change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub at: u64,
    pub by: Aci,
    /// A machine-readable kind ("channel_create", "member_kick", ...).
    pub kind: String,
    /// What it was done to, by name as it was then.
    pub target: String,
    /// Detail ("name: a → b"), if any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The moderator's reason, on a kick, ban or timeout, if they gave one
    /// (see `mod_reason.rs`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

/// How many records a server keeps.
pub const KEEP: usize = 500;

/// The changes from `a` to `b`, attributed to `b`'s author. People's own
/// follows, sync flag and interest in events aren't logged (nor are they
/// in Discord's log).
// Not translated: this is what's kept, and some of it is read again. Its
// words are made when it's shown (`admin_view::audit_words`).
pub fn describe(a: &Manifest, b: &Manifest, name_of: &dyn Fn(&Aci) -> String) -> Vec<AuditRecord> {
    let mut out = vec![];
    let mut log = |kind: &str, target: String, detail: String| {
        out.push(AuditRecord { at: b.updated_at, by: b.updated_by.clone(), kind: kind.into(), target, detail, reason: String::new() });
    };
    let server = b.name.clone();
    if a.name != b.name {
        log("server_update", server.clone(), format!("name: {} → {}", a.name, b.name));
    }
    if a.description != b.description {
        log("server_update", server.clone(), "description".into());
    }
    if a.icon_emoji != b.icon_emoji {
        log("server_update", server.clone(), format!("icon: {} → {}", a.icon_emoji.clone().unwrap_or_default(), b.icon_emoji.clone().unwrap_or_default()));
    }
    if a.automod != b.automod {
        log("automod_update", server.clone(), format!("{} blocked words", b.automod.words.len()));
    }
    for f in b.channel_follows.iter().filter(|f| !a.channel_follows.iter().any(|x| x.id == f.id)) {
        log("follow_create", f.target.0.clone(), f.source.clone());
    }
    for f in a.channel_follows.iter().filter(|f| !b.channel_follows.iter().any(|x| x.id == f.id)) {
        log("follow_delete", f.target.0.clone(), f.source.clone());
    }
    for c in b.invite_codes.iter().filter(|c| !a.invite_codes.iter().any(|x| x.code == c.code)) {
        log("invite_create", server.clone(), c.code.clone());
    }
    for c in a.invite_codes.iter().filter(|c| !b.invite_codes.iter().any(|x| x.code == c.code)) {
        log("invite_delete", server.clone(), c.code.clone());
    }
    for w in b.webhooks.iter().filter(|w| !a.webhooks.iter().any(|x| x.id == w.id)) {
        log("webhook_create", w.channel.0.clone(), w.name.clone());
    }
    for w in a.webhooks.iter().filter(|w| !b.webhooks.iter().any(|x| x.id == w.id)) {
        log("webhook_delete", w.channel.0.clone(), w.name.clone());
    }
    if a.vanity != b.vanity {
        log("vanity_update", server.clone(), b.vanity.as_ref().map(|v| v.name.clone()).unwrap_or_else(|| "off".into()));
    }
    if a.listing != b.listing {
        log("listing_update", server.clone(), if b.listing.is_some() { "listed".into() } else { "unlisted".into() });
    }
    let channel_name = |c: &ChannelId| b.channel(c).or_else(|| a.channel(c)).map(|c| format!("#{}", c.name)).unwrap_or_else(|| c.0.clone());
    for c in b.directories.difference(&a.directories) {
        log("directory_create", channel_name(c), String::new());
    }
    for c in a.directories.difference(&b.directories) {
        log("directory_delete", channel_name(c), String::new());
    }
    if a.onboarding != b.onboarding {
        let n = b.onboarding.len();
        log("onboarding_update", server.clone(), if n == 0 { "off".into() } else { format!("{n} question{}", if n == 1 { "" } else { "s" }) });
    }
    if a.invites != b.invites {
        log("invites_update", server.clone(), b.invites.as_str().into());
    }
    let (la, lb) = (&a.invite_limits, &b.invite_limits);
    if (la.expires_at, la.max_uses) != (lb.expires_at, lb.max_uses) {
        let mut what = vec![];
        if let Some(n) = lb.max_uses {
            what.push(format!("{n} uses"));
        }
        if lb.expires_at.is_some() {
            what.push("expires".to_string());
        }
        log("invite_limits_update", server.clone(), if what.is_empty() { "no limits".into() } else { what.join(", ") });
    }
    if a.rules != b.rules {
        log("rules_update", server.clone(), format!("{} rules", b.rules.len()));
    }
    if a.owner != b.owner {
        log("owner_transfer", name_of(&b.owner), String::new());
    }
    if a.everyone_permissions != b.everyone_permissions {
        log("role_update", "@everyone".into(), perms_detail(a.everyone_permissions, b.everyone_permissions));
    }

    // Channels and categories.
    if !a.channels.ptr_eq(&b.channels) {
        let old: BTreeMap<&ChannelId, &Channel> = a.channels.iter().map(|c| (&c.id, c)).collect();
        let new: BTreeMap<&ChannelId, &Channel> = b.channels.iter().map(|c| (&c.id, c)).collect();
        for (id, c) in &new {
            match old.get(id) {
                None => log("channel_create", format!("#{}", c.name), String::new()),
                Some(o) if o != c => {
                    let mut what = vec![];
                    if o.name != c.name {
                        what.push(format!("name: {} → {}", o.name, c.name));
                    }
                    if o.topic != c.topic {
                        what.push("topic".into());
                    }
                    if o.visibility != c.visibility {
                        what.push("who can see it".into());
                    }
                    if o.kind != c.kind {
                        what.push(format!("kind: {:?} → {:?}", o.kind, c.kind).to_lowercase());
                    }
                    if o.opt_in != c.opt_in {
                        what.push(if c.opt_in { "opt-in" } else { "open to all" }.into());
                    }
                    if o.media != c.media {
                        what.push(if c.media { "made a media channel" } else { "no longer a media channel" }.into());
                    }
                    if o.age_restricted != c.age_restricted {
                        what.push(if c.age_restricted { "age-restricted" } else { "no longer age-restricted" }.into());
                    }
                    if o.forum != c.forum {
                        what.push(if c.forum { "made a forum" } else { "no longer a forum" }.into());
                    }
                    if o.tags != c.tags {
                        what.push("tags".into());
                    }
                    if o.overrides != c.overrides {
                        what.push("permissions".into());
                    }
                    if o.slowmode != c.slowmode {
                        what.push(format!("slowmode: {}s → {}s", o.slowmode, c.slowmode));
                    }
                    if o.category != c.category || o.position != c.position {
                        what.push("moved".into());
                    }
                    if !what.is_empty() {
                        log("channel_update", format!("#{}", c.name), what.join(", "));
                    }
                }
                Some(_) => {}
            }
        }
        for (id, c) in &old {
            if !new.contains_key(id) {
                log("channel_delete", format!("#{}", c.name), String::new());
            }
        }
    }
    if a.categories != b.categories {
        let names = |m: &Manifest| m.categories.iter().map(|c| (c.id.clone(), c.name.clone())).collect::<BTreeMap<_, _>>();
        let (o, n) = (names(a), names(b));
        for (id, name) in &n {
            match o.get(id) {
                None => log("category_create", name.clone(), String::new()),
                Some(old) if old != name => log("category_update", name.clone(), format!("name: {old} → {name}")),
                _ => {}
            }
        }
        for (id, name) in &o {
            if !n.contains_key(id) {
                log("category_delete", name.clone(), String::new());
            }
        }
    }

    // Roles.
    if a.roles != b.roles {
        let old: BTreeMap<&RoleId, &Role> = a.roles.iter().map(|r| (&r.id, r)).collect();
        let new: BTreeMap<&RoleId, &Role> = b.roles.iter().map(|r| (&r.id, r)).collect();
        for (id, r) in &new {
            match old.get(id) {
                None => log("role_create", r.name.clone(), String::new()),
                Some(o) if o != r => {
                    let mut what = vec![];
                    if o.name != r.name {
                        what.push(format!("name: {} → {}", o.name, r.name));
                    }
                    if o.permissions != r.permissions {
                        what.push(perms_detail(o.permissions, r.permissions));
                    }
                    if o.color != r.color || o.emoji != r.emoji || o.hoist != r.hoist {
                        what.push("look".into());
                    }
                    if o.position != r.position {
                        what.push("moved".into());
                    }
                    log("role_update", r.name.clone(), what.join(", "));
                }
                _ => {}
            }
        }
        for (id, r) in &old {
            if !new.contains_key(id) {
                log("role_delete", r.name.clone(), String::new());
            }
        }
    }
    let role_name = |m: &Manifest, id: &RoleId| m.role(id).map(|r| r.name.clone()).unwrap_or_else(|| id.0.clone());

    // Members.
    if !a.members.ptr_eq(&b.members) {
        let all: BTreeSet<&Aci> = a.members.keys().chain(b.members.keys()).collect();
        for who in all {
            let name = name_of(who);
            match (a.members.get(who), b.members.get(who)) {
                (None, Some(_)) => log("member_add", name, String::new()),
                (Some(_), None) if b.bans.contains(who) => {} // logged as a ban
                (Some(_), None) if who == &b.updated_by => log("member_leave", name, String::new()),
                (Some(_), None) => log("member_kick", name, String::new()),
                (Some(x), Some(y)) => {
                    for r in y.roles.difference(&x.roles) {
                        log("member_role_add", name.clone(), role_name(b, r));
                    }
                    for r in x.roles.difference(&y.roles) {
                        log("member_role_remove", name.clone(), role_name(a, r));
                    }
                    if x.nickname != y.nickname {
                        log("member_nickname", name.clone(), y.nickname.clone().unwrap_or_else(|| "(cleared)".into()));
                    }
                    if x.timeout_until != y.timeout_until {
                        match y.timeout_until {
                            Some(t) => log("member_timeout", name.clone(), format!("until {t}")),
                            None => log("member_timeout_remove", name.clone(), String::new()),
                        }
                    }
                }
                (None, None) => {}
            }
        }
    }
    if !a.bans.ptr_eq(&b.bans) {
        for who in b.bans.iter().filter(|x| !a.bans.contains(*x)) {
            log("member_ban", name_of(who), String::new());
        }
        for who in a.bans.iter().filter(|x| !b.bans.contains(*x)) {
            log("member_unban", name_of(who), String::new());
        }
    }

    // Emoji, stickers, events, threads. Not the guests a bridge brings and
    // takes as they're used, which nobody decided.
    let bridge = b.bridges.iter().any(|x| x.host == b.updated_by);
    let passing = |m: &Manifest, pack: &str| bridge && m.is_guest(pack);
    if a.emoji != b.emoji {
        let names = |m: &Manifest| m.emoji.iter().filter(|e| !passing(m, &e.pack.pack_id)).map(|e| e.name.clone()).collect::<BTreeSet<_>>();
        let (o, n) = (names(a), names(b));
        for e in n.difference(&o) {
            log("emoji_create", format!(":{e}:"), String::new());
        }
        for e in o.difference(&n) {
            log("emoji_delete", format!(":{e}:"), String::new());
        }
    }
    let packs = |m: &Manifest| m.sticker_packs.iter().filter(|p| !passing(m, &p.pack.pack_id)).cloned().collect::<Vec<_>>();
    if a.sticker_packs != b.sticker_packs && packs(a) != packs(b) {
        log("sticker_update", server.clone(), String::new());
    }
    if a.events != b.events {
        let old: BTreeMap<&String, &Event> = a.events.iter().map(|e| (&e.id, e)).collect();
        let new: BTreeMap<&String, &Event> = b.events.iter().map(|e| (&e.id, e)).collect();
        for (id, e) in &new {
            match old.get(id) {
                None => log("event_create", e.name.clone(), String::new()),
                Some(o) if !o.cancelled && e.cancelled => log("event_cancel", e.name.clone(), String::new()),
                Some(o) if o != e => log("event_update", e.name.clone(), String::new()),
                _ => {}
            }
        }
        for (id, e) in &old {
            if !new.contains_key(id) {
                log("event_delete", e.name.clone(), String::new());
            }
        }
    }
    if !a.threads.ptr_eq(&b.threads) {
        for (id, t) in b.threads.iter() {
            match a.threads.get(id) {
                None => log("thread_create", t.name.clone(), String::new()),
                Some(o) if o.archived != t.archived => log(if t.archived { "thread_archive" } else { "thread_unarchive" }, t.name.clone(), String::new()),
                Some(o) if o.name != t.name => log("thread_update", t.name.clone(), format!("name: {} → {}", o.name, t.name)),
                _ => {}
            }
        }
        for (id, t) in a.threads.iter() {
            if !b.threads.contains_key(id) {
                log("thread_delete", t.name.clone(), String::new());
            }
        }
    }
    // The change's reason, on what it did to members.
    if let Some(why) = &b.reason.0 {
        for r in out.iter_mut().filter(|r| crate::mod_reason::KINDS.contains(&r.kind.as_str())) {
            r.reason = why.clone();
        }
    }
    out
}

// Not translated: kept, as the rest.
fn perms_detail(a: Permissions, b: Permissions) -> String {
    let (o, n): (BTreeSet<&str>, BTreeSet<&str>) = (a.names().into_iter().collect(), b.names().into_iter().collect());
    let mut parts = vec![];
    let added: Vec<&str> = n.difference(&o).copied().collect();
    let removed: Vec<&str> = o.difference(&n).copied().collect();
    if !added.is_empty() {
        parts.push(format!("+{}", added.join(" +")));
    }
    if !removed.is_empty() {
        parts.push(format!("-{}", removed.join(" -")));
    }
    format!("permissions {}", parts.join(" "))
}
