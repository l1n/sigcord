//! Which messages a downloaded file is of (docs/design/storage-and-downloads.md,
//! What goes by itself). A message's file stays as long as the message has
//! it, since Signal's servers keep a file only for a while. Any other
//! download (a story's photo) is a cache, as stickers are: the least
//! recently used go when there's too much.
//!
//! Kept in the write that stores the message, and made with the index of
//! chats' media for a store from before it (store/media_index.rs). Until
//! that's done nobody knows which files have no message, so none goes.

use super::*;
use crate::backup_import::files_of;

/// (the start of a file id's hash, group, sent_at, author) → (). The ids
/// are whole pointers, hundreds of characters each.
pub(super) const OF: TableDefinition<(&str, &[u8], u64, &str), ()> = TableDefinition::new("file_of");

/// How [`BLOBS`] names a file: this, and its id.
pub const FILE: &str = "a:";

pub(super) type Of = (&'static str, &'static [u8], u64, &'static str);

/// How [`OF`] names a file.
pub fn short(id: &str) -> String {
    let mut h = crate::control::sha256_hex(id.as_bytes());
    h.truncate(32);
    h
}

/// The chats of the messages that have it, up to `most`: one for each
/// message.
fn chats_with(of: &impl ReadableTable<Of, ()>, id: &str, most: usize) -> Result<Vec<[u8; 32]>, StoreError> {
    let h = short(id);
    let first: (&str, &[u8], u64, &str) = (&h, &[], 0, "");
    let mut out = vec![];
    for e in of.range(first..).map_err(err)?.take(most) {
        let k = e.map_err(err)?.0;
        let (id, group, ..) = k.value();
        if id != h {
            break;
        }
        out.push(group.try_into().map_err(err)?);
    }
    Ok(out)
}

pub(super) fn has(of: &impl ReadableTable<Of, ()>, id: &str) -> Result<bool, StoreError> {
    Ok(!chats_with(of, id, 1)?.is_empty())
}

/// `m`'s files that `now` hasn't.
fn gone<'a>(m: &'a StoredMessage, now: Option<&StoredMessage>) -> Vec<&'a str> {
    let stays: BTreeSet<&str> = now.into_iter().flat_map(ids).collect();
    ids(m).filter(|id| !stays.contains(id)).collect()
}

fn ids(m: &StoredMessage) -> impl Iterator<Item = &str> {
    files_of(&m.attachments, &m.previews, m.special.as_ref()).map(|a| a.id.as_str())
}

/// Downloads and whose they are, in one write.
pub(super) struct Files<'t> {
    of: redb::Table<'t, Of, ()>,
    blobs: redb::Table<'t, &'static str, &'static [u8]>,
    meta: redb::Table<'t, &'static str, (u64, u64)>,
    let_go: redb::Table<'t, &'static str, ()>,
    again: again::Rows<'t>,
    /// Every message's are in `of`.
    known: bool,
    /// What this write adds to the cache, in bytes, or takes from it: for
    /// [`Store::cache_bytes`], once it's committed.
    pub(super) cached: i64,
}

impl<'t> Files<'t> {
    /// Before the media index is opened in the same write.
    pub fn open(w: &'t redb::WriteTransaction) -> Result<Self, StoreError> {
        Ok(Files {
            known: media_index::made(&w.open_table(media_index::STATE).map_err(err)?),
            of: w.open_table(OF).map_err(err)?,
            blobs: w.open_table(BLOBS).map_err(err)?,
            meta: w.open_table(BLOB_META).map_err(err)?,
            let_go: w.open_table(usage::LET_GO).map_err(err)?,
            again: again::Rows::open(w)?,
            cached: 0,
        })
    }

    /// `m` is stored as it is now, where `was` was; None: it's erased.
    pub fn message(&mut self, r: &MessageRef, was: Option<&StoredMessage>, m: Option<&StoredMessage>, kept: &mut Kept) -> Result<(), StoreError> {
        for id in was.map(|w| gone(w, m)).unwrap_or_default() {
            kept.drop_one(id, r)?;
            // Two of its files may be the same one.
            let had = self.of.remove((short(id).as_str(), &r.group.0[..], r.sent_at, r.author.0.as_str())).map_err(err)?.is_some();
            // (While they aren't all known, another message that has it
            // too may be missed: it's then as if this one were the last.)
            if !has(&self.of, id)? {
                self.drop_blob(id, !had)?;
                self.let_go.remove(id).map_err(err)?;
                self.again.forget(&short(id))?;
            }
        }
        match m {
            Some(m) => self.add(r, m),
            None => Ok(()),
        }
    }

