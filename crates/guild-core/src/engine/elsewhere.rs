//! Whether another of the account's own devices is in use, so a message
//! waits a little before it notifies here: it may well be read there (see
//! docs/design/notifications.md, Another device in use). The wait itself is
//! `notify_fold`'s; this says which messages have one.
//!
//! What counts is Signal-Android's (`SyncMessageProcessor`, wherever it
//! sets `lastSyncMessageSeenTimeMs`): a read, viewed or view-once sync, and
//! anything of ours sent from there, a reaction or a delete too. By when
//! we hear of it, not when it was: catching up after a while offline, the
//! reads that go with the messages are on their way as well. Not what our
//! app does there by itself (its control messages, a followed post passed
//! on), or two computers of ours would hold each other's notifications up
//! for good.
//!
//! The apps hold a waiting message in memory only. If ours ends meanwhile,
//! nobody would ever hear of it, so the chat remembers from where on it
//! owes (`Activity::owed`) until the app has had time to show it, and the
//! next run's app gets it as it starts. Better one buzz too many than a
//! message lost.

use super::*;

/// Another device counts as in use this long after it was last heard of:
/// Signal-Android's `DESKTOP_ACTIVITY_PERIOD`, and Signal-iOS's minute.
const IN_USE_MS: u64 = 60_000;
/// By then the app has shown a message that waited: both of
/// `notify_fold`'s waits, the gathering, and the sender's picture.
const SHOWN_BY_MS: u64 = 15_000;
/// Messages owed that are told of in one chat, the newest, and those kept
/// track of.
const OWED: usize = 200;

#[derive(Default)]
pub(super) struct Elsewhere {
    /// When another device of ours last did something (ms; 0: never).
    seen: u64,
    /// Each chat's waiting messages: when they came, when they were sent.
    waiting: HashMap<GroupId, Vec<(u64, u64)>>,
    /// Chats the last run owed something: from and to (sent).
    before: HashMap<GroupId, (u64, u64)>,
}

impl Engine {
    /// Someone's using another of our devices, as `ev` shows. (Messages are
    /// looked at as they're taken in: `sent_elsewhere`.)
    pub(super) fn notice_device(&mut self, ev: &BackendEvent) {
        let me = &self.me;
        let used = match ev {
            BackendEvent::ReadSync { reads } => !reads.is_empty(),
            BackendEvent::ViewedSync { .. } | BackendEvent::ViewOnceOpened { .. } | BackendEvent::StorySent { .. } => true,
            BackendEvent::Reaction { author, .. }
            | BackendEvent::Delete { author, .. }
            | BackendEvent::AdminDelete { author, .. }
            | BackendEvent::PollVote { author, .. }
            | BackendEvent::PollEnd { author, .. }
            | BackendEvent::Pin { author, .. } => author == me,
            _ => false,
        };
        if used {
            self.device_used();
        }
    }

    pub(super) fn device_used(&mut self) {
        self.elsewhere.seen = now_ms();
    }

    /// Never for a clock put back: then nobody knows, and it notifies.
    pub(super) fn used_elsewhere(&self, now: u64) -> bool {
        now.checked_sub(self.elsewhere.seen).is_some_and(|ago| ago < IN_USE_MS)
    }

    /// A message sent at `sent_at` waits, from `now`.
    pub(super) fn owe(&mut self, group: GroupId, sent_at: u64, now: u64) {
        let w = self.elsewhere.waiting.entry(group).or_default();
        if w.len() < OWED {
            w.push((now, sent_at));
        }
        self.set_owed(group);
    }

    /// The apps have shown what waited long enough ago. Often (the save
    /// loop's).
    pub fn settle_owed(&mut self, now: u64) {
        let groups: Vec<GroupId> = self.elsewhere.waiting.keys().copied().collect();
        for g in groups {
            let w = self.elsewhere.waiting.get_mut(&g).expect("just listed");
            let n = w.len();
            w.retain(|(came, _)| now.checked_sub(*came).is_some_and(|ago| ago < SHOWN_BY_MS));
            if w.len() == n {
                continue;
            }
            if w.is_empty() {
                self.elsewhere.waiting.remove(&g);
            }
            self.set_owed(g);
        }
        self.settle_reactions(now, SHOWN_BY_MS);
    }

    fn set_owed(&mut self, g: GroupId) {
        let live = self.elsewhere.waiting.get(&g).into_iter().flatten().map(|(_, sent)| *sent);
        let owed = live.chain(self.elsewhere.before.get(&g).map(|(from, _)| *from)).min().unwrap_or(0);
        let a = self.activity.entry(g).or_default();
        if a.owed == owed {
            return;
        }
        a.owed = owed;
        if self.store.is_some() {
            self.dirty_activity.insert(g);
        } else {
            self.state_dirty = true;
        }
    }

    /// What the last run left owing, from its saved chats.
    pub(super) fn load_owed(&mut self) {
        self.elsewhere.before = self.activity.iter().filter(|(_, a)| a.owed != 0).map(|(g, a)| (*g, (a.owed, a.last))).collect();
    }

