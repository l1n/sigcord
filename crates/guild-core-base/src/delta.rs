//! Manifest changes on the wire.
//!
//! A server can have 100k channels, so its full manifest is tens of MB.
//! Edits travel as deltas against a named parent snapshot instead. Each
//! snapshot's id is a hash chain: `id = H(parent id, delta)`, so it costs
//! O(change), not O(manifest), and two clients that apply the same deltas
//! agree on every id. Full snapshots are only sent to new members and
//! devices that fell behind (as one Signal attachment when they're large).

use crate::ids::*;
use crate::manifest::*;
use serde::{Deserialize, Serialize};
use verified_garbage::hashes::sha256::Sha256;
use std::collections::{HashMap, HashSet};

/// Server-wide settings, always carried whole (they're small).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub description: String,
    pub icon_emoji: Option<String>,
    pub owner: Aci,
    pub control_group: GroupRef,
    pub everyone_permissions: Permissions,
    /// The owner deleted the server. Left out while false, so every other
    /// change hashes as it always did; an older app can't check a deletion
    /// and refuses it (see DESIGN.md, Deleting a server).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestDelta {
    pub server_id: ServerId,
    pub parent: ParentRef,
    /// Chain id of the resulting snapshot; receivers recompute and check it.
    #[serde(default)]
    pub id: String,
    pub version: u64,
    pub updated_by: Aci,
    pub updated_at: u64,
    pub header: Header,
    // Short lists are replaced whole when they change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<Category>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<Vec<Role>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<Vec<CustomEmoji>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticker_packs: Option<Vec<StickerPackEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Event>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automod: Option<AutoMod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<(Vec<String>, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invites: Option<InviteMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_limits: Option<crate::manifest::InviteLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_codes: Option<Vec<crate::manifest::InviteCode>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding: Option<Vec<crate::manifest::OnboardingQuestion>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_follows: Option<Vec<crate::manifest::ChannelFollow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhooks: Option<Vec<crate::manifest::Webhook>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridges: Option<Vec<crate::manifest::Bridge>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<crate::manifest::SlashCommand>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vanity: Option<Option<crate::manifest::Vanity>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<Option<crate::manifest::Listing>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directories: Option<std::collections::BTreeSet<ChannelId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<std::collections::BTreeMap<ChannelId, std::collections::BTreeSet<crate::ids::Aci>>>,
    // Big collections change entry by entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels_set: Vec<Channel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels_del: Vec<ChannelId>,
    /// Only when channels were reordered in a way upserts can't express.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_order: Option<Vec<ChannelId>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members_set: Vec<(Aci, Member)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members_del: Vec<Aci>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bans_add: Vec<Aci>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bans_del: Vec<Aci>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_add: Vec<Aci>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_del: Vec<Aci>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads_set: Vec<Thread>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads_del: Vec<String>,
    /// The author's reason, for a kick, ban or timeout (the audit log
    /// shows it). Outside the id: an older app drops a field it doesn't
    /// know and hashes the rest, so we hash the rest too, and both agree.
    /// Signal vouches for who sent it, as for the delta (see
    /// docs/design/control-group-protocol.md, A moderator's reason).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// SHA-256 (verified-garbage, formally verified in Lean) over
/// length-prefixed parts, truncated to 128 bits.
fn hash_hex(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    hex::encode(&h.finalize()[..16])
}

/// Bridges as an app from before [`Bridge::channels`] and
/// [`Bridge::guests`] has them, to hash: it drops the fields, and would
/// refuse an edit whose id had them in.
fn unsaid(bridges: &mut [Bridge]) {
    for b in bridges {
        b.channels = None;
        b.guests.clear();
    }
}

/// Id of a snapshot nobody edited from: a hash of its whole content. Costs
/// O(manifest), but only once per server.
pub fn genesis_id(m: &Manifest) -> String {
    let mut bare = m.clone();
    bare.id = String::new();
    bare.parent = None;
    unsaid(&mut bare.bridges);
    let json = serde_json::to_vec(&bare).expect("manifest serialises");
    hash_hex(&[b"sg-genesis", &json])
}

