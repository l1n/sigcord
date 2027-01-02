//! Mark Unread and how the open chat reads (see `engine/mark_unread.rs`
//! and DESIGN.md, Navigation: Mark Unread). The apps open a chat with
//! `open_chat` and read what it shows with `read_open`, so a chat marked
//! unread stays unread while it's on screen; the rest is core's.

use super::*;
use crate::engine::arrive::InThread;
use crate::engine::read_at_newest::Shown;
use crate::engine::unread::UnreadMarker;

/// What became of the open chat's reading (`Client::read_open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenRead {
    Read,
    /// Unread till its newest message is reached.
    Waits,
    /// Marked unread during this visit.
    Held,
}

impl Client {
    /// Mark Unread on someone else's message (its menu, the desktop's
    /// Alt+click): it and everything after count as unread again, until
    /// the chat is next opened. Stays on this device: nothing is sent.
    /// The apps take the open chat's NEW line again after it
    /// (`unread_marker`).
    pub fn mark_unread(&self, r: &MessageRef) -> CResult<()> {
        if !self.inner.engine.lock().unwrap().mark_unread_from(r) {
            return Err(ClientError::Invalid(word!("That message can't be marked unread.").into()));
        }
        self.emit(vec![Change::Messages { group: r.group }, Change::Servers]);
        Ok(())
    }

    /// Mark Unread on a whole chat (its menu, where the chat's
    /// `can_mark_unread` says): marked, as Signal marks a chat, until it's
    /// next opened. Nothing is sent.
    pub fn mark_chat_unread(&self, group: &GroupId) -> CResult<()> {
        if !self.inner.engine.lock().unwrap().mark_chat_unread(group) {
            return Err(ClientError::Invalid(word!("That chat can't be marked unread.").into()));
        }
        self.emit(vec![Change::Servers]);
        Ok(())
    }

    /// A chat is being opened: from another one, from a list (the one
    /// already open too), or at start. A new visit, so what was marked
    /// unread there is read by the `read_open` that follows. Its NEW line,
    /// taken before that read (as `unread_marker`).
    /// One with none of its history here asks for it
    /// (engine/history_again.rs).
    pub fn open_chat(&self, group: &GroupId) -> Option<UnreadMarker> {
        let (marker, ask) = {
            let mut e = self.inner.engine.lock().unwrap();
            (e.open_chat(group), e.history_for_opened(group))
        };
        if let Some(ask) = ask {
            let c = self.clone();
            self.inner.rt.spawn(async move { c.run(vec![ask]).await });
            // For what's shown above its messages.
            self.emit(vec![Change::Messages { group: *group }]);
        }
        marker
    }

    /// The open chat is on screen, in front: read it, as `mark_read` does
    /// (our other devices and the senders hear it), unless it was marked
    /// unread during this visit, or the setting has it wait for its newest
    /// message (`engine/read_at_newest.rs`; `at_newest`: that's in view).
    /// The apps call this each time they show the open chat's messages,
    /// and, told that it waits, again once the list is at the newest; Mark
    /// As Read and the like call `mark_read`, which reads it whatever.
    pub fn read_open(&self, group: &GroupId, at_newest: bool) -> OpenRead {
        let (newly, receipts) = {
            let mut e = self.inner.engine.lock().unwrap();
            let newly = match e.read_open(group, at_newest) {
                Shown::Read(newly) => newly,
                Shown::Waits => return OpenRead::Waits,
                Shown::Held => return OpenRead::Held,
            };
            self.tell_notes(&mut e);
            (newly, !e.is_request(group))
        };
        self.emit(vec![Change::Servers]);
        self.report_read(group, newly, receipts);
        OpenRead::Read
    }

    /// The app is in front again with this chat open: the NEW line for what
    /// came meanwhile, to take before `read_open` reads it.
    pub fn back_to_chat(&self, group: &GroupId) -> Option<UnreadMarker> {
        self.inner.engine.lock().unwrap().back_to_chat(group)
    }

    /// Where a tap on the chat's notification goes on to: the thread its
    /// newest message is in, or our message sent at `ours`, for one about
    /// that (`engine/arrive.rs`).
    pub fn notified_thread(&self, group: &GroupId, ours: Option<u64>) -> Option<InThread> {
        self.inner.engine.lock().unwrap().notified_thread(group, ours)
    }

    /// "Mark as read only at the newest message".
    pub fn read_at_newest(&self) -> bool {
        self.inner.engine.lock().unwrap().read_at_newest()
    }

    pub fn set_read_at_newest(&self, on: bool) {
        self.inner.engine.lock().unwrap().set_read_at_newest(on);
    }

    /// Marked unread during this visit: the open chat's reading leaves it.
    pub fn holds_unread(&self, group: &GroupId) -> bool {
        self.inner.engine.lock().unwrap().holds_unread(group)
    }
}
