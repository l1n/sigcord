//! Servers deleted while we were in them (see DESIGN.md, Deleting a server,
//! What members keep): gone from every list with their messages, and
//! nothing more taken from their groups, nor any snapshot of them. Their
//! groups stay hidden as the app's own are, since we may stay in one for
//! a while (the owner until it's emptied, anyone the owner couldn't
//! remove).

use super::*;
use crate::delete_server::{DeletedServer, Finishing};

impl Engine {
    /// One of a deleted server's groups.
    pub(crate) fn of_deleted(&self, g: &GroupId) -> bool {
        self.deleted.values().any(|d| d.groups.contains(g))
    }

    /// A server we've deleted, or seen deleted.
    pub fn deleted_server(&self, sid: &ServerId) -> Option<&DeletedServer> {
        self.deleted.get(sid)
    }

    /// Servers we deleted here whose groups aren't emptied and left yet.
    pub fn deletions_unfinished(&self) -> Vec<ServerId> {
        self.deleted.iter().filter(|(_, d)| d.finishing.is_some()).map(|(s, _)| s.clone()).collect()
    }

    /// Delete a server we own: the deletion is made (and checked as any
    /// edit is), and the server forgotten here at once. It goes to the
    /// control group from [`Self::deletion_to_send`]; the client empties
    /// the groups after.
    pub fn begin_deleting(&mut self, sid: &ServerId) -> Result<Vec<Change>, Rejection> {
        let cur = &self.servers.get(sid).ok_or(Rejection::WrongServer)?.manifest;
        if cur.owner != self.me {
            return Err(Rejection::OwnerOnly);
        }
        let mut next = cur.next_version(&self.me);
        next.deleted = true;
        cur.validate_update(&next, &self.me)?;
        let mark = crate::delta::diff(cur, &next);
        Ok(self.forget_deleted(sid, Some(Finishing { mark, sent: false })))
    }

    /// Why [`Self::begin_dropping_pni_server`] would refuse, as we know
    /// the server's groups now, or `None`.
    pub fn pni_server_refusal(&self, sid: &ServerId, pni: &Aci) -> Option<String> {
        // Not translated: for a caller that made one up.
        let Some(s) = self.servers.get(sid) else { return Some("No server with that id.".into()) };
        crate::delete_server::pni_refusal(&s.manifest, &self.groups, &self.me, pni)
    }

    /// Delete a server made under our PNI (see DESIGN.md, Deleting a
    /// server, Made under our PNI), if nobody but us could have used it:
    /// forgotten here at once, as [`Self::begin_deleting`] does, and its
    /// groups left after. No deletion goes out: the PNI can't sign one as
    /// us, and nobody is there to take it.
    pub fn begin_dropping_pni_server(&mut self, sid: &ServerId, pni: &Aci) -> Result<Vec<Change>, String> {
        if let Some(why) = self.pni_server_refusal(sid, pni) {
            return Err(why);
        }
        let cur = &self.servers[sid].manifest;
        let mut next = cur.next_version(pni);
        next.deleted = true;
        // Only because a deletion under way keeps one: marked sent, it
        // never goes out, and the client goes straight to the groups.
        let mark = crate::delta::diff(cur, &next);
        Ok(self.forget_deleted(sid, Some(Finishing { mark, sent: true })))
    }

    /// The deletion to send to its control group, until it has gone out.
    pub fn deletion_to_send(&self, sid: &ServerId) -> Option<(GroupId, crate::delta::ManifestDelta)> {
        let f = self.deleted.get(sid)?.finishing.as_ref().filter(|f| !f.sent)?;
        Some((f.mark.header.control_group.id, f.mark.clone()))
    }

    pub fn deletion_sent(&mut self, sid: &ServerId) {
        if let Some(f) = self.deleted.get_mut(sid).and_then(|d| d.finishing.as_mut()) {
            f.sent = true;
            self.state_dirty = true;
        }
    }

    /// Its groups are emptied and left (or as far as we can): nothing
    /// more to do.
    pub fn deletion_finished(&mut self, sid: &ServerId) {
        if let Some(d) = self.deleted.get_mut(sid) {
            if d.finishing.take().is_some() {
                self.state_dirty = true;
            }
        }
    }

