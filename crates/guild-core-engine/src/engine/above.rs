//! What's above the oldest message here of a channel: more of its past, that
//! someone else may have, or its beginning. Decided here for every app, which
//! shows the beginning only once it's known, and asks for more by
//! [`Engine::ask_above`] (see docs/design/history-for-new-members.md, What's
//! above).

use super::*;
use crate::above::Above;
use crate::history::{ChannelHistory, MAX_ITEMS};

/// Any page of a channel's is asked for at most so often.
const PAGES_APART: u64 = 10_000;
/// How often the wait before the same page is asked for again doubles: from
/// ten minutes to most of a day.
const DOUBLED: u32 = 7;
/// An answer normally comes within seconds: whoever reads up while a
/// channel's latest messages are still to come waits for them so long.
const LATEST_FIRST: u64 = 60_000;

/// Channels' history that we've asked for, a page of each: those nobody has
/// answered for yet, and what opens the answer.
pub(super) struct Request {
    pub left: BTreeSet<GroupId>,
    pub secret: [u8; 32],
    pub at: u64,
    pub page: Page,
}

/// The latest messages from before `before` (`u64::MAX`: of all), and how
/// many at most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub before: u64,
    pub most: usize,
}

/// The page before this time was asked for, when last, and how often: not
/// yet, where the page after it came as a short one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Asked {
    before: u64,
    at: u64,
    tries: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AboveState {
    /// Channels that are here from their beginning: the bridge that has
    /// their past said so.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    starts: BTreeSet<GroupId>,
    /// Kept, so that what nobody has isn't asked for after every start.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    asked: BTreeMap<GroupId, Asked>,
    /// Bridged channels: back to when the bridge's pages have come, one
    /// after the other.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    reach: BTreeMap<GroupId, u64>,
    /// And since when everything comes as it's sent: since we were let in,
    /// or the first post of the bridge's that came so. What we have from
    /// before may have gaps.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    live: BTreeMap<GroupId, u64>,
    /// Until when the apps show that we've asked.
    #[serde(skip)]
    shown: BTreeMap<GroupId, u64>,
    /// Who reads up a page sooner than the next may be asked for: it's
    /// asked for then.
    #[serde(skip)]
    wanted: BTreeMap<GroupId, u64>,
}

/// Why there may be more than we have.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// It's bridged, by someone else: the bridge has copied its past, or may
    /// have.
    Bridged,
    /// Its oldest message here, from then, came as shared history, a page at
    /// a time.
    Shared(u64),
}

