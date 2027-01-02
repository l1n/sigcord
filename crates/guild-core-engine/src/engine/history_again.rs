//! Asking again for channels' history that never came. An answer can get
//! lost: whoever answers is out of room on Signal's servers, or its app is
//! closed while the file goes up. Nobody says so, nor that there's nothing
//! to share, so we ask a few times and then leave it, until someone opens
//! the channel and finds it empty. And asking at different times, when
//! everyone hears at once that there is some.

use super::*;

/// How often to ask again, each wait twice the one before.
const TRIES: u32 = 3;
/// An empty channel that's opened is asked for once in so many first waits
/// (an hour), when we're done asking by ourselves.
const OPENED: u64 = 6;
/// Who lets us into several channels does so one after the other: we ask for
/// them together once no other has come for so long, or the first has waited
/// for as long as the next.
const LET_IN: u64 = 5_000;
const LET_IN_MOST: u64 = 30_000;

/// Channels of one server that we were let into one after the other: since
/// when, and the last when.
pub(super) struct LetIn {
    server: ServerId,
    first: u64,
    last: u64,
    groups: Vec<GroupId>,
}

impl Engine {
    /// The first wait before asking again, longer than an answer may take
    /// (guild-signalcli's `uploads/room.rs` lets one wait just under ten
    /// minutes for room); and within how long everyone told at once asks.
    pub fn set_history_waits(&mut self, retry: std::time::Duration, spread: std::time::Duration) {
        (self.history_retry, self.history_spread) = (retry.as_millis() as u64, spread.as_millis() as u64);
    }

