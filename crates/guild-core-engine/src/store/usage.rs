//! What the store holds and how much of the disk that is, and taking a
//! message's files out of it (docs/design/storage-and-downloads.md, Manage
//! storage).

use super::files::{Files, FILE};
use super::*;
use crate::storage_use::{Found, StoredFile};
use std::collections::{HashMap, HashSet};

/// Files deleted here by the person: attachment id → (). Such a one doesn't
/// come down again by itself, only when it's asked for.
pub(super) const LET_GO: TableDefinition<&str, ()> = TableDefinition::new("let_go");

/// In [`DONE`]: the file is made as small as it can be at the next open.
// Not translated: a key.
const TIDY: &str = "tidy at next open";
/// Freeing less than this isn't worth the wait.
const TIDY_FROM: u64 = 8 << 20;

impl Store {
    /// What's here. Reads every message that has a file or a link, so not
    /// for the UI's thread.
    pub fn usage(&self) -> Result<Found, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let mut out = Found::default();
        // Every download, by its message's file; then the messages take
        // theirs, and what's left has none.
        let mut left: HashMap<String, u64> = HashMap::new();
        for e in r.open_table(BLOB_META).map_err(err)?.iter().map_err(err)? {
            let (k, v) = e.map_err(err)?;
            match (k.value().strip_prefix(FILE), v.value().0) {
                (Some(id), n) => drop(left.insert(id.to_string(), n)),
                // A group's photo; stickers, their packs and GIPHY's.
                (None, n) if k.value().starts_with("gp:") => out.loose += n,
                (None, n) => out.stickers += n,
            }
        }
        let mut kept: HashSet<String> = HashSet::new();
        for e in r.open_table(KEPT_FOR).map_err(err)?.iter().map_err(err)? {
            kept.insert(e.map_err(err)?.0.value().0.to_string());
        }
        let files = r.open_table(KEPT).map_err(err)?;
        let mut take = |g: GroupId, m: &StoredMessage| -> Result<(), StoreError> {
            for a in crate::backup_import::files_of(&m.attachments, &m.previews, m.special.as_ref()) {
                let (bytes, kept) = match left.remove(&a.id) {
                    Some(n) => (n, false),
                    None if kept.remove(&a.id) => match a.size {
                        0 => (files.get(a.id.as_str()).map_err(err)?.map_or(0, |v| v.value().len() as u64), true),
                        n => (n, true),
                    },
                    None => continue,
                };
                out.files.push(StoredFile { of: MessageRef { group: g, author: m.author.clone(), sent_at: m.sent_at }, file: a.clone(), bytes, kept });
            }
            Ok(())
        };
        let msgs = r.open_table(MESSAGES).map_err(err)?;
        if self.media_unindexed() {
            for e in msgs.iter().map_err(err)? {
                let (k, v) = e.map_err(err)?;
                if let (Ok(g), Ok(m)) = (<[u8; 32]>::try_from(k.value().0), serde_json::from_slice::<StoredMessage>(v.value())) {
                    take(GroupId(g), &m)?;
                }
            }
        } else {
            for (g, at, who) in media_index::messages(&r)? {
                let Some(v) = msgs.get((&g[..], at, who.as_str())).map_err(err)? else { continue };
                if let Ok(m) = serde_json::from_slice::<StoredMessage>(v.value()) {
                    take(GroupId(g), &m)?;
                }
            }
        }
        out.loose += left.values().sum::<u64>();
        for e in r.open_table(WALLPAPERS).map_err(err)?.iter().map_err(err)? {
            out.loose += e.map_err(err)?.1.value().len() as u64;
        }
        out.files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| (b.of.sent_at, &a.file.id).cmp(&(a.of.sent_at, &b.file.id))));
        macro_rules! sizes {
            ($($t:expr),*) => {$({
                let s = r.open_table($t).map_err(err)?.stats().map_err(err)?;
                out.messages += s.stored_bytes() + s.metadata_bytes() + s.fragmented_bytes();
            })*};
        }
        sizes!(MESSAGES, REACTIONS, ACTIVITY, EXPIRY, UNSTARTED, ERASED, BY_KEY);
        out.messages += media_index::size(&r)?;
        Ok(out)
    }

    /// Take these files out for good, and leave their messages. They don't
    /// come back by themselves.
    pub fn drop_files(&self, gone: &[StoredFile]) -> Result<(), StoreError> {
        let mut freed = 0;
        let mut cached = self.cache_bytes.lock().unwrap();
        let w = self.db.begin_write().map_err(err)?;
        let changed = {
            let mut files = Files::open(&w)?;
            let mut kept = w.open_table(KEPT).map_err(err)?;
            let mut of = w.open_table(KEPT_FOR).map_err(err)?;
            for f in gone {
                let id = f.file.id.as_str();
                files.delete(id)?;
                if f.kept {
                    kept.remove(id).map_err(err)?;
                    // All it was of: another message may have the same file.
                    of.retain_in((id, &[][..], 0, "")..(id, &[0xFF; 33][..], 0, ""), |_, _| false).map_err(err)?;
                }
                freed += f.bytes;
            }
            files.cached
        };
        tidy_after(&w, freed)?;
        w.commit().map_err(err)?;
        *cached = cached.saturating_add_signed(changed);
        Ok(())
    }

    /// Whether the person deleted this file here, and hasn't asked for it
    /// again.
    pub fn let_go(&self, id: &str) -> bool {
        let look = || Some(self.db.begin_read().ok()?.open_table(LET_GO).ok()?.get(id).ok()?.is_some());
        look().unwrap_or(false)
    }

    /// Whether a message's file is here.
    pub fn has_file(&self, id: &str) -> bool {
        self.has_blob(id) || self.has_kept(id)
    }

    pub(super) fn has_blob(&self, id: &str) -> bool {
        let look = || Some(self.db.begin_read().ok()?.open_table(BLOB_META).ok()?.get(format!("{FILE}{id}").as_str()).ok()?.is_some());
        look().unwrap_or(false)
    }

    /// Many messages go: give their room back at the next open.
    pub fn tidy_next_open(&self) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(DONE).map_err(err)?.insert(TIDY, ()).map_err(err)?;
        w.commit().map_err(err)
    }

    /// [`MessageSource::over_limits`].
    pub fn past_limits(&self, before: Option<u64>, most: Option<usize>) -> Result<BTreeSet<MessageRef>, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(MESSAGES).map_err(err)?;
        let mut out = BTreeSet::new();
        let mut at: Option<[u8; 32]> = None;
        loop {
            // The next chat: after the last possible message of this one.
            let next = match &at {
                None => t.first().map_err(err)?,
                Some(g) => t.range((std::ops::Bound::Excluded(group_end(g)), std::ops::Bound::Unbounded)).map_err(err)?.next().transpose().map_err(err)?,
            };
            let Some(g) = next.and_then(|(k, _)| <[u8; 32]>::try_from(k.value().0).ok()) else { return Ok(out) };
            at = Some(g);
            let mut push = |sent_at: u64, author: &str| out.insert(MessageRef { group: GroupId(g), author: Aci(author.to_string()), sent_at });
            // Newest first: whatever's past the length, or older than that.
            for (i, e) in t.range((&g[..], 0, "")..=group_end(&g)).map_err(err)?.rev().enumerate() {
                let k = e.map_err(err)?.0;
                let (_, sent_at, author) = k.value();
                if most.is_some_and(|n| i >= n) || before.is_some_and(|b| sent_at < b) {
                    push(sent_at, author);
                }
            }
        }
    }
}

