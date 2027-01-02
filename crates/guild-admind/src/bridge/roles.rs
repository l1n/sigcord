//! Discord's roles in a bridged server, and the channels they open (see
//! DESIGN.md, Discord's roles).
//!
//! Fletcher gives the whole picture each time (`roles`): what differs from
//! it is changed, in one edit, and the same again changes nothing. What's
//! done to the server's manifest is core's (`Client::bridge_roles`); here is
//! which of its roles are Discord's, which readers the bridge set and which
//! somebody there chose, and when a private channel can take a post.

use super::attach::Rights;
use super::proto::{self, id_str};
use super::store::{AccessRole, ChannelState, GuildLinks, GuildState, RoleState, Roles, State};
use super::{e2s, Bridge};
use guild_core::client::{BridgeRole, BridgeRoles};
use guild_core::ids::*;
use guild_core::manifest::{Manifest, Permissions, Visibility};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The bridge account's own role. In the server's words, not the app's.
const OWN_ROLE: &str = "Discord bridge";
/// And a number: for linked people who read a channel by none of their roles.
const ACCESS_ROLE: &str = "Discord access";
/// After a role's name, where the server has one of its own called that.
const CLASH: &str = " (Discord)";
/// Seconds until Fletcher asks again about a post that has to wait.
const AGAIN: u64 = 3;

/// A channel as Discord has it now, for what's about to go into it.
pub(super) enum Gate {
    Open,
    /// Not yet, and why, for the log and `!sigcord-status`.
    Later(&'static str),
    /// Everyone reads it here and not there, and it isn't the bridge's to
    /// close.
    Held,
}

/// What's to be done, and what to say of it.
struct Plan {
    want: BridgeRoles,
    /// Discord ids: of channels whose readers were chosen here, and of
    /// channels of the server's own that are private there and open here.
    hand: Vec<u64>,
    held: Vec<u64>,
    /// Of roles deleted here, and of those that go by another name here.
    deleted: Vec<u64>,
    clash: Vec<u64>,
    /// How many linked people are as high as the bridge's account, or higher.
    above: usize,
}

impl Gate {
    /// What a request that can't go through now is answered with.
    pub(super) fn answer(self) -> Option<Value> {
        match self {
            Gate::Open => None,
            Gate::Later(why) => Some(json!({"later": AGAIN, "why": why})),
            Gate::Held => Some(json!({"held": true})),
        }
    }
}

impl Bridge {
    /// `roles`: the server has Discord's roles, and its channels the readers
    /// they have there.
    pub(super) async fn roles(&self, p: proto::Roles) -> Result<Value, String> {
        let me = self.client.me();
        let _turn = self.links_turn.lock().await;
        let mut st = self.state();
        let gs = st.guilds.get_mut(&p.guild).ok_or("that guild isn't bridged")?;
        let server = gs.server.clone();
        let m = self.client.manifest(&server).ok_or("that server is missing")?;
        let links = self.guild_links(p.guild, &server);
        let plan = plan(&m, &me, gs, &p, &links);
        self.save(st)?;
        let done = self.client.bridge_roles(&server, &plan.want).await.map_err(e2s)?;

        let m = self.client.manifest(&server).ok_or("that server is missing")?;
        let mut st = self.state();
        let gs = st.guilds.get_mut(&p.guild).ok_or("that guild isn't bridged")?;
        for c in gs.channels.values_mut() {
            if let Some(v) = plan.want.readers.get(&c.id) {
                (c.readers, c.setting) = (Some(v.clone()), None);
            }
        }
        for r in gs.roles.made.values_mut().chain(&mut gs.roles.own).chain(gs.roles.access.values_mut().map(|a| &mut a.role)) {
            r.there |= m.role(&r.id).is_some();
        }
        let kept = |r: &RoleState| !plan.want.gone.contains(&r.id) || m.role(&r.id).is_some();
        gs.roles.made.retain(|_, r| kept(r));
        gs.roles.access.retain(|_, a| kept(&a.role));
        let gs = gs.clone();
        self.save(st)?;
        self.taken_back(p.guild, &links.over)?;
        self.settled.lock().unwrap().insert(p.guild, self.held(p.guild, &gs, &m));
        self.compared.lock().unwrap().extend(p.channels.iter().map(|c| c.id));

        let closed = |v: &Visibility| matches!(v, Visibility::Roles(rs) if !gs.roles.made.values().any(|r| rs.contains(&r.id)));
        let (shut, open): (Vec<_>, Vec<_>) = gs
            .channels
            .iter()
            .filter(|(_, c)| !c.off && plan.want.readers.contains_key(&c.id))
            .filter_map(|(k, c)| m.channel(&c.id).map(|ch| (*k, &ch.visibility)))
            .filter(|(_, v)| **v != Visibility::Everyone)
            .partition(|(_, v)| closed(v));
        let ids = |l: &[u64]| l.iter().map(|k| id_str(*k)).collect::<Vec<_>>();
        let roles = gs.roles.made.values().filter(|r| m.role(&r.id).is_some()).count();
        // Names and whose they are never go in the log, only how many.
        tracing::info!(
            "bridge: a guild's roles: {roles} here, {} channels for roles, {} for admins only, {} chosen here, {} held, {} stuck, changed: {}",
            open.len(),
            shut.len(),
            plan.hand.len(),
            plan.held.len(),
            done.stuck.len(),
            done.changed
        );
        Ok(json!({
            "roles": roles,
            "changed": done.changed,
            "open": ids(&open.iter().map(|(k, _)| *k).collect::<Vec<_>>()),
            "admins": ids(&shut.iter().map(|(k, _)| *k).collect::<Vec<_>>()),
            "hand": ids(&plan.hand),
            "held": ids(&plan.held),
            "deleted": ids(&plan.deleted),
            "clash": ids(&plan.clash),
            "stuck": ids(&gs.roles.made.iter().filter(|(_, r)| done.stuck.contains(&r.id) && !plan.want.gone.contains(&r.id)).map(|(k, _)| *k).collect::<Vec<_>>()),
            "leftover": plan.want.gone.iter().filter(|r| m.role(r).is_some()).count(),
            "linked": links.users.values().filter(|a| m.is_member(a)).count() - plan.above,
            "above": plan.above,
            "missing": Rights::of(&m, &me).missing(),
            "administrator": without_administrator(&m, &me, &gs),
        }))
    }

