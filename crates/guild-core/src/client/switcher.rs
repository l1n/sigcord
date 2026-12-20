//! The quick switcher from what this client knows: everything to jump to,
//! ranked by crate::switcher's rule, and the places opened lately, kept
//! here so every app counts a visit the same way (a thread opened from its
//! channel's list counts, wherever the app opened it from).

use super::*;
use crate::switcher::{self, SwitchItem};

impl Client {
    /// A place was opened: a chat (its group, base64) or a thread (its
    /// id), as [`SwitchItem::key`] names it.
    pub fn note_visit(&self, key: &str) {
        self.inner.places.lock().unwrap().visit(key);
    }

    /// The quick switcher's answer for `query` (see [`crate::switcher`]):
    /// up to `limit` places, best first ([`switcher::SHOWN`] in both apps).
    /// With nothing typed, what was opened lately comes first, leaving out
    /// what's `open` now, so the top is where we were before.
    pub fn quick_switch(&self, query: &str, open: &[&str], limit: usize) -> Vec<SwitchItem> {
        let recent = self.inner.places.lock().unwrap().without(open);
        let items = switcher::items(&self.inner.engine.lock().unwrap());
        switcher::rank(&items, query, &recent, limit).into_iter().map(|i| items[i].clone()).collect()
    }
}
