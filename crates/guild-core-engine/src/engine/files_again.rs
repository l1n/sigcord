//! Files that Signal has deleted, asked of a server's members and of our
//! own phone (docs/design/files-again.md): what we asked and until when we
//! wait, who may ask and answer, and what others say they're sending. The
//! files themselves are client/files_again.rs's.

use super::*;
use crate::files_again::{hex32, Limits, Standing, DAY, MOST_FILES};
use crate::store::short;
use std::collections::VecDeque;

/// Requests of ours whose answers still count, and others' we remember
/// answers of.
const MOST_ASKED: usize = 40;
const MOST_HEARD: usize = 500;
/// What's remembered of one of those.
const MOST_SAID: usize = 1000;
/// Requests a day heeded from one member: as an honest app makes, twice
/// over (Ask Again isn't counted there).
const MOST_FROM_ONE: u32 = 100;

/// What of this is kept with the state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    asked: Vec<Asked>,
    /// Requests made by themselves: the day, and how many.
    #[serde(default)]
    made: BTreeMap<ServerId, (u64, u32)>,
    /// Bytes uploaded for others: the day, and for whom.
    #[serde(default)]
    shared: (u64, BTreeMap<Aci, u64>),
    /// Who sent us another file than the one asked for, and until when
    /// nothing they say of files counts.
    #[serde(default)]
    liars: BTreeMap<Aci, u64>,
    /// Files of messages sent before this needn't be fetched ahead: they
    /// were, or came before that began. 0: it's never been on.
    #[serde(default)]
    fetched_to: u64,
}

impl Kept {
    pub(super) fn is_empty(&self) -> bool {
        *self == Kept::default()
    }
}

/// A request of ours.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Asked {
    id: String,
    server: ServerId,
    #[serde(with = "hex32")]
    secret: [u8; 32],
    at: u64,
    /// In the request's order.
    files: Vec<Ask>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Ask {
    /// The file, as the store names it.
    of: String,
    #[serde(with = "hex32")]
    mark: [u8; 32],
    /// Waited for until then; 0: no more, though an answer still counts.
    until: u64,
    /// Who said last that it's coming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<Aci>,
    /// Asked for a second time, as the first answer was no good.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    again: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    came: bool,
}

/// A file that waits to be asked for with others.
struct Wanted {
    of: String,
    mark: [u8; 32],
    /// Someone pressed for it, or it's asked for again: never one of the
    /// day's.
    pressed: bool,
    again: bool,
    except: Vec<Aci>,
    since: u64,
}

/// A message whose files our phone was asked for.
struct PhoneAsk {
    target: MessageRef,
    of: String,
    until: u64,
    /// Ask the server's members then, if it hasn't said a word.
    members: Option<(u64, ServerId, [u8; 32])>,
}

#[derive(Default)]
pub struct Files {
    pub(super) kept: Kept,
    pub(super) limits: Limits,
    waiting: BTreeMap<ServerId, VecDeque<Wanted>>,
    last: BTreeMap<ServerId, u64>,
    phone: Vec<PhoneAsk>,
    /// Nobody had these, which isn't kept yet ([`Engine::files_ended`]).
    ending: BTreeSet<String>,
    /// Others' requests: who says which file is up (`u64::MAX`), or coming
    /// until when.
    heard: HashMap<String, Heard>,
    from_one: BTreeMap<Aci, (u64, u32)>,
    /// New messages with files, for an app that fetches them ahead.
    ahead: bool,
    arrived: Vec<MessageRef>,
}

#[derive(Default)]
struct Heard {
    asked: bool,
    except: Vec<Aci>,
    said: BTreeMap<(u32, Aci), u64>,
}

/// What the time has brought ([`Engine::files_due`]).
#[derive(Debug, Default, PartialEq)]
pub struct Due {
    pub cmds: Vec<Command>,
    /// Files nobody had, and those our phone alone was asked for.
    pub nobody: Vec<String>,
    pub no_phone: Vec<String>,
    /// Whose standing is another now.
    pub changed: Vec<String>,
    /// When to look again (ms).
    pub next: Option<u64>,
}

/// A day, for the day's limits.
fn day(now: u64) -> u64 {
    now / DAY
}

impl Engine {
    pub fn set_file_limits(&mut self, limits: Limits) {
        self.files.limits = limits;
    }

    // New files, fetched ahead (client/fetch_new.rs).

