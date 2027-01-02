//! Viewed receipts, as Signal does them (see DESIGN.md, Viewed receipts).
//!
//! Opening someone's view-once media, or starting to play their voice
//! message (any audio, as Signal's apps play it in the chat), views it.
//! Nothing else does: Signal's apps never send one for a video, a GIF or
//! a photo. That happens once: our other devices hear it (Signal's viewed
//! sync) and, as the account's read-receipt setting allows, so does its
//! author (a VIEWED receipt, never to the group); the client sends both.
//! A viewed sync from another of our devices marks it viewed here, so
//! playing it here later tells no one again.
//!
//! Our own view-once media and voice messages keep who sent a viewed
//! receipt, and show "Viewed" or "Played", with who in a group. A receipt
//! names our message by its time alone; it counts only from someone in
//! that chat. (With read receipts off, Signal's apps ignore viewed
//! receipts too; the backend drops them.)
//!
//! A receipt or sync can come before its message (another of our devices
//! sent it, and its transcript is late): it's held in memory, as Signal's
//! early-message cache does, and applied when the message comes.

use super::*;

/// At most this many early receipts and syncs are held.
const EARLY_MAX: usize = 2000;

/// Viewed receipts and syncs that came before their message: (author,
/// sent_at) → who viewed it (in memory only).
#[derive(Default)]
pub(super) struct EarlyViews(HashMap<(Aci, u64), BTreeSet<Aci>>);

/// What a message is, for viewing: only these send or show viewed receipts
/// (Signal's apps send them for view-once media and audio played in the
/// chat, and for stories: see `engine/stories.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewable {
    /// A voice message, or other audio: "Played".
    Voice,
    /// View-once media: "Viewed".
    Media,
}

/// Whether, and how, a message is viewed rather than read.
pub fn viewable(m: &StoredMessage) -> Option<Viewable> {
    if m.deleted || m.call.is_some() {
        return None;
    }
    if m.view_once {
        return Some(Viewable::Media);
    }
    // Signal-Android marks any audio it plays viewed, not only voice notes.
    m.attachments.iter().any(|a| a.voice || a.content_type.starts_with("audio/")).then_some(Viewable::Voice)
}

impl Engine {
    /// We viewed or played someone's message here. If that's news (it's
    /// theirs, viewable, and not viewed before, here or on another of our
    /// devices), it's marked, and the answer is whether its author may get
    /// a receipt (not in a message request); else `None`, and no one is
    /// told.
    pub fn viewed_here(&mut self, r: &MessageRef) -> Option<bool> {
        let m = self.lookup(r)?;
        if m.author == self.me || viewable(&m).is_none() || m.viewed_by.contains(&self.me) {
            return None;
        }
        if !self.patch_message(r, Patch::Viewed(self.me.clone())) {
            return None;
        }
        // Without a store, messages are saved with the snapshot.
        if self.store.is_none() {
            self.state_dirty = true;
        }
        Some(!self.is_request(&r.group))
    }

    /// Another of our devices viewed these (Signal's viewed sync): viewed
    /// here too, or as soon as they come.
    pub fn viewed_sync(&mut self, viewed: &[(Aci, u64)]) -> Vec<Change> {
        let me = self.me.clone();
        let mut out = vec![];
        for (author, sent_at) in viewed {
            if author == &me {
                continue;
            }
            // Someone's story, viewed on our phone.
            if self.story_viewed_elsewhere(author, *sent_at) {
                if !out.contains(&Change::Stories) {
                    out.push(Change::Stories);
                }
                continue;
            }
            match self.group_of(author, *sent_at) {
                Some(group) => {
                    let r = MessageRef { group, author: author.clone(), sent_at: *sent_at };
                    if self.mark_viewed_by(&r, &me) && !out.contains(&Change::Messages { group }) {
                        out.push(Change::Messages { group });
                    }
                }
                None => self.hold_early_view(author, *sent_at, &me),
            }
        }
        out
    }

    /// `by` viewed or played these messages of ours (Signal's VIEWED
    /// receipt).
    pub(super) fn viewed_receipt(&mut self, by: &Aci, sent_at: &[u64]) -> Vec<Change> {
        let me = self.me.clone();
        // Our own devices sync; they never send us receipts.
        if by == &me {
            return vec![];
        }
        let mut out = vec![];
        for t in sent_at {
            // One of our stories (they name it by its time alone too).
            if let Some(news) = self.story_viewed_by(by, *t) {
                if news && !out.contains(&Change::Stories) {
                    out.push(Change::Stories);
                }
                continue;
            }
            match self.group_of(&me, *t) {
                Some(group) => {
                    let r = MessageRef { group, author: me.clone(), sent_at: *t };
                    if self.in_chat(&group, by) && self.mark_viewed_by(&r, by) && !out.contains(&Change::Messages { group }) {
                        out.push(Change::Messages { group });
                    }
                }
                None => self.hold_early_view(&me, *t, by),
            }
        }
        out
    }