impl Engine {
    /// Of this chat's messages, wherever they are, when the first is from
    /// that `want` is true of; `who`: that they wrote.
    fn first_message(&self, g: &GroupId, who: Option<&Aci>, want: fn(&StoredMessage) -> bool) -> Option<StoredMessage> {
        let gone = |m: &StoredMessage| self.removed.contains(&MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
        let kept = self.store.as_ref().and_then(|s| s.first(g, who, &|m| want(m) && !gone(m)));
        let here = self.messages.get(g).into_iter().chain(self.pending.get(g)).flatten();
        here.filter(|m| who.is_none_or(|w| &m.author == w) && want(m)).cloned().chain(kept).min_by_key(|m| m.sent_at)
    }

    /// Why there may be more of this channel than we have; None: there
    /// isn't, or nobody would give it to us.
    fn past_elsewhere(&self, g: &GroupId) -> Option<Why> {
        let (s, Some(c)) = self.locate(g)? else { return None };
        let m = &s.manifest;
        let in_it = |g: &GroupId| self.groups.get(g).is_some_and(|i| i.members.contains(&self.me));
        let syncs = m.members.get(&self.me).is_some_and(|x| x.sync) && in_it(&m.control_group.id) && in_it(g);
        if !syncs || !self.others_keep(g) || self.above.starts.contains(g) {
            return None;
        }
        match self.bridge_carrying(m, c) {
            Some(b) => (b.host != self.me).then_some(Why::Bridged),
            None => self.first_message(g, None, |_| true).filter(|m| m.imported.is_some()).map(|m| Why::Shared(m.sent_at)),
        }
    }

    /// Before when the next page is, as far as we've worked that out. Of a
    /// bridged channel all its latest messages, until we have a page or a
    /// post of the bridge's.
    fn next_page(&self, g: &GroupId, why: Why) -> u64 {
        match why {
            Why::Shared(oldest) => oldest,
            Why::Bridged => self.above.reach.get(g).or(self.above.live.get(g)).copied().unwrap_or(u64::MAX),
        }
    }

    /// Since when we have everything of a bridged channel. Not seen being let
    /// in: since the bridge's first post that came as it was sent.
    fn bridge_heard_from(&mut self, g: &GroupId) -> Option<u64> {
        if let Some(at) = self.above.live.get(g) {
            return Some(*at);
        }
        let (s, Some(c)) = self.locate(g)? else { return None };
        let host = self.bridge_carrying(&s.manifest, c)?.host.clone();
        let at = self.first_message(g, Some(&host), |m| m.imported.is_none())?.sent_at;
        self.above.live.insert(*g, at);
        self.state_dirty = true;
        Some(at)
    }

    /// For how long what we've asked for may still come. A bridge's answer
    /// waits for room on Signal's servers, just under the first wait at
    /// most, and a new one says when there's nothing (`HistoryRef::all`).
    fn may_come(&self, why: Why) -> u64 {
        match why {
            Why::Bridged => self.history_retry,
            Why::Shared(_) => crate::limits::HISTORY_WAIT_SECS * 1000,
        }
    }

    /// What's above the oldest message we have of this channel. Nothing
    /// changes by asking this.
    pub fn above(&self, g: &GroupId) -> Above {
        let Some(why) = self.past_elsewhere(g) else { return Above::Start };
        let now = self.wall();
        let asked = self.above.asked.get(g).filter(|a| a.before == self.next_page(g, why));
        match asked {
            _ if (self.above.wanted.contains_key(g) && self.connected) || self.latest_may_come(g, why, self.history_retry) => Above::Asking,
            Some(a) if now < a.at + self.may_come(why) => Above::Asking,
            // Nobody says that they have nothing older, but for a bridge:
            // they sent less than a page, or nothing at all.
            Some(_) if why != Why::Bridged => Above::All,
            _ => Above::More,
        }
    }

    /// We're to ask for a bridged channel's latest messages, or asked less
    /// than `wait` ago and they haven't come (history_again.rs): they say
    /// where the next page is.
    fn latest_may_come(&self, g: &GroupId, why: Why, wait: u64) -> bool {
        if why != Why::Bridged || self.above.reach.contains_key(g) {
            return false;
        }
        self.history_waits_for(g) || (self.history_awaited.contains_key(g) && self.history_last_ask.get(g).is_some_and(|t| self.wall() < t + wait))
    }

    /// Ask for the page before what we have, if there may be one: the same
    /// page after ten minutes, then twenty and so on, and any page at most
    /// every ten seconds.
    pub fn ask_above(&mut self, g: &GroupId) -> Option<Command> {
        let why = self.past_elsewhere(g)?;
        if why == Why::Bridged {
            self.bridge_heard_from(g);
        }
        let before = self.next_page(g, why);
        let now = self.wall();
        let was = self.above.asked.get(g).copied();
        let same = was.filter(|a| a.before == before);
        if self.latest_may_come(g, why, LATEST_FIRST.min(self.history_retry)) || same.is_some_and(|a| a.tries > 0 && now < a.at + (self.history_retry << (a.tries - 1).min(DOUBLED))) {
            return None;
        }
        let next = was.map_or(now, |a| a.at + PAGES_APART.min(self.history_retry));
        // Offline it would only count as a try.
        if now < next || !self.connected {
            self.above.wanted.insert(*g, next);
            return None;
        }
        let cmd = self.ask_history_before(vec![*g], before)?;
        self.above.wanted.remove(g);
        self.above.asked.insert(*g, Asked { before, at: now, tries: same.map_or(1, |a| a.tries.saturating_add(1)) });
        self.above.shown.insert(*g, now + self.may_come(why));
        self.state_dirty = true;
        Some(cmd)
    }

    /// Time to ask for the next page of who has read up so far, or was
    /// offline.
    pub fn ask_above_due(&mut self) -> Vec<Command> {
        if !self.connected {
            return vec![];
        }
        let now = self.wall();
        let (due, later): (BTreeMap<_, _>, _) = std::mem::take(&mut self.above.wanted).into_iter().partition(|(_, at)| now >= *at);
        self.above.wanted = later;
        due.keys().filter_map(|g| self.ask_above(g)).collect()
    }

    /// A bridge has this channel's past, or may have, and none of it has come
    /// here: only what was said since. (Not with a limit to what's kept,
    /// which would only erase it again.)
    pub(super) fn lacks_past(&self, g: &GroupId) -> bool {
        self.past_elsewhere(g) == Some(Why::Bridged) && !self.above.reach.contains_key(g) && !self.data.limits.any()
    }

    /// We have a page of messages of our own since: its latest would be
    /// nothing new.
    pub(super) fn a_page_since(&mut self, g: &GroupId) -> bool {
        self.prepare_view(g, MAX_ITEMS, None);
        self.messages.get(g).is_some_and(|l| l.len() >= MAX_ITEMS && l.iter().rev().take(MAX_ITEMS).all(|m| m.imported.is_none()))
    }

    /// We were just let into this channel, maybe not for the first time: what
    /// was said before may not be here. (A minute more, for clocks differ.)
    pub(super) fn past_unknown(&mut self, g: &GroupId) {
        self.past_grew(g);
        self.above.live.insert(*g, self.wall() + 60_000);
        self.state_dirty = true;
    }

    /// There's more above than was known: all of it may be asked for.
    pub(super) fn past_grew(&mut self, g: &GroupId) {
        let a = &mut self.above;
        let known = a.starts.remove(g) | a.asked.remove(g).is_some() | a.reach.remove(g).is_some();
        a.shown.remove(g);
        a.wanted.remove(g);
        self.state_dirty |= known;
    }

    pub(super) fn above_forgotten(&mut self, g: &GroupId) {
        self.past_grew(g);
        self.above.live.remove(g);
    }

    /// Whether we've heard from everyone who'd have this channel's past once
    /// `who` has answered: of one that's bridged the bridge has it.
    pub(super) fn heard_all(&self, who: &Aci, g: &GroupId) -> bool {
        match self.locate(g) {
            Some((s, Some(c))) => self.bridge_carrying(&s.manifest, c).is_none_or(|b| &b.host == who || b.host == self.me),
            _ => true,
        }
    }

    /// The answer of `from` to what we asked for, `page` of these of our
    /// channels, and those whose beginning is in it.
    pub fn answer_came(&mut self, from: &Aci, page: Page, chans: Vec<ChannelHistory>, all: &[GroupId]) -> Vec<Change> {
        let mut changes = vec![];
        for h in chans {
            let g = h.group;
            let posts: Vec<(Aci, u64)> = h.items.iter().map(|i| (i.author.clone(), i.sent_at)).collect();
            // First, for a bridge that doesn't say what it carries is known
            // by its posts.
            changes.extend(self.history_arrived(g, from, h.items));
            let host = match self.locate(&g) {
                Some((s, Some(c))) => self.bridge_carrying(&s.manifest, c).map(|b| b.host.clone()),
                _ => continue,
            };
            if host.is_none() && posts.len() < page.most {
                if let Some(Why::Shared(before)) = self.past_elsewhere(&g) {
                    self.above.asked.insert(g, Asked { before, at: 0, tries: 0 });
                    self.state_dirty = true;
                }
            }
            // Anyone else's answer has gaps from before the bridge came, and
            // it has come when it first says something.
            let first = posts.iter().filter(|(who, _)| host.as_ref().is_some_and(|b| from == b || who == b)).map(|(_, at)| *at).min();
            if all.contains(&g) && self.carries(from, &g) {
                changes.extend(self.starts_here(g));
            } else if let Some(first) = first {
                let here = self.bridge_heard_from(&g).unwrap_or(u64::MAX);
                if page.before == u64::MAX || page.before == self.next_page(&g, Why::Bridged) {
                    let reach = self.above.reach.entry(g).or_insert(here);
                    *reach = first.min(*reach);
                    self.above.shown.remove(&g);
                    self.state_dirty = true;
                    changes.push(Change::Messages { group: g });
                }
            }
        }
        changes
    }

    /// The one who knows says there's nothing above what we have by now.
    pub(super) fn starts_here(&mut self, g: GroupId) -> Vec<Change> {
        self.history_awaited.remove(&g);
        self.past_grew(&g);
        if self.locate(&g).is_none() || !self.above.starts.insert(g) {
            return vec![];
        }
        self.state_dirty = true;
        vec![Change::Messages { group: g }]
    }

    /// Our answer to a request, and of which channels nothing's older than
    /// what's in it (or than `before`, where it has nothing of them). None of
    /// what someone else has answered meanwhile, but for what the bridge that
    /// did can't have: posts from before it came.
    pub fn history_answer(&mut self, id: &str, groups: Vec<GroupId>, before: u64) -> (Vec<ChannelHistory>, Vec<GroupId>) {
        let mut ours = vec![];
        for g in groups {
            let before = match self.history_answered.insert((id.to_string(), g), false) {
                None => before,
                Some(false) => continue,
                Some(true) => match self.bridge_heard_from(&g) {
                    Some(at) if before == u64::MAX || before <= at => before.min(at),
                    _ => continue,
                },
            };
            ours.push((g, before));
        }
        let per = crate::history::per_channel(ours.len());
        let mut chans: Vec<_> = ours.iter().map(|(g, before)| ChannelHistory { group: *g, items: self.history_items(g, *before, per) }).collect();
        crate::history::fit(&mut chans);
        let firsts: Vec<_> = chans.iter().map(|h| (h.group, h.items.first().map_or(before, |i| i.sent_at))).collect();
        let all = firsts.into_iter().filter(|(g, first)| self.nothing_before(g, *first)).map(|(g, _)| g).collect();
        chans.retain(|h| !h.items.is_empty());
        (chans, all)
    }

    /// As the bridge that has this channel's past: there's nothing to share
    /// of it from before `before`, nor anything that we hold back.
    fn nothing_before(&mut self, g: &GroupId, before: u64) -> bool {
        if !self.carries(&self.me, g) || self.bridge.holds.contains_key(g) || !self.history_items(g, before, MAX_ITEMS).is_empty() {
            return false;
        }
        // In a channel that was there before us others may have more, from
        // before we came: but not from before anyone was in the server.
        let server = self.locate(g).map(|(s, _)| &s.manifest);
        let first = server.and_then(|m| m.members.values().map(|x| x.joined_at).filter(|t| *t > 0).min());
        if self.bridge.theirs.contains(g) && first.is_none_or(|t| before >= t) {
            return false;
        }
        // Looked at to the end, past what isn't shared.
        self.store.is_none() || self.complete.contains(g)
    }

    /// Chats where what we asked for didn't come in time: the apps show
    /// that we did until then.
    pub fn above_news(&mut self) -> Vec<Change> {
        let now = self.wall();
        let over: Vec<GroupId> = self.above.shown.iter().filter(|(_, until)| now >= **until).map(|(g, _)| *g).collect();
        over.into_iter()
            .map(|g| {
                self.above.shown.remove(&g);
                Change::Messages { group: g }
            })
            .collect()
    }

    /// After a start: an answer to what the last run asked can't be opened
    /// any more, so a page that might still have come is asked for anew.
    pub(super) fn above_restored(&mut self) {
        let now = self.wall();
        let may_come = self.history_retry;
        self.above.asked.retain(|_, a| now >= a.at + may_come);
    }
}

#[cfg(test)]
mod tests {
    use super::super::history_again::tests::{aci, asked, joined, pass, MIN};
    use super::*;
    use crate::history::HistoryItem;