    /// This app fetches them.
    pub fn fetches_ahead(&mut self) {
        self.files.ahead = true;
    }

    pub(super) fn files_arrived(&mut self, r: &MessageRef, m: &StoredMessage) {
        if self.files.ahead && self.data.fetch_new && !m.attachments.is_empty() {
            self.files.arrived.push(r.clone());
        }
    }

    pub fn has_arrived(&self) -> bool {
        !self.files.arrived.is_empty()
    }

    pub fn take_arrived(&mut self) -> Vec<MessageRef> {
        std::mem::take(&mut self.files.arrived)
    }

    /// Where to go on from. The first time, and when it's turned on, that's
    /// now: a year of old photos isn't what was asked for.
    pub fn fetched_to(&mut self) -> u64 {
        if self.files.kept.fetched_to == 0 {
            self.files.kept.fetched_to = self.wall();
            self.state_dirty = true;
        }
        self.files.kept.fetched_to
    }

    /// Everything has come. The next start looks a day further back, for
    /// what was sent before then and came late.
    pub fn fetched_all(&mut self) {
        const HOUR: u64 = DAY / 24;
        let to = self.wall().saturating_sub(DAY);
        if to > self.files.kept.fetched_to + HOUR {
            self.files.kept.fetched_to = to;
            self.state_dirty = true;
        }
    }

    pub(super) fn forget_fetched(&mut self) {
        self.files.kept.fetched_to = 0;
        self.files.arrived.clear();
    }

    /// A message's files to fetch ahead: not a blocked person's, nor those
    /// of one that isn't shown. (Requests, sizes and kinds are
    /// `Client::comes_by_itself`'s.)
    pub fn files_to_fetch(&self, r: &MessageRef) -> Vec<Attachment> {
        let m = self.lookup(r).filter(|m| !m.deleted && !m.view_once && m.imported.is_none());
        m.filter(|m| !self.is_blocked(&m.author) && !self.bridge.held(&r.group, r.sent_at)).map(|m| m.attachments).unwrap_or_default()
    }

    /// The message that lets `who` and us have the file the store calls
    /// `of`, in `server`: in a channel both can see, and with nothing about
    /// it that keeps its files here (history's rules, and more: what isn't
    /// one of its files, as a link's picture, is nobody's to ask for).
    pub fn file_for(&self, of: &str, who: &Aci, server: &ServerId) -> Option<(MessageRef, usize, Attachment)> {
        let m = &self.servers.get(server)?.manifest;
        let sees = |who: &Aci, r: &MessageRef, ch: &Channel| m.can_view(who, ch) && self.groups.get(&r.group).is_some_and(|i| i.members.contains(who));
        self.messages_with(of).into_iter().find_map(|r| {
            let ch = m.channel_by_group(&r.group)?;
            if !sees(who, &r, ch) || !sees(&self.me, &r, ch) || self.bridge.held(&r.group, r.sent_at) {
                return None;
            }
            let msg = self.lookup(&r).filter(|m| !m.deleted && m.expires_in.is_none() && !m.view_once)?;
            let i = msg.attachments.iter().position(|a| short(&a.id) == of)?;
            Some((r, i, msg.attachments[i].clone()))
        })
    }

    fn messages_with(&self, of: &str) -> Vec<MessageRef> {
        self.store.as_ref().map(|s| s.messages_with(of)).unwrap_or_default()
    }

    /// The message a file is of, whatever chat it's in: our phone can be
    /// asked for it, unless it was view-once.
    pub fn file_message(&self, of: &str) -> Option<MessageRef> {
        let has = |r: &MessageRef| self.lookup(r).is_some_and(|m| !m.deleted && !m.view_once && m.attachments.iter().any(|a| short(&a.id) == of));
        self.messages_with(of).into_iter().find(has)
    }

    /// The server whose members can be asked for a file.
    pub fn file_server(&self, of: &str) -> Option<ServerId> {
        let server = self.messages_with(of).iter().find_map(|r| match self.locate(&r.group)? {
            (s, Some(_)) => Some(s.manifest.server_id.clone()),
            _ => None,
        })?;
        (self.can_ask(&server) && self.file_for(of, &self.me, &server).is_some()).then_some(server)
    }

