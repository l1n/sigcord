//! View-once media, as Signal does it (see DESIGN.md, View-once media).
//!
//! Someone else's view-once photo or video keeps its attachment's pointer
//! (where it is on Signal's file servers, and its key; nothing is
//! downloaded) until it's opened. Opening downloads it, marks it viewed,
//! and drops the pointer for good; so does our phone opening it (Signal's
//! `ViewOnceOpen` sync), and so does it going unopened for 30 days, as
//! Signal's apps erase it. A second open is refused. Our own view-once
//! messages keep nothing: Signal never lets the sender reopen one.
//!
//! The body, previews and anything else a view-once message carries are
//! dropped as it arrives (Signal's apps send none, and show none): only
//! "photo" or "video" is known about it, so notifications, quotes, search
//! and lists can't show its content.

use super::*;
pub use crate::stored::Once;
use crate::lang::Word;
use crate::word;

/// How long unopened view-once media is kept, from when it arrived:
/// Signal's apps erase it after 30 days.
pub const MAX_LIFESPAN_MS: u64 = 30 * 24 * 3600 * 1000;

/// Which unopened view-once media we hold, and what's being opened.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OnceIndex {
    /// (when it expires, the message), soonest first, so the sweep reads
    /// only what's due (the message itself may be on disk).
    #[serde(default)]
    unopened: BTreeSet<(u64, MessageRef)>,
    /// Being downloaded to open: a second tap waits its turn and finds it
    /// opened.
    #[serde(skip)]
    opening: HashSet<MessageRef>,
    /// Opened on another device before it reached us here (author,
    /// sent_at): it arrives already viewed. Signal names a message without
    /// its chat, so this can't be an early patch.
    #[serde(skip)]
    early: HashSet<(Aci, u64)>,
}

/// Why view-once media can't be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnceRefusal {
    /// No such view-once message.
    NotFound,
    /// Ours: Signal never lets the sender see it again.
    Ours,
    /// Opened already (here or on another device), or expired.
    Viewed,
    /// Being opened just now.
    Opening,
}

impl OnceRefusal {
    pub fn text(self) -> &'static str {
        match self {
            OnceRefusal::NotFound => tr!("no such view-once message", in "why a photo or video couldn't be opened, after a colon"),
            OnceRefusal::Ours => tr!("you sent this view-once message, so it can't be opened again", in "why a photo or video couldn't be opened, after a colon"),
            OnceRefusal::Viewed => tr!("this view-once media has been viewed", in "why a photo or video couldn't be opened, after a colon"),
            OnceRefusal::Opening => tr!("this view-once media is opening", in "why a photo or video couldn't be opened, after a colon"),
        }
    }
}

/// What a view-once message's media is, from its attachments.
pub(super) fn once_of(attachments: &[Attachment], ours: bool) -> Once {
    let first = attachments.first();
    Once {
        video: first.is_some_and(|a| a.content_type.starts_with("video/")),
        // Only photos and videos open; anything else is never fetched.
        media: first.filter(|a| !ours && (a.content_type.starts_with("image/") || a.content_type.starts_with("video/"))).cloned(),
    }
}

impl Engine {
    /// A view-once message arrived: index its media to expire, unless our
    /// phone opened it before it got here.
    pub(super) fn once_arrived(&mut self, r: &MessageRef, msg: &mut StoredMessage) {
        let Some(once) = msg.once.as_mut() else { return };
        if once.media.is_none() {
            return;
        }
        if self.view_once.early.remove(&(r.author.clone(), r.sent_at)) {
            once.media = None;
            return;
        }
        self.view_once.unopened.insert((msg.received_at.saturating_add(MAX_LIFESPAN_MS), r.clone()));
        self.state_dirty = true;
    }

    /// The media to download to open a view-once message, once; the
    /// message is held as opening until [`Engine::once_opened`] or
    /// [`Engine::once_not_opened`].
    pub fn once_begin(&mut self, r: &MessageRef) -> Result<Once, OnceRefusal> {
        let m = self.lookup(r).filter(|m| m.view_once && !m.deleted).ok_or(OnceRefusal::NotFound)?;
        if m.author == self.me {
            return Err(OnceRefusal::Ours);
        }
        let once = m.once.filter(|o| o.media.is_some()).ok_or(OnceRefusal::Viewed)?;
        if m.received_at.saturating_add(MAX_LIFESPAN_MS) <= self.wall() {
            return Err(OnceRefusal::Viewed);
        }
        if !self.view_once.opening.insert(r.clone()) {
            return Err(OnceRefusal::Opening);
        }
        Ok(once)
    }

