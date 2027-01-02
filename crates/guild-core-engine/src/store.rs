//! On-disk message store.
//!
//! The engine keeps only a recent window of each channel in memory; the rest
//! lives here. Writes are batched: the engine collects [`StoreOp`]s and the
//! client commits them in one transaction (one fsync) per save tick, so a
//! burst of a thousand reactions to one message costs one row write, not a
//! thousand.

use crate::at_rest::Vault;
use crate::calls::links::KeptLink;
use crate::stored::StoredMessage;
use crate::ids::*;
use crate::reactions::ReactionState;
use redb::{Database, Durability, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

pub mod again;
mod files;
pub use files::short;
pub(crate) mod media_index;
mod usage;

/// (group, sent_at, author) → JSON of a [`StoredMessage`].
const MESSAGES: TableDefinition<(&[u8], u64, &str), &[u8]> = TableDefinition::new("messages");
/// (group, sent_at, author) → JSON of a [`ReactionState`].
const REACTIONS: TableDefinition<(&[u8], u64, &str), &[u8]> = TableDefinition::new("reactions");
/// group → JSON of an [`Activity`].
const ACTIVITY: TableDefinition<&[u8], &[u8]> = TableDefinition::new("activity");
/// Downloaded attachments and sticker images, so they show offline:
/// key → bytes, and key → (size, last used) for eviction. A message's
/// attachments (`a:`, store/files.rs) stay until the person or their
/// message's end removes them: Signal's servers keep a file only for a
/// while. The rest can be fetched again any time, and goes when there's
/// too much of it.
const BLOBS: TableDefinition<&str, &[u8]> = TableDefinition::new("blobs");
const BLOB_META: TableDefinition<&str, (u64, u64)> = TableDefinition::new("blob_meta");
/// Attachments' files from Signal's own backup (backup_import.rs), by
/// attachment id. Nobody else has them any more, so they aren't a cache:
/// they stay as long as a message has them.
const KEPT: TableDefinition<&str, &[u8]> = TableDefinition::new("kept");
/// Which messages those are of: (attachment id, group, sent_at, author) → ().
const KEPT_FOR: TableDefinition<(&str, &[u8], u64, &str), ()> = TableDefinition::new("kept_for");
/// Disappearing messages whose timer has started: (expires at ms, group,
/// sent_at, author) → (). Ordered by deadline, so a sweep reads only what
/// is due.
const EXPIRY: TableDefinition<(u64, &[u8], u64, &str), ()> = TableDefinition::new("expiry");
/// Disappearing messages not yet seen (timer not started): (group,
/// sent_at, author) → (). Marking a channel read starts these.
const UNSTARTED: TableDefinition<(&[u8], u64, &str), ()> = TableDefinition::new("unstarted");
/// Disappearing messages erased for good: (group, sent_at, author) → ().
/// A copy that comes again stays gone (engine/erased.rs).
const ERASED: TableDefinition<(&[u8], u64, &str), ()> = TableDefinition::new("erased");
/// (sent_at, author) → group: Signal names a message by its author and
/// timestamp alone (read syncs, receipts), without the chat.
const BY_KEY: TableDefinition<(u64, &str), &[u8]> = TableDefinition::new("by_key");
/// One-time migrations done on this store: name → ().
const DONE: TableDefinition<&str, ()> = TableDefinition::new("done");
/// The last of what the backend gave us that's saved (engine/saving.rs).
const SAVED: TableDefinition<(), u64> = TableDefinition::new("saved");
/// Our messages on their way out (outbox.rs): (group, sent_at) → JSON of
/// an [`crate::outbox::Saved`], so a restart doesn't lose them. Not in
/// backups: its files are this device's, and a restored backup mustn't
/// offer to send old messages again.
const OUTBOX: TableDefinition<(&[u8], u64), &[u8]> = TableDefinition::new("outbox");
/// Messages waiting for their time (scheduled.rs): id → JSON of a
/// [`crate::scheduled::Scheduled`]. Not in backups either: two devices
/// would then both send it.
const SCHEDULED: TableDefinition<u64, &[u8]> = TableDefinition::new("scheduled");
/// Scheduled messages that couldn't be read back, once the person has been
/// told: id → what was there. Nothing reads them; they're kept in case
/// they can be mended. Not in backups, like the rest.
const UNREADABLE: TableDefinition<u64, &[u8]> = TableDefinition::new("scheduled_unreadable");
/// Which of those the person hasn't seen in the app yet: Home's line.
const UNSEEN: TableDefinition<u64, ()> = TableDefinition::new("scheduled_unseen");
/// The admin passkeys of the call links we made (client/link_passkeys.rs):
/// room → passkey. Signal gives none out again, so one goes only once the
/// call server has said its link is no more, and backups carry them.
const LINK_PASSKEYS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("link_passkeys");
/// The call links we made (client/call_links.rs): room → JSON of a
/// [`crate::calls::links::KeptLink`].
const CALL_LINKS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("call_links");

/// Chats' wallpaper photos (engine/chat_style.rs): (id, the blurred one?) →
/// JPEG. Never sent, and no message's, so nothing else here counts them.
/// "id/dark82.1" is a copy made from one (chat_style/deep.rs): not in
/// backups, and gone with it.
const WALLPAPERS: TableDefinition<(&str, bool), &[u8]> = TableDefinition::new("wallpapers");
/// The most of them a backup takes: it's made for the messages.
const WALLPAPERS_IN_BACKUP: usize = 16 << 20;

/// What the channel list needs about a channel without loading its
/// messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// Timestamp of the newest message.
    pub last: u64,
    /// Messages from others newer than `read_up_to`.
    pub unread: u32,
    pub read_up_to: u64,
    /// Unread messages that mention us.
    #[serde(default)]
    pub mentions: u32,
    /// Messages sent from then on (ms) may not have been notified of yet
    /// (engine/elsewhere.rs); 0: none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub owed: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Clone, Debug)]
pub enum StoreOp {
    Message { group: GroupId, msg: StoredMessage },
    Reaction { target: MessageRef, state: ReactionState },
    Activity { group: GroupId, activity: Activity },
    /// Erase a message for good (a disappearing message whose time is
    /// up): its row, reactions, timers and cached attachments. Its key
    /// stays, so a copy that comes again stays gone.
    Remove { target: MessageRef },
    /// A story that's over is done with its file.
    DoneWith { file: String },
    /// A wallpaper's photo, or that nothing uses it any more.
    Wallpaper { id: String, copies: Option<std::sync::Arc<crate::chat_style::photo::Copies>> },
    /// A copy made from a wallpaper's photo or its blurred one, if that's
    /// still here. One dark and one light one are kept.
    DeepWallpaper { id: String, blurred: bool, depth: crate::chat_style::deep::Depth, jpeg: Vec<u8> },
    /// All the backend gave up to this one is in this write
    /// (engine/saving.rs).
    Saved { up_to: u64 },
}

/// An edit or delete.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Patch {
    Edit(String, Vec<crate::rich::BodyRange>, Vec<crate::backend::LinkPreview>),
    Delete,
    /// Start a disappearing message's timer (it has been seen), at this
    /// time in ms. No effect if it has no timer or already started.
    StartTimer(u64),
    /// A vote in an open poll; an older or invalid one changes nothing.
    Vote { voter: crate::ids::Aci, count: u32, options: Vec<u32> },
    EndPoll,
    /// A call's line, updated.
    Call(crate::backend::CallInfo),
    /// View-once media was opened (here or on another device) or expired:
    /// its pointer goes for good (see DESIGN.md, View-once media).
    OnceViewed,
    /// Someone viewed or played it (see DESIGN.md, Viewed receipts).
    Viewed(crate::ids::Aci),
    /// Its file at this place (`backup_import::files_of`) is kept here now,
    /// under this id.
    FileId { place: usize, id: String },
    /// Its files are these now: a bridge has uploaded them once more.
    Files(Vec<crate::backend::Attachment>),
}

