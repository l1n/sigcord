//! Messages written now, to go later (see DESIGN.md, Scheduled messages):
//! the list, and sending from it when the time comes. The rules and words
//! are `crate::scheduled`'s.
//!
//! - Kept in the store as typed, with cleaned copies of its files in the
//!   outbox's folder. When it goes it's made into a message anew, by every
//!   check a send makes, so what's allowed is what's allowed then.
//! - It leaves the schedule and enters the outbox in one write, before
//!   anything is sent (`Client::send_scheduled`). From there it's a send
//!   like any other, which never goes again by itself.
//! - The save loop looks every tick, by the clock on the wall: a timer set
//!   for the moment would stop while a computer sleeps, and wouldn't know
//!   of a clock put right.

use super::*;
use crate::outbox::{content_type_of, image_size, remove_files, Was, FILE_GONE};
use crate::scheduled::{self, Draft, Leaving, List, Scheduled, Step, View};
use crate::staging::MAX_WAITING;
use std::time::Instant;

/// After the computer slept, a connection from before it may look alive a
/// while yet (the backend finds out within about a minute): what we know
/// of a chat may be as old as the sleep, so nothing goes by itself until
/// the backend has said it's connected again, or this long after waking.
const AWAKE: Duration = Duration::from_secs(75);

/// The wall's clock ran on this much without ours: the computer slept (or
/// its clock was changed, where waiting a moment costs nothing).
const SLEPT_MS: u64 = 10_000;

#[derive(Default)]
pub(super) struct Schedule {
    items: Vec<Scheduled>,
    known: Known,
    /// The last look, by the wall's clock and by ours.
    looked: Option<(u64, Instant)>,
    /// Notifications nobody was listening for yet (`notes_at_start`).
    untold: Vec<Notification>,
    /// What can't be read back, until the person has seen that in the app.
    unreadable: Vec<scheduled::Unreadable>,
    /// Those among them that `untold` is about: their records are put aside
    /// once it's told.
    damaged: Vec<u64>,
    /// Tests: the wall's clock is this much out ([`Client::debug_clock`]).
    skew: i64,
}

/// How far what we know of our chats can be trusted, from a backend that
/// says when it's caught up (`Backend::tells_connected`).
#[derive(Clone, Copy, Default)]
enum Known {
    /// Nothing heard since the start.
    #[default]
    Not,
    CaughtUp,
    /// It was, until the computer slept; it woke then.
    Woke(Instant),
}

impl Schedule {
    /// Note the time, and whether the computer slept since the last look.
    fn look(&mut self, now: u64) {
        let at = Instant::now();
        if let Some((wall, ours)) = self.looked.replace((now, at)) {
            let slept = now.saturating_sub(wall) > at.duration_since(ours).as_millis() as u64 + SLEPT_MS;
            if slept && !matches!(self.known, Known::Not) {
                self.known = Known::Woke(at);
            }
        }
    }

    fn caught_up(&self) -> bool {
        match self.known {
            Known::Not => false,
            Known::CaughtUp => true,
            Known::Woke(at) => at.elapsed() >= AWAKE,
        }
    }
}

impl Client {
    /// Send `draft` to `group` at `due` (ms since 1970). What a send now
    /// would refuse for good refuses it now; slowmode, or a timeout that's
    /// over by then, doesn't. Its files are copied and cleaned before this
    /// returns, so what can't go is refused while the person is there; on
    /// an error they stay the caller's. Returns its id.
    pub async fn schedule(&self, group: &GroupId, draft: Draft, due: u64) -> CResult<u64> {
        let now = self.clock();
        if let Some(why) = scheduled::time_refusal(now, due) {
            return Err(ClientError::Invalid(why.into()));
        }
        let asked = self.asked_at(group, now);
        let (server, server_name, title) = {
            let e = self.inner.engine.lock().unwrap();
            let (id, name) = e.locate(group).filter(|(_, ch)| ch.is_some()).map(|(s, _)| (s.manifest.server_id.clone(), s.manifest.name.clone())).unzip();
            (id, name.unwrap_or_default(), e.place_title(group))
        };
        let id = {
            let fresh = self.inner.outbox.lock().unwrap().fresh_ts(now, 0);
            let s = self.inner.schedule.lock().unwrap();
            // Ones from before a clock was put back may be ahead.
            (fresh..).find(|id| s.items.iter().all(|x| x.id != *id)).unwrap_or(fresh)
        };
        let mut s = Scheduled { id, group: *group, server, draft, due, asked, missed: None, open: false, making: true, title, server_name, place: self.place_of(group) };
        self.may_schedule(&s, now)?;
        let picked = s.draft.files.clone();
        if !picked.is_empty() {
            // Kept first as being made: a crash meanwhile leaves the words,
            // and files that are known.
            self.keep_scheduled(&s)?;
            s.draft.files = match self.keep_files(id, &picked).await {
                Ok(files) => files,
                Err(e) => {
                    self.forget_scheduled(id);
                    return Err(e);
                }
            };
        }
        s.making = false;
        if let Err(e) = self.keep_scheduled(&s) {
            remove_files(&paths(&s.draft.files));
            self.forget_scheduled(id);
            return Err(e);
        }
        self.note_text(group, &s.draft.text);
        self.inner.schedule.lock().unwrap().items.push(s);
        // The app's copies of what was picked: ours are made.
        remove_files(&self.handed_over(&picked));
        self.emit(vec![Change::Scheduled]);
        Ok(id)
    }

