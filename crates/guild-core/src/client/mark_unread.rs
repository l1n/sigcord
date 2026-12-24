//! Mark Unread and how the open chat reads (see `engine/mark_unread.rs`
//! and DESIGN.md, Navigation: Mark Unread). The apps open a chat with
//! `open_chat` and read what it shows with `read_open`, so a chat marked
//! unread stays unread while it's on screen; the rest is core's.

use super::*;
use crate::engine::unread::UnreadMarker;

impl Client {
    /// Mark Unread on someone else's message (its menu, the desktop's
    /// Alt+click): it and everything after count as unread again, until
    /// the chat is next opened. Stays on this device: nothing is sent.
    /// The apps take the open chat's NEW line again after it
    /// (`unread_marker`).
    pub fn mark_unread(&self, r: &MessageRef) -> CResult<()> {
        if !self.inner.engine.lock().unwrap().mark_unread_from(r) {
            return Err(ClientError::Invalid("That message can't be marked unread.".into()));
        }
        self.emit(vec![Change::Messages { group: r.group }, Change::Servers]);
        Ok(())
    }

    /// Mark Unread on a whole chat (its menu, where the chat's
    /// `can_mark_unread` says): marked, as Signal marks a chat, until it's
    /// next opened. Nothing is sent.
    pub fn mark_chat_unread(&self, group: &GroupId) -> CResult<()> {
        if !self.inner.engine.lock().unwrap().mark_chat_unread(group) {
            return Err(ClientError::Invalid("That chat can't be marked unread.".into()));
        }
        self.emit(vec![Change::Servers]);
        Ok(())
    }

    /// A chat is being opened: from another one, from a list (the one
    /// already open too), or at start. A new visit, so what was marked
    /// unread there is read by the `read_open` that follows. Its NEW line,
    /// taken before that read (as `unread_marker`).
    pub fn open_chat(&self, group: &GroupId) -> Option<UnreadMarker> {
        self.inner.engine.lock().unwrap().open_chat(group)
    }

    /// The open chat shows its messages: read them, as `mark_read` does
    /// (our other devices and the senders hear it), unless it was marked
    /// unread during this visit. The apps call this each time they show
    /// the open chat's messages; Mark As Read and the like call
    /// `mark_read`, which reads it whatever the mark.
    pub fn read_open(&self, group: &GroupId) {
        let (newly, receipts) = {
            let mut e = self.inner.engine.lock().unwrap();
            let Some(newly) = e.read_open(group) else { return };
            self.tell_notes(&mut e);
            (newly, !e.is_request(group))
        };
        self.emit(vec![Change::Servers]);
        self.report_read(group, newly, receipts);
    }

    /// Marked unread during this visit: the open chat's reading leaves it.
    pub fn holds_unread(&self, group: &GroupId) -> bool {
        self.inner.engine.lock().unwrap().holds_unread(group)
    }
}