impl Patch {
    pub fn apply(&self, m: &mut StoredMessage) {
        match self {
            // View-once media has no text to edit (see DESIGN.md, View-once media).
            Patch::Edit(..) if m.view_once => {}
            Patch::Edit(body, ranges, previews) => {
                // One that only brings a link's card, or takes it away (a
                // bridge's, as Discord's come late), is no edit to tell of.
                m.edited |= m.body != *body || m.ranges != *ranges;
                m.body = body.clone();
                m.ranges = ranges.clone();
                m.previews = previews.clone();
            }
            Patch::Call(c) => m.call = Some(c.clone()),
            Patch::Delete => {
                m.deleted = true;
                m.body.clear();
                m.ranges.clear();
                m.poll = None;
                m.previews.clear();
                m.attachments.clear();
                m.sticker = None;
                m.special = None;
                if let Some(o) = &mut m.once {
                    o.media = None;
                }
            }
            Patch::OnceViewed => {
                if let Some(o) = &mut m.once {
                    o.media = None;
                }
            }
            Patch::Viewed(by) => {
                if let Err(i) = m.viewed_by.binary_search(by) {
                    m.viewed_by.insert(i, by.clone());
                }
            }
            Patch::FileId { place, id } => {
                if let Some(a) = crate::backup_import::file_at_mut(m, *place) {
                    a.id = id.clone();
                }
            }
            Patch::Files(files) => {
                if !m.deleted {
                    m.attachments = files.clone();
                }
            }
            Patch::Vote { voter, count, options } => {
                let Some(p) = m.poll.as_mut().filter(|p| !p.ended) else { return };
                let mut options = options.clone();
                options.sort_unstable();
                options.dedup();
                if options.iter().any(|o| *o as usize >= p.options.len()) || (!p.allow_multiple && options.len() > 1) {
                    return;
                }
                match p.votes.iter_mut().find(|v| &v.voter == voter) {
                    Some(v) if v.count >= *count => {}
                    Some(v) => {
                        v.count = *count;
                        v.options = options;
                    }
                    None => p.votes.push(crate::stored::Vote { voter: voter.clone(), count: *count, options }),
                }
            }
            Patch::EndPoll => {
                if let Some(p) = &mut m.poll {
                    p.ended = true;
                }
            }
            Patch::StartTimer(at) => {
                if m.expires_in.is_some() && m.expire_start.is_none() {
                    m.expire_start = Some(*at);
                }
            }
        }
    }
}

/// Where the engine reads messages it doesn't hold in memory.
pub trait MessageSource: Send + Sync {
    /// Up to `limit` messages before `before` (exclusive; `None` = newest),
    /// oldest first.
    fn recent(&self, group: &GroupId, before: Option<(u64, &Aci)>, limit: usize) -> Vec<StoredMessage>;
    /// A group's first message that `want` is true of, and that `who` wrote.
    fn first(&self, _group: &GroupId, _who: Option<&Aci>, _want: &dyn Fn(&StoredMessage) -> bool) -> Option<StoredMessage> {
        None
    }
    fn get(&self, r: &MessageRef) -> Option<StoredMessage>;
    fn reactions(&self, refs: &[MessageRef]) -> Vec<(MessageRef, ReactionState)>;
    fn activity(&self) -> Vec<(GroupId, Activity)>;
    /// Disappearing messages due by `now` (ms).
    fn expired(&self, _now: u64) -> Vec<MessageRef> {
        vec![]
    }
    /// A group's disappearing messages whose timers haven't started.
    fn unstarted(&self, _group: &GroupId) -> Vec<MessageRef> {
        vec![]
    }
    /// The last [`StoreOp::Saved`].
    fn saved_up_to(&self) -> u64 {
        0
    }
    /// Was this message erased (a disappearing message whose time was up)?
    fn erased(&self, _r: &MessageRef) -> bool {
        false
    }
    /// Which group a message (by author and timestamp) is in.
    fn group_of(&self, _author: &Aci, _sent_at: u64) -> Option<GroupId> {
        None
    }
    /// A group's messages after `after` (exclusive) not written by `me`.
    fn others_after(&self, _group: &GroupId, _after: u64, _me: &Aci) -> Vec<MessageRef> {
        vec![]
    }
    /// A group's messages with something for `tab`, newest first, before
    /// `before`, up to about `limit`; and where to go on from, if it
    /// hasn't got to the oldest (store/media_index.rs).
    fn media(&self, _group: &GroupId, _tab: crate::chat_media::Tab, _before: Option<&media_index::Key>, _limit: usize) -> (Vec<media_index::Key>, Option<media_index::Key>) {
        (vec![], None)
    }
    /// Messages past the chat limits: from before `before`, and all but
    /// each chat's newest `most` (store/usage.rs).
    fn over_limits(&self, _before: Option<u64>, _most: Option<usize>) -> BTreeSet<MessageRef> {
        BTreeSet::new()
    }
    /// The wallpaper photos there are; `None` if that can't be told.
    fn wallpapers(&self) -> Option<BTreeSet<String>> {
        None
    }
    fn blurred_wallpaper(&self, _id: &str) -> Option<Vec<u8>> {
        None
    }
    /// A file's id where it is now, if Signal had deleted it and someone
    /// uploaded it again (store/again.rs).
    fn now_at(&self, _id: &str) -> Option<String> {
        None
    }
    /// The messages that have a file, by how the store names it
    /// ([`short`]).
    fn messages_with(&self, _of: &str) -> Vec<MessageRef> {
        vec![]
    }
    /// Walk a group's messages newest first until `f` returns false.
    fn scan_newest(&self, _group: &GroupId, _f: &mut dyn FnMut(StoredMessage) -> bool) {}
}

// Not translated: for the log, and as what the system says of a disk.
#[derive(Debug, thiserror::Error)]
#[error("message store: {0}")]
pub struct StoreError(String);