    /// What's scheduled in a chat (its threads' too), or in one `thread` of
    /// it; or everywhere, for Home's line. What couldn't go comes first.
    pub fn scheduled(&self, chat: Option<&GroupId>, thread: Option<&str>) -> List {
        let now = self.clock();
        let (mut here, lost): (Vec<Scheduled>, _) = {
            let s = self.inner.schedule.lock().unwrap();
            let here = s.items.iter().filter(|x| chat.is_none_or(|g| *g == x.group) && (thread.is_none() || x.draft.thread.as_deref() == thread)).cloned().collect();
            (here, if chat.is_none() { s.unreadable.clone() } else { vec![] })
        };
        here.sort_by_key(|s| (s.stopped(now).is_none(), s.due, s.id));
        let missed = here.iter().filter(|s| s.stopped(now).is_some()).count() + lost.len();
        let all = here.len() + lost.len();
        List {
            bar: if all == 0 { String::new() } else { scheduled::bar(all, missed) },
            alert: missed > 0,
            items: here.iter().map(|s| self.scheduled_view(s, now)).collect(),
            unreadable: scheduled::by_chat(&lost).into_iter().map(|(u, n)| scheduled::unreadable_line(u, n)).collect(),
        }
    }

    /// Before it's changed (its text, or its time): it won't go as it was
    /// meanwhile. Then [`Client::edit_scheduled`], [`Client::reschedule`]
    /// or, left as it was, [`Client::close_scheduled`].
    pub fn open_scheduled(&self, id: u64) -> CResult<()> {
        self.change_scheduled(id, |s| s.open = true)?;
        Ok(())
    }