    const CONTROL: GroupId = GroupId([9; 32]);

    fn by(who: u8, at: u64) -> HistoryItem {
        HistoryItem { author: aci(who), sent_at: at, body: "hi".into(), ..Default::default() }
    }

    fn live(e: &mut Engine, g: GroupId, items: Vec<HistoryItem>) {
        e.add_old(g, items.into_iter(), None);
    }

    fn manifest(e: &mut Engine) -> &mut Manifest {
        &mut e.servers.values_mut().next().unwrap().manifest
    }

    fn bridge(m: &mut Manifest, host: u8) {
        m.members.insert(aci(host), Default::default());
        let channels = Some(m.channels.iter().map(|c| c.id.clone()).collect());
        m.bridges = vec![Bridge { id: "b".into(), name: "Discord".into(), host: aci(host), created_by: aci(host), channels, guests: Default::default() }];
    }

    /// As [`joined`], long ago and in an earlier version, in a server of
    /// `owner`'s whose channels 2 bridges. Of `a` we have what 3 said at 500,
    /// before the bridge, and its first post, at 1000.
    fn bridged(owner: u8) -> (Engine, [GroupId; 2]) {
        let (mut e, [a, b]) = joined(owner);
        bridge(manifest(&mut e), 2);
        for g in [a, b] {
            e.groups.get_mut(&g).unwrap().admins.insert(aci(2));
        }
        live(&mut e, a, vec![by(3, 500), by(2, 1000)]);
        e.history_awaited.clear();
        e.history_asked.clear();
        e.above = Default::default();
        (e, [a, b])
    }