fn err(e: impl std::fmt::Display) -> StoreError {
    StoreError(e.to_string())
}

/// The files from Signal's backups, in one write.
pub struct Kept<'t> {
    files: redb::Table<'t, &'static str, &'static [u8]>,
    of: redb::Table<'t, (&'static str, &'static [u8], u64, &'static str), ()>,
}

impl Kept<'_> {
    /// The file goes with the last message that has it.
    fn drop_one(&mut self, id: &str, r: &MessageRef) -> Result<(), StoreError> {
        if self.of.remove((id, &r.group.0[..], r.sent_at, r.author.0.as_str())).map_err(err)?.is_none() {
            return Ok(());
        }
        let first: (&str, &[u8], u64, &str) = (id, &[], 0, "");
        let more = self.of.range(first..).map_err(err)?.next().transpose().map_err(err)?.is_some_and(|(k, _)| k.value().0 == id);
        if !more {
            self.files.remove(id).map_err(err)?;
        }
        Ok(())
    }
}

pub struct Store {
    db: Database,
    /// Bytes in BLOBS that are a cache ([`files::cache_bytes`]), counted
    /// at open. Locked before a write begins, never in one.
    cache_bytes: std::sync::Mutex<u64>,
}

/// The store as of one moment (one read transaction), for a backup.
pub struct Moment(redb::ReadTransaction);

impl Moment {
    /// Copied to a new store at `path`. Not the index of its media, which is
    /// made again from the messages.
    pub fn copy_to(&self, path: &Path, vault: &Vault) -> Result<(), StoreError> {
        let (out, r) = (vault.database(path).map_err(err)?, &self.0);
        let w = out.begin_write().map_err(err)?;
        macro_rules! copy {
            ($($t:ident),*) => {$({
                let src = r.open_table($t).map_err(err)?;
                let mut dst = w.open_table($t).map_err(err)?;
                for item in src.iter().map_err(err)? {
                    let (k, v) = item.map_err(err)?;
                    dst.insert(k.value(), v.value()).map_err(err)?;
                }
            })*};
        }
        copy!(MESSAGES, REACTIONS, ACTIVITY, BLOBS, BLOB_META, KEPT, KEPT_FOR, EXPIRY, UNSTARTED, ERASED, BY_KEY, DONE, LINK_PASSKEYS, CALL_LINKS);
        {
            let (src, mut dst) = (r.open_table(usage::LET_GO).map_err(err)?, w.open_table(usage::LET_GO).map_err(err)?);
            for item in src.iter().map_err(err)? {
                dst.insert(item.map_err(err)?.0.value(), ()).map_err(err)?;
            }
        }
        again::copy(r, &w)?;
        {
            // Those left out leave their chats without one
            // (chat_style's `only_photos`).
            let (src, mut dst, mut room) = (r.open_table(WALLPAPERS).map_err(err)?, w.open_table(WALLPAPERS).map_err(err)?, WALLPAPERS_IN_BACKUP);
            for item in src.range(("", true)..).map_err(err)? {
                let (k, small) = item.map_err(err)?;
                let (id, true) = k.value() else { continue };
                if id.contains('/') {
                    continue;
                }
                let Some(big) = src.get((id, false)).map_err(err)? else { continue };
                let size = small.value().len() + big.value().len();
                if size <= room {
                    room -= size;
                    dst.insert((id, true), small.value()).map_err(err)?;
                    dst.insert((id, false), big.value()).map_err(err)?;
                }
            }
        }
        w.commit().map_err(err)?;
        Ok(())
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        Store::open_in(path, &Vault::plain())
    }

    /// [`Store::open`], encrypted with the vault's key if it has one (a
    /// store that's still plain opens as it is).
    pub fn open_in(path: &Path, vault: &Vault) -> Result<Store, StoreError> {
        Store::opened(|| vault.database(path))
    }

    /// The same with another cache, to measure it (examples/at_rest.rs).
    #[doc(hidden)]
    pub fn open_holding(path: &Path, vault: &Vault, cache: Option<usize>) -> Result<Store, StoreError> {
        Store::opened(|| vault.database_holding(path, cache))
    }

    fn opened(open: impl Fn() -> Result<Database, redb::DatabaseError>) -> Result<Store, StoreError> {
        // A client shutting down in this process may still be closing it.
        let mut tries = 0;
        let db = loop {
            match open() {
                Ok(db) => break db,
                Err(redb::DatabaseError::DatabaseAlreadyOpen) if tries < 30 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(e) => return Err(err(e)),
            }
        };
        Store::init(db)
    }

    /// Everything as it is now, whatever is written from here on.
    pub fn moment(&self) -> Result<Moment, StoreError> {
        Ok(Moment(self.db.begin_read().map_err(err)?))
    }

    /// Copy everything to a new store at `path`, as of one moment, as a
    /// backup does (tests).
    #[doc(hidden)]
    pub fn copy_to(&self, path: &Path, vault: &Vault) -> Result<(), StoreError> {
        self.moment()?.copy_to(path, vault)
    }

    /// A store that lives only in memory (tests, and devices that mustn't
    /// write message history to disk).
    pub fn in_memory() -> Result<Store, StoreError> {
        let db = Database::builder().create_with_backend(redb::backends::InMemoryBackend::new()).map_err(err)?;
        Store::init(db)
    }

    fn init(mut db: Database) -> Result<Store, StoreError> {
        if let Err(e) = usage::tidy(&mut db) {
            tracing::warn!("couldn't give the room of what was deleted back: {e}");
        }
        let w = db.begin_write().map_err(err)?;
        {
            w.open_table(MESSAGES).map_err(err)?;
            w.open_table(REACTIONS).map_err(err)?;
            w.open_table(ACTIVITY).map_err(err)?;
            w.open_table(BLOBS).map_err(err)?;
            w.open_table(BLOB_META).map_err(err)?;
            w.open_table(KEPT).map_err(err)?;
            w.open_table(KEPT_FOR).map_err(err)?;
            w.open_table(EXPIRY).map_err(err)?;
            w.open_table(UNSTARTED).map_err(err)?;
            w.open_table(ERASED).map_err(err)?;
            w.open_table(DONE).map_err(err)?;
            w.open_table(SAVED).map_err(err)?;
            w.open_table(BY_KEY).map_err(err)?;
            w.open_table(OUTBOX).map_err(err)?;
            w.open_table(SCHEDULED).map_err(err)?;
            w.open_table(UNREADABLE).map_err(err)?;
            w.open_table(UNSEEN).map_err(err)?;
            w.open_table(LINK_PASSKEYS).map_err(err)?;
            w.open_table(CALL_LINKS).map_err(err)?;
            w.open_table(WALLPAPERS).map_err(err)?;
            w.open_table(usage::LET_GO).map_err(err)?;
            media_index::check(&w)?;
            again::Rows::open(&w)?;
        }
        w.commit().map_err(err)?;
        let total = files::cache_bytes(&db)?;
        Ok(Store { db, cache_bytes: std::sync::Mutex::new(total) })
    }