    /// Left as it was. What to tell the person, if its time came meanwhile:
    /// it hasn't gone, and waits for them.
    pub fn close_scheduled(&self, id: u64) -> Option<&'static str> {
        let (mut say, now) = (None, self.clock());
        let _ = self.change_scheduled(id, |s| say = close(s, now));
        say
    }

    /// Its text is `text` now. Refused as scheduling it would be, and then
    /// still open. Says what [`Client::close_scheduled`] does.
    pub fn edit_scheduled(&self, id: u64, text: &str) -> CResult<Option<&'static str>> {
        let now = self.clock();
        let mut to = self.scheduled_one(id)?;
        to.draft.text = text.into();
        self.may_schedule(&to, now)?;
        let (mut say, asked) = (None, self.asked_at(&to.group, now));
        self.change_scheduled(id, |s| {
            (s.draft.text, s.asked) = (text.into(), asked);
            say = close(s, now);
            if s.due > now {
                // Held back for them to look at (it was open when the app
                // closed): they have.
                s.missed = None;
            }
        })?;
        Ok(say)
    }

    /// It goes at `due` instead.
    pub fn reschedule(&self, id: u64, due: u64) -> CResult<()> {
        let now = self.clock();
        if let Some(why) = scheduled::time_refusal(now, due) {
            return Err(ClientError::Invalid(why.into()));
        }
        let s = self.scheduled_one(id)?;
        if let Some(why) = self.nowhere(&s) {
            return Err(ClientError::Invalid(why.into()));
        }
        let asked = self.asked_at(&s.group, now);
        self.change_scheduled(id, |s| (s.due, s.asked, s.missed, s.open) = (due, asked, None, false))
    }

    /// Send it now, as pressing Send would. A refusal leaves it scheduled.
    pub fn send_scheduled_now(&self, id: u64) -> CResult<Vec<u64>> {
        let s = self.scheduled_one(id)?;
        let msgs = self.scheduled_messages(&s)?;
        let seen = self.acting(&s.group);
        self.hand_over(&s, msgs, seen, false)
    }

    pub fn delete_scheduled(&self, id: u64) -> CResult<()> {
        let gone = {
            let mut s = self.inner.schedule.lock().unwrap();
            let i = s.items.iter().position(|x| x.id == id).ok_or_else(just_went)?;
            s.items.remove(i)
        };
        self.forget_scheduled(id);
        remove_files(&paths(&gone.draft.files));
        self.emit(vec![Change::Scheduled]);
        Ok(())
    }

    /// Asked before a backup, the move or linking again, saying what
    /// doesn't come along or can't go meanwhile; and as this copy stops
    /// after the move, if something's still going out. None: nothing to ask.
    pub fn scheduled_leaving(&self, leaving: Leaving) -> Option<crate::admin_view::Confirm> {
        let ask = scheduled::leaving_confirm(leaving, self.inner.schedule.lock().unwrap().items.len());
        match leaving {
            Leaving::Move => scheduled::leaving_unsent(ask, self.inner.outbox.lock().unwrap().items.len()),
            Leaving::Moved => scheduled::leaving_last(self.sends_going()),
            Leaving::Backup | Leaving::Relink => ask,
        }
    }

    /// Delete Chat's question about a 1:1 chat (`name`: what it's called),
    /// with what's scheduled in it.
    pub fn delete_chat_ask(&self, group: &GroupId, name: &str) -> crate::admin_view::Confirm {
        let there = self.inner.schedule.lock().unwrap().items.iter().filter(|s| s.group == *group).count();
        scheduled::deleted_with_chat(crate::asks::delete_chat_confirm(name), there)
    }

    /// For a phone's own clock, soonest first: when each goes, to wake the
    /// app, and where only an open app can send, what to remind with. One
    /// left open to be changed too: it waits for them.
    /// Asked again as the app is left, for what's due and hasn't gone.
    pub fn scheduled_reminders(&self) -> Vec<scheduled::Reminder> {
        let now = self.clock();
        let mut waiting: Vec<Scheduled> = self.inner.schedule.lock().unwrap().items.iter().filter(|s| s.missed.is_none()).cloned().collect();
        waiting.sort_by_key(|s| (s.due, s.id));
        waiting
            .iter()
            .map(|s| {
                let shown = scheduled::reminder(&s.group.to_base64(), s.server.as_ref().map(|s| s.0.clone()), &self.scheduled_title(s));
                scheduled::Reminder { id: s.id, at: s.due, remind_at: scheduled::remind_at(s.due, now), shown }
            })
            .collect()
    }

    /// Send what's due, and mark what can't go. The save loop calls this
    /// every tick.
    pub fn go_due(&self) {
        if self.stopped() {
            return;
        }
        let now = self.clock();
        let (mut waiting, before) = {
            let mut s = self.inner.schedule.lock().unwrap();
            let before = s.looked.map_or(now, |(wall, _)| wall);
            s.look(now);
            (s.items.iter().filter(|x| x.missed.is_none() && x.due <= now).cloned().collect::<Vec<_>>(), before)
        };
        if waiting.is_empty() {
            return;
        }
        waiting.sort_by_key(|s| (s.due, s.id));
        let ready = self.may_go_alone();
        for s in waiting {
            if s.open {
                // They have it open: the list says so, and they're told
                // when they're done with it.
                if s.due > before {
                    self.emit(vec![Change::Scheduled]);
                }
                continue;
            }
            match scheduled::step(s.due, now, ready) {
                Step::Wait(_) => {}
                Step::Late => self.miss(&s, scheduled::LATE.to_string(), scheduled::LATE.to_string()),
                Step::Go => self.go_alone(&s, now),
            }
        }
    }

    // ------------------------------------------------------------ internals

    /// Its time has come and we're connected: off it goes, or it's marked
    /// with why not, or it waits for what holds us to end.
    fn go_alone(&self, s: &Scheduled, now: u64) {
        if self.cleared_at(&s.group).is_some_and(|t| t >= s.asked) {
            return self.miss(s, scheduled::CHAT_DELETED.to_string(), scheduled::CHAT_DELETED.to_string());
        }
        let msgs = self.scheduled_messages(s);
        let e = match msgs {
            // Read by nobody here: no `seen`.
            Ok(msgs) => match self.hand_over(s, msgs, 0, true) {
                Ok(_) => return tracing::info!("a scheduled message goes"),
                // Changed a moment ago, or the store didn't take it: looked
                // at again next time.
                Err(e) => return tracing::warn!("a scheduled message stays for now: {e}"),
            },
            Err(e) => e,
        };
        if scheduled::ends_at(&e, now).is_some_and(|t| scheduled::waits_out(s.due, t)) {
            return;
        }
        self.miss(s, e.user_text(now), scheduled::safe_reason(&e, now));
    }

    /// Whether something may be sent with nobody asking: we're connected,
    /// and know what happened in our chats while we weren't.
    fn may_go_alone(&self) -> bool {
        if self.inner.groups_unread.load(std::sync::atomic::Ordering::Relaxed) || !self.inner.engine.lock().unwrap().is_connected() {
            return false;
        }
        !self.inner.backend.tells_connected() || self.inner.schedule.lock().unwrap().caught_up()
    }

    /// Everything that waited for this device at Signal by now is in: asked
    /// for anew, and waited for this long. The move's copy is only made
    /// then (docs/design/updates.md, The move): what came before the new
    /// app was linked waits for this one alone.
    pub async fn catch_up(&self, patience: Duration) -> bool {
        self.inner.schedule.lock().unwrap().known = Known::Not;
        self.inner.backend.catch_up();
        let begun = Instant::now();
        while !self.may_go_alone() {
            if begun.elapsed() > patience {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        true
    }

    /// The backend is connected and caught up. (Called with the engine
    /// held: takes no other lock.)
    pub(super) fn heard_connected(&self) {
        self.inner.schedule.lock().unwrap().known = Known::CaughtUp;
    }

    /// The messages it goes as, made and checked as a send's are.
    fn scheduled_messages(&self, s: &Scheduled) -> CResult<Vec<OutgoingMessage>> {
        self.reachable(s)?;
        let (g, d) = (&s.group, &s.draft);
        let (first, rest) = self.scheduled_quotes(s)?;
        let msgs = if d.view_once && !d.files.is_empty() {
            self.may_post_files(g, first.is_some())?;
            d.files.iter().map(|f| Ok(OutgoingMessage { photos: Some(d.photos.unwrap_or_else(|| self.photo_quality())), ..self.view_once_message(g, f)? })).collect::<CResult<Vec<_>>>()?
        } else if d.files.is_empty() {
            self.posts_only(g, false, first.is_some())?;
            let msg = self.text_message(g, &d.text, None)?;
            vec![OutgoingMessage { quote: first, ..msg }]
        } else {
            self.may_post_files(g, first.is_some())?;
            self.file_messages(g, &d.files, &d.text, first, rest, d.photos)?
        };
        self.slowmode_queued(g)?;
        if msgs.is_empty() {
            // Handed over as nothing, it would be gone without a word.
            return Err(ClientError::Invalid(scheduled::NOTHING.into()));
        }
        Ok(msgs)
    }

    /// The time, by the clock on the wall.
    fn clock(&self) -> u64 {
        let skew = self.inner.schedule.lock().unwrap().skew;
        now_ms().saturating_add_signed(skew)
    }

    /// When a 1:1 chat was last deleted, here or on another device of ours.
    fn cleared_at(&self, group: &GroupId) -> Option<u64> {
        self.inner.engine.lock().unwrap().cleared_at(group)
    }

    /// [`Scheduled::asked`], now: after any deleting there was, which may
    /// be stamped by a clock ahead of ours.
    fn asked_at(&self, group: &GroupId, now: u64) -> u64 {
        self.cleared_at(group).map_or(now, |t| now.max(t + 1))
    }

    /// What the first message answers, and the rest: in a thread, its root
    /// unless a message in it was picked.
    fn scheduled_quotes(&self, s: &Scheduled) -> CResult<(Option<Quote>, Option<Quote>)> {
        let Some((t, server)) = s.draft.thread.as_deref().zip(s.server.as_ref()) else {
            return Ok((s.draft.reply_to.as_ref().map(|r| self.quote_of(&s.group, r)).transpose()?, None));
        };
        let (g, target) = self.thread_target(server, t, s.draft.reply_to.as_ref())?;
        let (_, root) = self.thread_target(server, t, None)?;
        Ok((Some(self.quote_of(&g, &target)?), Some(self.quote_of(&g, &root)?)))
    }

    /// What scheduling (or changing) it refuses.
    fn may_schedule(&self, s: &Scheduled, now: u64) -> CResult<()> {
        let (g, d) = (&s.group, &s.draft);
        if d.files.is_empty() {
            if d.text.trim().is_empty() {
                return Err(ClientError::Invalid(scheduled::NOTHING.into()));
            }
            if crate::typed_shortcut::runs(&d.text, d.reply_to.is_some() || d.thread.is_some()) {
                return Err(ClientError::Invalid(scheduled::NO_COMMANDS.into()));
            }
        }
        if d.files.len() > MAX_WAITING {
            return Err(ClientError::said(|| crate::tr_n!(n = MAX_WAITING, "Up to {n} files go at once.")));
        }
        if d.view_once && d.files.iter().any(|f| crate::outbox::view_once_ext(f, "", "").is_none()) {
            return Err(ClientError::Invalid(refusals::ONCE_KINDS.into()));
        }
        self.reachable(s)?;
        match self.may_post(g) {
            // Over by then.
            Err(e) if scheduled::ends_at(&e, now).is_some_and(|t| t <= s.due.max(now)) || matches!(e, ClientError::Slowmode { .. }) => {}
            r => r?,
        }
        let (first, _) = self.scheduled_quotes(s)?;
        self.posts_only(g, !d.files.is_empty(), first.is_some())?;
        self.prepare_text(g, &d.text, !d.files.is_empty()).map(|_| ())
    }

    /// There's still a chat to send it to, with someone who'd have it.
    fn reachable(&self, s: &Scheduled) -> CResult<()> {
        if let Some(why) = self.nowhere(s) {
            return Err(ClientError::Invalid(why.into()));
        }
        let e = self.inner.engine.lock().unwrap();
        match crate::ids::dm_peer(&s.group) {
            Some(peer) if e.is_blocked(&peer) => Err(ClientError::said(|| scheduled::blocked(&e.place_title(&s.group)))),
            _ => Ok(()),
        }
    }

    /// Its chat or thread isn't there for us any more: why, in words.
    fn nowhere(&self, s: &Scheduled) -> Option<String> {
        let e = self.inner.engine.lock().unwrap();
        let me = e.me().clone();
        let Some(sid) = &s.server else {
            if crate::ids::dm_peer(&s.group).is_some() || e.group(&s.group).is_some_and(|g| g.members.contains(&me)) {
                return None;
            }
            return Some(scheduled::GROUP_GONE.to_string());
        };
        let there = matches!(e.locate(&s.group), Some((st, Some(_))) if st.manifest.server_id == *sid);
        match (e.manifest(sid), &s.draft.thread) {
            (Some(m), _) if !m.members.contains_key(&me) && m.owner != me => Some(scheduled::left_server(&m.name)),
            // Its name went with the server: kept since.
            (None, _) => Some(scheduled::left_server(s.server_name())),
            _ if !there => Some(scheduled::CHANNEL_GONE.to_string()),
            (Some(_), Some(t)) if e.thread_place(sid, t).is_none_or(|(g, _)| g != s.group) => Some(scheduled::THREAD_GONE.to_string()),
            _ => None,
        }
    }

    /// From the schedule to the outbox, unless it changed since `s` was
    /// read. After this it's never sent from here again.
    fn hand_over(&self, s: &Scheduled, msgs: Vec<OutgoingMessage>, seen: u64, alone: bool) -> CResult<Vec<u64>> {
        {
            let mut all = self.inner.schedule.lock().unwrap();
            let i = all.items.iter().position(|x| x == s).ok_or_else(just_went)?;
            all.items.remove(i);
        }
        match self.send_scheduled(&s.group, msgs, seen, Was { id: s.id, alone }) {
            Ok(at) => {
                self.emit(vec![Change::Scheduled]);
                Ok(at)
            }
            Err(e) => {
                self.inner.schedule.lock().unwrap().items.push(s.clone());
                Err(ClientError::Io(e.to_string()))
            }
        }
    }

    /// It isn't going: marked, for the person to say what happens to it,
    /// and they're told (`safe` says nothing of what's in it).
    fn miss(&self, s: &Scheduled, why: String, safe: String) {
        {
            let mut all = self.inner.schedule.lock().unwrap();
            // Changed a moment ago: looked at again next time.
            let Some(x) = all.items.iter_mut().find(|x| *x == s) else { return };
            x.missed = Some(why.clone());
        }
        tracing::info!("a scheduled message wasn't sent");
        if let Err(e) = self.keep_scheduled(&Scheduled { missed: Some(why), ..s.clone() }) {
            tracing::warn!("{e}");
        }
        self.emit(vec![Change::Scheduled]);
        self.tell_missed(&s.group, s.server.as_ref(), &self.scheduled_title(s), &safe);
    }

    fn tell_missed(&self, group: &GroupId, server: Option<&ServerId>, title: &str, why: &str) {
        let count = self.inner.schedule.lock().unwrap().items.iter().filter(|s| s.group == *group && s.missed.is_some()).count().max(1);
        let shown = scheduled::not_sent(&group.to_base64(), server.map(|s| s.0.clone()), title, count, why);
        self.tell_scheduled(shown);
    }

    /// One that went by itself failed on its way, or the app died with it
    /// there: it's in the chat, to retry or delete.
    pub(super) fn tell_not_sent(&self, group: &GroupId, why: &str) {
        let (server, title) = {
            let e = self.inner.engine.lock().unwrap();
            (e.locate(group).map(|(s, _)| s.manifest.server_id.0.clone()), e.place_title(group))
        };
        self.tell_scheduled(scheduled::not_sent(&group.to_base64(), server, &title, 1, why));
    }

    fn tell_scheduled(&self, mut shown: crate::notify_fold::Shown) {
        shown.silent = self.inner.engine.lock().unwrap().hushed();
        let n = Notification { group: shown.group.clone().unwrap_or_default(), server: shown.server.clone(), title: shown.title.clone(), body: shown.body.clone(), sent_at: self.clock(), shown: Some(Box::new(shown)), ..Default::default() };
        // The lock over both: no one starts to listen in between and asks
        // for what's untold too early.
        let mut s = self.inner.schedule.lock().unwrap();
        if self.inner.notes.receiver_count() == 0 || self.inner.notes.send(n.clone()).is_err() {
            s.untold.push(n);
        }
    }

    pub(super) fn untold_scheduled(&self) -> Vec<Notification> {
        let (untold, damaged) = {
            let mut s = self.inner.schedule.lock().unwrap();
            (std::mem::take(&mut s.untold), std::mem::take(&mut s.damaged))
        };
        if !damaged.is_empty() {
            self.put_aside(&damaged, false);
        }
        untold
    }

    fn put_aside(&self, damaged: &[u64], seen: bool) {
        let store = self.inner.store.lock().unwrap().clone();
        if let Some(Err(e)) = store.map(|st| st.put_unreadable_aside(damaged, seen)) {
            tracing::warn!("{e}");
        }
    }

    /// Ones that can't be read back, which will never go: notified once, by
    /// chat, and on Home until they're seen there, for whoever has
    /// notifications off. Their records stay until an app has heard
    /// (above), so a crash before that doesn't lose the news.
    fn tell_unreadable(&self, found: Vec<scheduled::Unreadable>, unseen: Vec<scheduled::Unreadable>) {
        for (u, n) in scheduled::by_chat(&found) {
            self.tell_scheduled(scheduled::unreadable(u, n));
        }
        let mut s = self.inner.schedule.lock().unwrap();
        s.damaged = found.iter().map(|u| u.id).collect();
        s.unreadable = unseen;
        s.unreadable.extend(found);
    }

    /// The list from Home's line has been closed: what couldn't be read
    /// back has been seen, and isn't said again.
    pub fn unreadable_seen(&self) {
        let damaged = {
            let mut s = self.inner.schedule.lock().unwrap();
            if s.unreadable.is_empty() {
                return;
            }
            s.unreadable.clear();
            std::mem::take(&mut s.damaged)
        };
        self.put_aside(&damaged, true);
        self.emit(vec![Change::Scheduled]);
    }

    /// Home's line: some weren't sent, here or in a chat that's gone.
    pub(super) fn missed_line(&self) -> Option<String> {
        let now = self.clock();
        let s = self.inner.schedule.lock().unwrap();
        let lost = s.unreadable.len();
        let missed = s.items.iter().filter(|x| x.stopped(now).is_some()).count() + lost;
        (missed > 0).then(|| scheduled::bar(s.items.len() + lost, missed))
    }

    /// A 1:1 chat deleted here takes what was scheduled in it along, as
    /// everything else in it.
    pub(super) fn drop_scheduled(&self, group: &GroupId) {
        let ids: Vec<u64> = self.inner.schedule.lock().unwrap().items.iter().filter(|s| s.group == *group).map(|s| s.id).collect();
        for id in ids {
            let _ = self.delete_scheduled(id);
        }
    }

    fn scheduled_one(&self, id: u64) -> CResult<Scheduled> {
        self.inner.schedule.lock().unwrap().items.iter().find(|s| s.id == id).cloned().ok_or_else(just_went)
    }

    fn change_scheduled(&self, id: u64, change: impl FnOnce(&mut Scheduled)) -> CResult<()> {
        let now = {
            let mut all = self.inner.schedule.lock().unwrap();
            let s = all.items.iter_mut().find(|s| s.id == id).ok_or_else(just_went)?;
            change(s);
            // Under the lock, so what's kept is the last change.
            let store = self.inner.store.lock().unwrap().clone();
            store.map_or(Ok(()), |st| st.put_scheduled(s))
        };
        self.emit(vec![Change::Scheduled]);
        now.map_err(|e| ClientError::Io(e.to_string()))
    }

    fn keep_scheduled(&self, s: &Scheduled) -> CResult<()> {
        let store = self.inner.store.lock().unwrap().clone();
        store.map_or(Ok(()), |st| st.put_scheduled(s)).map_err(|e| ClientError::Io(e.to_string()))
    }

    fn forget_scheduled(&self, id: u64) {
        let store = self.inner.store.lock().unwrap().clone();
        if let Some(Err(e)) = store.map(|st| st.remove_scheduled(id)) {
            tracing::warn!("{e}");
        }
    }

    /// Where their files wait: the outbox's folder, so nothing is moved
    /// when they go. With nothing kept, a temporary one.
    fn later_dir(&self) -> PathBuf {
        self.outbox_dir().unwrap_or_else(|| std::env::temp_dir().join("signal-guilds-scheduled").join("outbox"))
    }

    /// Our own copies of `picked`, cleaned (all or none).
    async fn keep_files(&self, id: u64, picked: &[String]) -> CResult<Vec<String>> {
        let (dir, vault, picked) = (self.later_dir(), self.vault().clone(), picked.to_vec());
        let job = move || {
            let mut kept: Vec<String> = vec![];
            for (i, p) in picked.iter().enumerate() {
                match crate::outbox::keep_for_later(&dir, id, i, p, &vault) {
                    Ok(f) => kept.push(f),
                    Err(e) => {
                        remove_files(&paths(&kept));
                        return Err(e);
                    }
                }
            }
            Ok(kept)
        };
        tokio::task::spawn_blocking(job).await.map_err(|e| ClientError::Io(e.to_string()))?.map_err(|e| match e {
            crate::clean_media::Trouble::Io(e) if e.kind() == std::io::ErrorKind::NotFound => ClientError::Invalid(FILE_GONE.into()),
            e => ClientError::said(|| e.to_string()),
        })
    }

    /// Nothing outlives a client that keeps nothing.
    pub(super) fn drop_unkept(&self) {
        if self.inner.opts.data_dir.is_none() {
            let all = std::mem::take(&mut self.inner.schedule.lock().unwrap().items);
            all.iter().for_each(|s| remove_files(&paths(&s.draft.files)));
        }
    }

    /// At start: what's waiting is waiting still.
    pub(super) fn restore_scheduled(&self) {
        let Some(store) = self.inner.store.lock().unwrap().clone() else { return };
        let dir = self.later_dir();
        let (mut items, mut cut) = (vec![], vec![]);
        let (kept, unreadable) = store.read_scheduled();
        self.tell_unreadable(unreadable, store.unseen_unreadable());
        for mut s in kept {
            if s.making {
                // Some of its files may be ours by now, and the app's own
                // copies don't outlive it. What was typed does.
                for i in 0..s.draft.files.len() {
                    let _ = std::fs::remove_dir_all(dir.join(format!("{}-{i}", s.id)));
                }
                s.draft.files.clear();
                (s.making, s.draft.view_once, s.missed) = (false, false, Some(scheduled::CUT_COPYING.to_string()));
                cut.push((s.clone(), scheduled::CUT_COPYING.text()));
                if s.draft.text.trim().is_empty() {
                    self.forget_scheduled(s.id);
                    continue;
                }
                if let Err(e) = self.keep_scheduled(&s) {
                    tracing::warn!("{e}");
                }
            }
            crate::outbox::scheduled_follow(&dir, s.id, &mut s.draft.files);
            if std::mem::take(&mut s.open) {
                s.missed = Some(scheduled::CUT_OFF.to_string());
                if let Err(e) = self.keep_scheduled(&s) {
                    tracing::warn!("{e}");
                }
                cut.push((s.clone(), scheduled::CUT_OFF.text()));
            }
            items.push(s);
        }
        if items.is_empty() && cut.is_empty() {
            return;
        }
        tracing::info!("{} message(s) scheduled", items.len());
        self.inner.schedule.lock().unwrap().items = items;
        for (s, why) in cut {
            self.tell_missed(&s.group, s.server.as_ref(), &s.title, why);
        }
    }

    /// The demo's last world's (`demo::carry_sends`), into the chats of
    /// those names here; ones whose chat or thread isn't here are dropped.
    /// Their files are in `old`, that world's outbox.
    pub(crate) fn adopt_scheduled(&self, old: &std::path::Path, kept: Vec<Scheduled>) {
        for mut s in kept {
            let files = std::mem::take(&mut s.draft.files);
            let Some(g) = self.find_place(&s.place).filter(|_| !s.making && s.draft.thread.is_none()) else { continue };
            s.group = g;
            // What it answered was that world's.
            s.draft.reply_to = None;
            s.server = self.inner.engine.lock().unwrap().locate(&g).map(|(s, _)| s.manifest.server_id.clone());
            for (i, f) in files.iter().enumerate().filter(|(_, f)| std::path::Path::new(f).starts_with(old)) {
                match crate::outbox::keep_for_later(&self.later_dir(), s.id, i, f, self.vault()) {
                    Ok(f) => s.draft.files.push(f),
                    Err(e) => tracing::warn!("a scheduled file didn't come along: {e}"),
                }
            }
            if self.keep_scheduled(&s).is_ok() {
                self.inner.schedule.lock().unwrap().items.push(s);
            }
        }
        self.emit(vec![Change::Scheduled]);
    }

    /// Tests, and the demo's shots of one that's late: its time is `due`,
    /// past or not.
    #[doc(hidden)]
    pub fn debug_scheduled_due(&self, id: u64, due: u64) -> CResult<()> {
        self.change_scheduled(id, |s| s.due = due)
    }

    /// Tests: one that can't be read back, as if found at the start.
    #[doc(hidden)]
    pub fn debug_unreadable(&self, one: scheduled::Unreadable) {
        self.inner.schedule.lock().unwrap().unreadable.push(one);
        self.emit(vec![Change::Scheduled]);
    }

    /// Tests: somebody sets the clock, `ms` on from what it was at the
    /// start. (What's scheduled goes by it; nothing else hears of it.)
    #[doc(hidden)]
    pub fn debug_clock(&self, ms: i64) {
        self.inner.schedule.lock().unwrap().skew = ms;
    }

    fn scheduled_title(&self, s: &Scheduled) -> String {
        if self.nowhere(s).is_some() {
            return s.title.clone();
        }
        self.inner.engine.lock().unwrap().place_title(&s.group)
    }

    fn scheduled_view(&self, s: &Scheduled, now: u64) -> View {
        let gone = self.nowhere(s).is_some();
        let title = self.scheduled_title(s);
        let d = &s.draft;
        let files = d.files.iter().enumerate().map(|(i, p)| {
            let (width, height) = image_size(p).unwrap_or((0, 0));
            Attachment {
                id: format!("{FILE}{}:{i}", s.id),
                content_type: content_type_of(p).into(),
                file_name: std::path::Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()),
                size: crate::at_rest::file_len(p).unwrap_or(0),
                width,
                height,
                voice: false,
                gif: false,
            }
        });
        let attachments = files.collect();
        let e = self.inner.engine.lock().unwrap();
        let manifest = e.locate(&s.group).map(|(s, _)| &s.manifest);
        let (body, ranges) = crate::rich::compose(&crate::emoji::expand_shortcodes(d.text.trim_end(), manifest));
        let quote = d.reply_to.as_ref().and_then(|r| e.find_message(r)).map(|m| {
            let from = d.reply_to.as_ref().map_or(s.group, |r| r.group);
            let (text, ranges) = e.passed(&from, m);
            Quote { author: m.author.clone(), sent_at: m.sent_at, text, ranges, group: (from != s.group).then_some(from) }
        });
        let message = crate::engine::StoredMessage {
            author: e.me().clone(),
            sent_at: s.due,
            received_at: s.due,
            body,
            quote,
            sticker: None,
            attachments,
            edited: false,
            deleted: false,
            expires_in: None,
            expire_start: None,
            view_once: false,
            once: None,
            ranges,
            poll: None,
            previews: vec![],
            imported: None,
            call: None,
            special: None,
            viewed_by: vec![],
            server_guid: None,
            was_in_card: false,
        };
        let thread_name = d.thread.as_ref().and_then(|t| manifest?.threads.get(t)).map(|t| t.name.clone());
        View {
            id: s.id,
            group: s.group.to_base64(),
            server: s.server.as_ref().map(|s| s.0.clone()),
            title,
            thread: d.thread.clone(),
            thread_line: thread_name.map(|n| crate::tr!("In {thread}", in "the thread a scheduled message goes to", thread = n)),
            message: e.unsent_view(&s.group, &message),
            source: d.text.clone(),
            due: s.due,
            missed: s.stopped(now).map(scheduled::missed_line),
            view_once: d.view_once,
            actions: scheduled::actions(gone, !d.text.trim().is_empty()),
        }
    }

    /// The bytes behind a scheduled message's file id.
    pub(super) fn scheduled_file(&self, id: &str) -> Option<CResult<Vec<u8>>> {
        let (id, i) = id.strip_prefix(FILE)?.split_once(':')?;
        let (id, i): (u64, usize) = (id.parse().ok()?, i.parse().ok()?);
        let path = self.inner.schedule.lock().unwrap().items.iter().find(|s| s.id == id)?.draft.files.get(i)?.clone();
        Some(self.vault().read(&path).map_err(|e| ClientError::Io(e.to_string())))
    }
}

