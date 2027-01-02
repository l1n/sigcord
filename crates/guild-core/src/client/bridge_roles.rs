//! A bridge's own roles in a server: those of the place it bridges, kept as
//! they are there, and which channels they open (see DESIGN.md, Discord's
//! roles). What they say of each other and of people comes from the bridge
//! (guild-admind); this carries it out by the server's rules, all in one
//! edit, as each channel's readers are a Signal group's members.

use super::*;
use crate::planner::Index;
use std::collections::{BTreeMap, BTreeSet};

/// One of the bridge's roles, as it's to be. It never carries a permission.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeRole {
    pub id: RoleId,
    pub name: String,
    pub color: u32,
    pub hoist: bool,
    pub mentionable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeRoles {
    /// All the bridge's roles, highest first. They go below every role of
    /// the server's own, whose holders and colours so come before theirs.
    pub roles: Vec<BridgeRole>,
    /// Those of the bridge's that go.
    pub gone: BTreeSet<RoleId>,
    /// Who reads these channels; others stay as they are.
    pub readers: BTreeMap<ChannelId, Visibility>,
    /// Roles to give (true) or take from people; what isn't named stays.
    pub people: BTreeMap<Aci, BTreeMap<RoleId, bool>>,
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BridgeRolesDone {
    pub changed: bool,
    /// Whose roles the bridge can't change: they're ranked as high as it.
    pub out_of_reach: BTreeSet<Aci>,
    /// Roles it can't change, give or delete: put above its own, given a
    /// permission, or held by somebody out of its reach.
    pub stuck: BTreeSet<RoleId>,
}

impl Client {
    /// Make the bridge's roles, who has them and what they open as `want`
    /// has it. One edit, or none if it's so already; another before it for
    /// new roles, as only one that's there can be given ([`step`]).
    pub async fn bridge_roles(&self, server: &ServerId, want: &BridgeRoles) -> CResult<BridgeRolesDone> {
        let me = self.me();
        let mut done = BridgeRolesDone::default();
        loop {
            let (mut now, mut more, mut changed) = (BridgeRolesDone::default(), false, false);
            self.edit(server, |m| {
                let before = m.clone();
                (now, more) = step(m, &me, want);
                changed = *m != before;
                Ok(())
            })
            .await?;
            done = BridgeRolesDone { changed: done.changed || changed, ..now };
            if !more {
                return Ok(done);
            }
        }
    }

    /// Whether a channel's Signal group holds nobody who mustn't read it, as
    /// far as we know: what goes in now is read by its readers alone. False
    /// while somebody is still being taken out, and for a group we don't
    /// know.
    pub fn only_its_readers(&self, server: &ServerId, channel: &ChannelId) -> bool {
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return false };
        let Some(ch) = m.channel(channel) else { return false };
        let Some(info) = e.group(&ch.group.id) else { return false };
        let ix = Index::new(m);
        let t = ix.channel_target(ch);
        let owed = e.removals_noted(server).and_then(|o| o.get(&ch.group.id));
        !info.members.iter().chain(&info.pending).chain(owed.into_iter().flatten()).any(|a| ix.must_go(&t, a))
    }
}

/// The next edit, and whether there's one more. If someone is to get a role
/// that isn't there yet, this one only makes the new ones, which nobody has
/// and which open nothing. All else is in the next, together: who has one role
/// for another is never without both, which would take them out of a channel
/// they may read and put them in again, and never has one that opens
/// something to them only until it's taken away.
fn step(m: &mut Manifest, me: &Aci, want: &BridgeRoles) -> (BridgeRolesDone, bool) {
    let there = |id: &RoleId| m.role(id).is_some();
    let new: BTreeSet<&RoleId> = want.roles.iter().map(|r| &r.id).filter(|id| !there(id) && !want.gone.contains(id)).collect();
    let mut given = want.people.iter().filter(|(who, _)| m.is_member(who)).flat_map(|(_, roles)| roles.iter().filter(|(_, on)| **on).map(|(id, _)| id));
    if given.any(|id| new.contains(id)) {
        return (apply(m, me, &BridgeRoles { roles: want.roles.clone(), ..Default::default() }), true);
    }
    (apply(m, me, want), false)
}

