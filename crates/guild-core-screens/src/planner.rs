//! Stage 4: turn the manifest's idea of who belongs where into Signal group
//! changes.
//!
//! Signal enforces membership cryptographically, so a role-gated channel is
//! just a group that only holds the people with that role. This module
//! compares what the manifest wants with what each group actually holds and
//! produces the group changes an admin's client should make.

use crate::backend::{GroupChange, GroupInfo};
use crate::ids::*;
use crate::manifest::{Channel, ChannelKind, InviteMode, Manifest, Permissions, Visibility};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

// Not translated: it goes to Signal, and every sigcord takes it off the title.
pub const CONTROL_TITLE_SUFFIX: &str = "sync (mute me)";
/// Marks a control group in its description, so a client that doesn't know
/// the server yet (a new member or a newly linked device) can recognise it.
// Not translated: it goes to Signal, and every sigcord looks for it.
pub const CONTROL_MARKER: &str = "[signal-guilds control]";
/// In an open server's control description: its Signal link asks for
/// approval, but our apps let everyone in, so previews say "Join".
// Not translated: it goes to Signal, and every sigcord looks for it.
pub const OPEN_LINE: &str = "Anyone with its link is let in.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Changes we are allowed to make (we are a Signal admin of the group).
    pub ops: Vec<(GroupId, GroupChange)>,
    /// Changes that are needed but we can't make: not admin, or not in the
    /// group. Why, for the log: no app shows it.
    pub blocked: Vec<(GroupId, String)>,
    /// People in an open channel's group who aren't server members. Left
    /// alone, shown to admins.
    pub strangers: Vec<(GroupId, Aci)>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

pub fn channel_title(m: &Manifest, ch: &Channel) -> String {
    let icon = m.icon_emoji.as_deref().map(|e| format!("{e} ")).unwrap_or_default();
    truncate(&format!("{icon}{} · #{}", m.name, ch.name), 32)
}

pub fn control_title(m: &Manifest) -> String {
    truncate(&format!("⚙ {} {CONTROL_TITLE_SUFFIX}", m.name), 32)
}

// Not translated: it goes to Signal, where every admin's app compares it with its own.
pub fn channel_description(m: &Manifest, ch: &Channel) -> String {
    let mut d = ch.topic.clone();
    if !d.is_empty() {
        d.push_str("\n\n");
    }
    d.push_str(&format!("Channel of “{}”, a sigcord server.", m.name));
    truncate(&d, 480)
}

// Not translated: it goes to Signal, and every sigcord reads the server's name out of it.
pub fn control_description(m: &Manifest) -> String {
    let open = if m.invites == InviteMode::Open { format!("\n\n{OPEN_LINE}") } else { String::new() };
    truncate(
        &format!(
            "Settings sync for the “{}” server. sigcord clients talk here; if you use the regular Signal app, mute or archive this group.",
            m.name
        ),
        440,
    ) + &open
        + "\n\n"
        + CONTROL_MARKER
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars - 1).collect();
        t.push('…');
        t
    }
}

/// Everything the planner asks about members, computed once per manifest
/// (O(members × roles)) instead of once per member per channel.
pub struct Index<'a> {
    /// When we plan for (ms): an expired invite link goes off.
    pub now: u64,
    pub m: &'a Manifest,
    /// Members in good standing (not banned).
    everyone: Arc<BTreeSet<Aci>>,
    /// Members with ADMINISTRATOR: they see every gated channel.
    administrators: BTreeSet<Aci>,
    /// Members whose permissions need Signal admin rights.
    signal_admins: HashSet<Aci>,
    role_members: HashMap<RoleId, Vec<Aci>>,
    /// Who follows each opt-in channel.
    followers: HashMap<ChannelId, Vec<Aci>>,
    gated: std::cell::RefCell<HashMap<BTreeSet<RoleId>, Arc<BTreeSet<Aci>>>>,
}

/// One group the manifest manages, and what it should look like.
pub struct Target {
    pub group: GroupId,
    pub want: Arc<BTreeSet<Aci>>,
    pub title: String,
    pub description: String,
    pub announce: bool,
    /// Remove anyone not wanted (control group, gated channels). Open
    /// channels only remove known members who shouldn't be there.
    pub strict: bool,
    /// Opt-in channels: managers who can see the channel and are already in
    /// its group stay (someone has to be there to run it), without being
    /// added anywhere new.
    pub keep: Option<Arc<BTreeSet<Aci>>>,
    /// The control group: whether its invite link should be on (always
    /// with approval: our apps let people in by adding them to the server).
    pub link: Option<bool>,
}