    /// Who reads a channel that's closed but for administrators and the
    /// bridge: its own role, made if need be, unless it owns the server.
    /// None: it couldn't read one itself.
    pub(super) async fn closed(&self, guild: u64) -> Result<Option<Visibility>, String> {
        let me = self.client.me();
        let mut st = self.state();
        let gs = st.guilds.get_mut(&guild).ok_or("that guild isn't bridged")?;
        let server = gs.server.clone();
        let m = self.client.manifest(&server).ok_or("that server is missing")?;
        if m.owner == me {
            return Ok(Some(Visibility::Roles(BTreeSet::new())));
        }
        if !Rights::of(&m, &me).roles {
            let own = gs.roles.own.as_ref().map(|o| &o.id).filter(|id| m.role(id).is_some() && m.members.get(&me).is_some_and(|x| x.roles.contains(*id)));
            return Ok(match own {
                Some(id) => Some(Visibility::Roles([id.clone()].into())),
                None => m.permissions_of(&me).contains(Permissions::ADMINISTRATOR).then(|| Visibility::Roles(BTreeSet::new())),
            });
        }
        let own = own_role(&m, &mut gs.roles);
        self.save(st)?;
        let want = BridgeRoles { roles: vec![access(&own)], people: only_mine(&m, &me, &own), ..Default::default() };
        self.client.bridge_roles(&server, &want).await.map_err(e2s)?;
        let mut st = self.state();
        if let Some(o) = st.guilds.get_mut(&guild).and_then(|g| g.roles.own.as_mut()) {
            o.there = true;
        }
        self.save(st)?;
        Ok(Some(Visibility::Roles([own].into())))
    }