    /// What `cmd` asks for the past of, and from before when.
    fn page(cmd: &Option<Command>) -> Option<(GroupId, u64)> {
        match cmd {
            Some(Command::SendControl { event: ControlEvent::HistoryRequest { groups, before, .. }, .. }) => Some((groups[0], *before)),
            _ => None,
        }
    }

    /// `from` answers what was asked: with these items, or only that there's
    /// nothing older in `all`.
    fn answer(e: &mut Engine, from: u8, g: GroupId, items: Vec<HistoryItem>, all: bool) -> Vec<Change> {
        let of = e.history_asked.iter().find(|(_, r)| r.left.contains(&g)).or(e.history_asked.iter().next());
        let id = of.expect("something's asked for").0.clone();
        let all = if all { vec![g] } else { vec![] };
        let groups = if items.is_empty() { vec![] } else { vec![g] };
        let file: Vec<Attachment> = groups.iter().map(|_| serde_json::from_value(serde_json::json!({"id": "f", "content_type": "x"})).unwrap()).collect();
        let head = ControlEvent::HistoryRef { groups, id, key: "k".into(), count: 0, sha256: String::new(), all };
        let (mut changes, cmds) = e.handle_control(CONTROL, &aci(from), head, &file);
        for c in cmds {
            let Command::FetchHistory { groups, sender, page, all, .. } = c else { panic!("{c:?}") };
            let chans = groups.into_iter().map(|group| ChannelHistory { group, items: items.clone() }).collect();
            changes.extend(e.answer_came(&sender, page, chans, &all));
        }
        changes.retain(|c| matches!(c, Change::Messages { .. }));
        changes
    }