    /// What an app that starts showing notifications folds first: the chats
    /// with nothing unread ([`Engine::read_chats`]), whose notifications may
    /// be up still, and the messages the last run ended before it could
    /// show, if they're unread. Those once: they're owed again until this
    /// run's app has had its time.
    pub fn notes_at_start(&mut self, now: u64) -> Vec<Notification> {
        let mut out = self.read_chats();
        for (g, (from, to)) in std::mem::take(&mut self.elsewhere.before) {
            let read = self.activity.get(&g).map_or(0, |a| a.read_up_to);
            let refs: Vec<MessageRef> = self.others_after(&g, read.max(from.saturating_sub(1))).into_iter().filter(|r| r.sent_at <= to).collect();
            for r in &refs[refs.len().saturating_sub(OWED)..] {
                let Some(m) = self.lookup(r).filter(|m| !m.deleted) else { continue };
                let mention = self.mention_in(&g, &m.author, m.sent_at, &m.body, &m.ranges, m.quote.as_ref());
                if let Some(note) = self.notification_of(g, &m, mention.is_some_and(|k| k != inbox::MentionKind::Reply)) {
                    out.push(note);
                    self.owe(g, m.sent_at, now);
                }
            }
            self.set_owed(g);
        }
        out.extend(self.reactions_owed(now));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: GroupId = GroupId([7; 32]);

    fn msg(author: &str, sent_at: u64, meta: MessageMeta) -> BackendEvent {
        BackendEvent::Message { group: G, author: Aci(author.into()), sent_at, body: "hi".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta }
    }

    fn waits(e: &mut Engine) -> Vec<bool> {
        e.take_notifications().into_iter().filter(|n| n.read.is_none()).map(|n| n.wait).collect()
    }

    #[test]
    fn a_minute_from_when_it_was_last_heard_of() {
        let mut e = Engine::new(Aci("me".into()));
        assert!(!e.used_elsewhere(now_ms()));
        e.elsewhere.seen = 1_000_000;
        assert!(e.used_elsewhere(1_000_000) && e.used_elsewhere(1_059_999));
        assert!(!e.used_elsewhere(1_060_000));
        assert!(!e.used_elsewhere(999_999), "the clock was put back");
    }

    #[test]
    fn what_counts_as_using_another_device() {
        let me = || Aci("me".into());
        let r = MessageRef { group: G, author: Aci("ada".into()), sent_at: 1 };
        let react = |author: Aci| BackendEvent::Reaction { group: G, author, target: r.clone(), emoji: "👍".into(), remove: false, at: 5 };
        for (ev, used) in [
            (BackendEvent::ReadSync { reads: vec![(Aci("ada".into()), 99)] }, true),
            (BackendEvent::ViewedSync { viewed: vec![(Aci("ada".into()), 1)] }, true),
            (BackendEvent::ViewOnceOpened { author: Aci("ada".into()), sent_at: 1 }, true),
            (react(me()), true),
            (react(Aci("bo".into())), false),
            (BackendEvent::Delete { group: G, author: me(), target_sent_at: 3 }, true),
            (BackendEvent::Typing { group: G, author: Aci("bo".into()), started: true }, false),
            (BackendEvent::Connection { connected: true }, false),
            (BackendEvent::StorageChanged, false),
            (msg("me", 6, Default::default()), true),
            (msg("me", 6, MessageMeta { call: Some(Default::default()), ..Default::default() }), false),
            (msg("bo", 6, Default::default()), false),
        ] {
            let mut e = Engine::new(me());
            let what = format!("{ev:?}");
            e.handle(ev);
            assert_eq!(e.elsewhere.seen != 0, used, "{what}");
        }
        // Reading, and sending, here.
        let mut e = Engine::new(me());
        e.handle(msg("ada", 1, Default::default()));
        e.mark_read(&G);
        e.record_sent(G, 9, &OutgoingMessage { body: "hello".into(), ..Default::default() });
        assert_eq!(e.elsewhere.seen, 0);
    }

    /// A message waits, a mention too; a call never. What waits is owed
    /// until the app has had its time, whatever comes after it.
    #[test]
    fn what_waits_is_owed_for_a_while() {
        let mut e = Engine::new(Aci("me".into()));
        e.handle(msg("ada", 10, Default::default()));
        e.device_used();
        e.handle(msg("ada", 20, Default::default()));
        e.handle(msg("ada", 30, MessageMeta { call: Some(Default::default()), ..Default::default() }));
        e.handle(msg("ada", 40, Default::default()));
        assert_eq!(waits(&mut e), [false, true, false, true]);
        assert_eq!(e.activity[&G].owed, 20);
        let w = e.elsewhere.waiting.get_mut(&G).unwrap();
        (w[0].0, w[1].0) = (1_000, 9_000);
        e.settle_owed(1_000 + SHOWN_BY_MS);
        assert_eq!(e.activity[&G].owed, 40, "the later one still");
        e.settle_owed(9_000 + SHOWN_BY_MS);
        assert_eq!(e.activity[&G].owed, 0);
        assert!(e.elsewhere.waiting.is_empty());
    }
}