/// This write deletes so many bytes: enough, and the next open gives their
/// room back.
pub(super) fn tidy_after(w: &redb::WriteTransaction, freed: u64) -> Result<(), StoreError> {
    if freed >= TIDY_FROM {
        w.open_table(DONE).map_err(err)?.insert(TIDY, ()).map_err(err)?;
    }
    Ok(())
}

/// At open, before anything else uses it: give the room of what was deleted
/// back to the disk, if that was asked. The mark goes first, so a start cut
/// short here doesn't do it again.
pub fn tidy(db: &mut Database) -> Result<(), StoreError> {
    let asked = || Some(db.begin_read().ok()?.open_table(DONE).ok()?.get(TIDY).ok()?.is_some());
    if !asked().unwrap_or(false) {
        return Ok(());
    }
    let w = db.begin_write().map_err(err)?;
    w.open_table(DONE).map_err(err)?.remove(TIDY).map_err(err)?;
    w.commit().map_err(err)?;
    let started = std::time::Instant::now();
    db.compact(redb::CompactionMode::Balanced).map_err(err)?;
    tracing::info!(ms = started.elapsed().as_millis() as u64, "gave the room of what was deleted back");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Attachment;

    const G: GroupId = GroupId([7; 32]);
    const H: GroupId = GroupId([255; 32]);

    fn at(group: GroupId, sent_at: u64) -> MessageRef {
        MessageRef { group, author: Aci("ada".into()), sent_at }
    }

    fn msg(group: GroupId, sent_at: u64, files: &[(&str, &str, u64)]) -> StoreOp {
        let mut msg: StoredMessage = serde_json::from_value(serde_json::json!({"author": "ada", "sent_at": sent_at, "received_at": sent_at, "body": "hi"})).unwrap();
        msg.attachments = files.iter().map(|(id, t, size)| Attachment { id: (*id).into(), content_type: (*t).into(), size: *size, ..Default::default() }).collect();
        StoreOp::Message { group, msg }
    }

    fn store() -> Store {
        let s = Store::in_memory().unwrap();
        s.write(&[msg(G, 1, &[("photo", "image/jpeg", 9)]), msg(G, 2, &[("video", "video/mp4", 40), ("never", "image/png", 5)]), msg(H, 3, &[("old", "image/jpeg", 6)]), msg(H, 4, &[])], true).unwrap();
        s.put_blob("a:photo", &[1; 9], 1000).unwrap();
        s.put_blob("a:video", &[2; 40], 1000).unwrap();
        s.put_blob("a:face", &[3; 7], 1000).unwrap();
        s.put_blob("s:pack:1", &[4; 11], 1000).unwrap();
        s.put_blob("gp:x", &[4; 2], 1000).unwrap();
        s.keep("old", &at(H, 3), Some(&[5; 6])).unwrap();
        s
    }

    fn has(f: &Found) -> Vec<(&str, u64, bool, u64)> {
        f.files.iter().map(|f| (f.file.id.as_str(), f.bytes, f.kept, f.of.sent_at)).collect()
    }

    #[test]
    fn finds_whats_here_and_whose_it_is() {
        let s = store();
        let u = s.usage().unwrap();
        assert_eq!(has(&u), [("video", 40, false, 2), ("photo", 9, false, 1), ("old", 6, true, 3)], "biggest first; not what was never downloaded");
        assert_eq!((u.stickers, u.loose), (11, 9));
        assert!(u.messages > 0);
    }

    /// A store whose index isn't made yet finds the same.
    #[test]
    fn finds_them_without_the_index() {
        let s = store();
        media_index::unmake(&s);
        assert!(s.media_unindexed());
        assert_eq!(has(&s.usage().unwrap()), [("video", 40, false, 2), ("photo", 9, false, 1), ("old", 6, true, 3)]);
    }

    #[test]
    fn a_dropped_file_is_gone_and_stays_away_till_its_asked_for() {
        let s = store();
        let files = s.usage().unwrap().files;
        s.drop_files(&files[1..]).unwrap();
        let u = s.usage().unwrap();
        assert_eq!(has(&u), [("video", 40, false, 2)]);
        assert!(s.blob("a:photo").is_none() && s.kept("old").is_none());
        assert!(s.let_go("photo") && s.let_go("old") && !s.let_go("video"));
        assert!(s.has_file("video") && !s.has_file("photo") && !s.has_file("old"));
        assert_eq!(s.recent(&G, None, 9).len(), 2, "its message stays");
        // Asked for again, and fetched.
        s.put_blob("a:photo", &[1; 9], 1000).unwrap();
        assert!(!s.let_go("photo") && s.has_file("photo"));
    }

    #[test]
    fn past_the_limits() {
        let s = Store::in_memory().unwrap();
        let mut ops: Vec<StoreOp> = (1..=5).map(|t| msg(G, t * 10, &[])).collect();
        ops.extend((1..=3).map(|t| msg(H, t * 10, &[])));
        s.write(&ops, true).unwrap();
        let which = |b, n| {
            let mut v: Vec<_> = s.over_limits(b, n).into_iter().map(|r| (r.group.0[0], r.sent_at)).collect();
            v.sort_unstable();
            v
        };
        assert_eq!(which(None, None), []);
        assert_eq!(which(Some(30), None), [(7, 10), (7, 20), (255, 10), (255, 20)]);
        assert_eq!(which(None, Some(2)), [(7, 10), (7, 20), (7, 30), (255, 10)]);
        assert_eq!(which(Some(20), Some(4)), [(7, 10), (255, 10)]);
    }

    /// Deleting a lot makes the file smaller at the next open, encrypted or
    /// not, and leaves the rest as it was.
    #[test]
    fn the_room_comes_back_at_the_next_open() {
        for vault in [Vault::plain(), Vault::with(crate::at_rest::Key::random().unwrap())] {
            let dir = std::env::temp_dir().join(format!("sg-tidy-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("messages.redb");
            let size = || std::fs::metadata(&path).unwrap().len();
            {
                let s = Store::open_in(&path, &vault).unwrap();
                let ops: Vec<StoreOp> = (1..=6).map(|t| msg(G, t, &[(&format!("f{t}"), "video/mp4", 4 << 20)])).collect();
                s.write(&ops, true).unwrap();
                for t in 1..=6 {
                    s.put_blob(&format!("a:f{t}"), &vec![t as u8; 4 << 20], 1000).unwrap();
                }
                let files = s.usage().unwrap().files;
                s.drop_files(&files.into_iter().filter(|f| f.file.id != "f6").collect::<Vec<_>>()).unwrap();
            }
            let before = size();
            let s = Store::open_in(&path, &vault).unwrap();
            assert!(size() < before / 2, "{} of {before}", size());
            assert_eq!(s.blob("a:f6").unwrap(), vec![6u8; 4 << 20]);
            assert_eq!(s.recent(&G, None, 9).len(), 6);
            drop(s);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
