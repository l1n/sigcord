//! Requests for channels' history, and those that come before we can answer.
//! Somebody let into channels asks for what was there as soon as they're in.
//! Our copy of those groups may not say so yet: we may be the one letting
//! them in, a group at a time, and read the groups again only when all are
//! done. Dropping the request would leave them without, for ten minutes or
//! for good, so it's kept until our copy has caught up.
//!
//! Being kept gives no right to anything: whether we answer, and who of the
//! admins does, is decided when it's time, as for one that just came.

use super::*;

/// Their app asks again after as long, with another key (`history_again.rs`).
const KEEP: u64 = 10 * 60_000;
/// How many are kept, in all and of one person, whose app may ask for each
/// channel by itself, on each of their devices.
const MOST: usize = 1000;
const EACH: usize = 100;
/// The channels of one request go in one file, unless some take longer than
/// the others by this.
const BEHIND: u64 = 60_000;

/// A request kept for what we can't answer yet.
pub(super) struct Early {
    who: Aci,
    control: GroupId,
    groups: Vec<GroupId>,
    id: String,
    key: String,
    before: u64,
    at: u64,
    /// How many of them we could answer, and since when it's that many.
    ready: (usize, u64),
}

/// What we can do about a channel somebody asks for.
#[derive(Clone, Copy, PartialEq)]
enum Share {
    Now,
    /// They may read it, but aren't in its group, as far as we know.
    Soon,
    No,
}

impl Engine {
    fn may_share(&self, control: &GroupId, who: &Aci, id: &str, g: &GroupId) -> Share {
        let Some((s, None)) = self.locate(control) else { return Share::No };
        let m = &s.manifest;
        let (Some(ch), Some(info)) = (m.channel_by_group(g), self.groups.get(g)) else { return Share::No };
        // From another device of ours: any device of ours that's in the
        // channel can answer. From someone else: only its admins.
        let ours = who == &self.me;
        let may = m.can_view(who, ch)
            && info.members.contains(&self.me)
            && (ours || info.admins.contains(&self.me))
            && self.history_answered.get(&(id.to_string(), *g)) != Some(&false);
        match (may, info.members.contains(who)) {
            (false, _) => Share::No,
            (true, true) => Share::Now,
            (true, false) => Share::Soon,
        }
    }

    /// What to answer with, and whether at once. Others who could wait, and
    /// leave it if someone else has. The first is the bridge that carries a
    /// channel, which has its past; the server's owner, if no bridge does.
    fn answers(&self, control: GroupId, groups: Vec<GroupId>, id: &str, key: &str, before: u64) -> Vec<Command> {
        let first = |g: &GroupId| match self.locate(g) {
            Some((s, Some(c))) => self.bridge_carrying(&s.manifest, c).map_or(&s.manifest.owner, |b| &b.host) == &self.me,
            _ => false,
        };
        let (at_once, later): (Vec<_>, Vec<_>) = groups.into_iter().partition(first);
        [(at_once, true), (later, false)]
            .into_iter()
            .filter(|(groups, _)| !groups.is_empty())
            .map(|(groups, now)| Command::AnswerHistory { control, groups, id: id.into(), key: key.into(), before, now })
            .collect()
    }

    pub(super) fn history_request(&mut self, control: GroupId, who: &Aci, groups: Vec<GroupId>, id: String, key: String, before: u64) -> Vec<Command> {
        if self.history_asked.contains_key(&id) {
            return vec![];
        }
        let Some((s, None)) = self.locate(&control) else { return vec![] };
        let most = s.manifest.channels.len();
        let (mut serve, mut soon) = (vec![], vec![]);
        for g in groups.into_iter().take(most) {
            match self.may_share(&control, who, &id, &g) {
                Share::Now => serve.push(g),
                Share::Soon => soon.push(g),
                Share::No => {}
            }
        }
        if !soon.is_empty() {
            let at = self.wall();
            self.early_asks.push(Early { who: who.clone(), control, groups: soon, id: id.clone(), key: key.clone(), before, at, ready: (0, at) });
            // The oldest go first: their app may have given up on them.
            if self.early_asks.iter().filter(|a| &a.who == who).count() > EACH {
                self.early_asks.iter().position(|a| &a.who == who).map(|oldest| self.early_asks.remove(oldest));
            } else if self.early_asks.len() > MOST {
                self.early_asks.remove(0);
            }
        }
        self.answers(control, serve, &id, &key, before)
    }

