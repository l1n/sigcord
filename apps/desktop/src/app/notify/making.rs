//! A chat's notification takes a moment to make: its sender's picture is
//! fetched, for up to 3 s. What becomes of the chat meanwhile decides: one
//! whose chat was seen or read isn't posted after all, and of two for one
//! chat the newer is. Linux's and Windows' (own.rs) and the Mac's (mac.rs)
//! alike, each with its own queue to the system.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Default)]
pub(super) struct Making(Arc<Mutex<HashMap<String, Began>>>);

#[derive(Clone, Copy, PartialEq)]
struct Began {
    n: u64,
    quiet: bool,
}

/// A notification being made.
pub(super) struct Ticket {
    tag: String,
    began: Began,
}

impl Making {
    fn tags(&self) -> MutexGuard<'_, HashMap<String, Began>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `quiet`: it says less of one before it (`Shown::quiet`). If that one
    /// is still being made, nobody has heard it: this takes its place,
    /// alert and all.
    pub fn begin(&self, tag: &str, quiet: bool) -> Ticket {
        static N: AtomicU64 = AtomicU64::new(0);
        let mut tags = self.tags();
        let quiet = quiet && tags.get(tag).is_none_or(|b| b.quiet);
        let began = Began { n: N.fetch_add(1, Ordering::Relaxed), quiet };
        tags.insert(tag.to_string(), began);
        Ticket { tag: tag.to_string(), began }
    }

    /// Made: `post` it (told whether quietly), unless it was taken back or
    /// a newer one began. Under the lock, so taking it back can't slip in
    /// before it's queued.
    pub fn done(&self, ticket: Ticket, post: impl FnOnce(bool)) {
        let mut tags = self.tags();
        if tags.get(&ticket.tag) == Some(&ticket.began) {
            tags.remove(&ticket.tag);
            post(ticket.began.quiet);
        }
    }

    /// Never post what's being made for `tag`, and `take_down` what's up.
    pub fn take_back(&self, tag: &str, take_down: impl FnOnce()) {
        let mut tags = self.tags();
        tags.remove(tag);
        take_down();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use std::cell::RefCell;

    #[test]
    fn a_quiet_one_alerts_in_place_of_one_never_posted() {
        let (m, posted) = (Making::default(), RefCell::new(vec![]));
        let post = |t: Ticket, what: &'static str| m.done(t, |quiet| posted.borrow_mut().push((what, quiet)));
        // Read in part while its picture was coming: the newer says it all,
        // and is the first anyone hears.
        let (whole, rest) = (m.begin("g1", false), m.begin("g1", true));
        post(whole, "whole");
        post(rest, "rest");
        // With that one up, the next that says less is quiet; so is one
        // that takes a quiet one's place.
        let (less, least) = (m.begin("g1", true), m.begin("g1", true));
        post(least, "least");
        post(less, "less");
        // Another chat's has nothing to do with it.
        let other = m.begin("g2", true);
        m.take_back("g1", || posted.borrow_mut().push(("down", false)));
        post(other, "other");
        assert_eq!(*posted.borrow(), [("rest", false), ("least", true), ("down", false), ("other", true)]);
    }
}