    /// The server's snapshot now says it's deleted: forget it, and its
    /// messages, keeping only a [`DeletedServer`]. `finishing` when we're
    /// the device deleting it. Members are told who deleted it.
    pub(crate) fn forget_deleted(&mut self, sid: &ServerId, finishing: Option<Finishing>) -> Vec<Change> {
        let Some(s) = self.servers.remove(sid) else { return vec![] };
        let m = s.manifest;
        let groups: Vec<GroupId> = std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect();
        let mut changes = vec![Change::Servers, Change::Channels { server: HOME.into() }, Change::Channels { server: sid.0.clone() }];
        for g in &groups {
            self.erase_group(g);
            self.notify.remove(&g.to_base64());
            self.typing.remove(g);
            self.asked_unknown.remove(g);
            self.heard.remove(g);
            self.history_last_ask.remove(g);
            self.above_forgotten(g);
            changes.push(Change::Messages { group: *g });
        }
        self.notify.remove(&sid.0);
        // Its categories' too (notify_menu::category_target).
        self.notify.retain(|k, _| crate::notify_menu::parse_category_target(k).is_none_or(|(s, _)| s != sid.0));
        self.webhook_hosts.remove(sid);
        self.forget_place(sid);
        self.forget_styles(&[crate::chat_style::Place::Server(sid.clone())]);
        // The device deleting it knows; everyone else, the owner's other
        // devices too, is told.
        if finishing.is_none() && m.is_member(&self.me) {
            let by = (m.owner != self.me).then(|| self.display_name(&m.owner, Some(&m)));
            changes.push(Change::Notice { text: crate::delete_server::notice(by.as_deref(), &m.name) });
        }
        self.deleted.insert(sid.clone(), DeletedServer { name: m.name.clone(), owner: m.owner.clone(), at: self.wall(), groups, finishing });
        self.state_dirty = true;
        changes
    }

    /// The first we hear of a server is that it was deleted (a device
    /// linked since, say): remember it as deleted, saying nothing.
    pub(crate) fn deleted_unseen(&mut self, m: &Manifest) {
        let groups = std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect();
        self.deleted.insert(m.server_id.clone(), DeletedServer { name: m.name.clone(), owner: m.owner.clone(), at: self.wall(), groups, finishing: None });
        self.state_dirty = true;
    }