impl<'a> Index<'a> {
    pub fn new(m: &'a Manifest) -> Self {
        let mut everyone = BTreeSet::new();
        let mut administrators = BTreeSet::new();
        let mut signal_admins = HashSet::new();
        let mut role_members: HashMap<RoleId, Vec<Aci>> = HashMap::new();
        let mut followers: HashMap<ChannelId, Vec<Aci>> = HashMap::new();
        let role_perms: HashMap<&RoleId, Permissions> = m.roles.iter().map(|r| (&r.id, r.permissions)).collect();
        for (a, mem) in m.members.iter() {
            if m.bans.contains(a) {
                continue;
            }
            everyone.insert(a.clone());
            let perms = if a == &m.owner {
                Permissions::ALL
            } else {
                mem.roles.iter().filter_map(|r| role_perms.get(r)).fold(m.everyone_permissions, |acc, p| acc.union(*p))
            };
            if perms.contains(Permissions::ADMINISTRATOR) {
                administrators.insert(a.clone());
            }
            if perms.intersects(Permissions::NEEDS_SIGNAL_ADMIN) {
                signal_admins.insert(a.clone());
            }
            for r in &mem.roles {
                role_members.entry(r.clone()).or_default().push(a.clone());
            }
            for c in &mem.follows {
                followers.entry(c.clone()).or_default().push(a.clone());
            }
        }
        Index { now: 0, m, everyone: Arc::new(everyone), administrators, signal_admins, role_members, followers, gated: Default::default() }
    }

    /// Who may see a channel (shared between channels with the same
    /// visibility).
    fn viewers(&self, ch: &Channel) -> Arc<BTreeSet<Aci>> {
        match &ch.visibility {
            Visibility::Everyone => self.everyone.clone(),
            Visibility::Roles(rs) => {
                if let Some(s) = self.gated.borrow().get(rs) {
                    return s.clone();
                }
                let mut set = self.administrators.clone();
                for r in rs {
                    for a in self.role_members.get(r).into_iter().flatten() {
                        if self.everyone.contains(a) {
                            set.insert(a.clone());
                        }
                    }
                }
                let set = Arc::new(set);
                self.gated.borrow_mut().insert(rs.clone(), set.clone());
                set
            }
        }
    }

    /// Who should be in a channel's group: everyone who can see it, or for
    /// an opt-in channel, those of them who follow it. Shared between
    /// channels with the same visibility, so 100k open channels cost one
    /// set.
    pub fn channel_members(&self, ch: &Channel) -> Arc<BTreeSet<Aci>> {
        let viewers = self.viewers(ch);
        if !ch.opt_in {
            return viewers;
        }
        let f = self.followers.get(&ch.id).map(|v| v.iter().filter(|a| viewers.contains(*a)).cloned().collect()).unwrap_or_default();
        Arc::new(f)
    }

    pub fn control_members(&self) -> BTreeSet<Aci> {
        self.everyone.iter().filter(|a| self.m.members.get(*a).map(|mem| mem.sync).unwrap_or(false)).cloned().collect()
    }

    pub fn wants_signal_admin(&self, a: &Aci) -> bool {
        self.signal_admins.contains(a)
    }

    pub fn control_target(&self) -> Target {
        Target {
            group: self.m.control_group.id,
            want: Arc::new(self.control_members()),
            title: control_title(self.m),
            description: control_description(self.m),
            announce: false,
            strict: true,
            keep: None,
            link: Some(self.m.invite_live(self.now)),
        }
    }

    pub fn channel_target(&self, ch: &Channel) -> Target {
        Target {
            group: ch.group.id,
            want: self.channel_members(ch),
            title: channel_title(self.m, ch),
            description: channel_description(self.m, ch),
            announce: ch.kind == ChannelKind::Announcement,
            strict: !matches!(ch.visibility, Visibility::Everyone),
            keep: ch.opt_in.then(|| self.viewers(ch)),
            link: None,
        }
    }

    /// A manager who stays in an opt-in channel's group once there.
    fn kept(&self, t: &Target, who: &Aci) -> bool {
        t.keep.as_ref().is_some_and(|k| k.contains(who) && self.wants_signal_admin(who))
    }

    /// Whether someone found in a group's target must be taken out of it
    /// (a stranger in an open channel is left alone).
    pub fn must_go(&self, t: &Target, who: &Aci) -> bool {
        let m = self.m;
        let stays = t.want.contains(who) || who == &m.owner || self.kept(t, who);
        !stays && (m.bans.contains(who) || m.removed.contains(who) || m.members.contains_key(who) || t.strict)
    }

    /// Every managed group: the control group, then each channel.
    pub fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        std::iter::once(self.control_target()).chain(self.m.channels.iter().map(|ch| self.channel_target(ch)))
    }
}

/// Who should be in a channel's group.
pub fn desired_channel_members(m: &Manifest, ch: &Channel) -> BTreeSet<Aci> {
    (*Index::new(m).channel_members(ch)).clone()
}