    pub fn add(&mut self, r: &MessageRef, m: &StoredMessage) -> Result<(), StoreError> {
        for id in ids(m) {
            // Fetched before its message was stored: no cache any more.
            if self.known && !has(&self.of, id)? {
                self.cached -= self.size(id)? as i64;
            }
            self.of.insert((short(id).as_str(), &r.group.0[..], r.sent_at, r.author.0.as_str()), ()).map_err(err)?;
        }
        Ok(())
    }

    /// Something that isn't a message is done with this file: it goes,
    /// unless a message has it.
    pub(super) fn done_with(&mut self, id: &str) -> Result<(), StoreError> {
        if self.known && !has(&self.of, id)? {
            self.drop_blob(id, true)?;
        }
        Ok(())
    }

    /// The person deletes it, whoever has it. It stays away until it's
    /// asked for.
    pub fn delete(&mut self, id: &str) -> Result<(), StoreError> {
        let cached = !has(&self.of, id)?;
        self.drop_blob(id, cached)?;
        self.let_go.insert(id, ()).map_err(err)?;
        Ok(())
    }

    /// The file itself; `cached`: it had no message. Its size.
    fn drop_blob(&mut self, id: &str, cached: bool) -> Result<u64, StoreError> {
        let key = format!("{FILE}{id}");
        self.blobs.remove(key.as_str()).map_err(err)?;
        let size = self.meta.remove(key.as_str()).map_err(err)?.map_or(0, |v| v.value().0);
        if cached && self.known {
            self.cached -= size as i64;
        }
        Ok(size)
    }

    fn size(&self, id: &str) -> Result<u64, StoreError> {
        Ok(self.meta.get(format!("{FILE}{id}").as_str()).map_err(err)?.map_or(0, |v| v.value().0))
    }

    /// Whether a download may go when there's too much of them.
    fn is_cache(&self, key: &str) -> Result<bool, StoreError> {
        match key.strip_prefix(FILE) {
            Some(id) => Ok(self.known && !has(&self.of, id)?),
            None => Ok(true),
        }
    }

    /// [`Store::put_blob`]; `total`: what the cache has so far.
    pub fn put(&mut self, key: &str, bytes: &[u8], budget: u64, total: u64) -> Result<(), StoreError> {
        if let Some(id) = key.strip_prefix(FILE) {
            // Deleted here once, and asked for again.
            self.let_go.remove(id).map_err(err)?;
        }
        let size = bytes.len() as u64;
        let cache = self.is_cache(key)?;
        if cache && size > budget {
            return Ok(()); // bigger than the whole cache: don't keep it
        }
        self.blobs.insert(key, bytes).map_err(err)?;
        let old = self.meta.insert(key, (size, now_secs())).map_err(err)?.map_or(0, |v| v.value().0);
        if !cache {
            return Ok(());
        }
        self.cached += size as i64 - old as i64;
        let mut total = total.saturating_add_signed(self.cached);
        if total <= budget {
            return Ok(());
        }
        let mut all: Vec<(u64, u64, String)> = vec![];
        for e in self.meta.iter().map_err(err)? {
            let (k, v) = e.map_err(err)?;
            if k.value() != key && self.is_cache(k.value())? {
                all.push((v.value().1, v.value().0, k.value().to_string()));
            }
        }
        all.sort();
        for (_, size, k) in all {
            if total <= budget * 9 / 10 {
                break;
            }
            self.blobs.remove(k.as_str()).map_err(err)?;
            self.meta.remove(k.as_str()).map_err(err)?;
            self.cached -= size as i64;
            total -= size;
        }
        Ok(())
    }

}

/// At open: the table, empty (`afresh`) if it's to be made again.
pub fn check(w: &redb::WriteTransaction, afresh: bool) -> Result<(), StoreError> {
    if afresh {
        w.delete_table(OF).map_err(err)?;
    }
    w.open_table(OF).map_err(err)?;
    Ok(())
}

