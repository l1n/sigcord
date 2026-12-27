//! Replies typed in a notification from before App lock had sigcord locked
//! (docs/design/app-lock.md, What was asked for waits). They aren't sent for
//! whoever holds the device: each goes to its own chat's draft once it's
//! unlocked, whatever is opened first.
//!
//! On disk until then, with everything else of a chat. The press may have
//! started the app, and the system may end it again before anybody unlocks
//! it. As drafts, they last as long as the app runs.

use super::*;

impl Engine {
    /// `text` was typed for `group`, and waits.
    pub fn keep_reply(&mut self, group: GroupId, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.waiting_replies.push((group, text.to_string()));
            self.state_dirty = true;
        }
    }

    /// It's unlocked: what waited, a text for each chat, in the order they
    /// were typed. Drafts from now on.
    pub fn take_replies(&mut self) -> Vec<(GroupId, String)> {
        let mut out: Vec<(GroupId, String)> = vec![];
        for (g, text) in std::mem::take(&mut self.waiting_replies) {
            self.state_dirty = true;
            match out.iter_mut().find(|(o, _)| *o == g) {
                Some((_, all)) => *all = after(all, &text),
                None => out.push((g, text)),
            }
        }
        out
    }
}

/// `text` after what's in a box already.
pub fn after(there: &str, text: &str) -> String {
    if there.trim().is_empty() {
        text.to_string()
    } else {
        format!("{there}\n{text}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: GroupId = GroupId([1; 32]);
    const B: GroupId = GroupId([2; 32]);

    fn engine() -> Engine {
        Engine::new(Aci("a0000000-0000-4000-8000-000000000001".into()))
    }

    #[test]
    fn each_goes_to_its_chat_once() {
        let mut e = engine();
        for (g, text) in [(A, "on my way"), (B, " yes\n"), (A, "in ten"), (B, "  ")] {
            e.keep_reply(g, text);
        }
        assert_eq!(e.take_replies(), vec![(A, "on my way\nin ten".to_string()), (B, "yes".to_string())]);
        assert!(e.take_replies().is_empty(), "once");
    }

    /// The app is ended while it's locked: they're there at the next start,
    /// until they've been given out.
    #[test]
    fn they_outlive_the_app_until_unlocked() {
        let mut e = engine();
        e.take_state_dirty();
        e.keep_reply(A, "on my way");
        assert!(e.take_state_dirty(), "saved");
        let mut next = engine();
        next.restore(serde_json::from_slice(&serde_json::to_vec(&e.snapshot()).unwrap()).unwrap());
        assert_eq!(next.take_replies(), vec![(A, "on my way".to_string())]);
        assert!(next.take_state_dirty(), "and that they're gone");
        let mut last = engine();
        last.restore(next.snapshot());
        assert!(last.take_replies().is_empty());
    }

    #[test]
    fn nothing_to_keep_saves_nothing() {
        let mut e = engine();
        e.take_state_dirty();
        e.keep_reply(A, " \n");
        assert!(e.take_replies().is_empty());
        assert!(!e.take_state_dirty());
    }

    #[test]
    fn after_whats_there() {
        assert_eq!(after("half", "on my way"), "half\non my way");
        assert_eq!(after(" \n", "on my way"), "on my way");
    }
}
