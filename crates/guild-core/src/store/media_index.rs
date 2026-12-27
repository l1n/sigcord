//! Which messages have photos, files, links or audio, by chat and newest
//! first (see docs/design/chat-media.md): the messages are JSON by time, so
//! finding a chat's files meant reading all of them. Kept in the write that
//! stores the message, so the two never disagree.
//!
//! A store from before this has none. It's made in the background, some
//! thousands of messages a write ([`Store::index_media`]), and until then a
//! page reads the messages themselves. An older version of the app opening
//! the store after that writes messages without it, so how many there were,
//! and how far what the backend gave us was saved, are kept too: another
//! number at the next open, and it's made again. Which messages a file is
//! of ([`super::files`]) is made with it, in the same reading.

use super::*;
use crate::chat_media::{tabs_of, Tab};

/// (group, tab, sent_at, author) → ().
const MEDIA: TableDefinition<(&[u8], u8, u64, &str), ()> = TableDefinition::new("media");
/// JSON of a [`State`].
pub(super) const STATE: TableDefinition<(), &[u8]> = TableDefinition::new("media_state");

/// A message's key: when, whose.
pub(crate) type Key = (u64, Aci);

/// Of [`tabs_of`] and the tables ([`files`]' too): another, and they're
/// made again.
const VERSION: u32 = 2;
/// How many messages a page reads for itself where there's no index yet.
const READ: usize = 4000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct State {
    version: u32,
    /// How many messages the store had when this was last kept.
    messages: u64,
    /// And the store's [`SAVED`] then.
    saved: u64,
    /// Making it has got to here (group, sent_at, author); None: all of it.
    next: Option<(GroupId, u64, String)>,
}

impl State {
    fn of(t: &impl ReadableTable<(), &'static [u8]>) -> Option<State> {
        serde_json::from_slice(t.get(()).ok()??.value()).ok()
    }

    fn put(&self, t: &mut redb::Table<(), &'static [u8]>) -> Result<(), StoreError> {
        t.insert((), &serde_json::to_vec(self).map_err(err)?[..]).map_err(err)?;
        Ok(())
    }
}

/// The index in one write.
pub(super) struct Index<'t> {
    media: redb::Table<'t, (&'static [u8], u8, u64, &'static str), ()>,
    state: redb::Table<'t, (), &'static [u8]>,
}

impl<'t> Index<'t> {
    pub(super) fn open(w: &'t redb::WriteTransaction) -> Result<Self, StoreError> {
        Ok(Index { media: w.open_table(MEDIA).map_err(err)?, state: w.open_table(STATE).map_err(err)? })
    }

    /// `msg` as it's stored now; `had`: one was stored under its key.
    pub(super) fn put(&mut self, group: &GroupId, msg: &StoredMessage, had: bool) -> Result<(), StoreError> {
        for (t, on) in Tab::ALL.into_iter().zip(tabs_of(msg)) {
            let k = (&group.0[..], t.code(), msg.sent_at, msg.author.0.as_str());
            if on {
                self.media.insert(k, ()).map_err(err)?;
            } else if had {
                self.media.remove(k).map_err(err)?;
            }
        }
        Ok(())
    }

    pub(super) fn remove(&mut self, r: &MessageRef) -> Result<(), StoreError> {
        for t in Tab::ALL {
            self.media.remove((&r.group.0[..], t.code(), r.sent_at, r.author.0.as_str())).map_err(err)?;
        }
        Ok(())
    }

    /// The write is over, with this many messages stored, up to there.
    pub(super) fn close(mut self, messages: u64, saved: u64) -> Result<(), StoreError> {
        let state = State::of(&self.state).unwrap_or_default();
        if (state.messages, state.saved) != (messages, saved) {
            State { messages, saved, ..state }.put(&mut self.state)?;
        }
        Ok(())
    }
}

/// How far what the backend gave us is saved.
pub(super) fn up_to(t: &impl ReadableTable<(), u64>) -> Result<u64, StoreError> {
    Ok(t.get(()).map_err(err)?.map_or(0, |v| v.value()))
}

/// Every message under a tab, once each.
pub(super) fn messages(r: &redb::ReadTransaction) -> Result<BTreeSet<([u8; 32], u64, String)>, StoreError> {
    let mut out = BTreeSet::new();
    for e in r.open_table(MEDIA).map_err(err)?.iter().map_err(err)? {
        let k = e.map_err(err)?.0;
        let (g, _, sent_at, author) = k.value();
        if let Ok(g) = g.try_into() {
            out.insert((g, sent_at, author.to_string()));
        }
    }
    Ok(out)
}

/// What it takes, in bytes.
pub(super) fn size(r: &redb::ReadTransaction) -> Result<u64, StoreError> {
    let s = r.open_table(MEDIA).map_err(err)?.stats().map_err(err)?;
    Ok(s.stored_bytes() + s.metadata_bytes() + s.fragmented_bytes())
}