impl ManifestDelta {
    /// The id this delta produces: H(parent id, delta without its own id).
    pub fn chain_id(&self) -> String {
        let mut bare = self.clone();
        bare.id = String::new();
        bare.reason = None;
        if let Some(b) = &mut bare.bridges {
            unsaid(b);
        }
        let json = serde_json::to_vec(&bare).expect("delta serialises");
        hash_hex(&[b"sg-delta", self.parent.id.as_bytes(), &json])
    }

    /// Number of entries touched, for logging and budgets.
    pub fn size(&self) -> usize {
        self.channels_set.len()
            + self.channels_del.len()
            + self.members_set.len()
            + self.members_del.len()
            + self.bans_add.len()
            + self.bans_del.len()
            + self.removed_add.len()
            + self.removed_del.len()
            + self.threads_set.len()
            + self.threads_del.len()
    }
}

/// What changed from `a` to `b`. `b` must have been edited from `a` (its
/// parent is `a`). Shared structure is skipped in O(1).
pub fn diff(a: &Manifest, b: &Manifest) -> ManifestDelta {
    let mut d = ManifestDelta {
        server_id: b.server_id.clone(),
        parent: a.as_parent(),
        id: String::new(),
        version: b.version,
        updated_by: b.updated_by.clone(),
        updated_at: b.updated_at,
        header: Header {
            name: b.name.clone(),
            description: b.description.clone(),
            icon_emoji: b.icon_emoji.clone(),
            owner: b.owner.clone(),
            control_group: b.control_group.clone(),
            everyone_permissions: b.everyone_permissions,
            deleted: b.deleted,
        },
        categories: (a.categories != b.categories).then(|| b.categories.clone()),
        roles: (a.roles != b.roles).then(|| b.roles.clone()),
        emoji: (a.emoji != b.emoji).then(|| b.emoji.clone()),
        sticker_packs: (a.sticker_packs != b.sticker_packs).then(|| b.sticker_packs.clone()),
        events: (a.events != b.events).then(|| b.events.clone()),
        automod: (a.automod != b.automod).then(|| b.automod.clone()),
        rules: (a.rules != b.rules || a.rules_rev != b.rules_rev).then(|| (b.rules.clone(), b.rules_rev)),
        invites: (a.invites != b.invites).then_some(b.invites),
        invite_limits: (a.invite_limits != b.invite_limits).then_some(b.invite_limits),
        invite_codes: (a.invite_codes != b.invite_codes).then(|| b.invite_codes.clone()),
        onboarding: (a.onboarding != b.onboarding).then(|| b.onboarding.clone()),
        channel_follows: (a.channel_follows != b.channel_follows).then(|| b.channel_follows.clone()),
        webhooks: (a.webhooks != b.webhooks).then(|| b.webhooks.clone()),
        bridges: (a.bridges != b.bridges).then(|| b.bridges.clone()),
        commands: (a.commands != b.commands).then(|| b.commands.clone()),
        vanity: (a.vanity != b.vanity).then(|| b.vanity.clone()),
        listing: (a.listing != b.listing).then(|| b.listing.clone()),
        directories: (a.directories != b.directories).then(|| b.directories.clone()),
        stages: (a.stages != b.stages).then(|| b.stages.clone()),
        channels_set: vec![],
        channels_del: vec![],
        channel_order: None,
        members_set: vec![],
        members_del: vec![],
        bans_add: vec![],
        bans_del: vec![],
        removed_add: vec![],
        removed_del: vec![],
        threads_set: vec![],
        threads_del: vec![],
        reason: b.reason.0.as_deref().and_then(crate::mod_reason::clean),
    };

    if !a.channels.ptr_eq(&b.channels) && a.channels != b.channels {
        let old: HashMap<&ChannelId, &Channel> = a.channels.iter().map(|c| (&c.id, c)).collect();
        let new_ids: HashSet<&ChannelId> = b.channels.iter().map(|c| &c.id).collect();
        for c in b.channels.iter() {
            if old.get(&c.id) != Some(&c) {
                d.channels_set.push(c.clone());
            }
        }
        for c in a.channels.iter() {
            if !new_ids.contains(&c.id) {
                d.channels_del.push(c.id.clone());
            }
        }
        // Does "keep survivors in place, append new ones" reproduce b's order?
        let expected = a
            .channels
            .iter()
            .map(|c| &c.id)
            .filter(|id| new_ids.contains(id))
            .chain(b.channels.iter().map(|c| &c.id).filter(|id| !old.contains_key(id)));
        if !expected.eq(b.channels.iter().map(|c| &c.id)) {
            d.channel_order = Some(b.channels.iter().map(|c| c.id.clone()).collect());
        }
    }

    if !a.members.ptr_eq(&b.members) {
        for (k, v) in b.members.iter() {
            if a.members.get(k) != Some(v) {
                d.members_set.push((k.clone(), v.clone()));
            }
        }
        d.members_del = a.members.keys().filter(|k| !b.members.contains_key(*k)).cloned().collect();
    }
    if !a.bans.ptr_eq(&b.bans) {
        d.bans_add = b.bans.iter().filter(|x| !a.bans.contains(*x)).cloned().collect();
        d.bans_del = a.bans.iter().filter(|x| !b.bans.contains(*x)).cloned().collect();
    }
    if !a.threads.ptr_eq(&b.threads) {
        for (k, v) in b.threads.iter() {
            if a.threads.get(k) != Some(v) {
                d.threads_set.push(v.clone());
            }
        }
        d.threads_del = a.threads.keys().filter(|k| !b.threads.contains_key(*k)).cloned().collect();
    }
    if !a.removed.ptr_eq(&b.removed) {
        d.removed_add = b.removed.iter().filter(|x| !a.removed.contains(*x)).cloned().collect();
        d.removed_del = a.removed.iter().filter(|x| !b.removed.contains(*x)).cloned().collect();
    }
    d.id = d.chain_id();
    d
}