    /// Whether something from Discord may go into a channel now. `private`:
    /// whether it is, there, at this moment; None from a Fletcher that
    /// doesn't keep roles.
    pub(super) fn gate(&self, st: &State, channel: u64, private: Option<bool>) -> Result<Gate, String> {
        let Some((guild, gs, cs)) = st.channel(channel) else { return Ok(Gate::Open) };
        let Some(m) = self.client.manifest(&gs.server) else { return Ok(Gate::Open) };
        let Some(ch) = m.channel(&cs.id) else { return Ok(Gate::Open) };
        let theirs = cs.attached || by_hand(&m, cs, &ch.visibility);
        let Some(private) = private else {
            // Opened to roles, which this Fletcher doesn't keep: whoever
            // lost one on Discord would read on.
            let own = gs.roles.own.as_ref().map(|r| &r.id);
            if !theirs && matches!(&ch.visibility, Visibility::Roles(rs) if rs.iter().any(|r| Some(r) != own)) {
                return Err("this channel is open to Discord's roles, which this version of Fletcher doesn't keep up to date".into());
            }
            return Ok(Gate::Open);
        };
        Ok(match ch.visibility {
            _ if !private => Gate::Open,
            Visibility::Everyone if cs.attached => Gate::Held,
            Visibility::Everyone if theirs => Gate::Open,
            _ if !self.compared.lock().unwrap().contains(&channel) => Gate::Later("its readers haven't been compared with Discord's yet"),
            Visibility::Everyone => Gate::Later("it isn't closed here yet"),
            _ if !self.guild_links(guild, &gs.server).over.is_empty() => Gate::Later("somebody whose account isn't linked any more still has the roles it had from here"),
            _ if !self.client.only_its_readers(&gs.server, &cs.id) => Gate::Later("somebody who may not read it is still in its Signal group"),
            _ => Gate::Open,
        })
    }
}

/// Discord's picture against the server as it is. Notes in `gs` what's about
/// to be made and set, to be saved before it's done.
fn plan(m: &Manifest, me: &Aci, gs: &mut GuildState, p: &proto::Roles, links: &GuildLinks) -> Plan {
    let rights = Rights::of(m, me);
    let ours = gs.roles.ids();
    let taken: BTreeSet<String> = m.roles.iter().filter(|r| !ours.contains(&r.id)).map(|r| r.name.trim().to_lowercase()).collect();
    let mut out = Plan { want: BridgeRoles::default(), hand: vec![], held: vec![], deleted: vec![], clash: vec![], above: 0 };

    let mut theirs: Vec<&proto::RoleIn> = p.roles.iter().collect();
    theirs.sort_by_key(|r| (std::cmp::Reverse(r.position), r.id));
    for r in theirs {
        let here = gs.roles.made.get(&r.id).is_some_and(|s| m.role(&s.id).is_some());
        if gs.roles.made.get(&r.id).is_some_and(|s| s.there) && !here {
            if !p.remake {
                out.deleted.push(r.id);
                continue;
            }
            gs.roles.made.remove(&r.id);
        }
        if !here && !rights.roles {
            continue;
        }
        let id = gs.roles.made.entry(r.id).or_insert_with(|| RoleState { id: RoleId::random(), there: false }).id.clone();
        let mut name: String = r.name.trim().chars().take(100).collect();
        if taken.contains(&name.to_lowercase()) {
            name.push_str(CLASH);
            out.clash.push(r.id);
        }
        out.want.roles.push(BridgeRole { id, name, color: r.color, hoist: r.hoist, mentionable: r.mentionable });
    }
    let named: BTreeSet<u64> = p.roles.iter().map(|r| r.id).collect();
    out.want.gone = gs.roles.made.iter().filter(|(k, _)| !named.contains(k)).map(|(_, r)| r.id.clone()).collect();

    // The account's own, where it needs one to read what's closed.
    let private = |c: &&proto::ReadersIn| !c.everyone && gs.channels.get(&c.id).is_some_and(|x| !x.off && !x.attached);
    let any = p.channels.iter().any(|c| private(&c));
    let own = match gs.roles.own.as_ref().map(|o| o.id.clone()).filter(|id| m.role(id).is_some()) {
        None if rights.roles && any && m.owner != *me => Some(own_role(m, &mut gs.roles)),
        had => had,
    };
    let open: BTreeMap<u64, RoleId> = gs.roles.made.iter().filter(|(k, r)| named.contains(k) && !out.deleted.contains(k) && (rights.roles || m.role(&r.id).is_some())).map(|(k, r)| (*k, r.id.clone())).collect();

    // Who is to read what, and which of the channels are the bridge's to say
    // it of.
    let (mut readers, mut ours) = (BTreeMap::new(), BTreeSet::new());
    for c in &p.channels {
        let Some(cs) = gs.channels.get(&c.id).filter(|x| !x.off) else { continue };
        let Some(ch) = m.channel(&cs.id) else { continue };
        let now = ch.visibility.clone();
        let there = if c.everyone { Visibility::Everyone } else { Visibility::Roles(c.roles.iter().filter_map(|r| open.get(&r.0)).chain(&own).cloned().collect()) };
        let set = if cs.attached {
            if !c.everyone && now == Visibility::Everyone {
                out.held.push(c.id);
            }
            now
        } else if by_hand(m, cs, &now) {
            if now != there {
                out.hand.push(c.id);
            }
            now
        } else if rights.channels {
            ours.insert(c.id);
            there
        } else {
            now
        };
        readers.insert(c.id, set);
    }
    if rights.roles {
        people(m, me, gs, p, links, &open, &ours, &mut readers, &mut out);
        if let Some(own) = &own {
            out.want.roles.push(access(own));
            for (who, has) in only_mine(m, me, own) {
                out.want.people.entry(who).or_default().extend(has);
            }
        }
    } else {
        out.want = BridgeRoles::default();
    }
    for c in ours {
        if let (Some(cs), Some(v)) = (gs.channels.get_mut(&c), readers.remove(&c)) {
            cs.setting = Some(v.clone());
            out.want.readers.insert(cs.id.clone(), v);
        }
    }
    out
}

/// What the linked people have: each role they have on Discord, unless it
/// opens something here that they can't read there, and for what they can read
/// by none of these, a role for that channel alone. And those whose link is
/// over have nothing.
#[allow(clippy::too_many_arguments)]
fn people(m: &Manifest, me: &Aci, gs: &mut GuildState, p: &proto::Roles, links: &GuildLinks, open: &BTreeMap<u64, RoleId>, ours: &BTreeSet<u64>, readers: &mut BTreeMap<u64, Visibility>, out: &mut Plan) {
    let mut has: BTreeMap<Aci, BTreeSet<RoleId>> = BTreeMap::new();
    if let Some(list) = &p.people {
        let private: Vec<&proto::ReadersIn> = p.channels.iter().filter(|c| !c.everyone).collect();
        let mut alone: BTreeMap<u64, Vec<&Aci>> = BTreeMap::new();
        for x in list {
            let Some(who) = links.users.get(&x.id).filter(|a| m.is_member(a)) else { continue };
            if m.top_position(who) >= m.top_position(me) {
                out.above += 1;
                continue;
            }
            let of = |l: &[proto::Snowflake]| l.iter().filter(|_| x.here).map(|s| s.0).collect::<BTreeSet<u64>>();
            let (roles, reads) = (of(&x.roles), of(&x.reads));
            let too_much = |r: &RoleId| private.iter().any(|c| !reads.contains(&c.id) && matches!(readers.get(&c.id), Some(Visibility::Roles(rs)) if rs.contains(r)));
            let good: BTreeSet<u64> = roles.iter().filter(|r| open.get(r).is_some_and(|id| !too_much(id))).copied().collect();
            for c in private.iter().filter(|c| ours.contains(&c.id) && reads.contains(&c.id)) {
                // One deleted here is somebody's choice: nothing makes up
                // for it.
                if !c.roles.iter().any(|r| good.contains(&r.0) || (roles.contains(&r.0) && out.deleted.contains(&r.0))) {
                    alone.entry(c.id).or_default().push(who);
                }
            }
            has.insert(who.clone(), good.iter().filter_map(|r| open.get(r)).cloned().collect());
        }
        let unused = gs.roles.access.iter().filter(|(c, _)| !alone.contains_key(c));
        out.want.gone.extend(unused.map(|(_, a)| a.role.id.clone()));
        for (c, who) in alone {
            if gs.roles.access.get(&c).is_some_and(|a| a.role.there && m.role(&a.role.id).is_none()) {
                if !p.remake {
                    continue;
                }
                gs.roles.access.remove(&c);
            }
            let n = (1..).find(|n| gs.roles.access.values().all(|a| a.n != *n)).unwrap_or(1);
            let a = gs.roles.access.entry(c).or_insert_with(|| AccessRole { n, role: RoleState { id: RoleId::random(), there: false } });
            out.want.roles.push(BridgeRole { name: format!("{ACCESS_ROLE} {}", a.n), ..access(&a.role.id) });
            if let Some(Visibility::Roles(rs)) = readers.get_mut(&c) {
                rs.insert(a.role.id.clone());
            }
            for w in who {
                has.entry(w.clone()).or_default().insert(a.role.id.clone());
            }
        }
    }
    for who in &links.over {
        has.entry(who.clone()).or_default();
    }
    let all: BTreeSet<RoleId> = gs.roles.given().map(|r| r.id.clone()).collect();
    out.want.people.extend(has.into_iter().map(|(who, has)| (who, all.iter().map(|r| (r.clone(), has.contains(r))).collect())));
}

/// Whether somebody in the server chose who reads a channel the bridge made:
/// it isn't as the bridge last set it, nor as it was about to. A role deleted
/// since counts for neither. From before the bridge kept this, it only ever
/// set everyone, or admins only.
pub(super) fn by_hand(m: &Manifest, cs: &ChannelState, now: &Visibility) -> bool {
    let known = |v: &Visibility| match v {
        Visibility::Everyone => Visibility::Everyone,
        Visibility::Roles(rs) => Visibility::Roles(rs.iter().filter(|r| m.role(r).is_some()).cloned().collect()),
    };
    let now = known(now);
    let set = match &cs.readers {
        Some(v) => known(v) == now,
        None => !matches!(&now, Visibility::Roles(rs) if !rs.is_empty()),
    };
    !set && cs.setting.as_ref().is_none_or(|v| known(v) != now)
}

/// The account's own role's id, a new one if it has none or it was deleted.
fn own_role(m: &Manifest, roles: &mut Roles) -> RoleId {
    if roles.own.as_ref().is_some_and(|o| o.there && m.role(&o.id).is_none()) {
        roles.own = None;
    }
    roles.own.get_or_insert_with(|| RoleState { id: RoleId::random(), there: false }).id.clone()
}

fn access(id: &RoleId) -> BridgeRole {
    BridgeRole { id: id.clone(), name: OWN_ROLE.into(), color: 0, hoist: false, mentionable: false }
}

/// The account's own role is its alone: whoever else was given it would read
/// every private channel.
fn only_mine(m: &Manifest, me: &Aci, own: &RoleId) -> BTreeMap<Aci, BTreeMap<RoleId, bool>> {
    m.members.iter().filter(|(a, x)| *a == me || x.roles.contains(own)).map(|(a, _)| (a.clone(), [(own.clone(), a == me)].into())).collect()
}

/// If the account is an administrator without owning the server: what it
/// would need instead (`give`), and which bridged channels it couldn't read
/// (`blind`), the server's own. None left: it can do without.
pub(super) fn without_administrator(m: &Manifest, me: &Aci, gs: &GuildState) -> Option<Value> {
    if m.owner == *me || !m.permissions_of(me).contains(Permissions::ADMINISTRATOR) {
        return None;
    }
    let mut less = m.clone();
    let strip = |p: &mut Permissions| p.0 &= !Permissions::ADMINISTRATOR.0;
    strip(&mut less.everyone_permissions);
    less.roles.iter_mut().for_each(|r| strip(&mut r.permissions));
    let blind: Vec<String> = gs.channels.iter().filter(|(_, c)| !c.off && less.channel(&c.id).is_some_and(|ch| !less.can_view(me, ch))).map(|(k, _)| id_str(*k)).collect();
    Some(json!({"give": Rights::of(&less, me).missing(), "blind": blind}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::manifest::{Channel, ChannelKind, Member, Role};

    const DEN: u64 = 21;
    const VAULT: u64 = 22;
    const ANN: u64 = 7;

    fn aci(s: &str) -> Aci {
        Aci::new(s)
    }

    fn channel(name: &str, n: u8) -> Channel {
        Channel {
            id: ChannelId(name.into()),
            group: GroupRef { id: GroupId([n; 32]), master_key: None },
            name: name.into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Roles(BTreeSet::new()),
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        }
    }

    /// The server and what the bridge remembers of it, with two private
    /// channels; Ada, in it, is Ann.
    fn hall() -> (Manifest, GuildState, GuildLinks) {
        let mut m = Manifest::new("Lantern Hall", aci("owen"), GroupRef { id: GroupId([1; 32]), master_key: None });
        let rights = Permissions(Permissions::MANAGE_ROLES.0 | Permissions::MANAGE_CHANNELS.0);
        m.roles = vec![role(&BridgeRole { id: RoleId("bridge".into()), name: "Bridge".into(), color: 0, hoist: false, mentionable: false }, 5, rights)];
        m.members.insert(aci("bridge"), Member { roles: [RoleId("bridge".into())].into(), ..Default::default() });
        m.members.insert(aci("ada"), Member::default());
        let mut gs = GuildState {
            server: ServerId("hall".into()),
            spare_category: None,
            spare_channel: None,
            categories: BTreeMap::new(),
            channels: BTreeMap::new(),
            threads: BTreeMap::new(),
            unnamed: BTreeMap::new(),
            personas: BTreeMap::new(),
            attached: true,
            made_categories: BTreeSet::new(),
            roles: Roles::default(),
        };
        for (id, name) in [(DEN, "den"), (VAULT, "vault")] {
            let c = channel(name, id as u8);
            gs.channels.insert(id, ChannelState { id: c.id.clone(), group: c.group.id, since: 0, copying: false, copied: 0, told_at: 0, told: false, round: 0, off: false, attached: false, readers: None, setting: None });
            m.channels.push_back(c);
        }
        (m, gs, GuildLinks { server: Some(ServerId("hall".into())), users: [(ANN, aci("ada"))].into(), over: BTreeSet::new() })
    }

    fn role(r: &BridgeRole, position: i32, permissions: Permissions) -> Role {
        Role { id: r.id.clone(), name: r.name.clone(), color: r.color, emoji: None, position, permissions, hoist: r.hoist, mentionable: r.mentionable }
    }

    /// As `Bridge::roles` does it, without core's own checks.
    fn step(m: &mut Manifest, gs: &mut GuildState, p: &proto::Roles, links: &GuildLinks) {
        let want = plan(m, &aci("bridge"), gs, p, links).want;
        m.drop_roles(&want.gone);
        for (i, r) in want.roles.iter().enumerate() {
            m.roles.retain(|x| x.id != r.id);
            m.roles.push(role(r, -1 - i as i32, Permissions::NONE));
        }
        for c in m.channels.iter_mut() {
            if let Some(v) = want.readers.get(&c.id) {
                c.visibility = v.clone();
            }
        }
        for (who, has) in &want.people {
            for (r, on) in has {
                let mine = &mut m.members.get_mut(who).unwrap().roles;
                if *on { mine.insert(r.clone()) } else { mine.remove(r) };
            }
        }
        for c in gs.channels.values_mut() {
            c.readers = want.readers.get(&c.id).cloned().or(c.readers.take());
            c.setting = None;
        }
        gs.roles.made.retain(|_, r| !want.gone.contains(&r.id));
        gs.roles.access.retain(|_, a| !want.gone.contains(&a.role.id));
        for r in gs.roles.made.values_mut().chain(&mut gs.roles.own).chain(gs.roles.access.values_mut().map(|a| &mut a.role)) {
            r.there = true;
        }
    }

    /// Every way two roles can open two channels and Ann can have them, be
    /// let in or be kept out by herself, each after many others: Ada reads
    /// what Ann does, no more and no less. And no more where somebody on
    /// sigcord opened one of the channels to a Discord role by hand.
    #[test]
    fn linked_people_read_what_they_read_there() {
        let sub = |bits: u64| [1u64, 2].into_iter().filter(|r| bits & r != 0).collect::<Vec<_>>();
        let cases = 4 * 4 * 4 * 9 * 2u64;
        for stride in [1, 7, 125, 601] {
            let (mut m, mut gs, links) = hall();
            for n in 0..cases {
                let x = n * stride % cases;
                let (den, vault, has, single, hand) = (sub(x % 4), sub(x / 4 % 4), sub(x / 16 % 4), x / 64 % 9, x / 576 == 1);
                // 0: as her roles have it; 1: let in; 2: kept out.
                let reads = |readers: &[u64], own: u64| own == 1 || (own == 0 && readers.iter().any(|r| has.contains(r)));
                let read: Vec<u64> = [(DEN, reads(&den, single % 3)), (VAULT, reads(&vault, single / 3))].into_iter().filter(|(_, on)| *on).map(|(c, _)| c).collect();
                let ids = |l: &[u64]| l.iter().map(|r| json!(r)).collect::<Value>();
                let p: proto::Roles = serde_json::from_value(json!({
                    "guild": 1,
                    "roles": [{"id": 1, "name": "Mods", "position": 2}, {"id": 2, "name": "Crew", "position": 1}],
                    "channels": [{"id": DEN, "roles": ids(&den)}, {"id": VAULT, "roles": ids(&vault)}],
                    "people": [{"id": ANN, "here": true, "roles": ids(&has), "reads": ids(&read)}],
                }))
                .unwrap();
                let choice = gs.roles.made.get(&1).filter(|_| hand).map(|r| r.id.clone());
                if let Some(mods) = &choice {
                    m.channels.iter_mut().find(|c| c.name == "vault").unwrap().visibility = Visibility::Roles([mods.clone()].into());
                    gs.channels.get_mut(&VAULT).unwrap().readers = Some(Visibility::Everyone);
                }
                step(&mut m, &mut gs, &p, &links);
                let why = format!("stride {stride}, {n}: den {den:?}, vault {vault:?}, has {has:?}, single {single}, by hand {hand}");
                let sees = |name: &str| m.can_view(&aci("ada"), m.channels.iter().find(|c| c.name == name).unwrap());
                assert_eq!(sees("den"), read.contains(&DEN), "#den, {why}");
                if choice.is_some() {
                    assert!(!sees("vault") || read.contains(&VAULT), "#vault, {why}");
                    // As if they'd left it to the bridge again.
                    let c = gs.channels.get_mut(&VAULT).unwrap();
                    c.readers = Some(m.channel(&c.id).unwrap().visibility.clone());
                } else {
                    assert_eq!(sees("vault"), read.contains(&VAULT), "#vault, {why}");
                }
                let rs = &m.members[&aci("ada")].roles;
                assert!(rs.iter().all(|r| m.role(r).is_some() && gs.roles.ids().contains(r)), "{why}");
                assert!(!m.members[&aci("ada")].roles.contains(&gs.roles.own.as_ref().unwrap().id), "never the bridge's own, {why}");
            }
        }
    }
}