    /// The bridge has copied a channel's past, or may have: there may be more
    /// above any message, not only above one that came as shared history.
    /// Elsewhere what came live is what there is.
    #[test]
    fn a_bridged_channel_may_go_on_above_any_message() {
        let (mut e, [a, _]) = bridged(2);
        assert_eq!(e.above(&a), Above::More);
        assert_eq!(page(&e.ask_above(&a)), Some((a, 1000)), "what we have from before the bridge isn't all there was");
        assert_eq!(e.above(&a), Above::Asking);

        let (mut e, [a, _]) = joined(2);
        live(&mut e, a, vec![by(2, 1000)]);
        assert_eq!(e.above(&a), Above::Start);
        assert!(e.ask_above(&a).is_none());
        e.add_old(a, [by(2, 500)].into_iter(), Some(&aci(2)));
        assert_eq!(e.above(&a), Above::More);
        assert_eq!(page(&e.ask_above(&a)), Some((a, 500)));
        assert_eq!(e.above(&a), Above::Asking);
        e.clock = e.wall() + crate::limits::HISTORY_WAIT_SECS * 1000;
        assert_eq!(e.above(&a), Above::All, "nobody had any");
        assert_eq!(e.above(&CONTROL), Above::Start);
    }

    /// An answer with less than a page of a channel is all that whoever
    /// answered has, which shows at once. Someone else may have more, so
    /// who reads up still asks.
    #[test]
    fn a_short_page_is_all_there_is_to_share() {
        let most = crate::history::per_channel(2) as u64;
        for (n, above) in [(most, Above::More), (most - 1, Above::All)] {
            let (mut e, [a, _]) = joined(2);
            answer(&mut e, 2, a, (0..n).map(|i| by(3, 1000 + i)).collect(), false);
            assert_eq!(e.above(&a), above, "{n}");
            assert_eq!(page(&e.ask_above(&a)), Some((a, 1000)));
            assert_eq!(e.above(&a), Above::Asking);
            answer(&mut e, 2, a, vec![by(3, 900)], false);
            assert_eq!(e.above(&a), Above::All);
        }
    }