/// Apply a delta to its parent. The result carries the delta's id; callers
/// check `delta.id == delta.chain_id()` first.
pub fn apply(parent: &Manifest, d: &ManifestDelta) -> Manifest {
    let mut m = parent.clone();
    m.parent = Some(d.parent.clone());
    m.id = d.id.clone();
    m.version = d.version;
    m.updated_by = d.updated_by.clone();
    m.updated_at = d.updated_at;
    // Cleaned again: it's the sender's text.
    m.reason = crate::mod_reason::ChangeReason(d.reason.as_deref().and_then(crate::mod_reason::clean));
    m.name = d.header.name.clone();
    m.description = d.header.description.clone();
    m.icon_emoji = d.header.icon_emoji.clone();
    m.owner = d.header.owner.clone();
    m.control_group = d.header.control_group.clone();
    m.everyone_permissions = d.header.everyone_permissions;
    m.deleted = d.header.deleted;
    if let Some(x) = &d.categories {
        m.categories = x.clone();
    }
    if let Some(x) = &d.roles {
        m.roles = x.clone();
    }
    if let Some(x) = &d.emoji {
        m.emoji = x.clone();
    }
    if let Some(x) = &d.sticker_packs {
        m.sticker_packs = x.clone();
    }
    if let Some(x) = &d.events {
        m.events = x.clone();
    }
    if let Some(x) = &d.automod {
        m.automod = x.clone();
    }
    if let Some(x) = d.invites {
        m.invites = x;
    }
    if let Some(x) = &d.invite_codes {
        m.invite_codes = x.clone();
    }
    if let Some(x) = d.invite_limits {
        m.invite_limits = x;
    }
    if let Some(x) = &d.onboarding {
        m.onboarding = x.clone();
    }
    if let Some(x) = &d.channel_follows {
        m.channel_follows = x.clone();
    }
    if let Some(x) = &d.webhooks {
        m.webhooks = x.clone();
    }
    if let Some(x) = &d.bridges {
        m.bridges = x.clone();
    }
    if let Some(x) = &d.commands {
        m.commands = x.clone();
    }
    if let Some(x) = &d.vanity {
        m.vanity = x.clone();
    }
    if let Some(x) = &d.listing {
        m.listing = x.clone();
    }
    if let Some(x) = &d.directories {
        m.directories = x.clone();
    }
    if let Some(x) = &d.stages {
        m.stages = x.clone();
    }
    if let Some((r, rev)) = &d.rules {
        m.rules = r.clone();
        m.rules_rev = *rev;
    }

    if !d.channels_del.is_empty() {
        let del: HashSet<&ChannelId> = d.channels_del.iter().collect();
        m.channels.retain(|c| !del.contains(&c.id));
    }
    if !d.channels_set.is_empty() {
        let index: HashMap<ChannelId, usize> = m.channels.iter().enumerate().map(|(i, c)| (c.id.clone(), i)).collect();
        for c in &d.channels_set {
            match index.get(&c.id) {
                Some(&i) => {
                    m.channels.set(i, c.clone());
                }
                None => m.channels.push_back(c.clone()),
            }
        }
    }
    if let Some(order) = &d.channel_order {
        let mut by_id: HashMap<ChannelId, Channel> = m.channels.iter().map(|c| (c.id.clone(), c.clone())).collect();
        m.channels = order.iter().filter_map(|id| by_id.remove(id)).collect();
    }
    for t in &d.threads_set {
        m.threads.insert(t.id.clone(), t.clone());
    }
    for k in &d.threads_del {
        m.threads.remove(k);
    }
    for (k, v) in &d.members_set {
        m.members.insert(k.clone(), v.clone());
    }
    for k in &d.members_del {
        m.members.remove(k);
    }
    for k in &d.bans_add {
        m.bans.insert(k.clone());
    }
    for k in &d.bans_del {
        m.bans.remove(k);
    }
    for k in &d.removed_add {
        m.removed.insert(k.clone());
    }
    for k in &d.removed_del {
        m.removed.remove(k);
    }
    m
}

