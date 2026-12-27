//! A phone's history arriving, perhaps late: resumed after a restart,
//! brought by linking again, or read from Signal's own backup.
//! The rules are here, not with whoever reads it, so every source keeps
//! them (docs/design/scale-and-storage.md, History transfer when linking):
//! this device has lived on since the history was written, so it adds what's
//! missing and undoes nothing done since.
//!
//! - Read: up to the newest message the phone had read (or we wrote).
//!   What it had unread is unread here, unless read since. A chat marked
//!   unread here stays so.
//! - Messages here already are left as they are (`add_old`), and ones that
//!   changed before their copy came (deleted, edited, unpinned) take that
//!   change. Those are saved for good, as a backup may be imported any time
//!   later.
//! - A chat deleted here stays deleted: only what's newer comes.
//! - Someone the phone had accepted is accepted, unless blocked or their
//!   chat deleted here since.

use super::*;

/// At most this many early changes are held, but for deletes: those undo
/// what someone wanted gone, so more of them, and never dropped for others.
const EARLY_MAX: usize = 2000;
const EARLY_DELETES: usize = 10_000;

/// Kept about histories on their way.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Late {
    /// One is on its way.
    #[serde(default)]
    pub(super) running: bool,
    /// 1:1 chats deleted here, and when (ms): nothing from before returns.
    #[serde(default)]
    cleared: BTreeMap<GroupId, u64>,
    /// Signal's own backup is being imported (engine/backup_import.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) importing: bool,
    /// Messages added since that began.
    #[serde(skip)]
    pub(super) added: u64,
    /// Changes to messages we don't have yet; only in a save.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    patches: Vec<(MessageRef, Patch)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unpins: Vec<MessageRef>,
}

impl Engine {
    pub(super) fn save_late(&self) -> Late {
        let mut l = self.late.clone();
        // An edit's text in a chat whose messages disappear isn't kept for
        // good: the message it's for may be gone, and no sweep finds it.
        let keep = |(r, p): &(&MessageRef, &Patch)| l.running || **p == Patch::Delete || self.groups.get(&r.group).is_none_or(|g| g.disappearing_timer.is_none());
        l.patches = self.early_patches.iter().filter(keep).map(|(r, p)| (r.clone(), p.clone())).collect();
        l.unpins = self.early_unpins.0.iter().cloned().collect();
        l
    }

    /// Keep a delete or edit of a message we don't have, for when it comes
    /// (see `early_patches`). A delete stays a delete; a later edit wins.
    pub(super) fn patch_early(&mut self, r: MessageRef, p: Patch) {
        let deletes = self.early_patches.values().filter(|p| **p == Patch::Delete).count();
        if p != Patch::Delete && self.early_patches.len() - deletes >= EARLY_MAX {
            self.early_patches.retain(|_, p| *p == Patch::Delete);
        }
        if p == Patch::Delete && deletes >= EARLY_DELETES {
            // The oldest tenth go.
            let mut times: Vec<u64> = self.early_patches.iter().filter(|(_, p)| **p == Patch::Delete).map(|(r, _)| r.sent_at).collect();
            times.sort_unstable();
            let to = times[EARLY_DELETES / 10];
            self.early_patches.retain(|r, p| *p != Patch::Delete || r.sent_at > to);
        }
        if self.early_patches.get(&r) != Some(&Patch::Delete) {
            self.early_patches.insert(r, p);
            self.state_dirty = true;
        }
    }

    /// When this 1:1 chat was last deleted, if it was.
    pub(crate) fn cleared_at(&self, g: &GroupId) -> Option<u64> {
        self.late.cleared.get(g).copied()
    }

    pub(super) fn was_cleared(&self, g: &GroupId) -> bool {
        self.late.cleared.contains_key(g)
    }

    pub(super) fn restore_late(&mut self, mut l: Late) {
        self.early_patches.extend(std::mem::take(&mut l.patches));
        self.early_unpins.0.extend(std::mem::take(&mut l.unpins));
        self.late = l;
    }