    /// Nobody answers: the same page is asked for after ten minutes, then
    /// twenty, forty and so on, across a restart too. And that the channel
    /// begins there isn't said, for nobody has.
    #[test]
    fn what_doesnt_come_is_asked_for_less_and_less() {
        let (mut e, [a, _]) = bridged(2);
        for (n, wait) in [0, 10, 20, 40, 80].into_iter().enumerate() {
            if wait > 0 {
                pass(&mut e, wait - 1);
                assert!(e.ask_above(&a).is_none() && e.history_for_opened(&a).is_none(), "not yet after {} minutes", wait - 1);
                pass(&mut e, 1);
            }
            assert!(e.ask_above(&a).is_some(), "ask {n}");
            let now = e.clock;
            assert!(e.ask_above(&a).is_none());
            pass(&mut e, 9);
            assert!(e.above_news().is_empty());
            assert_eq!(e.above(&a), Above::Asking);
            pass(&mut e, 1);
            assert_eq!(e.above(&a), Above::More);
            assert_eq!(e.above_news(), [Change::Messages { group: a }]);
            e.clock = now;
        }
        pass(&mut e, 100);
        let (kept, clock) = (serde_json::to_value(e.snapshot()).unwrap(), e.clock);
        let mut e = Engine::new(aci(1));
        e.set_history_waits(std::time::Duration::from_millis(10 * MIN), std::time::Duration::from_millis(MIN));
        e.clock = clock;
        e.restore(serde_json::from_value(kept).unwrap());
        assert!(e.ask_above(&a).is_none(), "not after a start either");
        pass(&mut e, 60);
        assert!(e.ask_above(&a).is_some());
    }

    /// Only the bridge that carries a channel knows where it begins. Then
    /// it's shown and nothing is asked for, until there's news of more.
    #[test]
    fn only_its_bridge_says_where_a_channel_begins() {
        let (mut e, [a, b]) = bridged(3);
        e.ask_above(&a).unwrap();
        assert!(answer(&mut e, 3, a, vec![], true).is_empty());
        assert_eq!(e.above(&a), Above::Asking, "its owner has only what came since");
        assert!(answer(&mut e, 2, b, vec![], true).is_empty(), "nobody asked for that one");
        assert_eq!(answer(&mut e, 2, a, vec![], true), [Change::Messages { group: a }]);
        assert_eq!((e.above(&a), e.above(&b)), (Above::Start, Above::More));
        pass(&mut e, 10_000);
        assert!(e.ask_above(&a).is_none() && e.history_for_opened(&a).is_none());
        assert_eq!(asked(&e.history_ready(CONTROL, &aci(3), vec![a])), [a], "it's open");
        assert_eq!(e.above(&a), Above::Asking);
    }

