//! Our own edits until someone builds on them, kept (on disk too): one
//! that failed to go out goes later, and one that lost a race to someone
//! else's is redone (see DESIGN.md, Reconciliation, "Changes that haven't
//! gone out").

use super::*;
use crate::delta::ManifestDelta;

/// Our edits nobody has built on, oldest first, each made on the one
/// before.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edits {
    /// What the first was made on. The history isn't saved, and redoing an
    /// edit takes what it changed from.
    base: Manifest,
    changes: Vec<ManifestDelta>,
    /// How many of them, from the first, are out.
    #[serde(default)]
    sent: usize,
    /// Others' edits that lost to these. What's built on one may yet win,
    /// and only shows that ours aren't in it if we still know it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    beaten: Vec<Manifest>,
}

/// Of those that are out, the most kept.
const KEPT: usize = 32;

/// How often lost edits are redone before giving up: someone else's may
/// come one by one, each beating ours until the last.
const REDONE: u8 = 64;

impl Edits {
    fn drop_first(&mut self, n: usize) {
        for d in self.changes.drain(..n) {
            self.base = crate::delta::apply(&self.base, &d);
        }
        self.sent = self.sent.saturating_sub(n);
    }

    /// Each edit: what it was made on, and what it made.
    fn steps(&self) -> Vec<(Manifest, Manifest)> {
        let mut at = self.base.clone();
        let step = |d| {
            let next = crate::delta::apply(&at, d);
            (std::mem::replace(&mut at, next.clone()), next)
        };
        self.changes.iter().map(step).collect()
    }
}

impl ServerState {
    /// We just made `delta` on `base`.
    pub(super) fn note_edit(&mut self, base: Manifest, delta: ManifestDelta) {
        let e = self.edits.get_or_insert_with(|| Edits { base, changes: vec![], sent: 0, beaten: vec![] });
        e.changes.push(delta);
        if e.changes.len() > KEPT && e.sent > 0 {
            e.drop_first(1);
        }
        self.tries = 0;
        self.redo = false;
    }

    /// An edit new to us, whoever made it.
    pub(super) fn note_beaten(&mut self, m: &Manifest) {
        if let Some(e) = &mut self.edits {
            if m.version > e.base.version && !e.changes.iter().any(|d| d.id == m.id) {
                e.beaten.push(m.clone());
                let extra = e.beaten.len().saturating_sub(KEPT);
                e.beaten.drain(..extra);
            }
        }
    }

    /// `next` replaced our manifest: forget the edits it has. Any left
    /// lost to it.
    pub(super) fn edits_after(&mut self, next: &Manifest) {
        let Some(e) = &self.edits else { return };
        let mut has = 0;
        for (i, d) in e.changes.iter().enumerate().rev() {
            match self.built_on(next, d) {
                Some(true) => {
                    has = has.max(i + 1);
                    break;
                }
                Some(false) => {}
                // A full snapshot far ahead of us. What's out is most
                // likely in it, and may have been changed again since.
                None if i < e.sent => has = has.max(i + 1),
                None => {}
            }
        }
        let e = self.edits.as_mut().expect("checked");
        e.drop_first(has);
        if e.changes.is_empty() {
            self.edits = None;
        }
        self.redo = self.edits.is_some();
    }

    /// Whether `m` has our edit `d`; None if remembered history doesn't
    /// say.
    fn built_on(&self, m: &Manifest, d: &ManifestDelta) -> Option<bool> {
        let mut at = m.as_parent();
        for _ in 0..64 {
            if at.version <= d.version {
                return Some(at.id == d.id);
            }
            at = if at == m.as_parent() { m.parent.clone() } else { self.find(&at)?.parent.clone() }?;
        }
        None
    }

    /// The newest others can have: without our unsent edits.
    pub(super) fn sent_manifest(&self) -> Manifest {
        match &self.edits {
            Some(e) if e.sent < e.changes.len() => e.changes[..e.sent].iter().fold(e.base.clone(), |m, d| crate::delta::apply(&m, d)),
            _ => self.manifest.clone(),
        }
    }

    /// If an edit that would replace what we have waits for its parent: the
    /// version to ask a sync from. Lower than ours if it only wins the tie
    /// (it's as new as ours), or nobody there would have a newer one.
    pub(super) fn missing(&self) -> Option<u64> {
        let have = &self.sent_manifest();
        let wins = |by: &Aci, v: u64| v > have.version || (v == have.version && *by < have.updated_by);
        let newest = self.orphans.iter().filter(|(by, o)| wins(by, o.version())).map(|(_, o)| o.version()).max()?;
        Some(have.version.min(newest.saturating_sub(1)))
    }

