//! Discord's inbox of recent mentions (Ctrl/⌘+I; the phone's "@" on the
//! rail): messages that mention us, from every server and chat, newest
//! first, each with where it was so the apps can jump there.
//!
//! A message mentions us when it @s us by name, @s a role we have, or is
//! an @everyone or @here from someone allowed to send one; or when it
//! replies to one of our messages outside a 1:1 chat (there everything is
//! to us, and the chat's own unread count says so). [`Engine::mention_in`]
//! decides, both here and for the mention badges as messages arrive, so
//! the badges count what the inbox lists as unread.
//!
//! Only each chat's newest [`PER_CHAT`] messages are looked at, as
//! [`super::unread::SCAN`] bounds the NEW line: older mentions would need
//! thousands of rows built to jump to.

use super::*;

/// How many of each chat's newest messages the inbox looks through.
pub const PER_CHAT: usize = 300;

/// How a message mentions us.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MentionKind {
    /// @us, by name.
    Me,
    /// A role we have.
    Role,
    /// @everyone or @here.
    Everyone,
    /// A reply to one of our messages.
    Reply,
}

/// A message in the inbox.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxItem {
    pub message: MessageView,
    pub kind: MentionKind,
    /// The server it's in, and its name; none for Home's chats.
    pub server: Option<String>,
    pub server_name: Option<String>,
    /// The channel's name (without "#"), or the chat's.
    pub chat: String,
    /// "text", "announcement", "forum", "media", "voice", "stage", or
    /// "dm" and "group" for Home's chats, for its icon.
    pub chat_kind: String,
    /// The thread it's in: the jump opens the thread there.
    pub thread: Option<String>,
    pub thread_name: Option<String>,
    /// After where we'd read the chat to.
    pub unread: bool,
    /// Where it was, in words (crate::inbox_words::place).
    #[serde(default)]
    pub place: String,
    /// Why it's here when it isn't an @ of us by name: "replied to you".
    #[serde(default)]
    pub why: Option<String>,
    /// What it has besides its text, or instead: "Poll: Lunch?", "Sticker",
    /// "2 attachments", "This message was deleted.".
    #[serde(default)]
    pub preview: Option<String>,
    /// How a screen reader says where it was, before the message's own
    /// words (`spoken::inbox`).
    #[serde(default)]
    pub spoken: String,
}

/// A mention found, before it's made a view.
struct Hit {
    group: GroupId,
    msg: StoredMessage,
    kind: MentionKind,
    thread: Option<String>,
}

impl Engine {
    /// Whether, and how, a message from `author` in `group` mentions us.
    pub(crate) fn mention_in(
        &self,
        group: &GroupId,
        author: &Aci,
        sent_at: u64,
        body: &str,
        ranges: &[rich::BodyRange],
        quote: Option<&Quote>,
    ) -> Option<MentionKind> {
        if author == &self.me {
            return None;
        }
        if rich::mentions(ranges, &self.me) {
            return Some(MentionKind::Me);
        }
        let manifest = self.server_of_group(group);
        if let Some(m) = manifest {
            if let Some(me) = m.members.get(&self.me) {
                let g = m.group_mentions(body, ranges, author);
                if g.roles.iter().any(|r| me.roles.contains(r)) {
                    return Some(MentionKind::Role);
                }
                if g.everyone {
                    return Some(MentionKind::Everyone);
                }
            }
        }
        let q = quote.filter(|q| q.author == self.me && q.sent_at != 0)?;
        if dm_peer(group).is_some() {
            return None;
        }
        // A thread's messages reply to its root to say they're in it (see
        // `thread_of`): that's no reply to whoever started the thread.
        let to_root = |m: &Manifest| {
            let Some(ch) = m.channel_by_group(group) else { return false };
            m.threads.values().any(|t| t.channel == ch.id && (&t.root_author, t.root_sent_at) == (&q.author, q.sent_at) && sent_at + 60_000 >= t.created_at)
        };
        (!manifest.is_some_and(to_root)).then_some(MentionKind::Reply)
    }