    /// Page after page of the bridge's, each from where the last began. What
    /// the owner has goes in too, but its posts from before the bridge leave
    /// gaps: the next page isn't from before those.
    #[test]
    fn the_bridges_pages_leave_no_gap() {
        let (mut e, [a, _]) = bridged(3);
        assert_eq!(page(&e.ask_above(&a)), Some((a, 1000)));
        answer(&mut e, 3, a, vec![by(3, 100), by(3, 400)], false);
        assert_eq!(e.above(&a), Above::Asking, "the bridge may still answer");
        assert!(!answer(&mut e, 2, a, vec![by(2, 800), by(2, 900)], false).is_empty());
        assert_eq!(e.above(&a), Above::More);
        pass(&mut e, 1);
        assert_eq!(page(&e.ask_above(&a)), Some((a, 800)));
        answer(&mut e, 2, a, vec![by(2, 300)], true);
        assert_eq!(e.above(&a), Above::Start);
        let have: Vec<u64> = e.messages[&a].iter().map(|m| m.sent_at).collect();
        assert_eq!(have, [100, 300, 400, 500, 800, 900, 1000]);

        // An owner who was there with the bridge has as much of it.
        let (mut e, [a, _]) = bridged(3);
        e.ask_above(&a);
        answer(&mut e, 3, a, vec![by(3, 100), by(2, 700), by(3, 900)], false);
        pass(&mut e, 1);
        assert_eq!(page(&e.ask_above(&a)), Some((a, 700)));
    }

    /// Let into a channel, we have everything from then on, whatever we have
    /// from an earlier stay.
    #[test]
    fn who_is_let_in_again_lacks_what_was_between() {
        let (mut e, [a, _]) = bridged(2);
        e.ask_above(&a).unwrap();
        answer(&mut e, 2, a, vec![by(2, 100)], true);
        assert_eq!(e.above(&a), Above::Start);
        pass(&mut e, 10);
        let out: GroupInfo = e.groups[&a].clone();
        let mut gone = out.clone();
        gone.members.remove(&aci(1));
        e.handle(BackendEvent::GroupUpdated { info: gone });
        e.handle(BackendEvent::GroupUpdated { info: out });
        assert_eq!(e.above(&a), Above::Asking, "its latest messages first");
        pass(&mut e, 1);
        let now = e.wall();
        assert_eq!(asked(&e.ask_history_due()), [a]);
        pass(&mut e, 10);
        assert!(page(&e.ask_above(&a)).is_some_and(|(_, before)| before.abs_diff(now) < 2 * MIN));
    }

    /// Who reads up a page within ten seconds gets the next by staying there;
    /// and who opens a channel offline once we're connected.
    #[test]
    fn the_next_page_comes_when_its_time() {
        let (mut e, [a, _]) = bridged(2);
        e.ask_above(&a).unwrap();
        answer(&mut e, 2, a, vec![by(2, 800)], false);
        assert_eq!(e.above(&a), Above::More);
        assert!(e.ask_above(&a).is_none());
        assert_eq!(e.above(&a), Above::Asking);
        e.clock = e.wall() + PAGES_APART - 10;
        assert!(e.ask_above_due().is_empty());
        e.clock += 10;
        assert_eq!(page(&e.ask_above_due().pop()), Some((a, 800)));
        assert!(e.ask_above_due().is_empty());

        let (mut e, [a, _]) = bridged(2);
        e.handle(BackendEvent::Connection { connected: false });
        assert!(e.history_for_opened(&a).is_none() && e.ask_above_due().is_empty());
        assert_eq!(e.above(&a), Above::More);
        e.handle(BackendEvent::Connection { connected: true });
        assert_eq!(page(&e.ask_above_due().pop()), Some((a, 1000)));
    }

    /// Opening a bridged channel that has none of the bridge's past asks for
    /// it, without anyone scrolling. Told that there's more, the app doesn't
    /// ask for its latest page if it has all of that.
    #[test]
    fn opening_it_asks_for_what_was_before() {
        let (mut e, [a, b]) = bridged(2);
        assert_eq!(page(&e.history_for_opened(&a)), Some((a, 1000)));
        assert!(e.history_for_opened(&a).is_none());
        answer(&mut e, 2, a, vec![by(2, 800)], false);
        pass(&mut e, 1000);
        assert!(e.history_for_opened(&a).is_none(), "the rest is for who reads up");

        let (mut e, _) = bridged(2);
        live(&mut e, a, (0..MAX_ITEMS as u64).map(|i| by(3, 2000 + i)).collect());
        assert!(e.history_ready(CONTROL, &aci(2), vec![a, b]).is_empty());
        pass(&mut e, 1);
        assert_eq!(asked(&e.ask_history_due()), [b]);
        assert_eq!(page(&e.history_for_opened(&a)), Some((a, 1000)));
        assert_eq!(e.history_ready(CONTROL, &aci(2), vec![a]).len(), 1, "the one that's open at once");

        // What's kept here for a month only would be erased again.
        let (mut e, _) = bridged(2);
        e.data.limits.length = Some(1000);
        assert!(e.history_for_opened(&a).is_none());
    }