/// `want` in `m`, by the account `me`.
fn apply(m: &mut Manifest, me: &Aci, want: &BridgeRoles) -> BridgeRolesDone {
    let mut done = BridgeRolesDone::default();
    let (mine, held) = (m.top_position(me), m.permissions_of(me));

    // A role that somebody out of its reach has can't be deleted, as nobody
    // may have one that isn't there: it's emptied, and opens nothing.
    let (gone, kept): (BTreeSet<RoleId>, BTreeSet<RoleId>) = want.gone.iter().filter(|id| m.role(id).is_some()).cloned().partition(|id| {
        m.role(id).is_some_and(|r| (r.position as i64) < mine) && m.members.iter().all(|(a, x)| a == me || !x.roles.contains(id) || m.top_position(a) < mine)
    });
    m.drop_roles(&gone);
    let low: BTreeSet<RoleId> = kept.iter().filter(|id| m.role(id).is_some_and(|r| (r.position as i64) < mine)).cloned().collect();
    let reach: BTreeSet<Aci> = m.members.keys().filter(|a| *a == me || m.top_position(a) < mine).cloned().collect();
    m.clear_roles(&low, |a| reach.contains(a));
    done.stuck = kept;

    // New ones above all for now, so that `place` sees them out of order.
    for w in &want.roles {
        match m.roles.iter_mut().find(|r| r.id == w.id) {
            Some(r) if (r.position as i64) < mine && held.contains(r.permissions) => {
                (r.name, r.color, r.hoist, r.mentionable) = (w.name.clone(), w.color, w.hoist, w.mentionable);
            }
            Some(r) => {
                done.stuck.insert(r.id.clone());
            }
            None => m.roles.push(Role {
                id: w.id.clone(),
                name: w.name.clone(),
                color: w.color,
                emoji: None,
                position: i32::MAX,
                permissions: Permissions::NONE,
                hoist: w.hoist,
                mentionable: w.mentionable,
            }),
        }
    }
    place(m, want, &done.stuck);

    for (id, readers) in &want.readers {
        if let Some(ch) = m.channels.iter_mut().find(|c| &c.id == id) {
            ch.visibility = readers.clone();
        }
    }

    for (who, roles) in &want.people {
        let Some(mut has) = m.members.get(who).map(|x| x.roles.clone()) else { continue };
        let before = has.clone();
        for (id, on) in roles {
            let Some(r) = m.role(id).filter(|_| !want.gone.contains(id)) else { continue };
            if (r.position as i64) >= mine || (*on && !before.contains(id) && !m.everyone_permissions.contains(r.permissions)) {
                // Given a permission here, it would be one to whoever gets it
                // on Discord.
                done.stuck.insert(id.clone());
            } else if *on {
                has.insert(id.clone());
            } else {
                has.remove(id);
            }
        }
        if has == before {
            continue;
        }
        if who != me && m.top_position(who) >= mine {
            done.out_of_reach.insert(who.clone());
        } else if let Some(x) = m.members.get_mut(who) {
            x.roles = has;
        }
    }
    done
}