    /// Erase what we have of a group's messages, here and (at the next
    /// flush) on disk.
    pub(crate) fn erase_group(&mut self, g: &GroupId) {
        self.chat_reactions_seen(g);
        let mut refs: BTreeSet<MessageRef> = BTreeSet::new();
        let mut take = |m: &StoredMessage| {
            refs.insert(MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
        };
        self.messages.remove(g).into_iter().flatten().for_each(|m| take(&m));
        self.pending.remove(g).into_iter().flatten().for_each(|m| take(&m));
        if let Some(store) = &self.store {
            for m in store.recent(g, None, usize::MAX) {
                take(&m);
            }
        }
        for r in &refs {
            self.reactions.remove(r);
            self.dirty_msgs.remove(r);
            self.dirty_reactions.remove(r);
            self.buttons.remove(r);
        }
        if self.store.is_some() {
            self.removed.extend(refs);
            self.dirty_activity.insert(*g);
        }
        self.loaded.remove(g);
        self.activity.remove(g);
        self.pins.remove(g);
        self.forget_styles(&[crate::chat_style::Place::Chat(*g)]);
    }

    /// An event from one of a deleted server's groups: handled here, so
    /// none of it reaches the rest of the engine. A group's new state is
    /// kept (the device deleting it plans from it), and someone new in a
    /// group it's still emptying sends it back to work. `None`: not ours.
    pub(crate) fn from_deleted(&mut self, ev: &BackendEvent) -> Option<Vec<Command>> {
        let g = match ev {
            BackendEvent::Message { group, .. }
            | BackendEvent::Delete { group, .. }
            | BackendEvent::Reaction { group, .. }
            | BackendEvent::Call { group, .. }
            | BackendEvent::Typing { group, .. }
            | BackendEvent::PollVote { group, .. }
            | BackendEvent::PollEnd { group, .. }
            | BackendEvent::Pin { group, .. }
            | BackendEvent::AdminDelete { group, .. }
            | BackendEvent::History { group, .. }
            | BackendEvent::Story { group: Some(group), .. } => group,
            BackendEvent::GroupUpdated { info } => &info.group.id,
            _ => return None,
        };
        if !self.of_deleted(g) {
            return None;
        }
        let BackendEvent::GroupUpdated { info } = ev else { return Some(vec![]) };
        let mut info = info.clone();
        if info.group.master_key.is_none() {
            info.group.master_key = self.groups.get(&info.group.id).and_then(|old| old.group.master_key);
        }
        let others = |i: &GroupInfo| i.members.iter().chain(&i.pending).chain(&i.requesting).any(|a| a != &self.me) || i.invite_link.is_some();
        let work = info.members.contains(&self.me) && others(&info);
        let unfinished: Vec<ServerId> =
            self.deleted.iter().filter(|(_, d)| d.finishing.is_some() && d.groups.contains(&info.group.id)).map(|(s, _)| s.clone()).collect();
        self.groups.insert(info.group.id, info);
        Some(if work { unfinished.into_iter().map(|server| Command::FinishDeleting { server }).collect() } else { vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::ControlEvent;

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    fn group(id: u8, members: &[&Aci], admins: &[&Aci], description: &str) -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: GroupId([id; 32]), master_key: None },
            title: String::new(),
            description: description.into(),
            members: members.iter().map(|a| (*a).clone()).collect(),
            admins: admins.iter().map(|a| (*a).clone()).collect(),
            announcement_only: false,
            pending: Default::default(),
            requesting: Default::default(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        }
    }

    fn msg(author: &Aci, sent_at: u64, body: &str) -> BackendEvent {
        BackendEvent::Message {
            group: GroupId([2; 32]),
            author: author.clone(),
            sent_at,
            body: body.into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: Default::default(),
        }
    }

    fn home_groups(e: &Engine) -> Vec<String> {
        e.channels_view(HOME).categories.iter().flat_map(|c| c.channels.iter().map(|c| c.group.clone())).collect()
    }

    /// A server owned by `owner` with #general, both engines in its groups
    /// and holding its snapshot, and a message in #general.
    fn pair() -> (Engine, Engine, Manifest) {
        let (owner, ada) = (aci(1), aci(2));
        let control = GroupRef { id: GroupId([1; 32]), master_key: None };
        let mut m = Manifest::new("Night Owls", owner.clone(), control.clone());
        m.members.insert(ada.clone(), Member { sync: true, ..Default::default() });
        let group_ref = serde_json::to_value(GroupRef { id: GroupId([2; 32]), master_key: None }).unwrap();
        m.channels.push_back(serde_json::from_value(serde_json::json!({"id": "general", "group": group_ref, "name": "general", "position": 0})).unwrap());
        m.id = crate::delta::genesis_id(&m);
        let mut engines = vec![];
        for me in [&owner, &ada] {
            let mut e = Engine::new(me.clone());
            e.handle(BackendEvent::GroupUpdated { info: group(1, &[&owner, &ada], &[&owner], crate::planner::CONTROL_MARKER) });
            e.handle(BackendEvent::GroupUpdated { info: group(2, &[&owner, &ada], &[&owner], "") });
            e.handle_control(GroupId([1; 32]), &owner, ControlEvent::Manifest { manifest: m.clone() }, &[]);
            assert!(e.manifest(&m.server_id).is_some());
            e.handle(msg(&owner, 5, "hello"));
            engines.push(e);
        }
        let ada = engines.pop().unwrap();
        (engines.pop().unwrap(), ada, m)
    }

    #[test]
    fn a_member_forgets_the_server_and_its_messages_and_is_told() {
        let (mut owner, mut ada, m) = pair();
        assert_eq!(ada.messages_view(&GroupId([2; 32]), 50, None).len(), 1);
        let by = ada.display_name(&aci(1), Some(&m));
        let ch = owner.begin_deleting(&m.server_id).unwrap();
        assert!(!ch.iter().any(|c| matches!(c, Change::Notice { .. })), "the deleting device isn't told");
        assert!(owner.manifest(&m.server_id).is_none() && owner.servers_view().iter().all(|s| s.id != m.server_id.0));
        let (control, mark) = owner.deletion_to_send(&m.server_id).unwrap();
        assert_eq!(control, GroupId([1; 32]));
        assert_eq!(owner.deletions_unfinished(), vec![m.server_id.clone()]);

        let (ch, cmds) = ada.handle_control(control, &aci(1), ControlEvent::Delta { delta: mark.clone() }, &[]);
        assert!(cmds.is_empty(), "no hello, no reconcile, no sync: {cmds:?}");
        assert!(ch.contains(&Change::Notice { text: format!("{by} deleted Night Owls.") }), "{ch:?}");
        assert!(ada.manifest(&m.server_id).is_none());
        assert!(ada.messages_view(&GroupId([2; 32]), 50, None).is_empty(), "nothing kept, as in Discord");
        assert_eq!(ada.deleted_server(&m.server_id).map(|d| d.name.as_str()), Some("Night Owls"));
        assert!(ada.deletions_unfinished().is_empty(), "only the deleting device finishes");

        // Nothing from its groups gets through any more, nor a snapshot
        // bringing it back; its groups are in no list while we're in them.
        let (ch, _) = ada.handle(msg(&aci(1), 6, "late"));
        assert!(ch.is_empty() && ada.messages_view(&GroupId([2; 32]), 50, None).is_empty());
        let (_, cmds) = ada.handle_control(control, &aci(1), ControlEvent::Manifest { manifest: m.clone() }, &[]);
        assert!(cmds.is_empty() && ada.manifest(&m.server_id).is_none());
        let (_, cmds) = ada.handle(BackendEvent::GroupUpdated { info: group(1, &[&aci(1), &aci(2), &aci(3)], &[&aci(1)], crate::planner::CONTROL_MARKER) });
        assert!(cmds.is_empty(), "no sync request for a deleted server's control group: {cmds:?}");
        assert!(!home_groups(&ada).contains(&GroupId([2; 32]).to_base64()), "{:?}", home_groups(&ada));
        assert!(ada.ask_unknown_servers().is_empty());

        // Kept across a restart.
        let mut again = Engine::new(aci(2));
        again.restore(ada.snapshot());
        assert!(again.deleted_server(&m.server_id).is_some() && again.manifest(&m.server_id).is_none());
    }

    /// As the bridge's state was left by its run under its PNI: the server
    /// it made then names that PNI as owner and only member, and Signal
    /// has us (our ACI) alone in its groups.
    #[test]
    fn a_server_made_under_our_pni_goes_without_a_deletion() {
        let (me, pni) = (aci(1), aci(0xf1));
        let mut m = Manifest::new("The Spire", pni.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        let group_ref = serde_json::to_value(GroupRef { id: GroupId([2; 32]), master_key: None }).unwrap();
        m.channels.push_back(serde_json::from_value(serde_json::json!({"id": "general", "group": group_ref, "name": "general", "position": 0})).unwrap());
        let sid = m.server_id.clone();
        let mut old = Engine::new(pni.clone());
        old.publish(m).unwrap();
        let mut e = Engine::new(me.clone());
        e.restore(old.snapshot());
        e.handle(BackendEvent::GroupUpdated { info: group(1, &[&me], &[&me], crate::planner::CONTROL_MARKER) });
        e.handle(BackendEvent::GroupUpdated { info: group(2, &[&me], &[&me], "") });
        assert!(e.manifest(&sid).is_some());
        assert!(e.begin_deleting(&sid).is_err(), "not ours to delete as ourselves");
        assert_eq!(e.begin_dropping_pni_server(&sid, &aci(9)).unwrap_err(), "The Spire wasn't made under our PNI.");
        // Someone asking to join #general: not while they're there.
        let mut asking = group(2, &[&me], &[&me], "");
        asking.requesting.insert(aci(3));
        e.handle(BackendEvent::GroupUpdated { info: asking });
        assert!(e.begin_dropping_pni_server(&sid, &pni).unwrap_err().contains("#general has 1 other"));
        assert!(e.manifest(&sid).is_some());
        e.handle(BackendEvent::GroupUpdated { info: group(2, &[&me], &[&me], "") });

        let ch = e.begin_dropping_pni_server(&sid, &pni).unwrap();
        assert!(!ch.iter().any(|c| matches!(c, Change::Notice { .. })), "{ch:?}");
        assert!(e.manifest(&sid).is_none() && e.servers_view().iter().all(|s| s.id != sid.0));
        assert!(e.deletion_to_send(&sid).is_none(), "nothing goes out");
        assert_eq!(e.deletions_unfinished(), vec![sid.clone()], "its groups are still to leave");
        assert_eq!(e.deleted_server(&sid).map(|d| (d.owner.clone(), d.groups.clone())), Some((pni.clone(), vec![GroupId([1; 32]), GroupId([2; 32])])));
        e.deletion_finished(&sid);
        assert!(e.deletions_unfinished().is_empty());
        assert_eq!(e.begin_dropping_pni_server(&sid, &pni).unwrap_err(), "No server with that id.");
    }

    #[test]
    fn only_the_owner_as_we_know_them_deletes() {
        let (owner, mut ada, m) = pair();
        // Ada, a member, can't make one.
        let mut forged = m.next_version(&aci(2));
        forged.deleted = true;
        let d = crate::delta::diff(&m, &forged);
        ada.handle_control(GroupId([1; 32]), &aci(2), ControlEvent::Delta { delta: d.clone() }, &[]);
        let mut theirs = Engine::new(aci(1));
        theirs.restore(owner.snapshot());
        theirs.handle_control(GroupId([1; 32]), &aci(2), ControlEvent::Delta { delta: d }, &[]);
        assert!(theirs.manifest(&m.server_id).is_some() && theirs.deleted_server(&m.server_id).is_none());
        // Nor in a full snapshot, even as a Signal admin of the control group.
        let mut e = Engine::new(aci(3));
        e.handle(BackendEvent::GroupUpdated { info: group(1, &[&aci(1), &aci(2), &aci(3)], &[&aci(1), &aci(2)], crate::planner::CONTROL_MARKER) });
        e.handle_control(GroupId([1; 32]), &aci(1), ControlEvent::Manifest { manifest: m.clone() }, &[]);
        let mut full = m.next_version(&aci(2));
        full.deleted = true;
        full.parent = None;
        e.handle_control(GroupId([1; 32]), &aci(2), ControlEvent::Manifest { manifest: full }, &[]);
        assert!(e.manifest(&m.server_id).is_some(), "a catch-up snapshot can't delete");
        // A deletion that changes anything else isn't one.
        let mut sneaky = m.next_version(&aci(1));
        sneaky.deleted = true;
        sneaky.name = "Mine now".into();
        assert!(m.validate_update(&sneaky, &aci(1)).is_err());
    }

    #[test]
    fn the_owners_deletion_counts_without_its_parent_and_beats_any_other_edit() {
        let (mut owner, mut ada, m) = pair();
        // The owner's edit Ada never got, then the deletion built on it.
        let mut e1 = owner.begin_edit(&m.server_id).unwrap();
        e1.description = "lost".into();
        owner.publish(e1).unwrap();
        owner.begin_deleting(&m.server_id).unwrap();
        let (control, mark) = owner.deletion_to_send(&m.server_id).unwrap();
        // Meanwhile Ada's own edit, at the same version.
        let mut mine = ada.begin_edit(&m.server_id).unwrap();
        mine.members.get_mut(&aci(2)).unwrap().nickname = Some("ada".into());
        ada.publish(mine).unwrap();
        ada.handle_control(control, &aci(1), ControlEvent::Delta { delta: mark }, &[]);
        assert!(ada.manifest(&m.server_id).is_none() && ada.deleted_server(&m.server_id).is_some());
        // Deleted outranks a later version, either way round.
        let mut later = m.next_version(&aci(1));
        later.version += 10;
        let mut del = m.next_version(&aci(1));
        del.deleted = true;
        assert!(later.supersedes(&del) && !del.supersedes(&later));
    }
}