    /// Apply a batch in one transaction. `durable` waits for the disk;
    /// otherwise the batch becomes durable with the next durable one.
    pub fn write(&self, ops: &[StoreOp], durable: bool) -> Result<(), StoreError> {
        if ops.is_empty() && !durable {
            return Ok(());
        }
        let mut cached = self.cache_bytes.lock().unwrap();
        let mut w = self.db.begin_write().map_err(err)?;
        w.set_durability(if durable { Durability::Immediate } else { Durability::None }).map_err(err)?;
        let changed = {
            let mut msgs = w.open_table(MESSAGES).map_err(err)?;
            let mut reacts = w.open_table(REACTIONS).map_err(err)?;
            let mut act = w.open_table(ACTIVITY).map_err(err)?;
            let mut expiry = w.open_table(EXPIRY).map_err(err)?;
            let mut unstarted = w.open_table(UNSTARTED).map_err(err)?;
            let mut erased = w.open_table(ERASED).map_err(err)?;
            let mut files = files::Files::open(&w)?;
            let mut kept = Kept { files: w.open_table(KEPT).map_err(err)?, of: w.open_table(KEPT_FOR).map_err(err)? };
            let mut by_key = w.open_table(BY_KEY).map_err(err)?;
            let mut saved = w.open_table(SAVED).map_err(err)?;
            let mut media = media_index::Index::open(&w)?;
            for op in ops {
                match op {
                    StoreOp::Message { group, msg } => {
                        let v = serde_json::to_vec(msg).map_err(err)?;
                        let k = (&group.0[..], msg.sent_at, msg.author.0.as_str());
                        let old = msgs.insert(k, &v[..]).map_err(err)?;
                        media.put(group, msg, old.is_some())?;
                        // Files it had and hasn't any more go: it was
                        // deleted, or an edit has another link's picture.
                        let old = old.and_then(|v| serde_json::from_slice::<StoredMessage>(v.value()).ok());
                        let r = MessageRef { group: *group, author: msg.author.clone(), sent_at: msg.sent_at };
                        files.message(&r, old.as_ref(), Some(msg), &mut kept)?;
                        by_key.insert((msg.sent_at, msg.author.0.as_str()), &group.0[..]).map_err(err)?;
                        match (msg.expires_in, msg.expire_at()) {
                            (Some(_), None) => {
                                unstarted.insert(k, ()).map_err(err)?;
                            }
                            (_, Some(at)) => {
                                unstarted.remove(k).map_err(err)?;
                                expiry.insert((at, &group.0[..], msg.sent_at, msg.author.0.as_str()), ()).map_err(err)?;
                            }
                            (None, None) => {}
                        }
                    }
                    StoreOp::Remove { target } => {
                        let k = (&target.group.0[..], target.sent_at, target.author.0.as_str());
                        let old: Option<StoredMessage> =
                            msgs.remove(k).map_err(err)?.and_then(|v| serde_json::from_slice(v.value()).ok());
                        reacts.remove(k).map_err(err)?;
                        unstarted.remove(k).map_err(err)?;
                        media.remove(target)?;
                        erased.insert(k, ()).map_err(err)?;
                        by_key.remove((target.sent_at, target.author.0.as_str())).map_err(err)?;
                        if let Some(m) = old {
                            files.message(target, Some(&m), None, &mut kept)?;
                            if let Some(at) = m.expire_at() {
                                expiry.remove((at, &target.group.0[..], target.sent_at, target.author.0.as_str())).map_err(err)?;
                            }
                        }
                    }
                    StoreOp::DoneWith { file } => files.done_with(file)?,
                    StoreOp::Wallpaper { id, copies } => {
                        let mut t = w.open_table(WALLPAPERS).map_err(err)?;
                        match copies {
                            Some(c) => {
                                t.insert((id.as_str(), false), &c.plain[..]).map_err(err)?;
                                t.insert((id.as_str(), true), &c.blurred[..]).map_err(err)?;
                            }
                            None => {
                                t.remove((id.as_str(), false)).map_err(err)?;
                                t.remove((id.as_str(), true)).map_err(err)?;
                                let (from, to) = (format!("{id}/"), format!("{id}0"));
                                t.retain_in((from.as_str(), false)..(to.as_str(), false), |_, _| false).map_err(err)?;
                            }
                        }
                    }
                    StoreOp::DeepWallpaper { id, blurred, depth, jpeg } => {
                        let mut t = w.open_table(WALLPAPERS).map_err(err)?;
                        if t.get((id.as_str(), *blurred)).map_err(err)?.is_some() {
                            let (from, to) = (format!("{id}/{}", depth.side()), format!("{id}/{}~", depth.side()));
                            t.retain_in((from.as_str(), false)..(to.as_str(), false), |k, _| k.1 != *blurred).map_err(err)?;
                            t.insert((format!("{id}/{}", depth.key()).as_str(), *blurred), &jpeg[..]).map_err(err)?;
                        }
                    }
                    StoreOp::Reaction { target, state } => {
                        let k = (&target.group.0[..], target.sent_at, target.author.0.as_str());
                        if state.is_empty() {
                            reacts.remove(k).map_err(err)?;
                        } else {
                            let v = serde_json::to_vec(state).map_err(err)?;
                            reacts.insert(k, &v[..]).map_err(err)?;
                        }
                    }
                    StoreOp::Saved { up_to } => {
                        saved.insert((), *up_to).map_err(err)?;
                    }
                    StoreOp::Activity { group, activity } => {
                        let v = serde_json::to_vec(activity).map_err(err)?;
                        act.insert(&group.0[..], &v[..]).map_err(err)?;
                    }
                }
            }
            media.close(msgs.len().map_err(err)?, media_index::up_to(&saved)?)?;
            files.cached
        };
        w.commit().map_err(err)?;
        *cached = cached.saturating_add_signed(changed);
        Ok(())
    }

    /// A wallpaper's photo, or its blurred copy.
    pub fn wallpaper(&self, id: &str, blurred: bool) -> Option<Vec<u8>> {
        let t = self.db.begin_read().ok()?.open_table(WALLPAPERS).ok()?;
        let v = t.get((id, blurred)).ok()??;
        Some(v.value().to_vec())
    }

    /// The copy made from it for `depth`.
    pub fn deep_wallpaper(&self, id: &str, blurred: bool, depth: crate::chat_style::deep::Depth) -> Option<Vec<u8>> {
        self.wallpaper(&format!("{id}/{}", depth.key()), blurred)
    }