/// A scheduled message's files' ids begin so.
const FILE: &str = "scheduled:";

fn paths(files: &[String]) -> Vec<PathBuf> {
    files.iter().map(PathBuf::from).collect()
}

fn just_went() -> ClientError {
    ClientError::Invalid(scheduled::JUST_WENT.into())
}

/// Not being changed any more. What to say, if its time came meanwhile.
fn close(s: &mut Scheduled, now: u64) -> Option<&'static str> {
    if !std::mem::take(&mut s.open) || s.due > now || s.missed.is_some() {
        return None;
    }
    s.missed = Some(scheduled::WHILE_OPEN.to_string());
    Some(scheduled::PASSED_MEANWHILE.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that slept may have been removed from a chat meanwhile:
    /// nothing goes until we hear, or enough time has passed that a dead
    /// connection would have been found.
    #[test]
    fn after_a_sleep_we_wait_to_hear() {
        let mut s = Schedule::default();
        assert!(!s.caught_up(), "nothing heard since the start");
        s.look(1_000_000);
        s.known = Known::CaughtUp;
        s.look(1_000_100);
        assert!(s.caught_up(), "no sleep");
        s.look(1_000_100 + 3_600_000);
        assert!(!s.caught_up(), "an hour gone while our own clock stood still");
        s.known = Known::CaughtUp;
        assert!(s.caught_up());
        // Woken a while ago, and nothing said the connection was dead.
        if let Some(then) = Instant::now().checked_sub(AWAKE) {
            s.known = Known::Woke(then);
            assert!(s.caught_up());
        }
        // Asleep before anything was heard: still nothing heard.
        let mut s = Schedule::default();
        s.look(1_000_000);
        s.look(9_000_000);
        assert!(matches!(s.known, Known::Not));
        // The clock put back isn't a sleep.
        let mut s = Schedule { known: Known::CaughtUp, ..Default::default() };
        s.look(9_000_000);
        s.look(1_000_000);
        assert!(s.caught_up());
    }
}