pub fn desired_control_members(m: &Manifest) -> BTreeSet<Aci> {
    Index::new(m).control_members()
}

pub enum Outcome {
    Nothing,
    Change(GroupChange),
    Blocked(String),
}

/// Plan one group. `strangers` collects people in an open channel who
/// aren't server members (left alone, shown to admins).
pub fn plan_group(ix: &Index, t: &Target, info: Option<&GroupInfo>, me: &Aci, strangers: &mut Vec<(GroupId, Aci)>) -> Outcome {
    let m = ix.m;
    // Not translated: for the log.
    let Some(info) = info else { return Outcome::Blocked("we are not in this group".into()) };
    if info.ended {
        // Signal takes no change to it, now or later.
        // Not translated: for the log.
        return Outcome::Blocked("its Signal group has ended".into());
    }
    let mut change = GroupChange::default();
    for who in t.want.iter() {
        if !info.members.contains(who) && !info.pending.contains(who) {
            change.add_members.push(who.clone());
        }
    }
    // Managers kept in an opt-in channel count as wanted while they're there.
    let kept = |who: &Aci| ix.kept(t, who);
    for who in info.members.iter().chain(info.pending.iter()) {
        if t.want.contains(who) || who == &m.owner || kept(who) {
            continue;
        }
        if ix.must_go(t, who) {
            if who != me {
                // Never remove ourselves as part of a reconcile.
                change.remove_members.push(who.clone());
            }
        } else {
            strangers.push((t.group, who.clone()));
        }
    }
    for who in t.want.iter().chain(info.members.iter().filter(|w| kept(w))) {
        if ix.wants_signal_admin(who) && !info.admins.contains(who) && !change.make_admin.contains(who) {
            change.make_admin.push(who.clone());
        }
    }
    for who in &info.admins {
        if who == &m.owner || who == me {
            continue;
        }
        if m.members.contains_key(who) && !ix.wants_signal_admin(who) && t.want.contains(who) {
            change.revoke_admin.push(who.clone());
        }
    }
    // People asking to join through the link: the wanted are in add_members
    // above (adding approves them). The banned are turned down, and so are
    // members not wanted here (let in on the official app, sync off: they're
    // in through the channels).
    for who in &info.requesting {
        if m.bans.contains(who) || (m.members.contains_key(who) && !t.want.contains(who)) {
            change.remove_members.push(who.clone());
        }
    }
    if let Some(on) = t.link {
        let approval = info.invite_link.as_ref().map(|l| l.approval);
        if on && approval != Some(true) {
            change.invite_link = Some(true);
        } else if !on && approval.is_some() {
            change.invite_link = Some(false);
        }
    }
    if info.title != t.title {
        change.title = Some(t.title.clone());
    }
    if info.description != t.description {
        change.description = Some(t.description.clone());
    }
    if info.announcement_only != t.announce {
        change.announcement_only = Some(t.announce);
    }
    change.add_members.sort();
    change.add_members.dedup();
    change.remove_members.sort();
    change.remove_members.dedup();
    if change.is_empty() {
        Outcome::Nothing
    } else if info.admins.contains(me) {
        Outcome::Change(change)
    } else {
        // Not translated: for the log.
        Outcome::Blocked("we are not a Signal admin of this group".into())
    }
}

/// Plan every managed group (or only `only`, when given).
pub fn plan_some(m: &Manifest, groups: &HashMap<GroupId, GroupInfo>, me: &Aci, only: Option<&HashSet<GroupId>>) -> Plan {
    plan_some_at(m, groups, me, only, crate::ids::now_ms())
}

/// As [`plan_some`], as of `now` (ms): an invite link past its expiry
/// goes off.
pub fn plan_some_at(m: &Manifest, groups: &HashMap<GroupId, GroupInfo>, me: &Aci, only: Option<&HashSet<GroupId>>, now: u64) -> Plan {
    let mut ix = Index::new(m);
    ix.now = now;
    let mut plan = Plan::default();
    for t in ix.targets() {
        if only.map(|o| !o.contains(&t.group)).unwrap_or(false) {
            continue;
        }
        match plan_group(&ix, &t, groups.get(&t.group), me, &mut plan.strangers) {
            Outcome::Nothing => {}
            Outcome::Change(c) => plan.ops.push((t.group, c)),
            Outcome::Blocked(why) => plan.blocked.push((t.group, why)),
        }
    }
    plan
}

pub fn plan(m: &Manifest, groups: &HashMap<GroupId, GroupInfo>, me: &Aci) -> Plan {
    plan_some(m, groups, me, None)
}