    /// A download, if we have it.
    pub fn blob(&self, key: &str) -> Option<Vec<u8>> {
        let bytes = {
            let r = self.db.begin_read().ok()?;
            let t = r.open_table(BLOBS).ok()?;
            let v = t.get(key).ok()??.value().to_vec();
            v
        };
        // Note the use for eviction, at most once a day per item (a write
        // per view would cost power).
        let now = now_secs();
        let stale = (|| {
            let r = self.db.begin_read().ok()?;
            let t = r.open_table(BLOB_META).ok()?;
            let (_, used) = t.get(key).ok()??.value();
            Some(now.saturating_sub(used) > 86_400)
        })()
        .unwrap_or(false);
        if stale {
            let _ = (|| -> Result<(), StoreError> {
                let mut w = self.db.begin_write().map_err(err)?;
                w.set_durability(Durability::None).map_err(err)?;
                {
                    let mut m = w.open_table(BLOB_META).map_err(err)?;
                    let size = m.get(key).map_err(err)?.map(|g| g.value().0);
                    if let Some(size) = size {
                        m.insert(key, (size, now)).map_err(err)?;
                    }
                }
                w.commit().map_err(err)
            })();
        }
        Some(bytes)
    }

    /// An attachment's file from Signal's own backup.
    pub fn kept(&self, id: &str) -> Option<Vec<u8>> {
        let r = self.db.begin_read().ok()?;
        let t = r.open_table(KEPT).ok()?;
        let v = t.get(id).ok()??.value().to_vec();
        Some(v)
    }

    pub fn has_kept(&self, id: &str) -> bool {
        let look = || Some(self.db.begin_read().ok()?.open_table(KEPT).ok()?.get(id).ok()?.is_some());
        look().unwrap_or(false)
    }

