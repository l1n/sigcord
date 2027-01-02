//! What an audit record says under its line, in the reader's language.
//!
//! `audit.rs` keeps English ("name: A → B, permissions +kick_members"), in
//! records older than this app too, so it's read back here. A part this
//! doesn't know shows as it's kept.

use crate::manifest::Permissions;
use crate::{lang, tr, tr_n};

/// `d` is as `audit.rs` keeps it, and so is `target`, which has the new
/// name after a rename.
pub(super) fn audit_detail(kind: &str, target: &str, d: &str, ch: &dyn Fn(&str) -> String) -> String {
    match kind {
        "server_update" => changes(d, target, server),
        "channel_update" => changes(d, target.strip_prefix('#').unwrap_or(target), channel),
        "role_update" => changes(d, target, role),
        "category_update" | "thread_update" => changes(d, target, |_| None),
        // Not translated: what's kept, read back; what it says then is.
        "automod_update" => count(d, " blocked words").map_or_else(|| d.into(), |n| tr_n!(n, "1 blocked word", "{n} blocked words", in "the audit log: how many words AutoMod blocks now")),
        "rules_update" => count(d, " rules").map_or_else(|| d.into(), |n| tr_n!(n, "1 rule", "{n} rules", in "the audit log: how many rules the server has now")),
        "onboarding_update" if d == "off" => tr!("Turned off", in "the audit log: a server's onboarding").into(),
        "onboarding_update" => count(d, " question")
            .or_else(|| count(d, " questions"))
            .map_or_else(|| d.into(), |n| tr_n!(n, "1 question", "{n} questions", in "the audit log: how many questions a new member is asked now")),
        "invite_limits_update" => changes(d, target, invite_limit),
        "follow_create" | "follow_delete" if !d.is_empty() => tr!("From {channel}", in "the audit log: the channel whose news are followed", channel = d),
        "webhook_create" | "webhook_delete" => tr!("In {channel}", in "the audit log: where a webhook posts", channel = ch(target)),
        "member_nickname" if d == "(cleared)" => String::new(),
        // What they say is in the line already, or nothing to read.
        "owner_transfer" | "vanity_update" | "listing_update" | "directory_create" | "directory_delete" | "invites_update" | "invite_create" | "invite_delete" | "member_add"
        | "member_leave" | "member_kick" | "member_ban" | "member_unban" | "member_timeout_remove" | "emoji_create" | "emoji_delete" | "sticker_update" | "event_create"
        | "event_update" | "event_cancel" | "event_delete" | "thread_create" | "thread_archive" | "thread_unarchive" | "thread_delete" => String::new(),
        _ => d.into(),
    }
}

fn count(d: &str, what: &str) -> Option<usize> {
    d.strip_suffix(what)?.parse().ok()
}

/// Each change of a detail in words, `say` knowing those of its kind: a
/// rename is every kind's, and always the first.
fn changes(d: &str, now: &str, say: impl Fn(&str) -> Option<String>) -> String {
    let mut out: Vec<String> = vec![];
    let mut rest = d;
    if let Some((old, new, after)) = renamed(d, now) {
        out.push(tr!("name: {old} → {new}", in "the audit log: what something was called before, and is now"));
        rest = after;
    }
    out.extend(rest.split(", ").filter(|p| !p.is_empty()).map(|p| say(p).unwrap_or_else(|| p.into())));
    lang::commas(&out)
}

/// "name: A → B, …": A, B and what's after. Either may have commas and
/// arrows of its own, so B is looked for as it's known to be (`now`).
fn renamed<'a>(d: &'a str, now: &str) -> Option<(&'a str, &'a str, &'a str)> {
    const TO: &str = " → ";
    let names = d.strip_prefix("name: ")?;
    let ends = |at: usize| names[at..].is_empty() || names[at..].starts_with(", ");
    let known = names.match_indices(TO).map(|(i, _)| (i, i + TO.len() + now.len())).find(|&(i, end)| names[i + TO.len()..].starts_with(now) && ends(end));
    let (i, end) = known.or_else(|| {
        let i = names.find(TO)?;
        let new = i + TO.len();
        Some((i, names[new..].find(", ").map_or(names.len(), |n| new + n)))
    })?;
    Some((&names[..i], &names[i + TO.len()..end], names[end..].strip_prefix(", ").unwrap_or_default()))
}