    /// The newest `limit` messages that mention us, newest first, from
    /// every chat the apps list (see [`PER_CHAT`]).
    pub fn inbox(&self, limit: usize) -> Vec<InboxItem> {
        let mut hits = self.inbox_hits();
        hits.truncate(limit);
        hits.into_iter().map(|h| self.inbox_item(h)).collect()
    }

    /// The chats with unread messages in the inbox: what Mark all read
    /// reads.
    pub fn inbox_unread_chats(&self) -> Vec<GroupId> {
        let read = |g: &GroupId| self.activity.get(g).map(|a| a.read_up_to).unwrap_or(0);
        let chats: BTreeSet<GroupId> = self.inbox_hits().into_iter().filter(|h| h.msg.sent_at > read(&h.group)).map(|h| h.group).collect();
        chats.into_iter().collect()
    }

    fn inbox_hits(&self) -> Vec<Hit> {
        let mut hits = vec![];
        for g in self.groups.keys().filter(|g| self.in_inbox(g)) {
            let roots = self.server_of_group(g).map(|m| self.thread_roots(m, g)).unwrap_or_default();
            let mut memo = HashMap::new();
            for msg in self.newest(g, PER_CHAT) {
                if msg.deleted {
                    continue;
                }
                let Some(kind) = self.mention_in(g, &msg.author, msg.sent_at, &msg.body, &msg.ranges, msg.quote.as_ref()) else { continue };
                let thread = if roots.is_empty() { None } else { self.thread_of(g, &roots, &msg, &mut memo) };
                hits.push(Hit { group: *g, msg, kind, thread });
            }
        }
        hits.sort_by(|a, b| (b.msg.sent_at, &b.msg.author).cmp(&(a.msg.sent_at, &a.msg.author)));
        hits
    }

    /// Chats the inbox looks in: what the apps list, as they show it. Not
    /// control groups, channels we can't see, age-restricted ones not yet
    /// confirmed, plain chats hidden by "Hide and mute plain Signal
    /// chats" (which badge nothing either), or the app's own groups.
    fn in_inbox(&self, g: &GroupId) -> bool {
        if self.looks_like_control(g) || self.age_gated(g) || self.plain_hidden(g) || self.app_group(g) {
            return false;
        }
        match self.locate(g) {
            Some((_, None)) => false,
            Some((s, Some(c))) => s.manifest.can_view(&self.me, c),
            None => self.groups.get(g).is_some_and(|i| i.members.contains(&self.me)),
        }
    }

    /// A chat's newest `n` messages, oldest first, wherever they are
    /// (memory, waiting to be written, disk), without loading them into
    /// memory: the inbox looks through every chat, and shouldn't push the
    /// ones being read out of the memory budget.
    fn newest(&self, g: &GroupId, n: usize) -> Vec<StoredMessage> {
        let held = self.messages.get(g);
        let whole = self.store.is_none() || (self.loaded.contains(g) && (self.complete.contains(g) || held.is_some_and(|l| l.len() >= n)));
        let mut all: BTreeMap<(u64, Aci), StoredMessage> = BTreeMap::new();
        if !whole {
            if let Some(store) = &self.store {
                // Expired but not yet erased from disk: ask for that many more.
                let skip = self.removed.iter().filter(|r| r.group == *g).count();
                for m in store.recent(g, None, n + skip) {
                    all.insert((m.sent_at, m.author.clone()), m);
                }
            }
        }
        // Newer copies (edited or deleted since) win over the disk's.
        for m in self.pending.get(g).into_iter().flatten().chain(held.into_iter().flatten()) {
            all.insert((m.sent_at, m.author.clone()), m.clone());
        }
        let mut v: Vec<StoredMessage> =
            all.into_values().filter(|m| !self.removed.contains(&MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at })).collect();
        let extra = v.len().saturating_sub(n);
        v.drain(..extra);
        v
    }

    fn inbox_item(&self, h: Hit) -> InboxItem {
        let located = self.locate(&h.group);
        let manifest = located.map(|(s, _)| &s.manifest);
        let (chat, chat_kind) = match located {
            Some((_, Some(c))) => (c.name.clone(), channel_kind(c)),
            _ => match dm_peer(&h.group) {
                Some(p) => (self.dm_name(&p), "dm"),
                None => (self.groups.get(&h.group).map(|i| i.title.clone()).unwrap_or_default(), "group"),
            },
        };
        let read = self.activity.get(&h.group).map(|a| a.read_up_to).unwrap_or(0);
        let message = self.message_view(&h.group, &h.msg, manifest);
        let thread_name = h.thread.as_ref().and_then(|t| manifest?.threads.get(t)).map(|t| t.name.clone());
        let server_name = manifest.map(|m| m.name.clone());
        let place = crate::inbox_words::place(&chat, chat_kind, thread_name.as_deref(), server_name.as_deref());
        let (why, unread) = (crate::inbox_words::why(h.kind), h.msg.sent_at > read);
        InboxItem {
            spoken: crate::spoken::inbox(&place, why, unread),
            place,
            why: why.map(str::to_string),
            preview: crate::inbox_words::preview(&message),
            message,
            kind: h.kind,
            server: manifest.map(|m| m.server_id.0.clone()),
            server_name,
            chat,
            chat_kind: chat_kind.into(),
            thread_name,
            thread: h.thread,
            unread,
        }
    }
}

