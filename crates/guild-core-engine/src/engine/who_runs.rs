//! Who runs sigcord, for the member list. Everyone says hello once, on
//! joining, so a device that wasn't there then never hears it. But only
//! sigcord speaks in a control group, so anything someone says there shows
//! it as well as their hello does.
//!
//! The sender is whoever Signal says sent the message, never a name inside
//! it, so people can only show it of themselves. It counts in the control
//! group of a server they're in.

use super::*;

/// Control groups, and people in each, that we note before we know the
/// server: anyone can send us these, so not without end. Signal's groups
/// hold about a thousand.
const HEARD_GROUPS: usize = 64;
const HEARD_PEOPLE: usize = 1000;

/// What an event says it's about, to hold against where it was said.
struct About {
    server: Option<ServerId>,
    control: Option<GroupId>,
    /// A message in one of the server's channels.
    channel: Option<GroupId>,
}

impl About {
    fn of(ev: &ControlEvent) -> About {
        let (mut server, mut control, mut channel) = (None, None, None);
        match ev {
            ControlEvent::Manifest { manifest } => (server, control) = (Some(&manifest.server_id), Some(manifest.control_group.id)),
            ControlEvent::Delta { delta } => (server, control) = (Some(&delta.server_id), Some(delta.header.control_group.id)),
            ControlEvent::SnapshotRef { server_id, .. }
            | ControlEvent::SyncRequest { server_id, .. }
            | ControlEvent::Hello { server_id, .. }
            | ControlEvent::WebhookHost { server_id, .. }
            | ControlEvent::Persona { server_id, .. } => server = Some(server_id),
            ControlEvent::Reaction { target, .. }
            | ControlEvent::SuperReaction { target, .. }
            | ControlEvent::Buttons { target, .. }
            | ControlEvent::ButtonPress { target, .. } => channel = Some(target.group),
            ControlEvent::Modal { group, .. } => channel = Some(*group),
            ControlEvent::Presence { .. }
            | ControlEvent::ModalSubmit { .. }
            | ControlEvent::HistoryRequest { .. }
            | ControlEvent::HistoryRef { .. }
            | ControlEvent::HistoryReady { .. }
            | ControlEvent::FilesWanted { .. }
            | ControlEvent::FilesAgain { .. } => {}
        }
        // Asking for a server we don't know yet names none.
        About { server: server.filter(|s| !s.0.is_empty()).cloned(), control, channel }
    }
}

impl ServerState {
    /// Whether we'd have heard `who` start sigcord: they joined since this
    /// device has the server. Of the others we can't say they haven't.
    pub(super) fn would_have_heard(&self, who: &Aci) -> bool {
        self.manifest.members.get(who).is_some_and(|m| m.joined_at > self.since)
    }
}

impl Engine {
    /// A save from before `since` was kept doesn't say when we got its
    /// servers.
    pub(super) fn since_from_save(&mut self) {
        for s in self.servers.values_mut().filter(|s| s.since == 0) {
            s.since = now_ms();
            self.state_dirty = true;
        }
    }

    /// A control event `sender` sent in `group`, both as Signal has them.
    pub(super) fn handle_control(&mut self, group: GroupId, sender: &Aci, ev: ControlEvent, attachments: &[Attachment]) -> (Vec<Change>, Vec<Command>) {
        let about = About::of(&ev);
        // Ours come from our other devices. Only a hello counts: we're
        // noted once we've said it, and saying it goes with asking for what
        // this device missed ([`Engine::greet_servers`]).
        let counts = sender != &self.me || matches!(ev, ControlEvent::Hello { .. });
        let (mut changes, cmds) = self.act_on_control(group, sender, ev, attachments);
        // After, as it may have been what told us of the server.
        if counts && !self.of_deleted(&group) && self.is_about(&about, &group) {
            self.hear(group, sender);
        }
        if let Some(server) = self.settle_heard(&group) {
            let change = Change::Members { server: server.0 };
            if !changes.contains(&change) {
                changes.push(change);
            }
        }
        (changes, cmds)
    }

    /// Whether an event said in `group` is about that group's server, as
    /// far as we can tell.
    fn is_about(&self, about: &About, group: &GroupId) -> bool {
        let here = match self.locate(group) {
            Some((_, Some(_))) => return false, // a channel
            Some((s, None)) => Some(&s.manifest.server_id),
            None => None,
        };
        let channel_of = about.channel.and_then(|g| self.server_of_group(&g)).map(|m| &m.server_id);
        about.control.is_none_or(|c| &c == group)
            && about.server.as_ref().is_none_or(|s| here.map_or(!self.servers.contains_key(s), |h| h == s))
            && channel_of.is_none_or(|s| here == Some(s))
    }