fn server(part: &str) -> Option<String> {
    if let Some((old, new)) = part.strip_prefix("icon: ").and_then(|p| p.split_once(" → ")) {
        return Some(tr!("icon: {old} → {new}", in "the audit log: the emoji that stands for the server, before and now; either may be missing"));
    }
    (part == "description").then(|| tr!("description", in "the audit log: what changed of a server").into())
}

fn channel(part: &str) -> Option<String> {
    if let Some((old, new)) = part.strip_prefix("kind: ").and_then(|p| p.split_once(" → ")) {
        return Some(tr!("kind: {old} → {new}", in "the audit log: what kind of channel it was, and is now: text → voice", old = channel_kind(old), new = channel_kind(new)));
    }
    if let Some((old, new)) = part.strip_prefix("slowmode: ").and_then(|p| p.split_once(" → ")) {
        let (old, new) = (old.strip_suffix('s')?, new.strip_suffix('s')?);
        return Some(tr!("slowmode: {old}s → {new}s", in "the audit log: how many seconds (s) members wait between two messages in a channel, before and now"));
    }
    Some(
        match part {
            "topic" => tr!("topic", in "the audit log: what changed of a channel"),
            "who can see it" => tr!("who can see it", in "the audit log: what changed of a channel"),
            "opt-in" => tr!("opt-in", in "the audit log: a channel is now only for those who choose it"),
            "open to all" => tr!("open to all", in "the audit log: a channel isn't only for those who choose it any more"),
            "made a media channel" => tr!("made a media channel", in "the audit log: what changed of a channel"),
            "no longer a media channel" => tr!("no longer a media channel", in "the audit log: what changed of a channel"),
            "age-restricted" => tr!("age-restricted", in "the audit log: what a channel is now"),
            "no longer age-restricted" => tr!("no longer age-restricted", in "the audit log: what changed of a channel"),
            "made a forum" => tr!("made a forum", in "the audit log: what changed of a channel"),
            "no longer a forum" => tr!("no longer a forum", in "the audit log: what changed of a channel"),
            "tags" => tr!("tags", in "the audit log: what changed of a forum"),
            "permissions" => tr!("permissions", in "the audit log: what changed of a channel"),
            "moved" => tr!("moved", in "the audit log: a channel or a role has another place in its list"),
            _ => return None,
        }
        .into(),
    )
}

fn channel_kind(kind: &str) -> &str {
    match kind {
        "text" => tr!("text", in "a kind of channel, in a line: kind: text → voice"),
        "voice" => tr!("voice", in "a kind of channel, in a line: kind: text → voice"),
        "announcement" => tr!("announcement", in "a kind of channel, in a line: kind: text → announcement"),
        "stage" => tr!("stage", in "a kind of channel, in a line: kind: text → stage"),
        other => other,
    }
}

fn role(part: &str) -> Option<String> {
    if let Some(names) = part.strip_prefix("permissions ") {
        let signed = |tok: &str| {
            let mut cs = tok.chars();
            let sign = cs.next()?;
            let name = cs.as_str();
            let label = Permissions::label(name).unwrap_or(name);
            match sign {
                '+' => Some(format!("+{label}")),
                '-' => Some(format!("−{label}")),
                _ => None,
            }
        };
        let list = names.split(' ').filter_map(signed).collect::<Vec<_>>().join(" ");
        return Some(tr!("permissions: {list}", in "the audit log: what a role may do now (+) and no longer (−): +Kick Members −Ban Members"));
    }
    match part {
        "look" => Some(tr!("look", in "the audit log: a role's colour, emoji, or whether it's shown by itself").into()),
        "moved" => channel(part),
        _ => None,
    }
}

