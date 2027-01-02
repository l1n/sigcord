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
use super::store::{ChannelState, GuildState, RoleState, Roles, State};
use super::{e2s, Bridge};
use guild_core::client::{BridgeRole, BridgeRoles};
use guild_core::ids::*;
use guild_core::manifest::{Manifest, Permissions, Visibility};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The bridge account's own role. In the server's words, not the app's.
const OWN_ROLE: &str = "Discord bridge";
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
        let mut st = self.state();
        let gs = st.guilds.get_mut(&p.guild).ok_or("that guild isn't bridged")?;
        let server = gs.server.clone();
        let m = self.client.manifest(&server).ok_or("that server is missing")?;
        let plan = plan(&m, &me, gs, &p);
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
        for r in gs.roles.made.values_mut().chain(&mut gs.roles.own) {
            r.there |= m.role(&r.id).is_some();
        }
        gs.roles.made.retain(|_, r| !plan.want.gone.contains(&r.id) || m.role(&r.id).is_some());
        let gs = gs.clone();
        self.save(st)?;
        self.compared.lock().unwrap().extend(p.channels.iter().map(|c| c.id));

        let closed = |v: &Visibility| matches!(v, Visibility::Roles(rs) if rs.iter().all(|r| gs.roles.own.as_ref().is_some_and(|o| &o.id == r)));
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
        let Some((_, gs, cs)) = st.channel(channel) else { return Ok(Gate::Open) };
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
            _ if !self.client.only_its_readers(&gs.server, &cs.id) => Gate::Later("somebody who may not read it is still in its Signal group"),
            _ => Gate::Open,
        })
    }
}

/// Discord's picture against the server as it is. Notes in `gs` what's about
/// to be made and set, to be saved before it's done.
fn plan(m: &Manifest, me: &Aci, gs: &mut GuildState, p: &proto::Roles) -> Plan {
    let rights = Rights::of(m, me);
    let ours = gs.roles.ids();
    let taken: BTreeSet<String> = m.roles.iter().filter(|r| !ours.contains(&r.id)).map(|r| r.name.trim().to_lowercase()).collect();
    let mut out = Plan { want: BridgeRoles::default(), hand: vec![], held: vec![], deleted: vec![], clash: vec![] };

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
    if let (true, Some(own)) = (rights.roles, &own) {
        out.want.roles.push(access(own));
        out.want.people.extend(only_mine(m, me, own));
    }
    if !rights.roles {
        out.want = BridgeRoles::default();
    }

    let open: BTreeMap<u64, RoleId> = gs.roles.made.iter().filter(|(k, r)| named.contains(k) && !out.deleted.contains(k) && (rights.roles || m.role(&r.id).is_some())).map(|(k, r)| (*k, r.id.clone())).collect();
    for c in &p.channels {
        let Some(cs) = gs.channels.get_mut(&c.id).filter(|x| !x.off) else { continue };
        let Some(ch) = m.channel(&cs.id) else { continue };
        if cs.attached {
            if !c.everyone && ch.visibility == Visibility::Everyone {
                out.held.push(c.id);
            }
            continue;
        }
        let readers = if c.everyone { Visibility::Everyone } else { Visibility::Roles(c.roles.iter().filter_map(|r| open.get(&r.0)).chain(&own).cloned().collect()) };
        if by_hand(m, cs, &ch.visibility) {
            if ch.visibility != readers {
                out.hand.push(c.id);
            }
        } else if rights.channels {
            cs.setting = Some(readers.clone());
            out.want.readers.insert(cs.id.clone(), readers);
        }
    }
    out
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
