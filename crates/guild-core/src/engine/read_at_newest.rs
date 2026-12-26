//! "Mark as read at the newest message" (DESIGN.md, Navigation: When a
//! chat is read). Off, as ever: a chat is read as soon as it's on screen.
//! On: only once its newest message is reached. The apps say where their
//! list is ([`Engine::read_open`]); what that means is here. On this
//! device only, as "Hide and mute plain Signal chats" is.
//!
//! All of the chat is read or none: Signal's read position is one place in
//! a chat, and "read once you've been at the bottom" is easy to know,
//! where "read as far as you scrolled" isn't.

use super::*;

pub const TITLE: &str = "Mark as read only at the newest message";
pub const NOTE: &str = "A chat you open stays unread, here and for whoever wrote, until you scroll down to its newest message. Off, opening it is enough. Only on this device.";

/// What became of the open chat's reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Read, and what of it is news to our other devices and the senders.
    Read(Vec<MessageRef>),
    /// Unread till its newest message is reached: say so when it is.
    Waits,
    /// Marked unread during this visit: left be.
    Held,
}

impl Engine {
    pub fn read_at_newest(&self) -> bool {
        self.read_at_newest
    }

    pub fn set_read_at_newest(&mut self, on: bool) {
        if self.read_at_newest != on {
            self.read_at_newest = on;
            self.state_dirty = true;
        }
    }

    /// The open chat is on screen; `at_newest`: with its newest message in
    /// view ([`crate::present::AT_NEWEST`]). A forum has no messages of its
    /// own to scroll, so seeing it is enough.
    pub fn read_open(&mut self, g: &GroupId, at_newest: bool) -> Shown {
        if self.holds_unread(g) {
            return Shown::Held;
        }
        if self.read_at_newest && !at_newest && !self.is_forum(g) {
            return Shown::Waits;
        }
        Shown::Read(self.mark_read(g))
    }

    /// The app is in front again with this chat open: the NEW line for what
    /// came meanwhile, taken before it's read. Not a new visit: none if it
    /// was marked unread during this one, whose line is up.
    pub fn back_to_chat(&mut self, g: &GroupId) -> Option<super::unread::UnreadMarker> {
        if self.holds_unread(g) {
            return None;
        }
        self.unread_marker(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Aci {
        Aci("a0000000-0000-4000-8000-000000000001".into())
    }

    #[test]
    fn off_by_default_and_kept() {
        let mut e = Engine::new(me());
        assert!(!e.read_at_newest(), "a chat on screen is read, as before");
        e.set_read_at_newest(true);
        let mut back = Engine::new(me());
        back.restore(e.snapshot());
        assert!(back.read_at_newest());
    }

    #[test]
    fn waits_for_the_newest_only_when_on() {
        let g = GroupId([4; 32]);
        let ada = Aci("ada".into());
        let mut e = Engine::new(me());
        let hear = |e: &mut Engine, at: u64| {
            e.handle(BackendEvent::Message {
                group: g,
                author: ada.clone(),
                sent_at: at,
                body: "hi".into(),
                quote: None,
                sticker: None,
                attachments: vec![],
                edit_of: None,
                meta: Default::default(),
            });
        };
        let unread = |e: &Engine| e.activity.get(&g).map_or(0, |a| a.unread);
        hear(&mut e, 10);
        assert!(matches!(e.read_open(&g, false), Shown::Read(n) if n.len() == 1), "off: on screen is enough");
        e.set_read_at_newest(true);
        hear(&mut e, 20);
        hear(&mut e, 30);
        assert_eq!(e.read_open(&g, false), Shown::Waits);
        assert_eq!(unread(&e), 2, "nothing of it is read");
        assert!(matches!(e.read_open(&g, true), Shown::Read(n) if n.len() == 2), "all of it, at the newest");
        assert_eq!(unread(&e), 0);
        // Away with it open, and back: the line for what came.
        assert!(e.back_to_chat(&g).is_none());
        hear(&mut e, 40);
        assert_eq!(e.back_to_chat(&g).map(|m| (m.sent_at, m.count)), Some((40, 1)));
        // Mark Unread holds against both.
        assert!(e.mark_unread_from(&MessageRef { group: g, author: ada.clone(), sent_at: 30 }));
        assert!(e.back_to_chat(&g).is_none(), "its line is up already");
        assert_eq!(e.read_open(&g, true), Shown::Held);
        // Mark As Read needs no scrolling.
        e.mark_read(&g);
        assert_eq!(unread(&e), 0);
    }
}