    /// Whether we're in the control group, and anybody else is.
    fn can_ask(&self, server: &ServerId) -> bool {
        let Some(s) = self.servers.get(server) else { return false };
        s.manifest.members.get(&self.me).is_some_and(|m| m.sync) && self.groups.get(&s.manifest.control_group.id).is_some_and(|i| i.members.contains(&self.me))
    }

    /// Ask a server's members for a file, with others wanted about now.
    pub fn want_file(&mut self, server: ServerId, of: &str, mark: [u8; 32], pressed: bool) {
        self.want(server, Wanted { of: of.into(), mark, pressed, again: false, except: vec![], since: self.wall() });
    }

    fn want(&mut self, server: ServerId, mut w: Wanted) {
        let now = self.wall();
        if !w.again && self.files.under_way(&w.of, now) {
            // Wanted lately: it goes before those scrolled past since.
            if let Some(q) = self.files.waiting.get_mut(&server) {
                if let Some(mut had) = q.iter().position(|x| x.of == w.of).and_then(|i| q.remove(i)) {
                    had.pressed |= w.pressed;
                    q.push_back(had);
                }
            }
            return;
        }
        let most = self.files.limits.waiting;
        let q = self.files.waiting.entry(server).or_default();
        if let Some(had) = q.iter().position(|x| x.of == w.of).and_then(|i| q.remove(i)) {
            w.pressed |= had.pressed;
            w.since = had.since;
        }
        q.push_back(w);
        while q.len() > most {
            q.pop_front();
        }
    }

    /// What's due by now: requests to send, and files nobody sent in time.
    pub fn files_due(&mut self) -> Due {
        let now = self.wall();
        let lim = self.files.limits.clone();
        let mut due = Due::default();
        let mut next = u64::MAX;
        let before = self.files.kept.clone();
        // Nobody has those asked for too long ago.
        let mut again = vec![];
        for a in &mut self.files.kept.asked {
            for f in a.files.iter_mut().filter(|f| !f.came && f.until != 0) {
                if f.until > now {
                    next = next.min(f.until);
                    continue;
                }
                f.until = 0;
                match f.by.take() {
                    // Said to be coming, and it didn't: whoever else has it
                    // held back for them.
                    Some(who) if !f.again => again.push((a.server.clone(), Wanted { of: f.of.clone(), mark: f.mark, pressed: true, again: true, except: vec![who], since: now })),
                    _ => due.nobody.push(f.of.clone()),
                }
            }
        }
        self.files.kept.asked.retain(|a| now < a.at + lim.kept && a.files.iter().any(|f| !f.came));
        self.files.kept.liars.retain(|_, until| now < *until);
        for (server, w) in again {
            self.want(server, w);
        }
        // Our phone, which may be off.
        let mut members = vec![];
        let mut ended = vec![];
        self.files.phone.retain_mut(|p| {
            if p.members.as_ref().is_some_and(|(at, ..)| *at <= now) {
                let (_, server, mark) = p.members.take().expect("just seen");
                members.push((server, p.of.clone(), mark));
            }
            next = next.min(p.until).min(p.members.as_ref().map_or(u64::MAX, |m| m.0));
            let over = p.until <= now;
            if over {
                ended.push(p.of.clone());
            }
            !over
        });
        for (server, of, mark) in members {
            self.want(server, Wanted { of: of.clone(), mark, pressed: true, again: false, except: vec![], since: now.saturating_sub(lim.gather) });
            due.changed.push(of);
        }
        due.no_phone.extend(ended.into_iter().filter(|of| !self.files.asking(of, now)));
        // What's wanted, a screenful at a time.
        for server in self.files.waiting.keys().cloned().collect::<Vec<_>>() {
            if !self.can_ask(&server) {
                due.changed.extend(self.files.waiting.remove(&server).into_iter().flatten().map(|w| w.of));
                continue;
            }
            let today = match self.files.kept.made.get(&server) {
                Some((d, n)) if *d == day(now) => *n,
                _ => 0,
            };
            let q = self.files.waiting.get_mut(&server).expect("its key");
            if today >= lim.a_day {
                due.changed.extend(q.iter().filter(|w| !w.pressed).map(|w| w.of.clone()));
                q.retain(|w| w.pressed);
            }
            let Some(first) = q.iter().map(|w| w.since).min() else {
                self.files.waiting.remove(&server);
                continue;
            };
            let at = (first + lim.gather).max(self.files.last.get(&server).map_or(0, |t| t + lim.between));
            if at > now {
                next = next.min(at);
                continue;
            }
            // Those pressed for, then what was wanted last.
            let mut all: Vec<Wanted> = q.drain(..).collect();
            all.reverse();
            all.sort_by_key(|w| !w.pressed);
            let rest = all.split_off(all.len().min(MOST_FILES));
            q.extend(rest.into_iter().rev());
            match q.is_empty() {
                true => drop(self.files.waiting.remove(&server)),
                false => next = next.min(now + lim.between),
            }
            self.files.last.insert(server.clone(), now);
            if all.iter().any(|w| !w.pressed) {
                self.files.kept.made.insert(server.clone(), (day(now), today + 1));
            }
            due.cmds.extend(self.ask_members(server, all, now));
            next = next.min(now + lim.nobody);
        }
        self.files.ending.extend(due.nobody.iter().chain(&due.no_phone).cloned());
        let over = self.files.kept.asked.len().saturating_sub(MOST_ASKED);
        self.files.kept.asked.drain(..over);
        self.state_dirty |= self.files.kept != before;
        due.next = (next != u64::MAX).then_some(next);
        due
    }