    /// As the bridge: nothing's before the first message, once its copy is
    /// done. In a channel that was there before the bridge, others may have
    /// some, unless it's from before anyone was in the server.
    #[test]
    fn a_bridge_knows_where_its_own_channels_begin() {
        let (mut e, [a, _]) = joined(2);
        bridge(manifest(&mut e), 1);
        manifest(&mut e).members.get_mut(&aci(2)).unwrap().joined_at = 700;
        live(&mut e, a, vec![by(1, 500), by(1, 1000)]);
        let mut n = 0;
        let mut says = |e: &mut Engine, before: u64| {
            n += 1;
            let (chans, all) = e.history_answer(&n.to_string(), vec![a], before);
            (chans.iter().map(|h| h.items.len()).sum::<usize>(), all == [a])
        };
        assert_eq!(says(&mut e, u64::MAX), (2, true));
        assert_eq!(says(&mut e, 500), (0, true));
        e.set_history_hold(a, Some(300));
        assert_eq!(says(&mut e, u64::MAX), (2, false), "the copy isn't done");
        e.set_history_hold(a, None);
        e.set_there_before([a].into());
        assert_eq!(says(&mut e, u64::MAX), (2, true));
        manifest(&mut e).members.get_mut(&aci(2)).unwrap().joined_at = 400;
        assert_eq!(says(&mut e, 500), (0, false));
        bridge(manifest(&mut e), 3);
        manifest(&mut e).members.get_mut(&aci(2)).unwrap().joined_at = 700;
        assert_eq!(says(&mut e, 500), (0, false), "another's");
        // Further back than one page looks: no more than that's known.
        bridge(manifest(&mut e), 1);
        let gone = |i: u64| HistoryItem { deleted: true, ..by(1, 100 + i) };
        live(&mut e, a, (0..3).map(gone).collect());
        assert_eq!(says(&mut e, 500), (0, true), "what's deleted isn't more");
    }

    /// The owner's app leaves what the bridge has answered for, but for what
    /// it has from before the bridge came, in the page where that goes.
    #[test]
    fn what_was_before_the_bridge_is_the_owners_to_give() {
        let (mut e, [a, b]) = bridged(1);
        live(&mut e, b, vec![by(2, 1000), by(3, 2000)]);
        let mut n = 0;
        let mut gives = |e: &mut Engine, before: u64, bridge_did: bool| {
            n += 1;
            let id = n.to_string();
            if bridge_did {
                let head = ControlEvent::HistoryRef { groups: vec![a, b], id: id.clone(), key: "k".into(), count: 1, sha256: String::new(), all: vec![] };
                e.handle_control(CONTROL, &aci(2), head, &[]);
            }
            let (chans, all) = e.history_answer(&id, vec![a, b], before);
            assert!(all.is_empty());
            assert!(e.history_answer(&id, vec![a, b], before).0.is_empty(), "once");
            chans.into_iter().map(|h| (h.group, h.items.iter().map(|i| i.sent_at).collect::<Vec<_>>())).collect::<Vec<_>>()
        };
        assert_eq!(gives(&mut e, u64::MAX, false), [(a, vec![500, 1000]), (b, vec![1000, 2000])]);
        assert_eq!(gives(&mut e, u64::MAX, true), [(a, vec![500])]);
        assert_eq!(gives(&mut e, 2000, true), []);
        assert_eq!(gives(&mut e, 900, true), [(a, vec![500])]);
    }
}