/// A channel's kind as the apps name it (as in `channels`).
fn channel_kind(c: &Channel) -> &'static str {
    match c.kind {
        _ if c.media => "media",
        _ if c.forum => "forum",
        ChannelKind::Text => "text",
        ChannelKind::Announcement => "announcement",
        ChannelKind::Voice => "voice",
        ChannelKind::Stage => "stage",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{BodyRange, RangeKind};

    const ME: &str = "00000000-0000-4000-8000-00000000000a";
    const ADA: &str = "00000000-0000-4000-8000-00000000000b";
    const BOB: &str = "00000000-0000-4000-8000-00000000000c";

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn group(n: u8, title: &str) -> (GroupId, BackendEvent) {
        let id = GroupId([n; 32]);
        let info = GroupInfo {
            group: GroupRef { id, master_key: None },
            title: title.into(),
            description: String::new(),
            members: [aci(ME), aci(ADA), aci(BOB)].into(),
            admins: BTreeSet::new(),
            announcement_only: false,
            pending: BTreeSet::new(),
            requesting: BTreeSet::new(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
        };
        (id, BackendEvent::GroupUpdated { info })
    }

    fn say(e: &mut Engine, g: GroupId, who: &str, at: u64, body: &str, ranges: Vec<BodyRange>, quote: Option<(&str, u64)>) {
        e.handle(BackendEvent::Message {
            group: g,
            author: aci(who),
            sent_at: at,
            body: body.into(),
            quote: quote.map(|(a, t)| Quote { author: aci(a), sent_at: t, text: String::new(), ranges: vec![] }),
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: MessageMeta { ranges, ..Default::default() },
        });
    }

    fn at_me() -> Vec<BodyRange> {
        vec![BodyRange { start: 3, length: 1, kind: RangeKind::Mention { aci: aci(ME) } }]
    }

    fn mentions(e: &Engine, g: &GroupId) -> u32 {
        e.activity.get(g).map(|a| a.mentions).unwrap_or(0)
    }

    /// @us and replies to us, newest first across chats; not our own
    /// messages, someone else's mention, or a reply in a 1:1 chat.
    #[test]
    fn mentions_and_replies_newest_first() {
        let mut e = Engine::new(aci(ME));
        let (friends, ev) = group(1, "Friends");
        e.handle(ev);
        let (club, ev) = group(2, "Book club");
        e.handle(ev);
        let dm = dm_group(&aci(ADA)).unwrap();
        say(&mut e, friends, ME, 100, "my question", vec![], None);
        say(&mut e, friends, ADA, 200, "hi \u{FFFC}", at_me(), None);
        say(&mut e, club, BOB, 300, "an answer", vec![], Some((ME, 100)));
        say(&mut e, friends, BOB, 400, "hi \u{FFFC}", vec![BodyRange { start: 3, length: 1, kind: RangeKind::Mention { aci: aci(ADA) } }], None);
        say(&mut e, friends, ME, 500, "hi \u{FFFC}", at_me(), None);
        say(&mut e, dm, ADA, 600, "sure", vec![], Some((ME, 100)));
        say(&mut e, dm, ADA, 700, "hey \u{FFFC}", at_me(), None);
        let items = e.inbox(50);
        let ada = e.dm_name(&aci(ADA));
        let got: Vec<(u64, MentionKind, &str, &str, bool)> =
            items.iter().map(|i| (i.message.sent_at, i.kind, i.chat.as_str(), i.chat_kind.as_str(), i.unread)).collect();
        assert_eq!(
            got,
            [
                (700, MentionKind::Me, ada.as_str(), "dm", true),
                (300, MentionKind::Reply, "Book club", "group", true),
                // Read: we wrote in Friends after it (engine/acted.rs).
                (200, MentionKind::Me, "Friends", "group", false),
            ]
        );
        assert!(items.iter().all(|i| i.server.is_none() && i.thread.is_none()));
        assert_eq!(e.inbox(2).len(), 2, "the newest within the limit");
        // The badges count the same: the unread ones.
        assert_eq!((mentions(&e, &friends), mentions(&e, &club), mentions(&e, &dm)), (0, 1, 1));
    }

    /// Read chats' mentions stay, marked read; Mark all read reads the
    /// chats with unread ones.
    #[test]
    fn read_and_unread() {
        let mut e = Engine::new(aci(ME));
        let (friends, ev) = group(1, "Friends");
        e.handle(ev);
        let (club, ev) = group(2, "Book club");
        e.handle(ev);
        say(&mut e, friends, ADA, 200, "hi \u{FFFC}", at_me(), None);
        say(&mut e, club, BOB, 300, "hi \u{FFFC}", at_me(), None);
        e.mark_read(&friends);
        let unread: Vec<(u64, bool)> = e.inbox(50).iter().map(|i| (i.message.sent_at, i.unread)).collect();
        assert_eq!(unread, [(300, true), (200, false)]);
        assert_eq!(e.inbox_unread_chats(), [club]);
        say(&mut e, friends, ADA, 400, "again \u{FFFC}", at_me(), None);
        let mut chats = e.inbox_unread_chats();
        chats.sort();
        assert_eq!(chats, [friends, club]);
        for g in &chats {
            e.mark_read(g);
        }
        assert!(e.inbox_unread_chats().is_empty());
        assert!(e.inbox(50).iter().all(|i| !i.unread));
        assert_eq!(e.inbox(50).len(), 3, "still listed, read");
    }

    /// Deleted messages leave; only the newest PER_CHAT of a chat are
    /// looked at; hidden plain chats aren't.
    #[test]
    fn deleted_old_and_hidden_ones_are_left_out() {
        let mut e = Engine::new(aci(ME));
        let (friends, ev) = group(1, "Friends");
        e.handle(ev);
        say(&mut e, friends, ADA, 1, "first \u{FFFC}", at_me(), None);
        say(&mut e, friends, ADA, 2, "gone \u{FFFC}", at_me(), None);
        e.handle(BackendEvent::Delete { group: friends, author: aci(ADA), target_sent_at: 2 });
        assert_eq!(e.inbox(50).iter().map(|i| i.message.sent_at).collect::<Vec<_>>(), [1]);
        for i in 0..PER_CHAT as u64 {
            say(&mut e, friends, BOB, 10 + i, "chatter", vec![], None);
        }
        assert!(e.inbox(50).is_empty(), "too far back");
        say(&mut e, friends, ADA, 10_000, "now \u{FFFC}", at_me(), None);
        assert_eq!(e.inbox(50).len(), 1);
        e.chats.hide_plain = true;
        assert!(e.inbox(50).is_empty(), "hidden");
    }
}