    /// Keep one for a message (`None`: it's here already, for another),
    /// durable with the next durable write.
    pub fn keep(&self, id: &str, of: &MessageRef, bytes: Option<&[u8]>) -> Result<(), StoreError> {
        let mut w = self.db.begin_write().map_err(err)?;
        w.set_durability(Durability::None).map_err(err)?;
        {
            if let Some(b) = bytes {
                w.open_table(KEPT).map_err(err)?.insert(id, b).map_err(err)?;
            }
            w.open_table(KEPT_FOR).map_err(err)?.insert((id, &of.group.0[..], of.sent_at, of.author.0.as_str()), ()).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// A message went while its file was being kept.
    pub fn unkeep(&self, id: &str, of: &MessageRef) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        Kept { files: w.open_table(KEPT).map_err(err)?, of: w.open_table(KEPT_FOR).map_err(err)? }.drop_one(id, of)?;
        w.commit().map_err(err)
    }

    /// Keep a download. A message's file stays; of the rest, the least
    /// recently used go beyond `budget` bytes.
    pub fn put_blob(&self, key: &str, bytes: &[u8], budget: u64) -> Result<(), StoreError> {
        let mut cached = self.cache_bytes.lock().unwrap();
        let mut w = self.db.begin_write().map_err(err)?;
        w.set_durability(Durability::None).map_err(err)?;
        let changed = {
            let mut files = files::Files::open(&w)?;
            files.put(key, bytes, budget, *cached)?;
            files.cached
        };
        w.commit().map_err(err)?;
        *cached = cached.saturating_add_signed(changed);
        Ok(())
    }

    /// Has the one-time migration `name` run on this store?
    pub fn done(&self, name: &str) -> bool {
        let Ok(r) = self.db.begin_read() else { return false };
        let Ok(t) = r.open_table(DONE) else { return false };
        let found = t.get(name).ok().flatten().is_some();
        found
    }

    pub fn mark_done(&self, name: &str) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(DONE).map_err(err)?;
            t.insert(name, ()).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Keep (or update) a message on its way out, at once: a send is the
    /// user's, and must outlive a crash right after it.
    pub fn put_send(&self, s: &crate::outbox::Saved) -> Result<(), StoreError> {
        let v = serde_json::to_vec(s).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(OUTBOX).map_err(err)?;
            t.insert((&s.group.0[..], s.sent_at), &v[..]).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Forget one that was sent or deleted.
    pub fn remove_send(&self, group: &GroupId, sent_at: u64) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(OUTBOX).map_err(err)?;
            t.remove((&group.0[..], sent_at)).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Every message kept on its way out.
    pub fn sends(&self) -> Vec<crate::outbox::Saved> {
        let read = || -> Result<Vec<crate::outbox::Saved>, StoreError> {
            let r = self.db.begin_read().map_err(err)?;
            let t = r.open_table(OUTBOX).map_err(err)?;
            let mut out = vec![];
            for e in t.iter().map_err(err)? {
                let (_, v) = e.map_err(err)?;
                match serde_json::from_slice(v.value()) {
                    Ok(s) => out.push(s),
                    Err(e) => tracing::warn!("an unsent message couldn't be read back: {e}"),
                }
            }
            Ok(out)
        };
        read().unwrap_or_else(|e| {
            tracing::warn!("{e}");
            vec![]
        })
    }

    /// Keep (or update) a message waiting for its time.
    pub fn put_scheduled(&self, s: &crate::scheduled::Scheduled) -> Result<(), StoreError> {
        let v = serde_json::to_vec(s).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(SCHEDULED).map_err(err)?;
            t.insert(s.id, &v[..]).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Forget one that was deleted.
    pub fn remove_scheduled(&self, id: u64) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(SCHEDULED).map_err(err)?;
            t.remove(id).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// A scheduled message's time has come: it's on its way out from now,
    /// as `sends`. All in one write, so after a crash it's one or the
    /// other: still scheduled, or a send that never goes again by itself.
    /// This, before anything is sent, is what keeps it from going twice.
    pub fn hand_over(&self, id: u64, sends: &[crate::outbox::Saved]) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut from = w.open_table(SCHEDULED).map_err(err)?;
            if from.remove(id).map_err(err)?.is_none() {
                // Not translated: for the log; the client has looked before.
                return Err(err("that message isn't scheduled any more"));
            }
            let mut to = w.open_table(OUTBOX).map_err(err)?;
            for s in sends {
                let v = serde_json::to_vec(s).map_err(err)?;
                to.insert((&s.group.0[..], s.sent_at), &v[..]).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    /// Every message waiting for its time.
    pub fn scheduled(&self) -> Vec<crate::scheduled::Scheduled> {
        self.read_scheduled().0
    }

    /// Every message waiting for its time, and what's known of those that
    /// can't be read back.
    pub fn read_scheduled(&self) -> (Vec<crate::scheduled::Scheduled>, Vec<crate::scheduled::Unreadable>) {
        let read = || -> Result<_, StoreError> {
            let r = self.db.begin_read().map_err(err)?;
            let t = r.open_table(SCHEDULED).map_err(err)?;
            let (mut out, mut bad) = (vec![], vec![]);
            for e in t.iter().map_err(err)? {
                let (id, v) = e.map_err(err)?;
                match serde_json::from_slice(v.value()) {
                    Ok(s) => out.push(s),
                    Err(e) => {
                        // Where, not what: serde's words may quote it.
                        tracing::warn!("a scheduled message couldn't be read back (line {}, column {})", e.line(), e.column());
                        bad.push(crate::scheduled::Unreadable::of(id.value(), v.value()));
                    }
                }
            }
            Ok((out, bad))
        };
        read().unwrap_or_else(|e| {
            tracing::warn!("{e}");
            Default::default()
        })
    }

    /// The person has been notified of these: kept aside as they are, so
    /// the next start doesn't do it again. `seen`: they've seen them in the
    /// app too, these and any put aside before, and Home needn't say it.
    pub fn put_unreadable_aside(&self, ids: &[u64], seen: bool) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut from = w.open_table(SCHEDULED).map_err(err)?;
            let mut to = w.open_table(UNREADABLE).map_err(err)?;
            let mut unseen = w.open_table(UNSEEN).map_err(err)?;
            for id in ids {
                if let Some(v) = from.remove(id).map_err(err)? {
                    to.insert(id, v.value()).map_err(err)?;
                    unseen.insert(id, ()).map_err(err)?;
                }
            }
            if seen {
                unseen.retain(|_, _| false).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    /// Those put aside that the person hasn't seen in the app yet.
    pub fn unseen_unreadable(&self) -> Vec<crate::scheduled::Unreadable> {
        let read = || -> Result<_, StoreError> {
            let r = self.db.begin_read().map_err(err)?;
            let (unseen, kept) = (r.open_table(UNSEEN).map_err(err)?, r.open_table(UNREADABLE).map_err(err)?);
            let mut out = vec![];
            for e in unseen.iter().map_err(err)? {
                let id = e.map_err(err)?.0.value();
                if let Some(v) = kept.get(id).map_err(err)? {
                    out.push(crate::scheduled::Unreadable::of(id, v.value()));
                }
            }
            Ok(out)
        };
        read().unwrap_or_else(|e| {
            tracing::warn!("{e}");
            vec![]
        })
    }

    /// Tests: a scheduled message's record, damaged.
    #[doc(hidden)]
    pub fn debug_put_scheduled(&self, id: u64, record: &[u8]) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(SCHEDULED).map_err(err)?;
            t.insert(id, record).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Tests: what's been put aside.
    #[doc(hidden)]
    pub fn debug_unreadable(&self) -> Vec<(u64, Vec<u8>)> {
        let r = self.db.begin_read().unwrap();
        let t = r.open_table(UNREADABLE).unwrap();
        t.iter().unwrap().map(|e| e.map(|(k, v)| (k.value(), v.value().to_vec())).unwrap()).collect()
    }

    /// Keep call links' admin passkeys, on the disk when this returns: all
    /// of them or none. One already here stays as it is.
    pub fn put_link_passkeys(&self, keys: &[(GroupId, Vec<u8>)]) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(LINK_PASSKEYS).map_err(err)?;
            for (room, passkey) in keys {
                if t.get(&room.0[..]).map_err(err)?.is_none() {
                    t.insert(&room.0[..], &passkey[..]).map_err(err)?;
                }
            }
        }
        w.commit().map_err(err)
    }

    /// The admin passkey of the call link whose room this is, if we made it.
    pub fn link_passkey(&self, room: &GroupId) -> Result<Option<Vec<u8>>, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(LINK_PASSKEYS).map_err(err)?;
        let found = t.get(&room.0[..]).map_err(err)?.map(|v| v.value().to_vec());
        Ok(found)
    }

    /// The call links we keep, by room.
    pub fn call_links(&self) -> Result<Vec<(GroupId, KeptLink)>, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(CALL_LINKS).map_err(err)?;
        let mut out = vec![];
        for item in t.iter().map_err(err)? {
            let (k, v) = item.map_err(err)?;
            let Ok(room) = <[u8; 32]>::try_from(k.value()) else { continue };
            match serde_json::from_slice(v.value()) {
                Ok(l) => out.push((GroupId(room), l)),
                Err(e) => tracing::warn!("a kept call link couldn't be read: {e}"),
            }
        }
        Ok(out)
    }

    /// Change what we keep of one call link and its passkey, both or
    /// neither, on the disk when this returns: `f` gets them as they are.
    pub fn change_call_link<R>(&self, room: &GroupId, f: impl FnOnce(&mut Option<KeptLink>, &mut Option<Vec<u8>>) -> R) -> Result<R, StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        let out = {
            let mut links = w.open_table(CALL_LINKS).map_err(err)?;
            let mut keys = w.open_table(LINK_PASSKEYS).map_err(err)?;
            let id = &room.0[..];
            let link_was: Option<KeptLink> = links.get(id).map_err(err)?.and_then(|v| serde_json::from_slice(v.value()).ok());
            let key_was = keys.get(id).map_err(err)?.map(|v| v.value().to_vec());
            let (mut link, mut key) = (link_was.clone(), key_was.clone());
            let out = f(&mut link, &mut key);
            if link != link_was {
                match &link {
                    Some(l) => drop(links.insert(id, &serde_json::to_vec(l).map_err(err)?[..]).map_err(err)?),
                    None => drop(links.remove(id).map_err(err)?),
                }
            }
            if key != key_was {
                match &key {
                    Some(k) => drop(keys.insert(id, &k[..]).map_err(err)?),
                    None => drop(keys.remove(id).map_err(err)?),
                }
            }
            out
        };
        w.commit().map_err(err)?;
        Ok(out)
    }

    /// Every message of a group, oldest first.
    pub fn all(&self, group: &GroupId) -> Vec<StoredMessage> {
        self.recent(group, None, usize::MAX)
    }

    pub fn is_empty(&self) -> bool {
        let Ok(r) = self.db.begin_read() else { return true };
        let Ok(t) = r.open_table(MESSAGES) else { return true };
        let empty = t.first().ok().flatten().is_none();
        empty
    }

    fn try_recent(&self, group: &GroupId, before: Option<(u64, &Aci)>, limit: usize) -> Result<Vec<StoredMessage>, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(MESSAGES).map_err(err)?;
        let g = &group.0[..];
        let lo = (g, 0u64, "");
        let mut out = Vec::new();
        let mut push = |v: &[u8]| -> bool {
            if let Ok(m) = serde_json::from_slice::<StoredMessage>(v) {
                out.push(m);
            }
            out.len() < limit
        };
        match before {
            Some((at, who)) => {
                for e in t.range(lo..(g, at, who.0.as_str())).map_err(err)?.rev() {
                    let (_, v) = e.map_err(err)?;
                    if !push(v.value()) {
                        break;
                    }
                }
            }
            None => {
                for e in t.range(lo..=group_end(g)).map_err(err)?.rev() {
                    let (_, v) = e.map_err(err)?;
                    if !push(v.value()) {
                        break;
                    }
                }
            }
        }
        out.reverse();
        Ok(out)
    }
}

