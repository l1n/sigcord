//! A chat's photos, files and links for the apps, and the store's index of
//! them made in the background (docs/design/chat-media.md).

use super::*;
use crate::chat_media::{Cursor, Page, Tab, PAGE};

/// How many messages are indexed in one write, and the rest between two:
/// other writes wait for one, and the phone has other things to do.
const INDEX: usize = 2000;
const REST: Duration = Duration::from_millis(20);

impl Client {
    /// A page of `tab` in a chat, newest first, from before `before`: the
    /// thread's named (its id in this server), or the chat's own.
    pub fn chat_media(&self, group: &GroupId, thread: Option<&str>, tab: Tab, before: Option<&Cursor>, limit: usize) -> Page {
        let e = self.inner.engine.lock().unwrap();
        if e.age_gated(group) {
            return Page::default();
        }
        e.chat_media(group, thread, tab, before, limit.max(1))
    }

    /// A list read again, as far as it had got (`to`, its last page's
    /// `next`; None: to its end): one of its messages was deleted, ran out
    /// or was edited, or a new one came. Page by page, so nothing else
    /// waits for all of it. Not for the UI's thread.
    pub fn chat_media_again(&self, group: &GroupId, thread: Option<&str>, tab: Tab, to: Option<&Cursor>) -> Page {
        let mut all = Page::default();
        loop {
            let page = self.chat_media(group, thread, tab, all.next.as_ref(), PAGE);
            all.items.extend(page.items);
            all.next = page.next;
            if all.next.is_none() || to.is_some_and(|to| all.next.as_ref() <= Some(to)) {
                return all;
            }
        }
    }

    /// A store from before there was an index: make it, a bit at a time.
    pub(super) fn index_chat_media(&self) {
        let Some(store) = self.inner.store.lock().unwrap().clone().filter(|s| s.media_unindexed()) else { return };
        // Not kept open past the client: another may open it then.
        let store = Arc::downgrade(&store);
        tokio::task::spawn_blocking(move || {
            let started = std::time::Instant::now();
            while let Some(s) = store.upgrade() {
                let made = s.index_media(INDEX);
                drop(s);
                match made {
                    Ok(true) => std::thread::sleep(REST),
                    Ok(false) => return tracing::info!(ms = started.elapsed().as_millis() as u64, "indexed the chats' photos, files and links"),
                    Err(e) => return tracing::warn!("couldn't index the chats' photos, files and links: {e}"),
                }
            }
        });
    }
}