    /// Note that `who` runs sigcord, until [`Engine::settle_heard`] can
    /// tell whether it counts.
    fn hear(&mut self, group: GroupId, who: &Aci) {
        let here = self.locate(&group).map(|(s, _)| s);
        if here.is_some_and(|s| s.clients.contains(who)) {
            return;
        }
        // Not in a group we know to be something else. One we don't know
        // yet may turn out to be a control group.
        if here.is_none() && (who == &self.me || self.groups.contains_key(&group) && !self.looks_like_control(&group)) {
            return;
        }
        if !self.heard.contains_key(&group) && self.heard.len() >= HEARD_GROUPS {
            return;
        }
        let people = self.heard.entry(group).or_default();
        if people.len() < HEARD_PEOPLE && people.insert(who.clone()) {
            self.state_dirty = true;
        }
    }

    /// Count those we heard in a server's control group who are in the
    /// server, or in that group by Signal's list. The server, if that
    /// showed anyone new. The rest wait: a hello can overtake the news that
    /// its sender joined.
    pub(super) fn settle_heard(&mut self, group: &GroupId) -> Option<ServerId> {
        let people = self.heard.get(group)?;
        let s = match self.locate(group) {
            Some((s, None)) => s,
            // Not a control group after all.
            here => {
                if here.is_some() || self.groups.contains_key(group) && !self.looks_like_control(group) {
                    self.heard.remove(group);
                    self.state_dirty = true;
                }
                return None;
            }
        };
        let sid = s.manifest.server_id.clone();
        let listed = self.groups.get(group).map(|i| &i.members);
        let (here, wait): (BTreeSet<Aci>, BTreeSet<Aci>) =
            people.iter().cloned().partition(|a| s.manifest.is_member(a) || listed.is_some_and(|l| l.contains(a)));
        if here.is_empty() {
            return None;
        }
        if wait.is_empty() {
            self.heard.remove(group);
        } else {
            self.heard.insert(*group, wait);
        }
        self.state_dirty = true;
        let clients = &mut self.servers.get_mut(&sid)?.clients;
        let before = clients.len();
        clients.extend(here);
        (clients.len() > before).then_some(sid)
    }