    /// Answers to what was kept, as far as our copy of the groups has caught
    /// up. What can't be answered any more, they having left or lost the
    /// role, or someone else having answered, is forgotten.
    pub fn early_asks_due(&mut self) -> Vec<Command> {
        let at = self.wall();
        let mut cmds = vec![];
        for mut a in std::mem::take(&mut self.early_asks) {
            if at >= a.at + KEEP {
                continue;
            }
            let shares: BTreeMap<GroupId, Share> = a.groups.iter().map(|g| (*g, self.may_share(&a.control, &a.who, &a.id, g))).collect();
            a.groups.retain(|g| shares[g] != Share::No);
            let ready: Vec<GroupId> = a.groups.iter().copied().filter(|g| shares[g] == Share::Now).collect();
            if a.ready.0 != ready.len() {
                a.ready = (ready.len(), at);
            }
            if !ready.is_empty() && (ready.len() == a.groups.len() || at >= a.ready.1 + BEHIND) {
                a.groups.retain(|g| shares[g] == Share::Soon);
                cmds.extend(self.answers(a.control, ready, &a.id, &a.key, a.before));
            }
            if !a.groups.is_empty() {
                self.early_asks.push(a);
            }
        }
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;
    const CONTROL: GroupId = GroupId([9; 32]);
    const CHANS: [GroupId; 3] = [GroupId([10; 32]), GroupId([11; 32]), GroupId([12; 32])];

    fn aci(w: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
    }

    fn info(g: GroupId, members: &[Aci]) -> GroupInfo {
        serde_json::from_value(serde_json::json!({"group": {"id": g}, "title": "", "description": "", "members": members, "admins": [aci(1)]})).unwrap()
    }

    /// We run a server with three channels for a role Zed (3) has just been
    /// given, and haven't read the channels' groups since letting him in.
    fn letting_in() -> Engine {
        let mut m = Manifest::new("Owls", aci(1), GroupRef { id: CONTROL, master_key: None });
        m.roles.push(serde_json::from_value(serde_json::json!({"id": "staff", "name": "Staff", "color": 0, "position": 1, "permissions": 0})).unwrap());
        m.members.insert(aci(3), crate::manifest::Member { sync: true, roles: [RoleId("staff".into())].into(), ..Default::default() });
        for (i, g) in CHANS.iter().enumerate() {
            let visibility = crate::manifest::Visibility::Roles([RoleId("staff".into())].into());
            m.channels.push_back(serde_json::from_value(serde_json::json!({"id": format!("c{i}"), "group": {"id": g}, "name": format!("c{i}"), "position": i, "visibility": visibility})).unwrap());
        }
        let mut e = Engine::new(aci(1));
        e.handle(BackendEvent::GroupUpdated { info: info(CONTROL, &[aci(1), aci(3)]) });
        e.servers.insert(m.server_id.clone(), ServerState::new(m));
        for g in CHANS {
            e.handle(BackendEvent::GroupUpdated { info: info(g, &[aci(1)]) });
        }
        e
    }

    fn asks(e: &mut Engine, who: u8, id: &str, groups: &[GroupId]) -> Vec<Command> {
        let ev = ControlEvent::HistoryRequest { groups: groups.to_vec(), id: id.into(), key: "k".into(), before: u64::MAX };
        e.handle_control(CONTROL, &aci(who), ev, &[]).1
    }

    fn sees(e: &mut Engine, g: GroupId) {
        e.handle(BackendEvent::GroupUpdated { info: info(g, &[aci(1), aci(3)]) });
    }

    /// Which request is answered, for which channels.
    fn answers(cmds: Vec<Command>) -> Vec<(String, Vec<GroupId>)> {
        cmds.into_iter()
            .map(|c| match c {
                Command::AnswerHistory { groups, id, .. } => (id, groups),
                c => panic!("{c:?}"),
            })
            .collect()
    }

    fn pass(e: &mut Engine, ms: u64) {
        e.clock = e.wall() + ms;
    }

    /// What's asked of us at once, and what only if nobody else answers.
    #[test]
    fn who_has_the_past_answers_first() {
        for (host, owner, first) in [(1, 1, true), (1, 2, true), (2, 1, false)] {
            let mut e = letting_in();
            CHANS.iter().for_each(|g| sees(&mut e, *g));
            let m = &mut e.servers.values_mut().next().unwrap().manifest;
            m.owner = aci(owner);
            m.members.insert(aci(2), Default::default());
            m.members.insert(aci(1), Default::default());
            let channels = Some([m.channels[0].id.clone()].into());
            m.bridges.push(Bridge { id: "b".into(), name: "Discord".into(), host: aci(host), created_by: aci(host), channels, guests: Default::default() });
            let now = |e: &mut Engine, id: &str| -> BTreeMap<GroupId, bool> {
                let of = |c| match c {
                    Command::AnswerHistory { groups, now, .. } => groups.into_iter().map(move |g| (g, now)),
                    c => panic!("{c:?}"),
                };
                asks(e, 3, id, &CHANS[..2]).into_iter().flat_map(of).collect()
            };
            assert_eq!(now(&mut e, "one"), [(CHANS[0], first), (CHANS[1], owner == 1)].into(), "bridged by {host} in {owner}'s");

            // Somebody else was quicker: only the bridge has more.
            let ask = ControlEvent::HistoryRef { groups: CHANS[..2].to_vec(), id: "two".into(), key: "k".into(), count: 1, sha256: String::new(), all: vec![] };
            e.handle_control(CONTROL, &aci(4), ask, &[]);
            assert_eq!(now(&mut e, "two").keys().eq([&CHANS[0]]), host == 1);
            assert_eq!(now(&mut e, "two").is_empty(), host != 1);
        }
    }

    /// All of one request in one file, once the last of its groups shows him.
    #[test]
    fn who_asks_before_we_know_hes_in_is_answered_once_we_do() {
        let mut e = letting_in();
        assert!(asks(&mut e, 3, "one", &CHANS).is_empty());
        assert!(e.early_asks_due().is_empty(), "as far as we know he isn't in them");
        for g in CHANS {
            assert!(e.early_asks_due().is_empty());
            sees(&mut e, g);
        }
        assert_eq!(answers(e.early_asks_due()), [("one".to_string(), CHANS.to_vec())]);
        assert!(e.early_asks_due().is_empty() && e.early_asks.is_empty(), "once");
    }

    /// In parts only if a group stays behind the others for a minute.
    #[test]
    fn a_group_that_stays_behind_doesnt_hold_up_the_others() {
        let mut e = letting_in();
        asks(&mut e, 3, "one", &CHANS);
        sees(&mut e, CHANS[0]);
        assert!(e.early_asks_due().is_empty());
        pass(&mut e, MIN - 1);
        sees(&mut e, CHANS[1]);
        assert!(e.early_asks_due().is_empty(), "another has just come");
        pass(&mut e, MIN);
        assert_eq!(answers(e.early_asks_due()), [("one".to_string(), CHANS[..2].to_vec())]);
        sees(&mut e, CHANS[2]);
        assert_eq!(answers(e.early_asks_due()), [("one".to_string(), CHANS[2..].to_vec())]);
    }

    /// Nothing is kept for who may not read it, and what's kept is no right:
    /// who loses the role, or waits for ten minutes, gets nothing.
    #[test]
    fn being_kept_gives_no_right_to_anything() {
        let mut e = letting_in();
        asks(&mut e, 4, "stranger", &CHANS);
        e.servers.values_mut().next().unwrap().manifest.members.insert(aci(5), Default::default());
        asks(&mut e, 5, "no role", &CHANS);
        assert!(e.early_asks.is_empty());

        asks(&mut e, 3, "one", &CHANS);
        for g in CHANS {
            sees(&mut e, g);
        }
        let mut lost = e.servers.clone();
        lost.values_mut().next().unwrap().manifest.members.get_mut(&aci(3)).unwrap().roles.clear();
        let had = std::mem::replace(&mut e.servers, lost);
        assert!(e.early_asks_due().is_empty(), "he's still in the groups, but may not read them");
        e.servers = had;
        assert!(e.early_asks_due().is_empty(), "forgotten, not put off");

        let mut e = letting_in();
        asks(&mut e, 3, "one", &CHANS);
        pass(&mut e, 10 * MIN);
        for g in CHANS {
            sees(&mut e, g);
        }
        assert!(e.early_asks_due().is_empty(), "his app has asked again by now");
    }

    /// Another admin's app, or another of our devices, was quicker.
    #[test]
    fn what_somebody_else_answered_isnt_answered_twice() {
        let mut e = letting_in();
        asks(&mut e, 3, "one", &CHANS);
        let answer = ControlEvent::HistoryRef { groups: CHANS[1..].to_vec(), id: "one".into(), key: "k".into(), count: 1, sha256: String::new(), all: vec![] };
        e.handle_control(CONTROL, &aci(1), answer, &[]);
        for g in CHANS {
            sees(&mut e, g);
        }
        assert_eq!(answers(e.early_asks_due()), [("one".to_string(), vec![CHANS[0]])]);
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut e = letting_in();
        for i in 0..EACH + 5 {
            asks(&mut e, 3, &i.to_string(), &CHANS[..1]);
        }
        let ids: Vec<&str> = e.early_asks.iter().map(|a| a.id.as_str()).collect();
        assert_eq!((ids.len(), ids[0]), (EACH, "5"));
    }
}