    /// It's kept that nobody had these ([`Due::nobody`]): until then they're
    /// still being asked for, or there'd be a moment with neither.
    pub fn files_ended(&mut self, ofs: &[String]) {
        for of in ofs {
            self.files.ending.remove(of);
        }
    }

    fn ask_members(&mut self, server: ServerId, files: Vec<Wanted>, now: u64) -> Option<Command> {
        let control = self.servers.get(&server)?.manifest.control_group.id;
        let (secret, key) = crate::history::new_key().ok()?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let except: BTreeSet<Aci> = files.iter().flat_map(|w| w.except.iter().cloned()).collect();
        let names = files.iter().map(|w| crate::files_again::name(&id, &w.mark)).collect();
        let until = now + self.files.limits.nobody;
        let files = files.into_iter().map(|w| Ask { of: w.of, mark: w.mark, until, by: None, again: w.again, came: false }).collect();
        self.files.kept.asked.push(Asked { id: id.clone(), server, secret, at: now, files });
        Some(Command::SendControl { group: control, event: ControlEvent::FilesWanted { id, key, at: now, files: names, except: except.into_iter().collect() } })
    }

    /// Someone asks for files: whether we'd answer, before looking which we
    /// have.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn files_wanted(&mut self, control: GroupId, who: &Aci, id: String, key: String, at: u64, files: Vec<String>, except: Vec<Aci>) -> Option<Command> {
        let now = self.wall();
        if !(1..=MOST_FILES).contains(&files.len()) || id.len() > 64 || key.len() != 64 || self.files.kept.asked.iter().any(|a| a.id == id) {
            return None;
        }
        let heard = self.files.heard_of(&id);
        if std::mem::replace(&mut heard.asked, true) {
            return None;
        }
        heard.except = except;
        let out = heard.except.contains(&self.me);
        let lim = &self.files.limits;
        let Some((s, None)) = self.locate(&control) else { return None };
        let in_it = |a: &Aci| self.groups.get(&control).is_some_and(|i| i.members.contains(a));
        if out || !self.data.share_files || now >= at.saturating_add(lim.kept) || !in_it(who) || !in_it(&self.me) || self.is_blocked(who) {
            return None;
        }
        let first = (who == &self.me || s.manifest.owner == self.me) && now < at.saturating_add(lim.young);
        let (server, members) = (s.manifest.server_id.clone(), s.manifest.members.values().filter(|m| m.sync).count());
        let n = self.files.from_one.entry(who.clone()).or_default();
        *n = if n.0 == day(now) { (n.0, n.1 + 1) } else { (day(now), 1) };
        if n.1 > MOST_FROM_ONE && who != &self.me {
            return None;
        }
        Some(Command::AnswerFiles { server, control, who: who.clone(), id, key, files, first, members })
    }

    /// Someone says which of a request's files are up again, or coming.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn files_said(&mut self, control: GroupId, who: &Aci, id: String, key: String, up: Vec<u32>, coming: Vec<u32>, data: String) -> Option<Command> {
        let now = self.wall();
        let Some((s, None)) = self.locate(&control) else { return None };
        let server = s.manifest.server_id.clone();
        let in_it = self.groups.get(&control).is_some_and(|i| i.members.contains(who));
        if !in_it || self.files.kept.liars.get(who).is_some_and(|until| now < *until) {
            return None;
        }
        let Some(a) = self.files.kept.asked.iter().position(|a| a.id == id && a.server == server) else {
            let until = now + self.files.limits.hold;
            let heard = self.files.heard_of(&id);
            for (n, until) in coming.into_iter().map(|n| (n, until)).chain(up.into_iter().map(|n| (n, u64::MAX))) {
                if (n as usize) < MOST_FILES && heard.said.len() < MOST_SAID {
                    heard.said.insert((n, who.clone()), until);
                }
            }
            return None;
        };
        // Only files they may have had.
        let may: Vec<(u32, String)> = {
            let a = &self.files.kept.asked[a];
            let numbered = |n: u32| Some((n, a.files.get(n as usize).filter(|f| !f.came)?.of.clone()));
            let all: BTreeSet<u32> = up.iter().chain(&coming).copied().collect();
            all.into_iter().filter_map(numbered).filter(|(_, of)| self.file_for(of, who, &server).is_some()).collect()
        };
        let until = now + self.files.limits.coming;
        let a = &mut self.files.kept.asked[a];
        for (n, _) in may.iter().filter(|(n, _)| coming.contains(n)) {
            let f = &mut a.files[*n as usize];
            // One that nobody had after all is waited for again.
            (f.until, f.by) = (until, Some(who.clone()));
        }
        if may.is_empty() {
            return None;
        }
        self.state_dirty = true;
        // Without any that are up, for what's waited for until when.
        let files: Vec<(u32, String)> = may.into_iter().filter(|(n, _)| up.contains(n)).collect();
        Some(Command::TakeFiles { server, from: who.clone(), id, key, secret: a.secret, data, files })
    }

    /// Whether someone else who may have it says that file `n` of request
    /// `id`, the one we call `of`, is up, or coming.
    pub fn file_claimed(&self, server: &ServerId, id: &str, n: u32, of: &str) -> Option<u64> {
        let now = self.wall();
        let h = self.files.heard.get(id)?;
        let first = (n, Aci(String::new()));
        let theirs = h.said.range(first..).take_while(|((m, _), _)| *m == n);
        theirs.filter(|((_, who), until)| **until > now && *who != self.me && !h.except.contains(who) && self.file_for(of, who, server).is_some()).map(|(_, until)| *until).max()
    }

    /// The file is here, however it came.
    pub fn file_came(&mut self, of: &str) {
        self.files.phone.retain(|p| p.of != of);
        for q in self.files.waiting.values_mut() {
            q.retain(|w| w.of != of);
        }
        for f in self.files.kept.asked.iter_mut().flat_map(|a| &mut a.files).filter(|f| f.of == of && !f.came) {
            f.came = true;
            self.state_dirty = true;
        }
    }

    /// What `who` gave us for a file of request `id` was no good: another
    /// file (`lied`), or nothing there. It's asked for once more, not of
    /// them.
    pub fn file_was_bad(&mut self, server: &ServerId, id: &str, of: &str, who: &Aci, lied: bool) {
        let now = self.wall();
        if lied {
            self.files.kept.liars.insert(who.clone(), now + DAY);
        }
        self.state_dirty = true;
        let Some(f) = self.files.kept.asked.iter_mut().filter(|a| a.id == id).flat_map(|a| &mut a.files).find(|f| f.of == of && !f.came) else { return };
        if f.again {
            return;
        }
        (f.again, f.until, f.by) = (true, 0, None);
        let w = Wanted { of: of.into(), mark: f.mark, pressed: true, again: true, except: vec![who.clone()], since: now };
        self.want(server.clone(), w);
    }

    /// Whether `bytes` more go up for `who` today, of `a_day` for all.
    pub fn day_allows(&self, who: &Aci, bytes: u64, a_day: u64) -> bool {
        let (d, given) = &self.files.kept.shared;
        let (all, one) = match *d == day(self.wall()) {
            true => (given.values().sum(), given.get(who).copied().unwrap_or(0)),
            false => (0u64, 0),
        };
        let for_one = match who == &self.me {
            true => a_day,
            false => (a_day as f64 * self.files.limits.for_one) as u64,
        };
        all + bytes <= a_day && one + bytes <= for_one
    }

    pub fn shared(&mut self, who: &Aci, bytes: u64) {
        let today = day(self.wall());
        let s = &mut self.files.kept.shared;
        if s.0 != today {
            *s = (today, BTreeMap::new());
        }
        *s.1.entry(who.clone()).or_default() += bytes;
        self.state_dirty = true;
    }

    /// Our phone was asked for a message's files: `of` is the one wanted,
    /// and `mark` its digest. Without a word from it, the members of
    /// `server` are asked.
    pub fn asked_phone(&mut self, target: MessageRef, of: &str, mark: [u8; 32], server: Option<ServerId>) {
        let now = self.wall();
        let lim = &self.files.limits;
        let p = PhoneAsk { target, of: of.into(), until: now + lim.phone, members: server.map(|s| (now + lim.phone_first, s, mark)) };
        self.files.phone.retain(|p| p.of != of);
        self.files.phone.push(p);
    }

    /// Our phone answers, us or another of our devices.
    pub(super) fn phone_said(&mut self, target: MessageRef, answer: PhoneAnswer) -> Option<Command> {
        let m = self.lookup(&target)?;
        let now = self.wall();
        let busy = now + self.files.limits.phone_busy;
        let mut files = vec![];
        for (i, a) in m.attachments.iter().enumerate() {
            let of = short(&a.id);
            let says = match &answer {
                PhoneAnswer::NoMessage => &PhoneFile::Gone,
                PhoneAnswer::Files(all) => match all.get(i) {
                    Some(f) => f,
                    None => continue,
                },
            };
            let mine = self.files.phone.iter().position(|p| p.target == target && p.of == of);
            match (says, mine) {
                (PhoneFile::At(id), _) => files.push((a.id.clone(), id.clone())),
                (PhoneFile::Coming, Some(p)) => {
                    let p = &mut self.files.phone[p];
                    (p.until, p.members) = (busy, None);
                }
                // Over now: the members next, or nobody has it.
                (PhoneFile::Gone, Some(p)) => {
                    let p = &mut self.files.phone[p];
                    p.until = now;
                    if let Some(m) = &mut p.members {
                        m.0 = now;
                    }
                }
                (_, None) => {}
            }
        }
        Some(Command::TakePhoneFiles { files })
    }

    /// Our phone couldn't be asked: whoever's next is, at once.
    pub fn phone_cant(&mut self, of: &str) {
        let now = self.wall();
        if let Some(p) = self.files.phone.iter_mut().find(|p| p.of == of) {
            p.until = now;
            if let Some(m) = &mut p.members {
                m.0 = now;
            }
        }
    }

    /// Our request `id` didn't go out: the files of it that are still
    /// wanted, which nobody was asked for.
    pub fn not_asked(&mut self, id: &str) -> Vec<String> {
        let Some(i) = self.files.kept.asked.iter().position(|a| a.id == id) else { return vec![] };
        self.state_dirty = true;
        self.files.kept.asked.remove(i).files.into_iter().filter(|f| !f.came).map(|f| f.of).collect()
    }

    /// The id of a file the store calls `of`.
    pub fn file_id(&self, of: &str) -> Option<String> {
        let id = |r: MessageRef| self.lookup(&r)?.attachments.into_iter().map(|a| a.id).find(|id| short(id) == of);
        self.messages_with(of).into_iter().find_map(id)
    }

    /// Whether a file is being asked for now, and of whom.
    pub fn file_asked(&self, of: &str) -> Option<Standing> {
        let now = self.wall();
        if self.files.under_way(of, now) {
            return Some(Standing::AskingMembers);
        }
        self.files.phone.iter().any(|p| p.of == of).then_some(Standing::AskingPhone)
    }
}

impl Files {
    fn asking(&self, of: &str, now: u64) -> bool {
        self.waiting.values().flatten().any(|w| w.of == of) || self.kept.asked.iter().flat_map(|a| &a.files).any(|f| f.of == of && !f.came && f.until > now)
    }

    /// The same until it's been said that it's over (`files_due`).
    fn under_way(&self, of: &str, now: u64) -> bool {
        let late = |f: &Ask| f.of == of && !f.came && f.until != 0;
        self.asking(of, now) || self.ending.contains(of) || self.kept.asked.iter().flat_map(|a| &a.files).any(late)
    }

    fn heard_of(&mut self, id: &str) -> &mut Heard {
        if self.heard.len() >= MOST_HEARD && !self.heard.contains_key(id) {
            self.heard.clear();
        }
        self.heard.entry(id.into()).or_default()
    }
}