fn invite_limit(part: &str) -> Option<String> {
    match part {
        "no limits" => Some(tr!("no limits", in "the audit log: a server's invite link works for everybody, and for good").into()),
        "expires" => Some(tr!("expires", in "the audit log: a server's invite link works only for some time").into()),
        _ => count(part, " uses").map(|n| tr_n!(n, "1 use", "{n} uses", in "the audit log: how often a server's invite link can be used")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::describe;
    use crate::ids::*;
    use crate::manifest::*;

    fn say(kind: &str, target: &str, d: &str) -> String {
        audit_detail(kind, target, d, &|id| id.into())
    }

    /// Every change `audit.rs` keeps the details of, made to a server.
    fn everything() -> Vec<crate::audit::AuditRecord> {
        let owner = Aci::new("owner");
        let group = |n| GroupRef { id: GroupId([n; 32]), master_key: None };
        let mut a = Manifest::new("Owls", owner.clone(), group(1));
        let mut ch = Channel {
            id: ChannelId("c".into()),
            group: group(2),
            name: "a, b → c".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        };
        a.channels.push_back(ch.clone());
        a.roles.push(Role { id: RoleId("r".into()), name: "Mod".into(), color: 0, emoji: None, position: 1, permissions: Permissions::BAN_MEMBERS, hoist: false, mentionable: false });
        a.categories.push(Category { id: CategoryId("k".into()), name: "Old".into(), position: 0 });
        let mut b = a.next_version(&owner);
        b.name = "Night, Owls".into();
        b.description = "we".into();
        b.icon_emoji = Some("🦉".into());
        b.automod.words = vec!["a".into()];
        b.rules = vec!["Be kind".into(), "No spam".into()];
        b.invite_limits.max_uses = Some(1);
        b.invite_limits.expires_at = Some(5);
        ch.name = "c, d".into();
        ch.topic = "t".into();
        ch.visibility = Visibility::Roles([RoleId("r".into())].into());
        ch.kind = ChannelKind::Voice;
        (ch.opt_in, ch.media, ch.age_restricted, ch.forum, ch.slowmode, ch.position) = (true, true, true, true, 10, 7);
        ch.tags = vec!["x".into()];
        ch.overrides = vec![Override { target: OverrideTarget::Role(RoleId("r".into())), allow: Permissions::NONE, deny: Permissions::SEND_MESSAGES }];
        b.channels.set(0, ch);
        b.roles[0] = Role { name: "Mods".into(), color: 1, position: 2, permissions: Permissions::KICK_MEMBERS, ..a.roles[0].clone() };
        b.categories[0].name = "New".into();
        describe(&a, &b, &|who| who.0.clone())
    }

    #[test]
    fn what_changed_reads_as_it_is_kept_in_english() {
        let said: Vec<String> = everything().iter().map(|r| say(&r.kind, &r.target, &r.detail)).collect();
        assert_eq!(
            said,
            [
                "name: Owls → Night, Owls",
                "description",
                "icon:  → 🦉",
                "1 blocked word",
                "1 use, expires",
                "2 rules",
                "name: a, b → c → c, d, topic, who can see it, kind: text → voice, opt-in, made a media channel, age-restricted, made a forum, tags, permissions, slowmode: 0s → 10s, moved",
                "name: Old → New",
                "name: Mod → Mods, permissions: +Kick Members −Ban Members, look, moved",
            ]
        );
        assert_eq!(say("onboarding_update", "S", "1 question"), "1 question");
        assert_eq!(say("onboarding_update", "S", "3 questions"), "3 questions");
        assert_eq!(say("invite_limits_update", "S", "no limits"), "no limits");
        assert_eq!(say("channel_update", "#a", "open to all, no longer a media channel, no longer age-restricted, no longer a forum"), "open to all, no longer a media channel, no longer age-restricted, no longer a forum");
        assert_eq!(say("thread_update", "B, C", "name: A, B → B, C"), "name: A, B → B, C");
        assert_eq!(say("member_role_add", "Bo", "Mod"), "Mod", "a role's own name");
        // A newer app's: as it's kept.
        assert_eq!(say("channel_update", "#a", "sparkles, topic"), "sparkles, topic");
        assert_eq!(say("rules_update", "S", "many rules"), "many rules");
    }

    /// Nothing of what we say stays English where the reader's language is
    /// another: only names, emoji and numbers do.
    #[test]
    fn no_change_is_left_in_english() {
        lang::with(lang::MADE_UP, || {
            for r in everything() {
                let said = say(&r.kind, &r.target, &r.detail);
                for word in ["name", "description", "icon", "blocked", "use", "expires", "rules", "topic", "see it", "kind", "text", "voice", "opt-in", "made", "restricted", "tags", "permissions", "slowmode", "moved", "look", "Kick"] {
                    assert!(!said.contains(word), "{said:?} says {word:?}");
                }
            }
        });
    }
}
