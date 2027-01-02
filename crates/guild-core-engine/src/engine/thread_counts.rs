//! The threads started from a page of messages, each with how many replies it
//! has and when the last came, in one go through the chat's messages. Each
//! counted for itself went through all of them again, at every load of a
//! chat's page.

use super::*;

#[cfg(test)]
thread_local! {
    /// How often this test went through a chat's messages to count.
    pub(super) static TALLIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A chat's threads by their root, and the tallies of those on a page.
#[derive(Default)]
pub(super) struct Started<'a> {
    roots: HashMap<(Aci, u64), &'a Thread>,
    tallies: HashMap<String, (u32, u64)>,
}

impl Engine {
    /// `roots`: [`Self::thread_roots`]'.
    pub(super) fn started<'a>(&self, g: &GroupId, roots: HashMap<(Aci, u64), &'a Thread>, page: &[&StoredMessage]) -> Started<'a> {
        let first = page.iter().filter_map(|m| roots.get(&(m.author.clone(), m.sent_at))).map(|t| t.since()).min();
        let tallies = first.map(|from| self.thread_tallies(g, &roots, from)).unwrap_or_default();
        Started { roots, tallies }
    }

    /// [`Self::started`] for one message by itself. Few start a thread, so
    /// the others cost only the look.
    pub(super) fn started_alone<'a>(&self, m: Option<&'a Manifest>, g: &GroupId, msg: &StoredMessage) -> Started<'a> {
        let is_root = |t: &Thread| t.root_sent_at == msg.sent_at && t.root_author == msg.author;
        match m {
            Some(m) if m.threads.values().any(is_root) => self.started(g, self.thread_roots(m, g), &[msg]),
            _ => Started::default(),
        }
    }

    /// The thread started from `msg`, if one was.
    pub(super) fn started_from(&self, m: &Manifest, g: &GroupId, msg: &StoredMessage, all: &Started) -> Option<ThreadView> {
        let t = all.roots.get(&(msg.author.clone(), msg.sent_at))?;
        Some(self.thread_view(m, g, t, all.tallies.get(&t.id).copied()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MessageMeta;

    const ME: &str = "00000001-0000-4000-8000-000000000001";
    const ADA: &str = "00000002-0000-4000-8000-000000000002";

    /// Twenty messages of Ada's, 1 to 20, each with a thread of as many
    /// replies (but the first's, which has none).
    fn world() -> (Engine, GroupId) {
        let (me, ada, g) = (Aci::new(ME), Aci::new(ADA), GroupId([2; 32]));
        let mut e = Engine::new(me.clone());
        let mut m = Manifest::new("Night Owls", me.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.channels.push_back(Channel {
            id: ChannelId("general".into()),
            group: GroupRef { id: g, master_key: None },
            name: "general".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        });
        for n in 1..=20 {
            let id = format!("t{n}");
            m.threads.insert(id.clone(), Thread { id: id.clone(), channel: ChannelId("general".into()), root_author: ada.clone(), root_sent_at: n, name: id, created_by: ada.clone(), created_at: n, archived: false, tags: BTreeSet::new() });
        }
        e.servers.insert(m.server_id.clone(), ServerState::new(m));
        let mut say = |author: &Aci, at: u64, quote: Option<u64>| {
            let quote = quote.map(|sent_at| Quote { author: ada.clone(), sent_at, text: String::new(), ..Default::default() });
            e.handle(BackendEvent::Message { group: g, author: author.clone(), sent_at: at, body: format!("number {at}"), quote, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() });
        };
        (1..=20).for_each(|n| say(&ada, n, None));
        for n in 2..=20 {
            (1..=n).for_each(|i| say(&me, n * 1000 + i, Some(n)));
        }
        (e, g)
    }

    #[test]
    fn a_page_of_roots_is_counted_in_one_go() {
        let (e, g) = world();
        TALLIED.set(0);
        let page = e.messages_view(&g, 50, None);
        assert_eq!(TALLIED.get(), 1, "times through the chat's messages");
        let got: Vec<(u64, u32, u64)> = page.iter().map(|v| (v.sent_at, v.thread.as_ref().map_or(0, |t| t.count), v.thread.as_ref().map_or(0, |t| t.last_at))).collect();
        let want: Vec<(u64, u32, u64)> = (1..=20).map(|n| (n, if n == 1 { 0 } else { n as u32 }, if n == 1 { 1 } else { n * 1001 })).collect();
        assert_eq!(got, want);
        // As the list of threads says, and each message by itself.
        let (threads, m) = (e.threads_view(&g), e.server_of_group(&g));
        for v in &page {
            let t = threads.iter().find(|t| t.root_sent_at == v.sent_at);
            assert!(t.is_some() && v.thread.as_ref() == t);
            let msg = e.lookup(&MessageRef { group: g, author: Aci::new(ADA), sent_at: v.sent_at }).unwrap();
            assert_eq!(e.message_view(&g, &msg, m).thread.as_ref(), t);
        }
    }

    /// A bridged thread can have more in it than came after its root
    /// ([`Thread::since`]).
    #[test]
    fn what_is_older_than_the_root_counts_too() {
        let (mut e, g) = world();
        for s in e.servers.values_mut() {
            s.manifest.threads.get_mut("t20").unwrap().created_at = 5;
        }
        let quote = Quote { author: Aci::new(ADA), sent_at: 20, text: String::new(), ..Default::default() };
        e.handle(BackendEvent::Message { group: g, author: Aci::new(ME), sent_at: 10, body: "before it".into(), quote: Some(quote), sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() });
        // Its root alone on the page: no older thread's has it counted.
        let page = e.messages_view(&g, 1, None);
        let counts: Vec<_> = page.iter().map(|v| (v.sent_at, v.thread.as_ref().map(|t| t.count))).collect();
        assert_eq!(counts, [(20, Some(21))]);
        assert_eq!(e.threads_view(&g).iter().find(|t| t.root_sent_at == 20).map(|t| t.count), Some(21));
    }

    /// A page with no root on it isn't counted at all.
    #[test]
    fn a_page_without_roots_counts_nothing() {
        let (mut e, g) = world();
        for at in 90_000..90_010 {
            e.handle(BackendEvent::Message { group: g, author: Aci::new(ADA), sent_at: at, body: "and on".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() });
        }
        TALLIED.set(0);
        assert_eq!(e.messages_view(&g, 10, None).len(), 10);
        assert_eq!(TALLIED.get(), 0);
    }
}