/// What the cache has, counted.
pub(super) fn cache_bytes(db: &Database) -> Result<u64, StoreError> {
    let r = db.begin_read().map_err(err)?;
    let known = media_index::made(&r.open_table(media_index::STATE).map_err(err)?);
    let of = r.open_table(OF).map_err(err)?;
    let mut total = 0;
    for e in r.open_table(BLOB_META).map_err(err)?.iter().map_err(err)? {
        let (k, v) = e.map_err(err)?;
        let cache = match k.value().strip_prefix(FILE) {
            Some(id) => known && !has(&of, id)?,
            None => true,
        };
        if cache {
            total += v.value().0;
        }
    }
    Ok(total)
}

impl Store {
    /// Take the files of `group`'s messages out, but for those another chat
    /// has too, and leave the messages. False: it isn't known yet which
    /// those are, and nothing was done.
    pub fn drop_files_of(&self, group: &GroupId) -> Result<bool, StoreError> {
        if self.media_unindexed() {
            return Ok(false);
        }
        let mut ids: BTreeSet<String> = BTreeSet::new();
        self.scan_newest(group, &mut |m| {
            ids.extend(gone(&m, None).into_iter().map(str::to_string));
            true
        });
        ids.retain(|id| self.has_blob(id));
        if ids.is_empty() {
            return Ok(true);
        }
        let mut total = self.cache_bytes.lock().unwrap();
        let w = self.db.begin_write().map_err(err)?;
        let mut freed = 0;
        let cached = {
            let mut files = Files::open(&w)?;
            for id in &ids {
                let chats = chats_with(&files.of, id, usize::MAX)?;
                if chats.iter().all(|g| *g == group.0) {
                    freed += files.drop_blob(id, chats.is_empty())?;
                }
            }
            files.cached
        };
        usage::tidy_after(&w, freed)?;
        w.commit().map_err(err)?;
        *total = total.saturating_add_signed(cached);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{cache_bytes, FILE};
    use crate::backend::{Attachment, LinkPreview};
    use crate::special::{ContactCard, Special};

    const G: GroupId = GroupId([7; 32]);
    const H: GroupId = GroupId([9; 32]);
    const BUDGET: u64 = 100;

    fn file(id: &str) -> Attachment {
        Attachment { id: id.into(), content_type: "image/jpeg".into(), size: 10, ..Default::default() }
    }

    fn msg(sent_at: u64, files: &[&str]) -> StoredMessage {
        let mut m: StoredMessage = serde_json::from_value(serde_json::json!({"author": "ada", "sent_at": sent_at, "received_at": sent_at, "body": "hi"})).unwrap();
        m.attachments = files.iter().map(|id| file(id)).collect();
        m
    }

    fn write(s: &Store, group: GroupId, m: &StoredMessage) {
        s.write(&[StoreOp::Message { group, msg: m.clone() }], true).unwrap();
    }

    fn remove(s: &Store, group: GroupId, sent_at: u64) {
        s.write(&[StoreOp::Remove { target: MessageRef { group, author: Aci("ada".into()), sent_at } }], true).unwrap();
    }

    fn put(s: &Store, id: &str) {
        s.put_blob(&format!("a:{id}"), &[1; 10], BUDGET).unwrap();
    }

    fn fill(s: &Store, name: &str, n: u64) {
        for i in 0..n {
            s.put_blob(&format!("{name}{i}"), &[2; 10], BUDGET).unwrap();
        }
    }

    fn here(s: &Store, id: &str) -> bool {
        let r = s.db.begin_read().unwrap();
        let (b, m) = (r.open_table(BLOBS).unwrap(), r.open_table(BLOB_META).unwrap());
        let key = format!("a:{id}");
        let (b, m) = (b.get(key.as_str()).unwrap().is_some(), m.get(key.as_str()).unwrap().is_some());
        assert_eq!(b, m, "{id}: the file and its row go together");
        b
    }

    #[test]
    fn a_messages_file_is_still_there_after_the_budget_is_passed() {
        let s = Store::in_memory().unwrap();
        write(&s, G, &msg(1, &["photo"]));
        put(&s, "photo");
        // Fetched before its message was stored.
        put(&s, "early");
        write(&s, G, &msg(2, &["early"]));
        fill(&s, "s:", 30);
        assert!(here(&s, "photo") && here(&s, "early"));
    }

    #[test]
    fn a_file_of_no_message_is_a_cache() {
        let s = Store::in_memory().unwrap();
        put(&s, "story");
        // An hour ago.
        let w = s.db.begin_write().unwrap();
        w.open_table(BLOB_META).unwrap().insert("a:story", (10, now_secs() - 3600)).unwrap();
        w.commit().unwrap();
        fill(&s, "a:other", 9);
        assert!(here(&s, "story"), "there's room");
        fill(&s, "a:more", 1);
        assert!(!here(&s, "story"), "the least recently used");
        let r = s.db.begin_read().unwrap();
        let total: u64 = r.open_table(BLOB_META).unwrap().iter().unwrap().map(|e| e.unwrap().1.value().0).sum();
        assert!(total <= BUDGET, "{total}");
    }

    #[test]
    fn a_file_goes_with_its_message() {
        let s = Store::in_memory().unwrap();
        // Deleted for everyone: its row stays, with nothing in it.
        write(&s, G, &msg(1, &["taken back"]));
        put(&s, "taken back");
        let mut gone = msg(1, &["taken back"]);
        Patch::Delete.apply(&mut gone);
        write(&s, G, &gone);
        assert!(!here(&s, "taken back"));
        // Erased, a contact card's photo too.
        let mut card = msg(2, &["photo"]);
        card.special = Some(Special::Contact { cards: vec![ContactCard { avatar: Some(file("face")), ..Default::default() }] });
        card.previews = vec![LinkPreview { image: Some(file("link")), ..Default::default() }];
        write(&s, G, &card);
        for id in ["photo", "face", "link"] {
            put(&s, id);
        }
        // An edit's new link card has another picture.
        card.previews[0].image = Some(file("link 2"));
        write(&s, G, &card);
        assert!(!here(&s, "link") && here(&s, "photo") && here(&s, "face"));
        put(&s, "link 2");
        remove(&s, G, 2);
        assert!(!here(&s, "photo") && !here(&s, "face") && !here(&s, "link 2"));
    }

    #[test]
    fn a_file_two_messages_have_goes_with_the_last() {
        let s = Store::in_memory().unwrap();
        for (g, at) in [(G, 1), (G, 2), (H, 3)] {
            write(&s, g, &msg(at, &["twice", "twice"]));
        }
        put(&s, "twice");
        remove(&s, G, 1);
        let mut gone = msg(2, &[]);
        gone.deleted = true;
        write(&s, G, &gone);
        assert!(here(&s, "twice"));
        fill(&s, "s:", 30);
        assert!(here(&s, "twice"));
        remove(&s, H, 3);
        assert!(!here(&s, "twice"));
    }

    /// The update group's files go, but for one another chat has too.
    #[test]
    fn a_chats_files_go_and_its_messages_stay() {
        let s = Store::in_memory().unwrap();
        write(&s, G, &msg(1, &["old build"]));
        write(&s, G, &msg(2, &["passed on"]));
        write(&s, H, &msg(3, &["passed on", "theirs"]));
        for id in ["old build", "passed on", "theirs"] {
            put(&s, id);
        }
        media_index::unmake(&s);
        assert!(!s.drop_files_of(&G).unwrap() && here(&s, "old build"), "not yet");
        while s.index_media(1).unwrap() {}
        assert!(s.drop_files_of(&G).unwrap());
        assert!(!here(&s, "old build") && here(&s, "passed on") && here(&s, "theirs"));
        assert_eq!(s.recent(&G, None, 9).len(), 2);
        assert!(!s.let_go("old build"), "nobody deleted it");
    }

    use proptest::prelude::*;

    #[derive(Clone, Debug)]
    enum Step {
        Write(u8, u64, Vec<u8>),
        Remove(u8, u64),
        Put(u8, u8),
        Sticker(u8),
        DoneWith(u8),
        Delete(u8, u64),
        Index,
    }

    fn step() -> impl Strategy<Value = Step> {
        let files = prop::collection::vec(0u8..6, 0..3);
        prop_oneof![
            4 => (0u8..2, 0u64..4, files).prop_map(|(g, at, f)| Step::Write(g, at, f)),
            2 => (0u8..2, 0u64..4).prop_map(|(g, at)| Step::Remove(g, at)),
            6 => (0u8..6, 1u8..40).prop_map(|(f, n)| Step::Put(f, n)),
            2 => (0u8..6).prop_map(Step::Sticker),
            1 => (0u8..6).prop_map(Step::DoneWith),
            1 => (0u8..2, 0u64..4).prop_map(|(g, at)| Step::Delete(g, at)),
            1 => Just(Step::Index),
        ]
    }

    proptest! {
        /// Whatever comes and goes, before the index is made and after: what
        /// the cache has is what a count finds, within its budget; a file
        /// goes only when its last message does or the person deletes it;
        /// and nothing's left of one whose messages are gone.
        #[test]
        fn only_a_cache_is_cleared(steps in prop::collection::vec(step(), 1..60), unmade in any::<bool>()) {
            use std::collections::{BTreeMap, BTreeSet};
            let s = Store::in_memory().unwrap();
            let group = |g: u8| if g == 0 { G } else { H };
            let mut msgs: BTreeMap<(u8, u64), BTreeSet<u8>> = BTreeMap::new();
            if unmade {
                media_index::unmake(&s);
            }
            for st in steps {
                let has = |msgs: &BTreeMap<(u8, u64), BTreeSet<u8>>, f: u8| msgs.values().any(|m| m.contains(&f));
                let had: Vec<u8> = (0..6).filter(|f| has(&msgs, *f)).collect();
                let mut stays: Vec<u8> = had.iter().copied().filter(|f| here(&s, &f.to_string())).collect();
                match st {
                    Step::Write(g, at, f) => {
                        let ids: Vec<String> = f.iter().map(u8::to_string).collect();
                        write(&s, group(g), &msg(at, &ids.iter().map(String::as_str).collect::<Vec<_>>()));
                        msgs.insert((g, at), f.into_iter().collect());
                    }
                    Step::Remove(g, at) => {
                        remove(&s, group(g), at);
                        msgs.remove(&(g, at));
                    }
                    Step::Put(f, n) => {
                        s.put_blob(&format!("a:{f}"), &vec![1; n as usize], BUDGET).unwrap();
                        prop_assert!(here(&s, &f.to_string()));
                    }
                    Step::Sticker(n) => s.put_blob(&format!("s:{n}"), &[2; 30], BUDGET).unwrap(),
                    Step::DoneWith(f) => s.write(&[StoreOp::DoneWith { file: f.to_string() }], true).unwrap(),
                    Step::Delete(g, at) => {
                        let of = |f: &crate::storage_use::StoredFile| f.of.group == group(g) && f.of.sent_at == at;
                        let gone: Vec<_> = s.usage().unwrap().files.into_iter().filter(of).collect();
                        s.drop_files(&gone).unwrap();
                        stays.retain(|f| gone.iter().all(|g| g.file.id != f.to_string()));
                    }
                    Step::Index => while s.index_media(2).unwrap() {},
                }
                for f in had {
                    if !has(&msgs, f) {
                        prop_assert!(!here(&s, &f.to_string()), "{} is nobody's", f);
                    }
                }
                for f in stays {
                    prop_assert!(!has(&msgs, f) || here(&s, &f.to_string()), "{} has a message", f);
                }
                let count = cache_bytes(&s.db).unwrap();
                prop_assert_eq!(*s.cache_bytes.lock().unwrap(), count);
                if !s.media_unindexed() {
                    let loose = |k: &str| k.strip_prefix(FILE).is_none_or(|f| !has(&msgs, f.parse().unwrap()));
                    let r = s.db.begin_read().unwrap();
                    let want: u64 = r.open_table(BLOB_META).unwrap().iter().unwrap().map(|e| e.unwrap()).filter(|(k, _)| loose(k.value())).map(|(_, v)| v.value().0).sum();
                    prop_assert_eq!(count, want);
                }
            }
            // Room for one more, once it's all known.
            while s.index_media(100).unwrap() {}
            s.put_blob("s:last", &[2; 30], BUDGET).unwrap();
            prop_assert!(*s.cache_bytes.lock().unwrap() <= BUDGET);
        }
    }

    /// A store from before this: nothing goes while its files' messages
    /// aren't all known, and then what has none is a cache.
    #[test]
    fn whats_there_already_is_sorted_out() {
        let s = Store::in_memory().unwrap();
        write(&s, G, &msg(1, &["photo"]));
        write(&s, H, &msg(2, &["other"]));
        for id in ["photo", "other", "update", "story"] {
            put(&s, id);
        }
        media_index::unmake(&s);
        fill(&s, "s:", 30);
        assert!(["photo", "other", "update", "story"].iter().all(|id| here(&s, id)));
        while s.index_media(1).unwrap() {}
        fill(&s, "s:again", 30);
        assert!(here(&s, "photo") && here(&s, "other") && !here(&s, "update") && !here(&s, "story"));
    }
}