    /// Whether an edit made after `at` (ms) took `who` out, on the way to
    /// `now`, as far as remembered history shows.
    fn put_out_since(&self, now: &Manifest, who: &Aci, at: u64) -> bool {
        let mut cur = now;
        for _ in 0..64 {
            let Some(before) = cur.parent.as_ref().and_then(|p| self.find(p)) else { return false };
            if cur.updated_at > at && before.members.contains_key(who) && !cur.members.contains_key(who) {
                return true;
            }
            cur = before;
        }
        false
    }

    /// After a restart: so others' edits on any of ours can be checked.
    fn remember_edits(&mut self) {
        let Some(e) = &mut self.edits else { return };
        let beaten = std::mem::take(&mut e.beaten);
        let made: Vec<Manifest> = std::iter::once(e.base.clone()).chain(e.steps().into_iter().map(|(_, m)| m)).chain(beaten).chain([self.manifest.clone()]).collect();
        made.into_iter().for_each(|m| self.remember(m));
    }
}

impl Engine {
    pub(super) fn edits_from_save(&mut self) {
        self.servers.values_mut().for_each(ServerState::remember_edits);
    }

    /// The oldest edit of `sid` that isn't out yet, and where it goes. As
    /// it was made: sent twice, it's taken once, and later edits outrank
    /// it, so sending it late undoes nothing.
    pub fn next_unsent(&self, sid: &ServerId) -> Option<(GroupId, ManifestDelta)> {
        let e = self.servers.get(sid)?.edits.as_ref()?;
        let d = e.changes.get(e.sent)?;
        Some((d.header.control_group.id, d.clone()))
    }

    pub(crate) fn unsent_count(&self, sid: &ServerId) -> usize {
        self.servers.get(sid).and_then(|s| s.edits.as_ref()).map_or(0, |e| e.changes.len() - e.sent)
    }

    /// It's out.
    pub fn change_sent(&mut self, sid: &ServerId, id: &str) {
        let Some(e) = self.servers.get_mut(sid).and_then(|s| s.edits.as_mut()) else { return };
        if e.changes.get(e.sent).is_some_and(|d| d.id == id) {
            e.sent += 1;
            self.state_dirty = true;
        }
    }

    /// We're out of its control group: they can't go any more.
    pub(crate) fn drop_unsent(&mut self, sid: &ServerId) {
        if let Some(e) = self.servers.get_mut(sid).and_then(|s| s.edits.as_mut()) {
            e.changes.truncate(e.sent);
            self.state_dirty = true;
        }
    }

    pub(crate) fn servers_with_unsent(&self) -> Vec<ServerId> {
        self.servers.keys().filter(|s| self.unsent_count(s) > 0).cloned().collect()
    }