    /// A message arrived: apply any receipts or syncs that came first.
    pub(super) fn viewed_arrived(&mut self, r: &MessageRef, msg: &mut StoredMessage) {
        let Some(who) = self.early_views.0.remove(&(r.author.clone(), r.sent_at)) else { return };
        if viewable(msg).is_none() {
            return;
        }
        for by in who {
            // Ours: a receipt from someone in the chat. Theirs: our sync.
            let counts = if r.author == self.me { self.in_chat(&r.group, &by) } else { by == self.me };
            if counts {
                Patch::Viewed(by).apply(msg);
            }
        }
    }

    /// Mark it viewed by `by`, if it's viewable and that's news.
    fn mark_viewed_by(&mut self, r: &MessageRef, by: &Aci) -> bool {
        let Some(m) = self.lookup(r) else { return false };
        if viewable(&m).is_none() || m.viewed_by.contains(by) {
            return false;
        }
        self.patch_message(r, Patch::Viewed(by.clone()))
    }

    /// Receipts and syncs held for a message (or a story) that hadn't come.
    pub(super) fn take_early_views(&mut self, author: &Aci, sent_at: u64) -> Option<BTreeSet<Aci>> {
        self.early_views.0.remove(&(author.clone(), sent_at))
    }

    pub(super) fn hold_early_view(&mut self, author: &Aci, sent_at: u64, by: &Aci) {
        if self.early_views.0.len() >= EARLY_MAX {
            self.early_views.0.clear();
        }
        self.early_views.0.entry((author.clone(), sent_at)).or_default().insert(by.clone());
    }

    /// Whether `who` is in this chat: the other side of a 1:1 chat, or a
    /// member of the group.
    pub fn in_chat(&self, group: &GroupId, who: &Aci) -> bool {
        match dm_peer(group) {
            Some(peer) => &peer == who,
            None => self.groups.get(group).is_some_and(|g| g.members.contains(who)),
        }
    }

    /// How one of our messages shows its viewers, if anyone has viewed it.
    pub(super) fn viewed_view(&self, group: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>) -> Option<crate::views::ViewedView> {
        if msg.author != self.me || msg.viewed_by.is_empty() {
            return None;
        }
        let kind = viewable(msg)?;
        let mut by: Vec<_> = msg.viewed_by.iter().map(|a| self.person_ref(a, manifest)).collect();
        by.sort_by_key(|p| p.name.to_lowercase());
        Some(crate::views::ViewedView::new(kind == Viewable::Voice, dm_peer(group).is_some(), by))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Attachment;

    fn msg(attachments: Vec<Attachment>) -> StoredMessage {
        StoredMessage {
            author: Aci::new("a"),
            sent_at: 1,
            received_at: 1,
            body: String::new(),
            quote: None,
            sticker: None,
            attachments,
            edited: false,
            deleted: false,
            expires_in: None,
            expire_start: None,
            view_once: false,
            once: None,
            ranges: vec![],
            poll: None,
            previews: vec![],
            imported: None,
            call: None,
            special: None,
            viewed_by: vec![],
            server_guid: None,
            was_in_card: false,
        }
    }

    fn att(content_type: &str, voice: bool, gif: bool) -> Attachment {
        Attachment { id: "x".into(), content_type: content_type.into(), voice, gif, ..Default::default() }
    }

    #[test]
    fn only_view_once_and_audio_are_viewed() {
        assert_eq!(viewable(&msg(vec![att("audio/aac", true, false)])), Some(Viewable::Voice));
        assert_eq!(viewable(&msg(vec![att("audio/mpeg", false, false)])), Some(Viewable::Voice));
        assert_eq!(viewable(&StoredMessage { view_once: true, ..msg(vec![]) }), Some(Viewable::Media));
        // As in Signal's apps, a video, a GIF, a photo, a file or a text never is.
        assert_eq!(viewable(&msg(vec![att("video/mp4", false, false)])), None);
        assert_eq!(viewable(&msg(vec![att("video/mp4", false, true)])), None);
        assert_eq!(viewable(&msg(vec![att("image/jpeg", false, false)])), None);
        assert_eq!(viewable(&msg(vec![att("application/pdf", false, false)])), None);
        assert_eq!(viewable(&msg(vec![])), None);
        assert_eq!(viewable(&StoredMessage { deleted: true, ..msg(vec![att("audio/aac", true, false)]) }), None);
    }

    #[test]
    fn viewers_are_kept_once_each_in_order() {
        let mut m = msg(vec![att("audio/aac", true, false)]);
        for who in ["c", "a", "c", "b"] {
            Patch::Viewed(Aci::new(who)).apply(&mut m);
        }
        assert_eq!(m.viewed_by, vec![Aci::new("a"), Aci::new("b"), Aci::new("c")]);
    }
}