    /// There's history in these channels of one server, and everyone in them
    /// has just heard so. Each answer is a file of its own, as it's sealed
    /// for who asked, so we ask at some time within the next minute; at once
    /// if the chat we have open is among them, and has none of it.
    ///
    /// Where we have a page of messages since, the latest would be nothing
    /// new: what's before those is asked for when the channel is opened
    /// ([`Engine::history_for_opened`]).
    pub(super) fn ask_history_soon(&mut self, groups: Vec<GroupId>) -> Vec<Command> {
        self.history_soon.retain_mut(|(_, l)| {
            l.retain(|g| !groups.contains(g));
            !l.is_empty()
        });
        let open = self.history_opened.filter(|g| groups.contains(g));
        let (since, groups): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| self.a_page_since(g));
        if let Some(g) = open.filter(|g| since.contains(g)) {
            return self.ask_above(&g).into_iter().chain(self.ask_history_within(groups, false)).collect();
        }
        let now = open.is_some_and(|g| self.nothing_in(&g) || self.lacks_past(&g));
        self.ask_history_within(groups, now).into_iter().collect()
    }

    fn ask_history_within(&mut self, groups: Vec<GroupId>, now: bool) -> Option<Command> {
        if groups.is_empty() {
            return None;
        }
        if self.history_spread == 0 || now {
            return self.ask_history(groups);
        }
        let at = self.wall() + (uuid::Uuid::new_v4().as_u128() % self.history_spread as u128) as u64;
        self.history_soon.push((at, groups));
        None
    }

    /// We were let into this channel: its past is asked for with that of the
    /// others that we're being let into.
    pub(super) fn let_into(&mut self, g: GroupId) -> Option<Command> {
        self.past_unknown(&g);
        if self.history_spread == 0 || self.history_opened == Some(g) {
            return self.ask_history(vec![g]);
        }
        let now = self.wall();
        let server = self.locate(&g)?.0.manifest.server_id.clone();
        match self.history_let_in.iter_mut().find(|l| l.server == server) {
            Some(l) => {
                l.last = now;
                l.groups.retain(|x| *x != g);
                l.groups.push(g);
            }
            None => self.history_let_in.push(LetIn { server, first: now, last: now, groups: vec![g] }),
        }
        None
    }

    /// We're to ask for this channel's latest messages in a while.
    pub(super) fn history_waits_for(&self, g: &GroupId) -> bool {
        self.history_soon.iter().any(|(_, l)| l.contains(g)) || self.history_let_in.iter().any(|l| l.groups.contains(g))
    }

    /// The channels we're to ask for with this one, in a while: no more.
    fn take_waiting(&mut self, g: &GroupId) -> Option<Vec<GroupId>> {
        if let Some(i) = self.history_soon.iter().position(|(_, l)| l.contains(g)) {
            return Some(self.history_soon.remove(i).1);
        }
        let i = self.history_let_in.iter().position(|l| l.groups.contains(g))?;
        Some(self.history_let_in.remove(i).groups)
    }

    fn nothing_in(&mut self, g: &GroupId) -> bool {
        self.prepare_view(g, 1, None);
        self.messages.get(g).is_none_or(|l| l.is_empty())
    }

    /// We asked for these channels' latest messages.
    pub(super) fn history_awaited(&mut self, groups: &[GroupId]) {
        for g in groups {
            if self.others_keep(g) {
                self.history_awaited.entry(*g).or_insert(0);
            }
        }
    }

    /// Whether anyone but us may share this channel's history: else asking
    /// again would only tell the whole server that we did.
    pub(super) fn others_keep(&self, g: &GroupId) -> bool {
        matches!(self.locate(g), Some((s, Some(_))) if s.manifest.owner != self.me) || self.groups.get(g).is_some_and(|i| i.admins.iter().any(|a| *a != self.me))
    }

    /// Time to ask for what we were told of ([`Engine::ask_history_soon`]),
    /// and again for what hasn't come: one request a server, with its other
    /// channels that have waited as long as the first wait.
    pub fn ask_history_due(&mut self) -> Vec<Command> {
        // Offline it would only use up the tries.
        if !self.connected || (self.history_awaited.is_empty() && self.history_soon.is_empty() && self.history_let_in.is_empty()) {
            return vec![];
        }
        let now = self.wall();
        let (in_all, more): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.history_let_in).into_iter().partition(|l| now >= l.last + LET_IN || now >= l.first + LET_IN_MOST);
        self.history_let_in = more;
        let (told, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.history_soon).into_iter().partition(|(at, _)| *at <= now);
        self.history_soon = later;
        let due_now = told.into_iter().map(|(_, groups)| groups).chain(in_all.into_iter().map(|l| l.groups));
        let mut cmds: Vec<Command> = due_now.collect::<Vec<_>>().into_iter().filter_map(|groups| self.ask_history(groups)).collect();
        let asked = |e: &Engine, g: &GroupId, wait: u64| e.history_last_ask.get(g).is_none_or(|t| now >= t + wait);
        let mut due: BTreeMap<ServerId, Vec<GroupId>> = BTreeMap::new();
        let mut late: BTreeSet<ServerId> = BTreeSet::new();
        let waiting: Vec<(GroupId, u32)> = self.history_awaited.iter().map(|(g, n)| (*g, *n)).collect();
        for (g, n) in waiting {
            let sid = match self.locate(&g) {
                Some((s, Some(_))) if self.groups.get(&g).is_some_and(|i| i.members.contains(&self.me)) => s.manifest.server_id.clone(),
                // Gone, or we are.
                _ => {
                    self.history_awaited.remove(&g);
                    continue;
                }
            };
            if asked(self, &g, self.history_retry << n) {
                late.insert(sid.clone());
            }
            if asked(self, &g, self.history_retry) {
                due.entry(sid).or_default().push(g);
            }
        }
        due.retain(|sid, _| late.contains(sid));
        for (sid, groups) in due {
            tracing::info!("no history came for {} channels of {}: asking again", groups.len(), sid.0);
            for g in &groups {
                let n = self.history_awaited.entry(*g).or_insert(0);
                *n += 1;
                if *n == TRIES {
                    self.history_awaited.remove(g);
                }
            }
            cmds.extend(self.ask_history_now(groups));
        }
        cmds
    }

    /// A channel was opened: with nothing in it, ask for what there was, and
    /// so in a bridged one with only what came since. What we were to ask
    /// for soon, with the channels it came with.
    pub fn history_for_opened(&mut self, g: &GroupId) -> Option<Command> {
        self.history_opened = Some(*g);
        if !matches!(self.locate(g), Some((_, Some(_)))) || !self.others_keep(g) || !self.groups.get(g).is_some_and(|i| i.members.contains(&self.me)) {
            return None;
        }
        let awaited = self.history_awaited.contains_key(g);
        let wait = self.history_retry * if awaited { 1 } else { OPENED };
        let now = self.wall();
        let asked = self.history_last_ask.get(g).is_some_and(|t| now < t + wait);
        if !self.nothing_in(g) {
            if !self.lacks_past(g) || (awaited && asked) {
                return None;
            }
            if !self.history_waits_for(g) {
                return self.ask_above(g);
            }
        } else if asked {
            return None;
        }
        if let Some(groups) = self.take_waiting(g) {
            if !self.connected {
                self.history_soon.push((now, groups));
                return None;
            }
            return self.ask_history(groups);
        }
        if !self.connected {
            self.history_soon.push((now, vec![*g]));
            return None;
        }
        self.ask_history_now(vec![*g])
    }

    fn ask_history_now(&mut self, groups: Vec<GroupId>) -> Option<Command> {
        let now = self.wall();
        for g in &groups {
            self.history_last_ask.insert(*g, now);
        }
        self.ask_history_before(groups, u64::MAX)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub const MIN: u64 = 60_000;

    pub fn aci(w: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-00000000000{w}"))
    }

    /// We're in a server of `owner`'s with two channels, and have just
    /// learned it, which asks for them.
    pub fn joined(owner: u8) -> (Engine, [GroupId; 2]) {
        let (me, owner, control) = (aci(1), aci(owner), GroupId([9; 32]));
        let chans = [GroupId([10; 32]), GroupId([11; 32])];
        let mut m = Manifest::new("Owls", owner.clone(), GroupRef { id: control, master_key: None });
        m.members.insert(me.clone(), crate::manifest::Member { sync: true, ..Default::default() });
        for (i, g) in chans.iter().enumerate() {
            m.channels.push_back(serde_json::from_value(serde_json::json!({"id": format!("c{i}"), "group": {"id": g}, "name": format!("c{i}"), "position": i})).unwrap());
        }
        let mut e = Engine::new(me.clone());
        e.set_history_waits(std::time::Duration::from_millis(10 * MIN), std::time::Duration::from_millis(MIN));
        e.handle_control(control, &owner, ControlEvent::Manifest { manifest: m.clone() }, &[]);
        for (g, description) in [(control, crate::planner::control_description(&m)), (chans[0], String::new()), (chans[1], String::new())] {
            let info = serde_json::from_value(serde_json::json!({"group": {"id": g}, "title": "Owls", "description": description, "members": [me, owner], "admins": [owner]})).unwrap();
            assert_eq!(asked(&e.handle(BackendEvent::GroupUpdated { info }).1), []);
            // One after the other.
            e.clock = e.wall() + LET_IN - 1000;
            assert!(e.ask_history_due().is_empty(), "another may come");
        }
        e.clock = e.wall() + 1000;
        let cmds = e.ask_history_due();
        assert_eq!((cmds.len(), asked(&cmds)), (1, chans.to_vec()), "one request for both: {cmds:?}");
        assert!(asked(&e.greet_servers()).is_empty());
        (e, chans)
    }

    /// The channels these ask for.
    pub fn asked(cmds: &[Command]) -> Vec<GroupId> {
        let ask = |c: &Command| match c {
            Command::SendControl { event: ControlEvent::HistoryRequest { groups, .. }, .. } => groups.clone(),
            _ => vec![],
        };
        cmds.iter().flat_map(ask).collect()
    }

    pub fn pass(e: &mut Engine, mins: u64) {
        e.clock = e.wall() + mins * MIN;
    }

    fn comes(e: &mut Engine, g: GroupId) {
        let old = crate::history::HistoryItem { author: aci(2), sent_at: 5, body: "old".into(), ..Default::default() };
        assert!(!e.history_arrived(g, &aci(2), vec![old]).is_empty());
    }

    /// Ten minutes after, 20 after that, and 40: one request for both
    /// channels each time, and then no more.
    #[test]
    fn what_never_comes_is_asked_for_three_times() {
        let (mut e, _) = joined(2);
        for wait in [10, 20, 40] {
            pass(&mut e, wait - 1);
            assert!(e.ask_history_due().is_empty(), "not yet after {} minutes", wait - 1);
            pass(&mut e, 1);
            let cmds = e.ask_history_due();
            assert_eq!((cmds.len(), asked(&cmds).len()), (1, 2), "{cmds:?}");
            assert!(e.ask_history_due().is_empty());
        }
        pass(&mut e, 10_000);
        assert!(e.ask_history_due().is_empty(), "that's enough");
    }

    /// What has come isn't asked for again, nor a channel we're no longer in.
    #[test]
    fn what_came_is_left_alone() {
        let (mut e, [a, b]) = joined(2);
        comes(&mut e, a);
        pass(&mut e, 10);
        assert_eq!(asked(&e.ask_history_due()), [b]);
        e.groups.get_mut(&b).unwrap().members.remove(&aci(1));
        pass(&mut e, 20);
        assert!(e.ask_history_due().is_empty());
    }

    /// An empty channel that's opened is asked for, once we'd have had an
    /// answer, and once an hour when we've stopped. One with messages isn't.
    #[test]
    fn an_empty_channel_asks_when_its_opened() {
        let (mut e, [a, b]) = joined(2);
        assert!(e.history_for_opened(&a).is_none(), "an answer may be on its way");
        pass(&mut e, 10);
        assert_eq!(asked(e.history_for_opened(&a).as_slice()), [a]);
        assert!(e.history_for_opened(&a).is_none());
        for _ in 0..3 {
            pass(&mut e, 40);
            e.ask_history_due();
        }
        pass(&mut e, 59);
        assert!(e.history_for_opened(&a).is_none());
        pass(&mut e, 1);
        assert_eq!(asked(e.history_for_opened(&a).as_slice()), [a]);
        comes(&mut e, b);
        assert!(e.history_for_opened(&b).is_none(), "it isn't empty");
        assert!(e.history_for_opened(&GroupId([9; 32])).is_none(), "nor the control group");
    }

    /// Offline nothing is asked and no try is used up. Back online, what was
    /// due goes, and the empty channel that was opened meanwhile.
    #[test]
    fn nobody_asks_offline() {
        let (mut e, chans) = joined(2);
        e.handle(BackendEvent::Connection { connected: false });
        pass(&mut e, 600);
        assert!(e.ask_history_due().is_empty());
        e.handle(BackendEvent::Connection { connected: true });
        for wait in [0, 20, 40] {
            pass(&mut e, wait);
            assert_eq!(asked(&e.ask_history_due()).len(), 2, "all three are left");
        }
        e.handle(BackendEvent::Connection { connected: false });
        pass(&mut e, 600);
        for _ in 0..2 {
            assert!(e.history_for_opened(&chans[0]).is_none() && e.ask_history_due().is_empty());
        }
        e.handle(BackendEvent::Connection { connected: true });
        assert_eq!(asked(&e.ask_history_due()), [chans[0]]);
        assert!(e.ask_history_due().is_empty(), "once");
    }

    /// Everyone hears at once that there's history, and each asks at a time
    /// of its own within a minute, for all of it together.
    #[test]
    fn who_is_told_together_asks_apart() {
        let mut waits = BTreeSet::new();
        for _ in 0..20 {
            let (mut e, chans) = joined(2);
            let told = e.wall();
            assert!(e.history_ready(GroupId([9; 32]), &aci(2), chans.to_vec()).is_empty());
            let wait = (0..=60).find(|s| {
                e.clock = told + s * 1000;
                let cmds = e.ask_history_due();
                assert!(cmds.is_empty() || asked(&cmds) == chans, "{cmds:?}");
                !cmds.is_empty()
            });
            waits.insert(wait.expect("within a minute"));
            pass(&mut e, 9);
            assert!(e.ask_history_due().is_empty(), "once");
        }
        assert!(waits.len() > 5, "{waits:?}");
    }

    /// Nobody waits who looks at an empty channel: not as it's told of, nor
    /// when it's opened after. All it came with is asked for along with it.
    #[test]
    fn who_looks_at_it_asks_at_once() {
        let (mut e, chans) = joined(2);
        e.history_for_opened(&chans[1]);
        assert_eq!(asked(&e.history_ready(GroupId([9; 32]), &aci(2), chans.to_vec())), chans);

        let (mut e, chans) = joined(2);
        assert!(e.history_ready(GroupId([9; 32]), &aci(2), chans.to_vec()).is_empty());
        assert_eq!(asked(e.history_for_opened(&chans[0]).as_slice()), chans);
        pass(&mut e, 2);
        assert!(e.ask_history_due().is_empty(), "not twice");

        let (mut e, chans) = joined(2);
        comes(&mut e, chans[0]);
        e.history_for_opened(&chans[0]);
        assert!(e.history_ready(GroupId([9; 32]), &aci(2), chans.to_vec()).is_empty(), "there's something to look at");
    }

    /// A server of our own, which nobody else could answer for (a bridge
    /// that makes its channels, say): it asks once, as always.
    #[test]
    fn nobody_is_asked_again_for_what_only_we_have() {
        let (mut e, [a, _]) = joined(1);
        pass(&mut e, 100);
        assert!(e.ask_history_due().is_empty() && e.history_for_opened(&a).is_none());
    }
}