/// Our edit (`base` → `ours`) redone on top of `theirs`, a snapshot that
/// beat ours to the same parent. What we changed takes our value; the rest
/// keeps theirs. Roles, channels and members merge field by field (and a
/// member's role, follow and interest sets item by item), so an admin's
/// change to us and our own change to ourselves both survive, and a
/// permission just taken from a role stays taken. The result still has to
/// validate.
pub fn rebase(base: &Manifest, ours: &Manifest, theirs: &Manifest, me: &crate::ids::Aci) -> Manifest {
    let mut m = theirs.next_version(me);
    // Our reason goes with our change (it never counts as one).
    m.reason = ours.reason.clone();
    // Taken out by us, or gone, and since let back in: that's the later
    // decision, however late ours goes out (in the same millisecond too:
    // the others have it already). A ban stands: whoever let them in
    // didn't know of it.
    let let_back_in = |k: &crate::ids::Aci| {
        let (was, now) = (base.members.get(k), theirs.members.get(k));
        !ours.members.contains_key(k)
            && (!ours.bans.contains(k) || base.bans.contains(k))
            && was.zip(now).is_some_and(|(was, now)| now.joined_at != was.joined_at && now.joined_at >= ours.updated_at)
    };
    macro_rules! field {
        ($($f:ident),*) => {$(
            if ours.$f != base.$f {
                m.$f = ours.$f.clone();
            }
        )*};
    }
    field!(name, description, icon_emoji, owner, control_group, everyone_permissions, categories, emoji, sticker_packs, events, automod, rules, rules_rev, invites, onboarding, channel_follows, webhooks, bridges, commands, vanity, listing, directories, deleted);
    // Stages merge person by person: a moderator bringing someone up while
    // another steps down keeps both.
    if ours.stages != base.stages {
        let empty = std::collections::BTreeSet::new();
        let ids: std::collections::BTreeSet<&ChannelId> = ours.stages.keys().chain(base.stages.keys()).collect();
        for id in ids {
            let (b, o) = (base.stages.get(id).unwrap_or(&empty), ours.stages.get(id).unwrap_or(&empty));
            let mut now = m.stages.remove(id).unwrap_or_default();
            now.extend(o.difference(b).cloned());
            for gone in b.difference(o) {
                now.remove(gone);
            }
            if !now.is_empty() {
                m.stages.insert(id.clone(), now);
            }
        }
    }
    // Two people let in through the link at once both count.
    // Invite codes merge code by code; uses add up, as the link's do.
    if ours.invite_codes != base.invite_codes {
        let find = |l: &[crate::manifest::InviteCode], c: &str| l.iter().find(|x| x.code == c).cloned();
        let mut out: Vec<crate::manifest::InviteCode> = vec![];
        for t in &theirs.invite_codes {
            match (find(&base.invite_codes, &t.code), find(&ours.invite_codes, &t.code)) {
                // We deleted it.
                (Some(_), None) => {}
                (Some(b), Some(o)) => {
                    let mut t = t.clone();
                    t.limits.uses += o.limits.uses.saturating_sub(b.limits.uses);
                    out.push(t);
                }
                _ => out.push(t.clone()),
            }
        }
        for o in ours.invite_codes.iter().filter(|o| !base.invite_codes.iter().any(|b| b.code == o.code)) {
            if !out.iter().any(|x| x.code == o.code) {
                out.push(o.clone());
            }
        }
        m.invite_codes = out;
    }
    if ours.invite_limits != base.invite_limits {
        let (b, o, t) = (base.invite_limits, ours.invite_limits, theirs.invite_limits);
        let same = |x: &crate::manifest::InviteLimits| (x.expires_at, x.max_uses) == (b.expires_at, b.max_uses);
        m.invite_limits = if same(&o) && same(&t) { crate::manifest::InviteLimits { uses: t.uses + o.uses.saturating_sub(b.uses), ..t } } else { o };
    }
    if !base.channels.ptr_eq(&ours.channels) {
        for c in ours.channels.iter() {
            if base.channel(&c.id) != Some(c) {
                let at = m.channels.iter().position(|x| x.id == c.id);
                match (base.channel(&c.id), at.and_then(|i| m.channels.get_mut(i))) {
                    (Some(b), Some(t)) => merge_channel(b, c, t),
                    (None, Some(t)) => *t = c.clone(),
                    (_, None) => m.channels.push_back(c.clone()),
                }
            }
        }
        for c in base.channels.iter() {
            if ours.channel(&c.id).is_none() {
                m.channels.retain(|x| x.id != c.id);
            }
        }
    }
    if !base.members.ptr_eq(&ours.members) {
        for (k, v) in ours.members.iter() {
            match (base.members.get(k), m.members.get(k).cloned()) {
                (Some(b), Some(mut t)) if b != v => {
                    merge_member(b, v, &mut t);
                    m.members.insert(k.clone(), t);
                }
                (Some(b), None) if b != v => {} // they removed them: stays removed
                (None, _) => {
                    m.members.insert(k.clone(), v.clone());
                }
                _ => {}
            }
        }
        for k in base.members.keys() {
            if !ours.members.contains_key(k) && !let_back_in(k) {
                m.members.remove(k);
            }
        }
    }
    if ours.roles != base.roles {
        for o in &ours.roles {
            match (base.role(&o.id), m.roles.iter_mut().find(|r| r.id == o.id)) {
                (Some(b), Some(t)) => merge_role(b, o, t),
                (Some(_), None) => {} // they deleted it: stays deleted
                (None, Some(t)) => *t = o.clone(),
                (None, None) => m.roles.push(o.clone()),
            }
        }
        m.roles.retain(|r| ours.role(&r.id).is_some() || base.role(&r.id).is_none());
    }
    // One side deleted a role while the other gave it to somebody, or
    // opened a channel to it.
    let gone: std::collections::BTreeSet<_> = base.roles.iter().map(|r| &r.id).filter(|id| m.role(id).is_none()).cloned().collect();
    if !gone.is_empty() {
        m.clear_roles(&gone, |_| true);
    }
    if !base.threads.ptr_eq(&ours.threads) {
        for (k, v) in ours.threads.iter() {
            if base.threads.get(k) != Some(v) {
                m.threads.insert(k.clone(), v.clone());
            }
        }
        for k in base.threads.keys() {
            if !ours.threads.contains_key(k) {
                m.threads.remove(k);
            }
        }
    }
    for (b, o, t) in [(&base.bans, &ours.bans, &mut m.bans), (&base.removed, &ours.removed, &mut m.removed)] {
        if b.ptr_eq(o) {
            continue;
        }
        for x in o.iter().filter(|x| !b.contains(*x) && !let_back_in(x)) {
            t.insert(x.clone());
        }
        for x in b.iter().filter(|x| !o.contains(*x)) {
            t.remove(x);
        }
    }
    m
}