    /// Who a save shows running sigcord, for one from before we noted more
    /// than hellos: people whose edit or webhook host we took, checked when
    /// it came. Not us: that's for our own hello.
    pub(super) fn clients_from_save(&mut self) {
        for (sid, s) in &mut self.servers {
            let hosts = self.webhook_hosts.get(sid).into_iter().flat_map(|h| h.keys());
            let seen: Vec<Aci> = std::iter::once(&s.manifest.updated_by)
                .chain(s.audit.iter().map(|r| &r.by))
                .chain(hosts)
                .filter(|a| *a != &self.me && !s.clients.contains(*a))
                .cloned()
                .collect();
            self.state_dirty |= !seen.is_empty();
            s.clients.extend(seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::MemberView;

    const CONTROL: GroupId = GroupId([1; 32]);
    const GENERAL: GroupId = GroupId([2; 32]);

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    // The owner; us; Bo, who syncs; Cy, who doesn't; Di, in nothing.
    fn owner() -> Aci {
        aci(1)
    }
    fn me() -> Aci {
        aci(2)
    }
    fn bo() -> Aci {
        aci(3)
    }
    fn cy() -> Aci {
        aci(4)
    }
    fn di() -> Aci {
        aci(5)
    }

    fn group(id: GroupId, members: &[Aci], description: &str) -> BackendEvent {
        // From JSON, so fields GroupInfo gains later take their defaults.
        let info = serde_json::from_value(serde_json::json!({
            "group": {"id": id}, "title": "Night Owls", "description": description, "members": members, "admins": [owner()],
        }));
        BackendEvent::GroupUpdated { info: info.unwrap() }
    }

    fn control_group(members: &[Aci]) -> BackendEvent {
        group(CONTROL, members, crate::planner::CONTROL_MARKER)
    }

    fn manifest() -> Manifest {
        let mut m = Manifest::new("Night Owls", owner(), GroupRef { id: CONTROL, master_key: None });
        for (who, sync) in [(me(), true), (bo(), true), (cy(), false)] {
            m.members.insert(who, Member { sync, ..Default::default() });
        }
        m.channels.push_back(serde_json::from_value(serde_json::json!({"id": "general", "group": {"id": GENERAL}, "name": "general", "position": 0})).unwrap());
        m.id = crate::delta::genesis_id(&m);
        m
    }

    /// A control event as it comes from Signal: `from` is who Signal says
    /// sent it, and `group` where.
    fn said(e: &mut Engine, group: GroupId, from: &Aci, ev: ControlEvent) -> Vec<Change> {
        let mut changes = vec![];
        for body in control::encode(&ev) {
            let (c, _) = e.handle(BackendEvent::Message {
                group,
                author: from.clone(),
                sent_at: 5,
                body,
                quote: None,
                sticker: None,
                attachments: vec![],
                edit_of: None,
                meta: Default::default(),
            });
            changes.extend(c);
        }
        changes
    }

    fn joined() -> (Engine, Manifest) {
        let m = manifest();
        let mut e = Engine::new(me());
        e.handle(control_group(&[owner(), me(), bo()]));
        said(&mut e, CONTROL, &owner(), ControlEvent::Manifest { manifest: m.clone() });
        assert!(e.manifest(&m.server_id).is_some());
        (e, m)
    }

    fn row(e: &Engine, m: &Manifest, who: &Aci) -> MemberView {
        e.members_view(&m.server_id.0).sections.into_iter().flat_map(|s| s.members).find(|v| v.aci == who.0).unwrap()
    }

    fn hello(m: &Manifest) -> ControlEvent {
        ControlEvent::Hello { server_id: m.server_id.clone(), client: "x".into() }
    }

    fn reaction() -> ControlEvent {
        let target = MessageRef { group: GENERAL, author: owner(), sent_at: 1 };
        ControlEvent::Reaction { target, emoji: control::ReactionEmoji::Custom("owl".into()), add: true }
    }

    fn members_changes(changes: &[Change]) -> usize {
        changes.iter().filter(|c| matches!(c, Change::Members { .. })).count()
    }

    /// Their hello hasn't come: we don't know that they use the Signal app,
    /// so neither line says so. Nor that they haven't started, if they
    /// were there before this device: they may have said hello then.
    #[test]
    fn no_hello_yet_is_not_called_the_signal_app() {
        let (mut e, m) = joined();
        let lines = |e: &Engine| {
            let v = row(e, &m, &bo());
            assert!(!v.uses_client);
            (v.sub_line, v.client_line)
        };
        let both = |s: &str| (s.to_string(), s.to_string());
        assert_eq!(lines(&e), both("Not seen on sigcord yet"));
        // Joined after us.
        let s = e.servers.get_mut(&m.server_id).unwrap();
        s.since -= 10;
        s.manifest.members[&bo()].joined_at = s.since + 1;
        assert_eq!(lines(&e), both("Hasn’t started sigcord yet"));
        // An older save doesn't say when we got the server.
        let mut save = serde_json::to_value(e.snapshot()).unwrap();
        for s in save["servers"].as_object_mut().unwrap().values_mut() {
            assert!(s.as_object_mut().unwrap().remove("since").is_some());
        }
        let mut old = Engine::new(me());
        old.restore(serde_json::from_value(save).unwrap());
        assert_eq!(lines(&old), both("Not seen on sigcord yet"));
        // Not meant to use sigcord here: as before.
        let v = row(&e, &m, &cy());
        assert_eq!((v.sub_line.as_str(), v.client_line.as_str()), ("Signal app", "Uses the regular Signal app"));
        // We're running it, and whoever sent the server is too.
        assert_eq!(row(&e, &m, &me()).sub_line, "sigcord");
        assert_eq!(row(&e, &m, &owner()).sub_line, "sigcord");
    }

    /// We never got the hello, but got something else only sigcord sends.
    #[test]
    fn any_control_event_shows_who_runs_sigcord() {
        let (base, m) = joined();
        let sync = |id: &str| ControlEvent::SyncRequest { server_id: ServerId(id.into()), have_version: 1 };
        let answer = ControlEvent::SnapshotRef { server_id: m.server_id.clone(), version: 1, id: m.id.clone(), size: 1, sha256: String::new() };
        let presence = ControlEvent::Presence { presence: Default::default() };
        // The last: a manager's answer, whose last edit was the owner's.
        // Not taken as an edit, but Bo's app sent it.
        let resent = ControlEvent::Manifest { manifest: m.clone() };
        for ev in [hello(&m), reaction(), sync(&m.server_id.0), sync(""), answer, presence, resent] {
            let mut e = Engine::new(me());
            e.restore(base.snapshot());
            let what = format!("{ev:?}");
            let changes = said(&mut e, CONTROL, &bo(), ev.clone());
            assert_eq!(row(&e, &m, &bo()).sub_line, "sigcord", "{what}");
            assert_eq!(members_changes(&changes), 1, "{what}: {changes:?}");
            if !matches!(ev, ControlEvent::Presence { .. }) {
                assert_eq!(members_changes(&said(&mut e, CONTROL, &bo(), ev)), 0, "{what}: said once");
            }
            let mut again = Engine::new(me());
            again.restore(e.snapshot());
            assert_eq!(row(&again, &m, &bo()).sub_line, "sigcord", "{what}: kept across a restart");
        }
    }

    /// Only whoever Signal says sent it, only in the server's own control
    /// group, only if they're in it, and only about this server.
    #[test]
    fn nobody_can_mark_someone_else() {
        let (mut e, m) = joined();
        // Naming Bo in it marks the sender alone.
        let target = MessageRef { group: GENERAL, author: bo(), sent_at: 1 };
        said(&mut e, CONTROL, &owner(), ControlEvent::Reaction { target, emoji: control::ReactionEmoji::Custom("owl".into()), add: true });
        // In a channel, or another group.
        for g in [GENERAL, GroupId([9; 32])] {
            said(&mut e, g, &bo(), reaction());
            said(&mut e, g, &bo(), hello(&m));
        }
        // About another server.
        said(&mut e, CONTROL, &bo(), ControlEvent::Hello { server_id: ServerId("other".into()), client: "x".into() });
        // The marker alone, or a message that isn't one of ours.
        let text = BackendEvent::Message {
            group: CONTROL,
            author: bo(),
            sent_at: 6,
            body: format!("{}x 1/1 junk", control::PREFIX),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: Default::default(),
        };
        e.handle(text);
        assert!(!row(&e, &m, &bo()).uses_client);
        // Someone in neither the server nor its control group.
        assert_eq!(members_changes(&said(&mut e, CONTROL, &di(), hello(&m))), 0);
        assert!(!e.servers[&m.server_id].clients.contains(&di()));
    }

    /// Hellos that come before the server does count once it's here, also
    /// if we restarted in between.
    #[test]
    fn a_hello_before_the_server_counts() {
        for (group_first, restart) in [(true, false), (true, true), (false, false)] {
            let m = manifest();
            let mut e = Engine::new(me());
            let info = control_group(&[owner(), me(), bo()]);
            if group_first {
                e.handle(info.clone());
            }
            said(&mut e, CONTROL, &bo(), hello(&m));
            said(&mut e, CONTROL, &di(), hello(&m));
            e.handle(info);
            if restart {
                let snap = serde_json::to_string(&e.snapshot()).unwrap();
                e = Engine::new(me());
                e.restore(serde_json::from_str(&snap).unwrap());
            }
            let changes = said(&mut e, CONTROL, &owner(), ControlEvent::Manifest { manifest: m.clone() });
            assert_eq!(members_changes(&changes), 1);
            assert_eq!(row(&e, &m, &bo()).sub_line, "sigcord", "group first: {group_first}, restart: {restart}");
            assert!(!e.servers[&m.server_id].clients.contains(&di()), "not in it");
        }
    }

    /// A newcomer's hello can overtake the news that they're in.
    #[test]
    fn a_hello_before_we_know_they_joined_counts() {
        let (mut e, m) = joined();
        said(&mut e, CONTROL, &di(), hello(&m));
        assert!(!e.servers[&m.server_id].clients.contains(&di()));
        let (changes, _) = e.handle(control_group(&[owner(), me(), bo(), di()]));
        assert_eq!(members_changes(&changes), 1);
        assert!(e.servers[&m.server_id].clients.contains(&di()));
    }

    /// Another device of ours says things there too. That isn't this
    /// device's hello, which also asks for what this device missed.
    #[test]
    fn our_other_device_doesnt_stand_in_for_our_hello() {
        let (mut e, m) = joined();
        e.servers.get_mut(&m.server_id).unwrap().clients.clear();
        said(&mut e, CONTROL, &me(), reaction());
        assert!(!e.greet_servers().is_empty());
        assert_eq!(row(&e, &m, &me()).sub_line, "sigcord");
    }

    /// A save from before any of this: whoever edited the server or hosts
    /// webhooks for it was checked then, so a restart alone shows them.
    #[test]
    fn a_save_already_shows_who_edited() {
        let (e, m) = joined();
        let mut snap = e.snapshot();
        snap.servers.get_mut(&m.server_id).unwrap().clients.clear();
        snap.webhook_hosts.entry(m.server_id.clone()).or_default().insert(bo(), "https://example.org".into());
        let mut again = Engine::new(me());
        again.restore(snap);
        for who in [owner(), bo()] {
            assert!(row(&again, &m, &who).uses_client, "{who:?}");
        }
        assert!(!row(&again, &m, &cy()).uses_client);
        assert!(!again.greet_servers().is_empty(), "our own hello is still due");
    }
}