    /// If edits of ours lost a race, redo them on the winner, one by one
    /// (a few times at most), and publish that.
    pub(super) fn redo_lost_edits(&mut self, sid: &ServerId) -> Vec<Command> {
        let Some(state) = self.servers.get_mut(sid) else { return vec![] };
        if !std::mem::take(&mut state.redo) {
            return vec![];
        }
        // What's redone replaces them.
        let Some(edits) = state.edits.take() else { return vec![] };
        let tries = state.tries;
        if tries >= REDONE {
            tracing::warn!("gave up redoing an edit to {} that kept losing", sid.0);
            return vec![];
        }
        let mut cmds = vec![];
        for (base, ours) in edits.steps() {
            let Some(theirs) = self.servers.get(sid).map(|s| s.manifest.clone()) else { break };
            let mut next = crate::delta::rebase(&base, &ours, &theirs, &self.me);
            // As old as when it was decided, so what others decided since
            // still counts as later if it has to be redone again.
            next.updated_at = ours.updated_at;
            // Someone we let in, and others took out after that, stays out.
            for who in ours.members.keys().filter(|a| !base.members.contains_key(*a) && !theirs.members.contains_key(*a)) {
                if self.servers.get(sid).is_some_and(|s| s.put_out_since(&theirs, who, ours.updated_at)) {
                    next.members.remove(who);
                    if theirs.removed.contains(who) {
                        next.removed.insert(who.clone());
                    }
                }
            }
            let same = {
                let mut n = next.clone();
                (n.version, n.updated_by, n.updated_at, n.parent, n.id, n.reason) =
                    (theirs.version, theirs.updated_by.clone(), theirs.updated_at, theirs.parent.clone(), theirs.id.clone(), theirs.reason.clone());
                n == theirs
            };
            if same {
                continue; // nothing of ours left to add
            }
            match self.publish(next) {
                Ok(c) => {
                    // Each asks for the same: to send what's unsent.
                    cmds = c;
                    tracing::info!("redid our edit to {} after another won the race", sid.0);
                }
                Err(e) => tracing::info!("our edit to {} lost a race and no longer applies: {e}", sid.0),
            }
        }
        if let Some(s) = self.servers.get_mut(sid) {
            s.tries = tries + 1;
        }
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const CONTROL: GroupId = GroupId([1; 32]);

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    /// The owner's app and Ada's, who may do all but own the server, and
    /// the two people they take out and let in (3 and 4).
    fn pair() -> ([Engine; 2], ServerId) {
        let (owner, ada) = (aci(1), aci(2));
        let mut m = Manifest::new("Night Owls", owner.clone(), GroupRef { id: CONTROL, master_key: None });
        m.roles.push(serde_json::from_value(serde_json::json!({"id": "mods", "name": "Mods", "color": 0, "permissions": Permissions::ADMINISTRATOR, "position": 1})).unwrap());
        m.members.insert(ada.clone(), Member { sync: true, roles: [RoleId("mods".into())].into(), ..Default::default() });
        for who in [3, 4] {
            m.members.insert(aci(who), Member { sync: true, joined_at: 1, ..Default::default() });
        }
        m.id = crate::delta::genesis_id(&m);
        let e = [&owner, &ada].map(|me| {
            let mut e = Engine::new(me.clone());
            let info = serde_json::json!({"group": {"id": CONTROL}, "title": "", "description": crate::planner::CONTROL_MARKER, "members": [owner, ada], "admins": [owner, ada]});
            e.handle(BackendEvent::GroupUpdated { info: serde_json::from_value(info).unwrap() });
            e.handle_control(CONTROL, &owner, ControlEvent::Manifest { manifest: m.clone() }, &[]);
            assert!(e.manifest(&m.server_id).is_some());
            e
        });
        (e, m.server_id)
    }

    fn edit(e: &mut Engine, sid: &ServerId, at: u64, f: impl FnOnce(&mut Manifest)) {
        let mut next = e.begin_edit(sid).unwrap();
        next.updated_at = at;
        f(&mut next);
        e.publish(next).unwrap();
    }

    /// Take them out if they're in, or let them in: whether they're in now.
    fn flip(e: &mut Engine, sid: &ServerId, at: u64, who: &Aci) -> bool {
        let was = e.manifest(sid).unwrap().is_member(who);
        edit(e, sid, at, |m| {
            if was {
                m.members.remove(who);
                m.removed.insert(who.clone());
            } else {
                m.removed.remove(who);
                m.members.insert(who.clone(), Member { sync: true, joined_at: at, ..Default::default() });
            }
        });
        !was
    }

    /// `from`'s app reaches Signal: what it has goes to the other.
    fn send(e: &mut [Engine; 2], from: usize, sid: &ServerId) {
        while let Some((g, delta)) = e[from].next_unsent(sid) {
            let id = delta.id.clone();
            deliver(e, 1 - from, sid, g, ControlEvent::Delta { delta });
            e[from].change_sent(sid, &id);
        }
    }

    /// The control group's messages, with those they bring about: an app
    /// that was closed since asks for what it's missing.
    fn deliver(e: &mut [Engine; 2], to: usize, sid: &ServerId, g: GroupId, ev: ControlEvent) {
        let from = e[1 - to].me().clone();
        // As if a minute passed, so it may ask again.
        e[to].servers.get_mut(sid).unwrap().last_sync_request = 0;
        for c in e[to].handle_control(g, &from, ev, &[]).1 {
            match c {
                Command::SendControl { group, event } => deliver(e, 1 - to, sid, group, event),
                Command::SendSnapshot { group, manifest } => deliver(e, 1 - to, sid, group, ControlEvent::Manifest { manifest }),
                _ => {}
            }
        }
    }

    /// Everyone's online: until there's nothing left to send.
    fn settle(e: &mut [Engine; 2], sid: &ServerId) {
        for _ in 0..8 {
            send(e, 0, sid);
            send(e, 1, sid);
        }
        assert!(e.iter().all(|e| e.next_unsent(sid).is_none()));
    }

    fn restart(e: &mut Engine) {
        let snap = serde_json::to_string(&e.snapshot()).unwrap();
        let mut new = Engine::new(e.me().clone());
        new.restore(serde_json::from_str(&snap).unwrap());
        *e = new;
    }

    /// Two edits made offline both survive losing to someone else's, each
    /// with its reason, also when the app was closed in between.
    #[test]
    fn every_unsent_edit_is_redone() {
        for closed in [false, true] {
            let (mut e, sid) = pair();
            edit(&mut e[1], &sid, 10, |m| {
                m.members.remove(&aci(3));
                m.removed.insert(aci(3));
                m.reason = crate::mod_reason::ChangeReason(Some("spamming".into()));
            });
            edit(&mut e[1], &sid, 11, |m| m.description = "Hoot".into());
            if closed {
                restart(&mut e[1]);
            }
            for (at, name) in [(12, "a"), (13, "b"), (14, "c")] {
                edit(&mut e[0], &sid, at, |m| m.name = name.into());
            }
            settle(&mut e, &sid);
            let m = e[0].manifest(&sid).unwrap();
            assert_eq!((m.name.as_str(), m.description.as_str(), m.is_member(&aci(3))), ("c", "Hoot", false), "closed: {closed}");
            assert_eq!(e[1].manifest(&sid).unwrap(), m);
            assert!(e[1].audit_view(&sid.0).iter().any(|a| a.reason == "spamming"), "closed: {closed}");
        }
    }

    /// Taken out by one and, in the same millisecond, taken out and let
    /// back in by the other: they stay in.
    #[test]
    fn let_back_in_at_the_very_moment_of_a_late_kick() {
        let (mut e, sid) = pair();
        flip(&mut e[1], &sid, 10, &aci(3));
        flip(&mut e[0], &sid, 10, &aci(3));
        assert!(flip(&mut e[0], &sid, 10, &aci(3)), "let back in");
        // She missed those two, and gets the server as it is now: from the
        // first alone she'd see her kick was done already.
        let manifest = e[0].manifest(&sid).unwrap().clone();
        while let Some((_, delta)) = e[0].next_unsent(&sid) {
            e[0].change_sent(&sid, &delta.id);
        }
        deliver(&mut e, 1, &sid, CONTROL, ControlEvent::Manifest { manifest });
        settle(&mut e, &sid);
        for e in &e {
            assert!(e.manifest(&sid).unwrap().is_member(&aci(3)));
        }
    }

    /// Sent again after it had arrived: nothing happens.
    #[test]
    fn an_edit_sent_twice_is_taken_once() {
        let (mut e, sid) = pair();
        flip(&mut e[0], &sid, 10, &aci(3));
        let (g, delta) = e[0].next_unsent(&sid).unwrap();
        send(&mut e, 0, &sid);
        assert!(flip(&mut e[1], &sid, 20, &aci(3)), "let back in");
        let before = e[1].manifest(&sid).unwrap().clone();
        e[1].handle_control(g, &aci(1), ControlEvent::Delta { delta }, &[]);
        assert_eq!(e[1].manifest(&sid).unwrap(), &before);
    }

    proptest! {
        /// However long each app is offline, and however often it's
        /// closed, once all is sent both agree, and whoever was taken out
        /// or let in last (by the time it was done) stays so: an old edit
        /// going out late undoes nothing decided since. Not covered: one
        /// app changing its mind about someone while offline. If the other
        /// took them out too, that has nothing left to redo by the time
        /// the first app's letting them in arrives.
        #[test]
        fn late_edits_undo_nothing_later(ops in prop::collection::vec((0usize..2, 0u8..5), 1..24)) {
            let (mut e, sid) = pair();
            let mut last: BTreeMap<Aci, bool> = BTreeMap::new();
            let mut decided: BTreeSet<(usize, u8)> = BTreeSet::new();
            for (i, (who, op)) in ops.into_iter().enumerate() {
                let at = 100 + i as u64;
                match op {
                    0 | 1 if !decided.insert((who, op)) => {}
                    0 | 1 => {
                        let p = aci(3 + op);
                        let is_in = flip(&mut e[who], &sid, at, &p);
                        last.insert(p, is_in);
                    }
                    2 => edit(&mut e[who], &sid, at, |m| m.description = format!("{at}")),
                    3 => {
                        send(&mut e, who, &sid);
                        decided.retain(|(w, _)| *w != who);
                    }
                    _ => restart(&mut e[who]),
                }
            }
            settle(&mut e, &sid);
            let (a, b) = (e[0].manifest(&sid).unwrap(), e[1].manifest(&sid).unwrap());
            prop_assert_eq!(a, b);
            for (p, is_in) in last {
                prop_assert_eq!(a.is_member(&p), is_in, "{:?}", p);
            }
        }
    }
}