/// What a member who is only a Signal admin (neither the owner nor a
/// manager) carries out of a plan: making Signal admins of those already
/// in a group whom the manifest wants as admins, and nothing else. After a
/// handover the old owner is such a member, and only they can make the new
/// owner a Signal admin; adding or removing people stays the managers'
/// (docs/design/reconciliation.md, "Who carries out a manifest").
pub fn promotions_only(plan: Plan, m: &Manifest, groups: &HashMap<GroupId, GroupInfo>) -> Plan {
    let ops = plan
        .ops
        .into_iter()
        .filter_map(|(gid, c)| {
            let info = groups.get(&gid)?;
            let make_admin: Vec<Aci> = c.make_admin.into_iter().filter(|a| info.members.contains(a) && (a == &m.owner || m.wants_signal_admin(a))).collect();
            (!make_admin.is_empty()).then(|| (gid, GroupChange { make_admin, ..Default::default() }))
        })
        .collect();
    Plan { ops, ..Default::default() }
}

/// Which groups an edit from `old` to `new` can change, so a reconcile
/// after one role grant on a 100k-channel server touches a handful of
/// groups instead of all of them. `None` means all.
pub fn affected_groups(old: &Manifest, new: &Manifest) -> Option<HashSet<GroupId>> {
    // Titles and descriptions of every group carry the server's name.
    if old.name != new.name || old.icon_emoji != new.icon_emoji || old.control_group != new.control_group || old.owner != new.owner {
        return None;
    }
    let (a, b) = (Index::new(old), Index::new(new));
    let mut out = HashSet::new();
    // Members whose standing changed in any way the planner looks at.
    let changed: HashSet<&Aci> = old
        .members
        .keys()
        .chain(new.members.keys())
        .chain(old.bans.iter())
        .chain(new.bans.iter())
        .chain(old.removed.iter())
        .chain(new.removed.iter())
        .filter(|x| {
            a.everyone.contains(*x) != b.everyone.contains(*x)
                || a.administrators.contains(*x) != b.administrators.contains(*x)
                || a.signal_admins.contains(*x) != b.signal_admins.contains(*x)
                || old.members.get(*x).map(|m| (&m.roles, m.sync)) != new.members.get(*x).map(|m| (&m.roles, m.sync))
                || old.removed.contains(*x) != new.removed.contains(*x)
        })
        .collect();
    if !changed.is_empty() || old.members.len() != new.members.len() {
        out.insert(new.control_group.id);
    }
    if old.description != new.description || old.invites != new.invites || old.invite_limits != new.invite_limits {
        out.insert(new.control_group.id);
    }
    // Opt-in channels whose followers changed.
    let mut follow_changed: HashSet<ChannelId> = HashSet::new();
    let empty = BTreeSet::new();
    for x in old.members.keys().chain(new.members.keys()) {
        let f0 = old.members.get(x).map(|m| &m.follows).unwrap_or(&empty);
        let f1 = new.members.get(x).map(|m| &m.follows).unwrap_or(&empty);
        if f0 != f1 {
            follow_changed.extend(f0.symmetric_difference(f1).cloned());
        }
    }
    let follows_either = |x: &Aci, ch: &ChannelId| {
        [old.members.get(x), new.members.get(x)].iter().flatten().any(|m| m.follows.contains(ch))
    };
    let old_ch: HashMap<&ChannelId, &Channel> = old.channels.iter().map(|c| (&c.id, c)).collect();
    for ch in new.channels.iter() {
        let before = old_ch.get(&ch.id);
        if before != Some(&ch) {
            out.insert(ch.group.id);
            continue;
        }
        if ch.opt_in && follow_changed.contains(&ch.id) {
            out.insert(ch.group.id);
            continue;
        }
        if changed.is_empty() {
            continue;
        }
        let touch = |x: &Aci| match &ch.visibility {
            Visibility::Everyone => {
                a.everyone.contains(x) != b.everyone.contains(x)
                    || a.signal_admins.contains(x) != b.signal_admins.contains(x)
                    || old.removed.contains(x) != new.removed.contains(x)
            }
            Visibility::Roles(rs) => {
                a.administrators.contains(x) != b.administrators.contains(x)
                    || a.signal_admins.contains(x) != b.signal_admins.contains(x)
                    || a.everyone.contains(x) != b.everyone.contains(x)
                    || old.removed.contains(x) != new.removed.contains(x)
                    || [old.members.get(x), new.members.get(x)].iter().flatten().any(|m| m.roles.iter().any(|r| rs.contains(r)))
            }
        };
        // In an opt-in channel only followers and (kept) managers can be in
        // the group, so nobody else's change can touch it.
        let touches = changed.iter().any(|x| {
            (!ch.opt_in || follows_either(x, &ch.id) || a.signal_admins.contains(*x) || b.signal_admins.contains(*x)) && touch(x)
        });
        if touches {
            out.insert(ch.group.id);
        }
    }
    // Deleted channels: their groups are no longer managed.
    Some(out)
}