/// What we changed of it, each field by itself. A new field has to be named
/// here, or it doesn't compile.
macro_rules! merge_fields {
    ($name:ident, $of:ident: $($f:ident),*) => {
        fn $name(base: &$of, ours: &$of, theirs: &mut $of) {
            let $of { id: _, $($f: _),* } = ours;
            $(if ours.$f != base.$f {
                theirs.$f = ours.$f.clone();
            })*
        }
    };
}
merge_fields!(merge_role, Role: name, color, emoji, position, permissions, hoist, mentionable);
merge_fields!(merge_channel, Channel: group, name, topic, category, position, kind, visibility, opt_in, slowmode, forum, media, age_restricted, tags, overrides);

fn merge_member(base: &Member, ours: &Member, theirs: &mut Member) {
    use std::collections::BTreeSet;
    fn set<T: Ord + Clone>(b: &BTreeSet<T>, o: &BTreeSet<T>, t: &mut BTreeSet<T>) {
        t.extend(o.difference(b).cloned());
        for x in b.difference(o) {
            t.remove(x);
        }
    }
    set(&base.roles, &ours.roles, &mut theirs.roles);
    set(&base.follows, &ours.follows, &mut theirs.follows);
    set(&base.interested, &ours.interested, &mut theirs.interested);
    if ours.nickname != base.nickname {
        theirs.nickname = ours.nickname.clone();
    }
    if ours.sync != base.sync {
        theirs.sync = ours.sync;
    }
    if ours.timeout_until != base.timeout_until {
        theirs.timeout_until = ours.timeout_until;
    }
    if ours.agreed_rules != base.agreed_rules {
        theirs.agreed_rules = ours.agreed_rules;
    }
    if ours.answers != base.answers || ours.onboarded != base.onboarded {
        theirs.answers = ours.answers.clone();
        theirs.onboarded = ours.onboarded;
    }
}