    /// A 1:1 chat is being deleted. By the clock, or its newest message's
    /// time if that's ahead of it.
    pub(super) fn note_cleared(&mut self, g: &GroupId) {
        let last = self.activity.get(g).map_or(0, |a| a.last);
        let at = self.wall().max(last);
        self.late.cleared.insert(*g, at);
    }

    /// The card about it is worth drawing again.
    pub(crate) fn progress_news(&mut self) -> Option<Change> {
        let now = self.wall();
        self.progress.news(now).then_some(Change::HistoryCard)
    }

    /// The phone had accepted this person when it wrote its history.
    pub(super) fn accepted_before(&mut self, peer: &Aci) -> Vec<Change> {
        let deleted = dm_group(peer).is_some_and(|g| self.late.cleared.contains_key(&g));
        if peer == &self.me || deleted || self.blocked.contains(peer) || !self.accepted.insert(peer.clone()) {
            return vec![];
        }
        self.state_dirty = true;
        vec![Change::Channels { server: HOME.into() }]
    }

    /// Messages from a phone's history. They're Signal's own (not shared by
    /// anyone), and a 1:1 chat we wrote in counts as accepted, as there.
    pub fn transferred(&mut self, g: GroupId, items: Vec<crate::history::HistoryItem>) -> Vec<Change> {
        let peer = dm_peer(&g);
        let cleared = self.late.cleared.get(&g).copied();
        // Not what the live path acts on and never keeps: server control
        // messages, invite-code claims, an app's answers for us alone.
        let items: Vec<_> = items
            .into_iter()
            .filter(|i| {
                cleared.is_none_or(|t| i.sent_at > t)
                    && !control::is_control_body(&i.body)
                    && !i.body.starts_with(crate::EPHEMERAL_HEAD)
                    && !(peer.is_some() && i.author != self.me && crate::invite_code::claimed_code(&i.body).is_some())
            })
            .collect();
        // A 1:1 chat the phone had shows even if none of its messages are
        // kept (all disappeared, or only chat updates): the importer lists
        // it with an empty batch.
        let listed = peer.is_some() && !(items.is_empty() && cleared.is_some()) && self.ensure_dm(&g);
        let home = Change::Channels { server: HOME.into() };
        let Some(newest) = items.iter().map(|i| i.sent_at).max() else {
            return if listed { vec![home] } else { vec![] };
        };
        let wrote = items.iter().any(|i| i.author == self.me);
        let mut read = 0;
        let mut any_unread = false;
        for i in &items {
            if i.unread && i.author != self.me && !self.read_syncs.take(&i.author, i.sent_at) {
                any_unread = true;
            } else {
                read = read.max(i.sent_at);
            }
        }
        let added = self.add_old(g, items.into_iter(), None);
        self.late.added += added as u64;
        if let Some(peer) = peer.filter(|p| added > 0 && wrote && p != &self.me && !self.blocked.contains(p)) {
            self.accepted.insert(peer);
        }
        let marked = self.chats.marked.get(&g).is_some();
        let a = self.activity.entry(g).or_default();
        let before = *a;
        if added > 0 {
            a.last = a.last.max(newest);
        }
        if !marked {
            a.read_up_to = a.read_up_to.max(read);
        }
        let read_more = a.read_up_to > before.read_up_to && before.unread > 0;
        if read_more || (any_unread && added > 0) {
            let refs = self.others_after(&g, before.read_up_to.max(if marked { 0 } else { read }));
            let mentions = self.mentions_among(&g, &refs);
            let a = self.activity.entry(g).or_default();
            (a.unread, a.mentions) = (refs.len() as u32, mentions);
        }
        let now = self.activity[&g];
        let moved = (now.last, now.unread, now.read_up_to) != (before.last, before.unread, before.read_up_to);
        if added == 0 && !moved {
            return if listed { vec![home] } else { vec![] };
        }
        if self.store.is_some() {
            self.dirty_activity.insert(g);
        }
        if read_more && now.unread != before.unread {
            self.tell_read(&g);
        }
        self.state_dirty = true;
        vec![Change::Messages { group: g }, home]
    }
}