    /// The download failed: it can be opened again.
    pub fn once_not_opened(&mut self, r: &MessageRef) {
        self.view_once.opening.remove(r);
    }

    /// It's been opened here: viewed, its pointer gone for good.
    pub fn once_opened(&mut self, r: &MessageRef) -> Vec<Change> {
        self.view_once.opening.remove(r);
        self.once_gone(r)
    }

    /// Another of our devices opened it (Signal's `ViewOnceOpen` sync):
    /// viewed here too, or as soon as it arrives.
    pub(super) fn once_opened_elsewhere(&mut self, author: &Aci, sent_at: u64) -> Vec<Change> {
        match self.group_of(author, sent_at) {
            Some(group) => self.once_gone(&MessageRef { group, author: author.clone(), sent_at }),
            None => {
                if self.view_once.early.len() >= 2000 {
                    self.view_once.early.clear();
                }
                self.view_once.early.insert((author.clone(), sent_at));
                vec![]
            }
        }
    }

    /// Drop a view-once message's pointer wherever the message is.
    fn once_gone(&mut self, r: &MessageRef) -> Vec<Change> {
        self.view_once.unopened.retain(|(_, x)| x != r);
        self.state_dirty = true;
        if self.lookup(r).is_some_and(|m| m.once.as_ref().is_some_and(|o| o.media.is_some())) && self.patch_message(r, Patch::OnceViewed) {
            return vec![Change::Messages { group: r.group }];
        }
        vec![]
    }

    /// Unopened view-once media past its 30 days: viewed, as Signal's apps
    /// erase it.
    pub(super) fn expire_once(&mut self, now: u64) -> Vec<Change> {
        let due: Vec<MessageRef> = self.view_once.unopened.iter().take_while(|(at, _)| *at <= now).map(|(_, r)| r.clone()).collect();
        let mut out = vec![];
        for r in due {
            if self.view_once.opening.contains(&r) {
                continue;
            }
            for c in self.once_gone(&r) {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// How a view-once message shows.
    pub(super) fn once_view(&self, msg: &StoredMessage) -> Option<crate::views::OnceView> {
        use crate::views::{OnceState, OnceView};
        if !msg.view_once {
            return None;
        }
        let once = msg.once.clone().unwrap_or_default();
        let state = if msg.author == self.me {
            OnceState::Sent
        } else if once.media.is_some() && msg.received_at.saturating_add(MAX_LIFESPAN_MS) > self.wall() {
            OnceState::Unopened
        } else {
            OnceState::Viewed
        };
        Some(OnceView::new(once.video, state))
    }

    /// Whether this message is someone's view-once media (for quotes,
    /// which must never show it).
    pub(super) fn is_view_once(&self, r: &MessageRef) -> bool {
        match self.held_message(r) {
            Some(m) => m.view_once,
            None => self.lookup(r).is_some_and(|m| m.view_once),
        }
    }
}

/// What to say when view-once media couldn't be opened: `code` is the
/// refusal's (`ClientError::code`), `why` its words. Signal's file servers
/// not answering get advice rather than the error; the phone alone said
/// so, and the computer showed the raw error.
pub fn open_failed(code: Option<&str>, why: &str) -> String {
    match code {
        Some("unreachable") => tr!("Can't load it on this network. Try again later.", in "a photo or video").into(),
        _ => tr!("Couldn't open it: {why}", in "a photo or video"),
    }
}

/// Opened, but this app can't show it (a picture it can't read, a video
/// with no private file to play from).
pub const CANT_SHOW: Word = word!("Couldn't show this view-once media here.");

/// A short line for view-once media (notifications, lists, quotes), as
/// Signal words it.
pub fn once_text(once: Option<&Once>) -> &'static str {
    match once {
        Some(o) if o.video => tr!("View-once video", in "a message in a notification or quoted: it can be seen once"),
        Some(_) => tr!("View-once photo", in "a message in a notification or quoted: it can be seen once"),
        None => tr!("View-once media", in "a message in a notification or quoted: a photo or video that can be seen once"),
    }
}

#[cfg(test)]
mod words_tests {
    use super::*;

    #[test]
    fn a_failed_open_says_why() {
        assert_eq!(open_failed(Some("unreachable"), "timed out"), "Can't load it on this network. Try again later.");
        assert_eq!(open_failed(None, "already viewed"), "Couldn't open it: already viewed");
        assert_eq!(open_failed(Some("no_send"), "x"), "Couldn't open it: x");
    }
}