#[cfg(test)]
mod rebase_tests {
    use super::*;
    use crate::ids::{Aci, GroupId, GroupRef, RoleId};

    /// One moderator brings Bo up while Ada steps down: both stand.
    #[test]
    fn stage_edits_merge_person_by_person() {
        use crate::ids::ChannelId;
        let (owner, ada, bo) = (Aci::new("owner"), Aci::new("ada"), Aci::new("bo"));
        let stage = ChannelId("stage".into());
        let mut base = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        base.stages.insert(stage.clone(), [ada.clone()].into());
        let mut ours = base.next_version(&owner);
        ours.stages.get_mut(&stage).unwrap().insert(bo.clone());
        let mut theirs = base.next_version(&ada);
        theirs.stages.clear();
        let merged = rebase(&base, &ours, &theirs, &owner);
        assert_eq!(merged.stages.get(&stage), Some(&[bo.clone()].into()));
        // Both stepping off leaves no empty stage behind.
        let mut ours = base.next_version(&owner);
        ours.stages.clear();
        assert!(rebase(&base, &ours, &theirs, &owner).stages.is_empty());
    }

    /// Two change a role or a channel at once: each keeps what they
    /// changed. A permission taken away stays so, a channel closed stays
    /// closed, and a role deleted is nobody's.
    #[test]
    fn roles_and_channels_merge_field_by_field() {
        use crate::ids::ChannelId;
        use crate::manifest::{ChannelKind, Permissions, Visibility};
        use std::collections::BTreeSet;
        let (owner, me, bo) = (Aci::new("owner"), Aci::new("me"), Aci::new("bo"));
        let (mods, crew, late) = (RoleId("mods".into()), RoleId("crew".into()), RoleId("late".into()));
        let role = |id: &RoleId, position: i32| Role { id: id.clone(), name: id.0.clone(), color: 0, emoji: None, position, permissions: Permissions::ADMINISTRATOR, hoist: false, mentionable: false };
        let mut base = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        base.roles = vec![role(&mods, 3), role(&crew, 2)];
        for a in [&me, &bo] {
            base.members.insert(a.clone(), Member::default());
        }
        base.members.get_mut(&me).unwrap().roles.insert(mods.clone());
        let den = ChannelId("den".into());
        base.channels.push_back(Channel {
            id: den.clone(),
            group: GroupRef { id: GroupId([2; 32]), master_key: None },
            name: "den".into(),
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
        });

        // They take a permission from one role, delete the other and close
        // the channel; we recolour both, add one, give ours to Bo and rename
        // the channel.
        let mut theirs = base.next_version(&owner);
        theirs.roles[0].permissions = Permissions::NONE;
        theirs.roles.pop();
        theirs.channels.iter_mut().for_each(|c| c.visibility = Visibility::Roles([mods.clone()].into()));
        let mut ours = base.next_version(&me);
        ours.roles.iter_mut().for_each(|r| r.color = 7);
        ours.roles.push(role(&late, 1));
        ours.members.get_mut(&bo).unwrap().roles.extend([mods.clone(), crew.clone()]);
        ours.channels.iter_mut().for_each(|c| c.name = "lair".into());
        for (ours, theirs, by) in [(&ours, &theirs, &me), (&theirs, &ours, &owner)] {
            let next = rebase(&base, ours, theirs, by);
            assert_eq!(next.roles.iter().map(|r| (&r.id, r.color, r.permissions)).collect::<Vec<_>>(), [(&mods, 7, Permissions::NONE), (&late, 0, Permissions::ADMINISTRATOR)]);
            assert_eq!(next.members.get(&bo).unwrap().roles, [mods.clone()].into(), "nobody has one that's gone");
            let c = next.channel(&den).unwrap();
            assert_eq!((c.name.as_str(), &c.visibility), ("lair", &Visibility::Roles([mods.clone()].into())));
        }
        // Nor is a channel open to it.
        let mut ours = base.next_version(&me);
        ours.channels.iter_mut().for_each(|c| c.visibility = Visibility::Roles([crew.clone()].into()));
        let next = rebase(&base, &ours, &theirs, &me);
        assert_eq!(next.channel(&den).unwrap().visibility, Visibility::Roles(BTreeSet::new()));
    }