/// The last possible message key of a group (authors are ASCII ACIs).
fn group_end(g: &[u8]) -> (&[u8], u64, &'static str) {
    (g, u64::MAX, "\u{10FFFF}")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl MessageSource for Store {
    fn now_at(&self, id: &str) -> Option<String> {
        self.again(id)?.id
    }

    fn messages_with(&self, of: &str) -> Vec<MessageRef> {
        Store::messages_with(self, of)
    }

    fn wallpapers(&self) -> Option<BTreeSet<String>> {
        let t = self.db.begin_read().ok()?.open_table(WALLPAPERS).ok()?;
        let mut out = BTreeSet::new();
        for e in t.iter().ok()? {
            out.insert(e.ok()?.0.value().0.split('/').next()?.to_string());
        }
        Some(out)
    }

    fn blurred_wallpaper(&self, id: &str) -> Option<Vec<u8>> {
        self.wallpaper(id, true)
    }

    fn recent(&self, group: &GroupId, before: Option<(u64, &Aci)>, limit: usize) -> Vec<StoredMessage> {
        if limit == 0 {
            return vec![];
        }
        self.try_recent(group, before, limit).unwrap_or_else(|e| {
            tracing::warn!("{e}");
            vec![]
        })
    }

    fn first(&self, group: &GroupId, who: Option<&Aci>, want: &dyn Fn(&StoredMessage) -> bool) -> Option<StoredMessage> {
        let t = self.db.begin_read().ok()?.open_table(MESSAGES).ok()?;
        let g = &group.0[..];
        let found = t.range((g, 0u64, "")..=group_end(g)).ok()?.find_map(|e| {
            let (k, v) = e.ok()?;
            if who.is_some_and(|w| k.value().2 != w.0) {
                return None;
            }
            serde_json::from_slice(v.value()).ok().filter(|m| want(m))
        });
        found
    }

    fn get(&self, r: &MessageRef) -> Option<StoredMessage> {
        let tx = self.db.begin_read().ok()?;
        let t = tx.open_table(MESSAGES).ok()?;
        let v = t.get((&r.group.0[..], r.sent_at, r.author.0.as_str())).ok()??;
        serde_json::from_slice(v.value()).ok()
    }

    fn reactions(&self, refs: &[MessageRef]) -> Vec<(MessageRef, ReactionState)> {
        let Ok(tx) = self.db.begin_read() else { return vec![] };
        let Ok(t) = tx.open_table(REACTIONS) else { return vec![] };
        refs.iter()
            .filter_map(|r| {
                let v = t.get((&r.group.0[..], r.sent_at, r.author.0.as_str())).ok()??;
                Some((r.clone(), serde_json::from_slice(v.value()).ok()?))
            })
            .collect()
    }

    fn expired(&self, now: u64) -> Vec<MessageRef> {
        let Ok(tx) = self.db.begin_read() else { return vec![] };
        let Ok(t) = tx.open_table(EXPIRY) else { return vec![] };
        let lo: (u64, &[u8], u64, &str) = (0, &[], 0, "");
        let hi: (u64, &[u8], u64, &str) = (now.saturating_add(1), &[], 0, "");
        let Ok(it) = t.range(lo..hi) else { return vec![] };
        it.filter_map(|e| {
            let (k, _) = e.ok()?;
            let (_, g, sent_at, author) = k.value();
            Some(MessageRef { group: GroupId(g.try_into().ok()?), author: Aci(author.to_string()), sent_at })
        })
        .collect()
    }

    fn media(&self, group: &GroupId, tab: crate::chat_media::Tab, before: Option<&media_index::Key>, limit: usize) -> (Vec<media_index::Key>, Option<media_index::Key>) {
        self.try_media(group, tab, before, limit).unwrap_or_else(|e| {
            tracing::warn!("{e}");
            (vec![], None)
        })
    }

    fn over_limits(&self, before: Option<u64>, most: Option<usize>) -> BTreeSet<MessageRef> {
        self.past_limits(before, most).unwrap_or_else(|e| {
            tracing::warn!("{e}");
            BTreeSet::new()
        })
    }

    fn scan_newest(&self, group: &GroupId, f: &mut dyn FnMut(StoredMessage) -> bool) {
        let Ok(tx) = self.db.begin_read() else { return };
        let Ok(t) = tx.open_table(MESSAGES) else { return };
        let g = &group.0[..];
        let Ok(it) = t.range((g, 0u64, "")..=group_end(g)) else { return };
        for e in it.rev() {
            let Ok((_, v)) = e else { break };
            if let Ok(m) = serde_json::from_slice::<StoredMessage>(v.value()) {
                if !f(m) {
                    break;
                }
            }
        }
    }

    fn erased(&self, r: &MessageRef) -> bool {
        let Ok(tx) = self.db.begin_read() else { return false };
        let Ok(t) = tx.open_table(ERASED) else { return false };
        let found = t.get((&r.group.0[..], r.sent_at, r.author.0.as_str())).ok().flatten().is_some();
        found
    }

    fn group_of(&self, author: &Aci, sent_at: u64) -> Option<GroupId> {
        let tx = self.db.begin_read().ok()?;
        let t = tx.open_table(BY_KEY).ok()?;
        let v = t.get((sent_at, author.0.as_str())).ok()??;
        Some(GroupId(v.value().try_into().ok()?))
    }

    fn others_after(&self, group: &GroupId, after: u64, me: &Aci) -> Vec<MessageRef> {
        let Ok(tx) = self.db.begin_read() else { return vec![] };
        let Ok(t) = tx.open_table(MESSAGES) else { return vec![] };
        let g = &group.0[..];
        let Ok(it) = t.range((g, after.saturating_add(1), "")..) else { return vec![] };
        let mut out = vec![];
        for e in it {
            let Ok((k, _)) = e else { break };
            let (kg, sent_at, author) = k.value();
            if kg != g {
                break;
            }
            if author != me.0 {
                out.push(MessageRef { group: *group, author: Aci(author.to_string()), sent_at });
            }
        }
        out
    }

    fn unstarted(&self, group: &GroupId) -> Vec<MessageRef> {
        let Ok(tx) = self.db.begin_read() else { return vec![] };
        let Ok(t) = tx.open_table(UNSTARTED) else { return vec![] };
        let g = &group.0[..];
        let Ok(it) = t.range((g, 0u64, "")..) else { return vec![] };
        let mut out = vec![];
        for e in it {
            let Ok((k, _)) = e else { break };
            let (kg, sent_at, author) = k.value();
            if kg != g {
                break;
            }
            out.push(MessageRef { group: *group, author: Aci(author.to_string()), sent_at });
        }
        out
    }

    fn saved_up_to(&self) -> u64 {
        let Ok(tx) = self.db.begin_read() else { return 0 };
        let Ok(t) = tx.open_table(SAVED) else { return 0 };
        let up_to = t.get(()).ok().flatten().map(|v| v.value());
        up_to.unwrap_or(0)
    }

    fn activity(&self) -> Vec<(GroupId, Activity)> {
        let Ok(tx) = self.db.begin_read() else { return vec![] };
        let Ok(t) = tx.open_table(ACTIVITY) else { return vec![] };
        let Ok(it) = t.iter() else { return vec![] };
        it.filter_map(|e| {
            let (k, v) = e.ok()?;
            let id: [u8; 32] = k.value().try_into().ok()?;
            Some((GroupId(id), serde_json::from_slice(v.value()).ok()?))
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{OutgoingMessage, Quote};
    use crate::outbox::Saved;

    /// Erasing a message keeps its key, in backups too, and nothing else
    /// of it.
    #[test]
    fn erasing_keeps_the_key() {
        let s = Store::in_memory().unwrap();
        let g = GroupId([3; 32]);
        let msg: StoredMessage = serde_json::from_value(serde_json::json!({
            "author": "00000000-0000-4000-8000-000000000001", "sent_at": 5, "received_at": 5, "body": "secret",
            "expires_in": 60, "expire_start": 10,
        }))
        .unwrap();
        let r = MessageRef { group: g, author: msg.author.clone(), sent_at: 5 };
        s.write(&[StoreOp::Message { group: g, msg }], false).unwrap();
        assert!(!s.erased(&r));
        s.write(&[StoreOp::Remove { target: r.clone() }], false).unwrap();
        assert!(s.erased(&r));
        assert!(s.get(&r).is_none() && s.expired(u64::MAX).is_empty() && s.group_of(&r.author, 5).is_none());
        assert!(!s.erased(&MessageRef { sent_at: 6, ..r.clone() }), "only that one");

        let dir = std::env::temp_dir().join(format!("sg-erased-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        s.copy_to(&dir.join("copy.redb"), &Vault::plain()).unwrap();
        let copy = Store::open(&dir.join("copy.redb")).unwrap();
        assert!(copy.erased(&r), "a restored backup keeps it");
        drop(copy);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the outbox keeps comes back as it went in, and goes when asked.
    #[test]
    fn unsent_messages_round_trip() {
        let s = Store::in_memory().unwrap();
        let (g, h) = (GroupId([1; 32]), GroupId([2; 32]));
        let (body, ranges) = crate::rich::compose("hey <@abc> **now**");
        let text = Saved {
            group: g,
            sent_at: 1_765_800_000_123,
            msg: OutgoingMessage {
                body,
                ranges,
                quote: Some(Quote { author: Aci("abc".into()), sent_at: 1_765_799_999_000, text: "hi".into(), ranges: vec![], group: None }),
                expire_timer: Some(3600),
                sent_at: Some(1_765_800_000_123),
                ..Default::default()
            },
            queued_at: 1_765_800_000_100,
            seen: 1_765_799_999_000,
            temp: vec![],
            error: None,
            place: "Night Owls/general".into(),
            challenge: None,
            copying: false,
            // A new forum post, its thread to come.
            post: Some(crate::outbox::NewPost { id: "t1".into(), title: "Dark mode".into(), tags: vec!["idea".into()], posted: false }),
            scheduled: None,
            video: None,
        };
        let file = Saved {
            group: h,
            sent_at: 1_765_800_000_200,
            msg: OutgoingMessage { body: "the plan".into(), attachments: vec!["/data/outbox/1765800000200-0/plan.pdf".into()], ..Default::default() },
            queued_at: 1_765_800_000_200,
            seen: 0,
            temp: vec!["/data/outbox/1765800000200-0/plan.pdf".into()],
            error: Some("the upload stopped: connection lost".into()),
            place: String::new(),
            challenge: None,
            // Its file still being copied when it was kept.
            copying: true,
            post: None,
            scheduled: None,
            video: None,
        };
        s.put_send(&text).unwrap();
        s.put_send(&file).unwrap();
        let mut back = s.sends();
        back.sort_by_key(|x| x.sent_at);
        assert_eq!(back, vec![text.clone(), file.clone()]);

        // An update replaces it.
        let failed = Saved { error: Some("connection lost".into()), ..text.clone() };
        s.put_send(&failed).unwrap();
        assert_eq!(s.sends().iter().find(|x| x.group == g).unwrap().error.as_deref(), Some("connection lost"));

        s.remove_send(&g, text.sent_at).unwrap();
        assert_eq!(s.sends(), vec![file.clone()]);
        s.remove_send(&h, file.sent_at).unwrap();
        assert!(s.sends().is_empty());
    }

    /// A scheduled message leaves the schedule as it enters the outbox, in
    /// one write; and only once, whoever asks again.
    #[test]
    fn a_scheduled_message_is_handed_over_once() {
        use crate::scheduled::{Draft, Scheduled};
        let s = Store::in_memory().unwrap();
        let g = GroupId([1; 32]);
        let one = Scheduled {
            id: 7,
            group: g,
            server: None,
            draft: Draft { text: "later".into(), files: vec!["/data/outbox/7-0/a.jpg".into()], ..Default::default() },
            due: 900,
            asked: 1,
            missed: None,
            open: false,
            making: false,
            title: "Friends".into(),
            server_name: String::new(),
            place: "group/Friends".into(),
        };
        s.put_scheduled(&one).unwrap();
        s.put_scheduled(&Scheduled { id: 8, due: 950, ..one.clone() }).unwrap();
        assert_eq!(s.scheduled().len(), 2);
        let send = Saved {
            group: g,
            sent_at: 901,
            msg: OutgoingMessage { body: "later".into(), attachments: one.draft.files.clone(), ..Default::default() },
            queued_at: 901,
            seen: 0,
            temp: vec!["/data/outbox/7-0/a.jpg".into()],
            error: None,
            place: "group/Friends".into(),
            challenge: None,
            copying: false,
            post: None,
            scheduled: Some(crate::outbox::Was { id: 7, alone: true }),
            video: None,
        };
        s.hand_over(7, std::slice::from_ref(&send)).unwrap();
        assert_eq!(s.sends(), vec![send.clone()]);
        assert_eq!(s.scheduled().iter().map(|x| x.id).collect::<Vec<_>>(), [8]);
        // Not again, and nothing changed by asking.
        assert!(s.hand_over(7, &[Saved { sent_at: 902, ..send.clone() }]).is_err());
        assert_eq!(s.sends(), vec![send]);
        // Backups leave both behind.
        let dir = std::env::temp_dir().join(format!("sg-store-later-{}-{}", std::process::id(), crate::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        s.copy_to(&dir.join("copy.redb"), &Vault::plain()).unwrap();
        let copy = Store::open(&dir.join("copy.redb")).unwrap();
        assert!(copy.scheduled().is_empty() && copy.sends().is_empty());
        drop(copy);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