/// Whether all of it is made.
pub(super) fn made(t: &impl ReadableTable<(), &'static [u8]>) -> bool {
    State::of(t).is_some_and(|s| s.next.is_none())
}

/// At open: whether what's there can be gone on with.
pub(super) fn check(w: &redb::WriteTransaction) -> Result<(), StoreError> {
    let messages = w.open_table(MESSAGES).map_err(err)?.len().map_err(err)?;
    let saved = up_to(&w.open_table(SAVED).map_err(err)?)?;
    let state = State::of(&w.open_table(STATE).map_err(err)?);
    if state.is_some_and(|s| (s.version, s.messages, s.saved) == (VERSION, messages, saved)) {
        w.open_table(MEDIA).map_err(err)?;
        return files::check(w, false);
    }
    files::check(w, true)?;
    w.delete_table(MEDIA).map_err(err)?;
    w.open_table(MEDIA).map_err(err)?;
    let next = (messages > 0).then(|| (GroupId([0; 32]), 0, String::new()));
    State { version: VERSION, messages, saved, next }.put(&mut w.open_table(STATE).map_err(err)?)
}

impl Store {
    /// Whether there's still some of the index to make.
    pub fn media_unindexed(&self) -> bool {
        let state = || State::of(&self.db.begin_read().ok()?.open_table(STATE).ok()?);
        state().is_some_and(|s| s.next.is_some())
    }

    /// Make some more of the index, from up to `most` messages; whether
    /// there's more to make.
    pub fn index_media(&self, most: usize) -> Result<bool, StoreError> {
        let mut cached = self.cache_bytes.lock().unwrap();
        let w = self.db.begin_write().map_err(err)?;
        let more = {
            let msgs = w.open_table(MESSAGES).map_err(err)?;
            let mut files = files::Files::open(&w)?;
            let mut index = Index::open(&w)?;
            let Some(mut state) = State::of(&index.state) else { return Ok(false) };
            let Some((g, at, who)) = state.next.take() else { return Ok(false) };
            let mut left = most.max(1);
            for e in msgs.range((&g.0[..], at, who.as_str())..).map_err(err)? {
                let (k, v) = e.map_err(err)?;
                let (group, sent_at, author) = k.value();
                let Ok(group) = <[u8; 32]>::try_from(group) else { continue };
                if left == 0 {
                    state.next = Some((GroupId(group), sent_at, author.to_string()));
                    break;
                }
                left -= 1;
                if let Ok(m) = serde_json::from_slice::<StoredMessage>(v.value()) {
                    index.put(&GroupId(group), &m, false)?;
                    files.add(&MessageRef { group: GroupId(group), author: Aci(author.to_string()), sent_at }, &m)?;
                }
            }
            state.put(&mut index.state)?;
            state.next.is_some()
        };
        w.commit().map_err(err)?;
        if !more {
            // Now it's known which downloads no message has.
            *cached = files::cache_bytes(&self.db)?;
        }
        Ok(more)
    }

    pub(super) fn try_media(&self, group: &GroupId, tab: Tab, before: Option<&Key>, limit: usize) -> Result<(Vec<Key>, Option<Key>), StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let g = &group.0[..];
        let (at, who) = before.map_or((u64::MAX, "\u{10FFFF}"), |(at, who)| (*at, who.0.as_str()));
        let state = State::of(&r.open_table(STATE).map_err(err)?).unwrap_or_default();
        let mut out = vec![];
        // Made in the order of the chats, so those it's past are done.
        let ready = state.version == VERSION && state.next.is_none_or(|(next, ..)| next > *group);
        if ready {
            let t = r.open_table(MEDIA).map_err(err)?;
            for e in t.range((g, tab.code(), 0, "")..(g, tab.code(), at, who)).map_err(err)?.rev() {
                let (k, _) = e.map_err(err)?;
                let (_, _, sent_at, author) = k.value();
                out.push((sent_at, Aci(author.to_string())));
                if out.len() >= limit {
                    break;
                }
            }
            let next = (out.len() >= limit).then(|| out.last().cloned()).flatten();
            return Ok((out, next));
        }
        let t = r.open_table(MESSAGES).map_err(err)?;
        for (read, e) in t.range((g, 0, "")..(g, at, who)).map_err(err)?.rev().enumerate() {
            let (k, v) = e.map_err(err)?;
            let (_, sent_at, author) = k.value();
            let key = (sent_at, Aci(author.to_string()));
            if serde_json::from_slice::<StoredMessage>(v.value()).is_ok_and(|m| tabs_of(&m)[tab as usize]) {
                out.push(key.clone());
            }
            if out.len() >= limit || read + 1 >= READ {
                return Ok((out, Some(key)));
            }
        }
        Ok((out, None))
    }
}