    /// A reason belongs to one change: the change made after a ban, from
    /// the manifest the ban left, carries none (and a rename never shows
    /// someone's ban reason).
    #[test]
    fn a_reason_never_rides_on_the_next_change() {
        let (owner, linus) = (Aci::new("owner"), Aci::new("linus"));
        let mut base = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        base.members.insert(linus.clone(), Member::default());
        let mut ban = base.next_version(&owner);
        ban.members.remove(&linus);
        ban.bans.insert(linus.clone());
        ban.reason = crate::mod_reason::ChangeReason(Some("spamming".into()));
        let d = diff(&base, &ban);
        assert_eq!(d.reason.as_deref(), Some("spamming"));
        let after = apply(&base, &d);
        assert_eq!(after.reason.0.as_deref(), Some("spamming"), "the audit log reads it here");
        let mut rename = after.next_version(&owner);
        rename.name = "Renamed".into();
        let d2 = diff(&after, &rename);
        assert_eq!(d2.reason, None);
        assert_eq!(apply(&after, &d2).reason.0, None);
    }

    #[test]
    fn our_edit_survives_on_the_winner() {
        let (owner, me) = (Aci::new("owner"), Aci::new("me"));
        let mut base = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        base.members.insert(me.clone(), Member::default());
        let mods = RoleId("mods".into());
        // We set a nickname and an interest; they rename the server and
        // give us a role, from the same parent.
        let mut ours = base.next_version(&me);
        {
            let mm = ours.members.get_mut(&me).unwrap();
            mm.nickname = Some("Me!".into());
            mm.interested.insert("e1".into());
        }
        let mut theirs = base.next_version(&owner);
        theirs.name = "Renamed".into();
        theirs.members.get_mut(&me).unwrap().roles.insert(mods.clone());
        let next = rebase(&base, &ours, &theirs, &me);
        assert_eq!(next.version, theirs.version + 1);
        assert_eq!(next.name, "Renamed");
        let mm = next.members.get(&me).unwrap();
        assert_eq!(mm.nickname.as_deref(), Some("Me!"));
        assert!(mm.roles.contains(&mods) && mm.interested.contains("e1"));
        // Removed by them: we don't bring ourselves back.
        let mut kicked = base.next_version(&owner);
        kicked.members.remove(&me);
        assert!(rebase(&base, &ours, &kicked, &me).members.get(&me).is_none());
    }
}