/// The bridge's roles in `want`'s order, right below the server's own.
/// Moved only if they aren't in that order already.
fn place(m: &mut Manifest, want: &BridgeRoles, stuck: &BTreeSet<RoleId>) {
    let order: Vec<&RoleId> = want.roles.iter().map(|r| &r.id).filter(|id| !stuck.contains(*id)).collect();
    let ours: BTreeSet<&RoleId> = want.roles.iter().map(|r| &r.id).collect();
    let floor = m.roles.iter().filter(|r| !ours.contains(&r.id)).map(|r| r.position).min().unwrap_or(0);
    let now: Vec<i32> = order.iter().filter_map(|id| m.role(id)).map(|r| r.position).collect();
    if now.iter().all(|p| *p < floor) && now.windows(2).all(|w| w[0] > w[1]) {
        return;
    }
    let at: BTreeMap<&RoleId, i32> = order.into_iter().enumerate().map(|(i, id)| (id, floor.saturating_sub(1 + i as i32))).collect();
    for r in m.roles.iter_mut() {
        if let Some(p) = at.get(&r.id) {
            r.position = *p;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Channel, ChannelKind};
    use proptest::prelude::*;

    fn aci(s: &str) -> Aci {
        Aci::new(s)
    }

    fn role(id: &str, position: i32, permissions: Permissions) -> Role {
        Role { id: RoleId(id.into()), name: id.into(), color: 0, emoji: None, position, permissions, hoist: false, mentionable: false }
    }

    fn ours(id: &str) -> BridgeRole {
        BridgeRole { id: RoleId(id.into()), name: id.into(), color: 7, hoist: true, mentionable: false }
    }

    const BRIDGE: Permissions = Permissions(Permissions::MANAGE_ROLES.0 | Permissions::MANAGE_CHANNELS.0);

    /// Owen owns it; Mona is a moderator above the bridge, Ann is under it
    /// with a role of the server's own, and Bob has none.
    fn hall() -> Manifest {
        let mut m = Manifest::new("Lantern Hall", aci("owen"), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.roles = vec![role("mods", 9, Permissions::KICK_MEMBERS), role("bridge", 5, BRIDGE), role("lamps", 2, Permissions::NONE)];
        for (who, r) in [("owen", None), ("mona", Some("mods")), ("bridge", Some("bridge")), ("ann", Some("lamps")), ("bob", None)] {
            m.members.insert(aci(who), Member { roles: r.map(|r| RoleId(r.into())).into_iter().collect(), ..Default::default() });
        }
        for (i, id) in ["open", "staff"].iter().enumerate() {
            m.channels.push_back(Channel {
                id: ChannelId((*id).into()),
                group: GroupRef { id: GroupId([2 + i as u8; 32]), master_key: None },
                name: (*id).into(),
                topic: String::new(),
                category: None,
                position: 0,
                kind: ChannelKind::Text,
                visibility: if *id == "open" { Visibility::Everyone } else { Visibility::Roles(Default::default()) },
                opt_in: false,
                slowmode: 0,
                forum: false,
                media: false,
                age_restricted: false,
                tags: vec![],
                overrides: vec![],
            });
        }
        m
    }

    /// As `Client::bridge_roles`: each edit checked as every app does.
    fn run(m: &Manifest, want: &BridgeRoles) -> (Manifest, BridgeRolesDone) {
        let me = aci("bridge");
        let mut m = m.clone();
        for _ in 0..2 {
            let mut next = m.next_version(&me);
            let (done, more) = step(&mut next, &me, want);
            assert_eq!(m.validate_update(&next, &me), Ok(()), "what every app would refuse");
            m = next;
            if !more {
                return (m, done);
            }
        }
        panic!("a third edit");
    }

    fn names(m: &Manifest) -> Vec<String> {
        m.sorted_roles().iter().map(|r| r.id.0.clone()).collect()
    }

    fn give(who: &str, roles: &[(&str, bool)]) -> (Aci, BTreeMap<RoleId, bool>) {
        (aci(who), roles.iter().map(|(r, on)| (RoleId((*r).into()), *on)).collect())
    }

    #[test]
    fn they_go_below_the_servers_own_without_a_permission() {
        let want = BridgeRoles { roles: vec![ours("red"), ours("blue")], people: [give("bob", &[("red", true)])].into(), ..Default::default() };
        let (m, done) = run(&hall(), &want);
        assert_eq!(names(&m), ["mods", "bridge", "lamps", "red", "blue"]);
        assert_eq!(done, BridgeRolesDone::default());
        let red = m.role(&RoleId("red".into())).unwrap();
        assert_eq!((red.permissions, red.color, red.hoist), (Permissions::NONE, 7, true));
        assert_eq!(m.permissions_of(&aci("bob")), m.everyone_permissions, "no power comes with one");
        assert!(m.top_position(&aci("bob")) < m.top_position(&aci("ann")), "nor rank over anyone with a role of the server's own");

        // The same again is the same server: no edit.
        let mut again = m.clone();
        apply(&mut again, &aci("bridge"), &want);
        assert_eq!(again, m);

        // Another order, a new one in between, one gone.
        let want = BridgeRoles { roles: vec![ours("blue"), ours("green")], gone: [RoleId("red".into())].into(), ..Default::default() };
        let (m, _) = run(&m, &want);
        assert_eq!(names(&m), ["mods", "bridge", "lamps", "blue", "green"]);
        assert!(m.members[&aci("bob")].roles.is_empty());
        for id in ["mods", "bridge", "lamps"] {
            assert_eq!(m.role(&RoleId(id.into())), hall().role(&RoleId(id.into())), "the server's own are as they were");
        }
    }

    /// Bob is to have blue for red, as red opens another channel from now on,
    /// which he may not read. With each edit on the way he reads the one he
    /// may before and after, and never that other one.
    #[test]
    fn one_role_for_another_is_one_edit() {
        let (staff, open) = (ChannelId("staff".into()), ChannelId("open".into()));
        let to = |roles: &[&str]| Visibility::Roles(roles.iter().map(|r| RoleId((*r).into())).collect());
        let was = BridgeRoles { roles: vec![ours("red")], people: [give("bob", &[("red", true)])].into(), readers: [(staff.clone(), to(&["red"])), (open.clone(), to(&[]))].into(), ..Default::default() };
        let (mut m, _) = run(&hall(), &was);
        let want = BridgeRoles {
            roles: vec![ours("red"), ours("blue")],
            people: [give("bob", &[("red", false), ("blue", true)])].into(),
            readers: [(staff.clone(), to(&["blue"])), (open.clone(), to(&["red"]))].into(),
            ..Default::default()
        };
        let reads = |m: &Manifest, c: &ChannelId| m.can_view(&aci("bob"), m.channel(c).unwrap());
        assert!(reads(&m, &staff) && !reads(&m, &open));
        loop {
            let (_, more) = step(&mut m, &aci("bridge"), &want);
            assert!(reads(&m, &staff), "he's never taken out of it");
            assert!(!reads(&m, &open), "nor let into this one");
            if !more {
                break;
            }
        }
        assert_eq!(m.members[&aci("bob")].roles, [RoleId("blue".into())].into());
    }

    /// The first channel that it closes needs a role of its own, which it has
    /// with the same edit: the owner's app, which acts on each, would take it
    /// out of the group otherwise.
    #[test]
    fn its_never_out_of_what_it_closes() {
        let (open, me) = (ChannelId("open".into()), aci("bridge"));
        let own = BridgeRole { name: "Discord bridge".into(), ..ours("own") };
        let want = BridgeRoles {
            roles: vec![ours("red"), own],
            people: [give("bridge", &[("own", true)])].into(),
            readers: [(open.clone(), Visibility::Roles([RoleId("red".into()), RoleId("own".into())].into()))].into(),
            ..Default::default()
        };
        let mut m = hall();
        assert!(!m.permissions_of(&me).contains(Permissions::ADMINISTRATOR));
        loop {
            let (_, more) = step(&mut m, &me, &want);
            let ix = Index::new(&m);
            assert!(!ix.must_go(&ix.channel_target(m.channel(&open).unwrap()), &me));
            if !more {
                break;
            }
        }
        assert!(!m.can_view(&aci("bob"), m.channel(&open).unwrap()), "and it's closed");
    }

    #[test]
    fn what_it_cant_change_doesnt_stop_the_rest() {
        let want = BridgeRoles { roles: vec![ours("red"), ours("blue")], people: [give("mona", &[("red", true)]), give("owen", &[("red", true)]), give("bob", &[("red", true)])].into(), ..Default::default() };
        let (m, done) = run(&hall(), &want);
        assert_eq!(done.out_of_reach, [aci("mona"), aci("owen")].into());
        assert!(m.members[&aci("bob")].roles.contains(&RoleId("red".into())));

        // An admin gave red a permission the bridge hasn't got, and put blue
        // above the bridge: both stay so, and red isn't handed on.
        let mut by_hand = m.clone();
        for r in by_hand.roles.iter_mut() {
            match r.id.0.as_str() {
                "red" => r.permissions = Permissions::BAN_MEMBERS,
                "blue" => r.position = 7,
                _ => {}
            }
        }
        let want = BridgeRoles {
            roles: vec![BridgeRole { name: "crimson".into(), ..ours("red") }, ours("blue"), ours("green")],
            people: [give("ann", &[("red", true), ("green", true)]), give("bob", &[("red", false)])].into(),
            ..Default::default()
        };
        let (m, done) = run(&by_hand, &want);
        assert_eq!(done.stuck, [RoleId("red".into()), RoleId("blue".into())].into());
        assert_eq!(m.role(&RoleId("red".into())).unwrap().name, "red");
        assert_eq!(m.members[&aci("ann")].roles, [RoleId("lamps".into()), RoleId("green".into())].into());
        assert!(m.members[&aci("bob")].roles.is_empty(), "taking one away always goes");
    }

    #[test]
    fn one_held_by_somebody_higher_is_emptied_if_it_cant_go() {
        let want = BridgeRoles { roles: vec![ours("red")], people: [give("bob", &[("red", true)])].into(), readers: [(ChannelId("staff".into()), Visibility::Roles([RoleId("red".into())].into()))].into(), ..Default::default() };
        let (mut m, _) = run(&hall(), &want);
        // The owner took it too.
        m.members.get_mut(&aci("owen")).unwrap().roles.insert(RoleId("red".into()));
        let gone = BridgeRoles { gone: [RoleId("red".into())].into(), ..Default::default() };
        let (m, done) = run(&m, &gone);
        assert_eq!(done.stuck, [RoleId("red".into())].into());
        assert!(m.role(&RoleId("red".into())).is_some() && m.members[&aci("bob")].roles.is_empty());
        assert_eq!(m.channel(&ChannelId("staff".into())).unwrap().visibility, Visibility::Roles(Default::default()));
        let mut m = m;
        m.members.get_mut(&aci("owen")).unwrap().roles.clear();
        assert!(run(&m, &gone).0.role(&RoleId("red".into())).is_none(), "gone once it can");
    }

    fn some_roles() -> impl Strategy<Value = Vec<&'static str>> {
        proptest::sample::subsequence(vec!["a", "b", "c", "d"], 0..=4).prop_shuffle()
    }

    proptest! {
        /// Whatever it had before: what's asked for is what there is, by
        /// edits every app takes, the server's own roles and everybody's
        /// permissions as they were.
        #[test]
        fn any_change_is_one_every_app_takes(steps in proptest::collection::vec((some_roles(), proptest::collection::vec((0usize..5, 0usize..4, any::<bool>()), 0..6), any::<bool>(), proptest::option::of((0usize..5, 0usize..4))), 1..5)) {
            let people = ["owen", "mona", "bridge", "ann", "bob"];
            let all = ["a", "b", "c", "d"];
            let mut m = hall();
            for (roles, grants, open, by_hand) in steps {
                if let Some((p, r)) = by_hand.filter(|(_, r)| m.role(&RoleId(all[*r].into())).is_some()) {
                    m.members.get_mut(&aci(people[p])).unwrap().roles.insert(RoleId(all[r].into()));
                }
                let mut who: BTreeMap<Aci, BTreeMap<RoleId, bool>> = BTreeMap::new();
                for (p, r, on) in grants {
                    who.entry(aci(people[p])).or_default().insert(RoleId(all[r].into()), on);
                }
                let want = BridgeRoles {
                    gone: all.iter().filter(|r| !roles.contains(r)).map(|r| RoleId((*r).into())).collect(),
                    readers: [(ChannelId("staff".into()), Visibility::Roles(roles.iter().filter(|_| open).map(|r| RoleId((*r).into())).collect()))].into(),
                    people: who.clone(),
                    roles: roles.iter().map(|r| ours(r)).collect(),
                };
                let (next, done) = run(&m, &want);
                let left: Vec<String> = names(&next).into_iter().filter(|n| !done.stuck.contains(&RoleId(n.clone()))).collect();
                prop_assert_eq!(left, ["mods", "bridge", "lamps"].iter().map(|s| s.to_string()).chain(roles.iter().map(|s| s.to_string())).collect::<Vec<_>>());
                for r in &done.stuck {
                    prop_assert!(!roles.contains(&r.0.as_str()), "only one that's to go");
                    for (a, x) in next.members.iter().filter(|(_, x)| x.roles.contains(r)) {
                        prop_assert!(next.top_position(a) >= next.top_position(&aci("bridge")), "{:?} {:?}", a, x);
                    }
                    prop_assert!(next.channels.iter().all(|c| !matches!(&c.visibility, Visibility::Roles(rs) if rs.contains(r))));
                }
                for p in people {
                    prop_assert_eq!(next.permissions_of(&aci(p)), hall().permissions_of(&aci(p)));
                }
                for (a, rs) in &who {
                    for (r, on) in rs.iter().filter(|(r, _)| roles.contains(&r.0.as_str())) {
                        prop_assert!(done.out_of_reach.contains(a) || next.members[a].roles.contains(r) == *on);
                    }
                }
                prop_assert_eq!(&next.channel(&ChannelId("open".into())).unwrap().visibility, &Visibility::Everyone);
                m = next;
            }
        }
    }
}