/// Tests: all of it is still to be made.
#[cfg(test)]
pub(super) fn unmake(s: &Store) {
    let w = s.db.begin_write().unwrap();
    w.delete_table(MEDIA).unwrap();
    w.open_table(MEDIA).unwrap();
    files::check(&w, true).unwrap();
    {
        let mut t = w.open_table(STATE).unwrap();
        let had = State::of(&t).unwrap();
        State { next: Some((GroupId([0; 32]), 0, String::new())), ..had }.put(&mut t).unwrap();
    }
    w.commit().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    fn group(n: u8) -> GroupId {
        GroupId([n; 32])
    }

    fn message(at: u64, who: &str, body: &str, types: &[&str]) -> StoredMessage {
        let attachments: Vec<_> = types.iter().map(|t| serde_json::json!({"id": "f", "content_type": t})).collect();
        serde_json::from_value(serde_json::json!({"author": who, "sent_at": at, "received_at": at, "body": body, "attachments": attachments})).unwrap()
    }

    fn put(g: u8, m: StoredMessage) -> StoreOp {
        StoreOp::Message { group: group(g), msg: m }
    }

    /// All of a list, `limit` at a time.
    fn all(s: &Store, g: u8, tab: Tab, limit: usize) -> Vec<Key> {
        let (mut out, mut at) = (vec![], None);
        loop {
            let (keys, next) = s.try_media(&group(g), tab, at.as_ref(), limit).unwrap();
            out.extend(keys);
            match next {
                Some(n) => at = Some(n),
                None => return out,
            }
        }
    }

    /// What reading every message finds.
    fn read(s: &Store, g: u8, tab: Tab) -> Vec<Key> {
        s.all(&group(g)).into_iter().rev().filter(|m| tabs_of(m)[tab as usize]).map(|m| (m.sent_at, m.author)).collect()
    }

    /// The store as a version from before the index left it: its tables
    /// gone, or one that knows of them not having written `later`.
    fn by_an_older_version(path: &Path, gone: bool, later: &[StoredMessage]) {
        let db = Database::create(path).unwrap();
        let w = db.begin_write().unwrap();
        if gone {
            w.delete_table(MEDIA).unwrap();
            w.delete_table(STATE).unwrap();
        }
        let mut t = w.open_table(MESSAGES).unwrap();
        // As it does with what comes in.
        let mut saved = w.open_table(SAVED).unwrap();
        let at = up_to(&saved).unwrap() + later.len() as u64;
        saved.insert((), at).unwrap();
        drop(saved);
        for m in later {
            t.insert((&group(1).0[..], m.sent_at, m.author.0.as_str()), &serde_json::to_vec(m).unwrap()[..]).unwrap();
        }
        drop(t);
        w.commit().unwrap();
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sg-media-index-{name}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d.join("messages.redb")
    }

    #[test]
    fn a_store_from_before_it_is_indexed_and_reads_the_same_meanwhile() {
        let path = temp("old");
        let kinds: [(&str, &[&str]); 5] = [("hi", &[]), ("https://example.org", &[]), ("", &["image/png", "application/pdf"]), ("", &["audio/mpeg"]), ("look https://a.b", &["video/mp4"])];
        let msgs = |g: u8| (0..100u64).map(move |i| put(g, message(1000 + i, if i % 2 == 0 { "ada" } else { "bo" }, kinds[i as usize % 5].0, kinds[i as usize % 5].1)));
        {
            let s = Store::open(&path).unwrap();
            assert!(!s.media_unindexed(), "a new store has nothing to index");
            s.write(&msgs(1).chain(msgs(2)).collect::<Vec<_>>(), true).unwrap();
        }
        by_an_older_version(&path, true, &[]);
        let s = Store::open(&path).unwrap();
        assert!(s.media_unindexed());
        let every = || [1, 2].into_iter().flat_map(|g| Tab::ALL.map(|t| (g, t)));
        let right = || every().all(|(g, t)| [1, 7, 1000].into_iter().all(|n| all(&s, g, t, n) == read(&s, g, t)));
        assert_eq!(read(&s, 1, Tab::Media).len(), 40);
        assert!(right(), "before any of it is made");
        // Stopped partway, with messages coming and going.
        assert!(s.index_media(130).unwrap() && s.media_unindexed());
        assert!(right(), "partway");
        s.write(&[put(1, message(1002, "ada", "no files now", &[])), put(2, message(1099, "bo", "https://new.example", &[])), put(2, message(5000, "bo", "", &["image/png"]))], true).unwrap();
        s.write(&[StoreOp::Remove { target: MessageRef { group: group(2), author: Aci("ada".into()), sent_at: 1004 } }], true).unwrap();
        assert!(right(), "with changes meanwhile");
        drop(s);
        // Shut down in the middle of it, and gone on with.
        let s = Store::open(&path).unwrap();
        assert!(s.media_unindexed());
        while s.index_media(30).unwrap() {}
        assert!(!s.media_unindexed() && !s.index_media(30).unwrap());
        let made: Vec<_> = every().map(|(g, t)| all(&s, g, t, 9)).collect();
        assert_eq!(made, every().map(|(g, t)| read(&s, g, t)).collect::<Vec<_>>());
        drop(s);
        let s = Store::open(&path).unwrap();
        assert!(!s.media_unindexed(), "made once");
        drop(s);

        // The older version again, which doesn't know to keep it up.
        by_an_older_version(&path, false, &[message(9000, "bo", "", &["image/png"])]);
        let s = Store::open(&path).unwrap();
        assert!(s.media_unindexed());
        while s.index_media(1000).unwrap() {}
        assert_eq!(all(&s, 1, Tab::Media, 5)[0], (9000, Aci("bo".into())));
        assert_eq!(all(&s, 1, Tab::Media, 5), read(&s, 1, Tab::Media));
        drop(s);
        // Only an edit there: as many messages as before.
        by_an_older_version(&path, false, &[message(9000, "bo", "https://edited.example", &[])]);
        let s = Store::open(&path).unwrap();
        assert!(s.media_unindexed());
        while s.index_media(1000).unwrap() {}
        assert_eq!((all(&s, 1, Tab::Media, 5), all(&s, 1, Tab::Links, 5)), (read(&s, 1, Tab::Media), read(&s, 1, Tab::Links)));
        drop(s);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// A backup's copy has the messages; its index is made again.
    #[test]
    fn a_copy_is_indexed_afresh() {
        let path = temp("copy");
        let s = Store::in_memory().unwrap();
        s.write(&[put(1, message(1, "ada", "", &["image/png"]))], true).unwrap();
        s.copy_to(&path, &Vault::plain()).unwrap();
        let copy = Store::open(&path).unwrap();
        assert!(copy.media_unindexed());
        assert_eq!(all(&copy, 1, Tab::Media, 5).len(), 1);
        assert!(!copy.index_media(10).unwrap() && !copy.media_unindexed());
        assert_eq!(all(&copy, 1, Tab::Media, 5).len(), 1);
        drop(copy);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    proptest! {
        /// Whatever is written over whatever, in whatever batches, with the
        /// index being made or not: it says what the messages say.
        #[test]
        fn it_always_agrees_with_the_messages(
            steps in prop::collection::vec((1u8..3, 0u64..12, prop::bool::ANY, 0u8..6), 1..60),
            batch in 1usize..7,
            unmade in prop::bool::ANY,
        ) {
            let s = Store::in_memory().unwrap();
            let mut model: BTreeMap<(u8, u64, &str), StoredMessage> = BTreeMap::new();
            if unmade {
                let w = s.db.begin_write().unwrap();
                State { version: VERSION, messages: 0, saved: 0, next: Some((GroupId([0; 32]), 0, String::new())) }.put(&mut w.open_table(STATE).unwrap()).unwrap();
                w.commit().unwrap();
            }
            for chunk in steps.chunks(batch) {
                let mut ops = vec![];
                for (g, at, ada, what) in chunk {
                    let who = if *ada { "ada" } else { "bo" };
                    let m = match what {
                        0 => message(*at, who, "hi", &[]),
                        1 => message(*at, who, "https://a.b", &["image/png"]),
                        2 => message(*at, who, "", &["application/pdf", "audio/ogg"]),
                        3 => StoredMessage { deleted: true, ..message(*at, who, "", &["image/png"]) },
                        4 => StoredMessage { view_once: true, ..message(*at, who, "https://a.b", &["image/png"]) },
                        _ => {
                            model.remove(&(*g, *at, who));
                            ops.push(StoreOp::Remove { target: MessageRef { group: group(*g), author: Aci(who.into()), sent_at: *at } });
                            continue;
                        }
                    };
                    model.insert((*g, *at, who), m.clone());
                    ops.push(put(*g, m));
                }
                s.write(&ops, false).unwrap();
                if unmade {
                    s.index_media(2).unwrap();
                }
                for (g, t) in [1u8, 2].into_iter().flat_map(|g| Tab::ALL.map(|t| (g, t))) {
                    let want: Vec<Key> = model.iter().rev().filter(|((mg, ..), m)| *mg == g && tabs_of(m)[t as usize]).map(|((_, at, who), _)| (*at, Aci(who.to_string()))).collect();
                    prop_assert_eq!(all(&s, g, t, batch), want);
                }
            }
        }
    }
}
