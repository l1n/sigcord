//! Mark Unread, as Discord has it on a message and Signal on a chat (see
//! DESIGN.md, Navigation: Mark Unread).
//!
//! - From a message (its menu, Alt+click on the computer): the chat's read
//!   position goes to just before it, so it and everything after it count
//!   as unread again, mentions too, and the NEW line and its bar start
//!   there.
//! - From a chat's menu: Signal's mark on the chat, its read position left
//!   alone (nothing new to count), shown as Signal's own mark is.
//!
//! One rule for how long it holds: the open chat reads what it shows
//! (`read_open`; `engine/read_at_newest.rs`), but not a chat marked unread during this visit. The mark
//! goes when the chat is next opened (`open_chat`, then its read), when it's
//! read on purpose (Mark As Read, a notification's), when we act in it
//! (engine/acted.rs), or when another of our devices reads past it (a read
//! sync, or our own message from there): the newer read wins.
//!
//! Nothing is sent: Signal's read sync can't go backwards, and we never
//! write its storage. Reading the chat again later reports only what
//! Signal hadn't heard read before the mark ([`crate::mark_unread::Mark::told`]).

use super::*;
use super::unread::UnreadMarker;

impl Engine {
    /// Mark Unread on someone else's message: the chat's read position
    /// goes to just before it, held until the chat is next opened. False
    /// if it can't be (ours, gone, not here): the menus offer it where
    /// the message's `can_mark_unread` says.
    pub fn mark_unread_from(&mut self, r: &MessageRef) -> bool {
        if r.author == self.me || self.age_gated(&r.group) || self.removed.contains(r) {
            return false;
        }
        match self.lookup(r) {
            Some(m) if !m.deleted && m.call.is_none() => {}
            _ => return false,
        }
        let g = r.group;
        let a = self.activity.get(&g).copied().unwrap_or_default();
        self.chats.marked.mark(g, a.read_up_to, false);
        self.state_dirty = true;
        // Just before it: everything from it on is unread, its own
        // millisecond too.
        let at = r.sent_at.saturating_sub(1);
        let unread = self.unread_after(&g, at);
        let mentions = self.mentions_among(&g, &unread);
        let a = self.activity.entry(g).or_default();
        a.read_up_to = at;
        a.unread = unread.len() as u32;
        a.mentions = mentions;
        if self.store.is_some() {
            self.dirty_activity.insert(g);
        }
        true
    }

    /// Mark Unread on a whole chat (its menu): marked, as Signal marks a
    /// chat, until it's next opened. False for a chat we don't have.
    pub fn mark_chat_unread(&mut self, g: &GroupId) -> bool {
        if !self.groups.contains_key(g) || self.age_gated(g) {
            return false;
        }
        let read = self.activity.get(g).map(|a| a.read_up_to).unwrap_or(0);
        self.chats.marked.mark(*g, read, true);
        self.state_dirty = true;
        true
    }

    /// A chat is being opened (from another one, from a list, at start):
    /// a new visit, so a mark no longer holds against its reading. Its NEW
    /// line, taken before that read moves the read position.
    pub fn open_chat(&mut self, g: &GroupId) -> Option<UnreadMarker> {
        self.chats.marked.visit(g);
        self.unread_marker(g)
    }

    /// Marked unread here during this visit, so the open chat's reading
    /// leaves it be.
    pub fn holds_unread(&self, g: &GroupId) -> bool {
        self.chats.marked.holds(g)
    }

    /// The chat was read (or read elsewhere): its mark goes. How far Signal
    /// had already heard it read, not to report again (0 without a mark).
    pub(super) fn end_mark(&mut self, g: &GroupId) -> u64 {
        match self.chats.marked.end(g) {
            Some(m) => {
                self.state_dirty = true;
                m.told
            }
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn msg(g: GroupId, author: &str, sent_at: u64, body: &str, at_me: bool) -> BackendEvent {
        let ranges = if at_me { vec![rich::BodyRange { start: 0, length: 1, kind: rich::RangeKind::Mention { aci: aci("me") } }] } else { vec![] };
        BackendEvent::Message {
            group: g,
            author: aci(author),
            sent_at,
            body: if at_me { format!("\u{fffc} {body}") } else { body.into() },
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: MessageMeta { ranges, ..Default::default() },
        }
    }

    /// The open chat on screen, at its newest message: what was read, None
    /// if the mark holds.
    fn read_open(e: &mut Engine, g: &GroupId) -> Option<Vec<MessageRef>> {
        match e.read_open(g, true) {
            crate::engine::read_at_newest::Shown::Read(newly) => Some(newly),
            _ => None,
        }
    }

    fn unread(e: &Engine, g: &GroupId) -> (u32, u32) {
        let a = e.activity.get(g).copied().unwrap_or_default();
        (a.unread, a.mentions)
    }

    fn at(r: &[MessageRef]) -> Vec<u64> {
        r.iter().map(|r| r.sent_at).collect()
    }

    /// Ada's 10 (at us), our 20, Bo's 30 and 40, all read.
    fn chat() -> (Engine, GroupId) {
        let mut e = Engine::new(aci("me"));
        let g = GroupId([4; 32]);
        e.handle(msg(g, "ada", 10, "look", true));
        // Sent here (from another device, it would read the chat).
        e.record_sent(g, 20, &OutgoingMessage { body: "ok".into(), ..Default::default() });
        e.handle(msg(g, "bo", 30, "three", false));
        e.handle(msg(g, "bo", 40, "four", false));
        assert_eq!(at(&e.mark_read(&g)), [10, 30, 40]);
        (e, g)
    }

    fn r(g: GroupId, author: &str, sent_at: u64) -> MessageRef {
        MessageRef { group: g, author: aci(author), sent_at }
    }

    #[test]
    fn from_a_message_it_and_everything_after_count_again() {
        let (mut e, g) = chat();
        assert!(e.mark_unread_from(&r(g, "ada", 10)));
        assert_eq!(unread(&e, &g), (3, 1), "Ada's mention counts again; ours never does");
        let m = e.unread_marker(&g).expect("the NEW line");
        assert_eq!((m.author.as_str(), m.sent_at, m.count), ("ada", 10, 3));

        // From a later one: the line moves down to it.
        assert!(e.mark_unread_from(&r(g, "bo", 30)));
        assert_eq!(unread(&e, &g), (2, 0));
        assert_eq!(e.unread_marker(&g).map(|m| m.sent_at), Some(30));
    }

    #[test]
    fn the_open_chat_leaves_it_unread_until_its_next_visit() {
        let (mut e, g) = chat();
        e.mark_unread_from(&r(g, "bo", 30));
        // Every redraw of the open chat reads it, but not this visit's mark.
        assert_eq!(read_open(&mut e, &g), None);
        e.handle(msg(g, "cy", 50, "new while it's open", false));
        assert_eq!(read_open(&mut e, &g), None);
        assert_eq!(unread(&e, &g), (3, 0), "what comes in stays unread too");

        // Left and come back: the line is where it was marked, then read.
        let m = e.open_chat(&g).expect("the NEW line");
        assert_eq!(m.sent_at, 30);
        let newly = read_open(&mut e, &g).expect("read now");
        assert_eq!(at(&newly), [50], "Signal already heard 30 and 40 read: only what's new is reported");
        assert_eq!(unread(&e, &g), (0, 0));
        assert!(e.chats.marked.is_empty(), "the mark has gone");
    }

    /// The open chat tapped again is a new visit (DESIGN.md, Navigation:
    /// Mark Unread): its NEW line is what `open_chat` says now, so once the
    /// visit has read it there's none, and the apps drop the old line. The
    /// phone kept it; the computer didn't.
    #[test]
    fn the_open_chat_tapped_again_takes_its_line_afresh() {
        let (mut e, g) = chat();
        e.handle(msg(g, "cy", 50, "new", false));
        assert_eq!(e.open_chat(&g).map(|m| m.sent_at), Some(50), "opened: the line at what's new");
        assert!(read_open(&mut e, &g).is_some());
        assert_eq!(e.open_chat(&g), None, "tapped again: all read, no line");

        // Marked unread during the visit: tapped again, the line is the mark's,
        // and the chat is read.
        e.mark_unread_from(&r(g, "bo", 40));
        assert_eq!(read_open(&mut e, &g), None, "held while this visit lasts");
        assert_eq!(e.open_chat(&g).map(|m| m.sent_at), Some(40));
        assert!(read_open(&mut e, &g).is_some());
        assert_eq!(unread(&e, &g), (0, 0));
    }

    #[test]
    fn mark_as_read_and_acting_read_it_at_once() {
        let (mut e, g) = chat();
        e.mark_unread_from(&r(g, "ada", 10));
        assert!(e.mark_read(&g).is_empty(), "read again, nothing new to report");
        assert_eq!(unread(&e, &g), (0, 0));
        assert!(read_open(&mut e, &g).is_some(), "no longer held");

        e.mark_unread_from(&r(g, "ada", 10));
        let seen = e.newest_at(&g);
        assert!(e.read_by_acting(&g, seen).is_empty());
        assert_eq!(unread(&e, &g), (0, 0));
        assert!(!e.holds_unread(&g) && e.chats.marked.is_empty());
    }

    #[test]
    fn a_read_on_another_device_after_it_wins() {
        let (mut e, g) = chat();
        e.mark_unread_from(&r(g, "ada", 10));
        // A read sync for what's before the mark changes nothing.
        e.read_sync(&[(aci("ada"), 5)]);
        assert_eq!(unread(&e, &g), (3, 1));
        e.handle(msg(g, "bo", 50, "five", false));
        // The phone read the new one: it saw the chat, so here it's read.
        e.read_sync(&[(aci("bo"), 50)]);
        assert_eq!(unread(&e, &g), (0, 0));
        assert!(!e.holds_unread(&g) && e.chats.marked.is_empty());
    }

    #[test]
    fn a_whole_chat_is_marked_without_moving_its_read_position() {
        let (mut e, g) = chat();
        let info = GroupInfo {
            group: GroupRef { id: g, master_key: None },
            title: "Friends".into(),
            description: String::new(),
            members: [aci("me"), aci("ada"), aci("bo")].into(),
            admins: BTreeSet::new(),
            announcement_only: false,
            pending: BTreeSet::new(),
            requesting: BTreeSet::new(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        };
        e.groups.insert(g, info);
        assert!(e.mark_chat_unread(&g));
        assert!(e.chats.marked_unread(&g));
        assert_eq!(unread(&e, &g), (0, 0), "nothing new to count");
        assert!(e.unread_marker(&g).is_none(), "and no NEW line");
        assert_eq!(read_open(&mut e, &g), None, "held while it's open");
        assert!(e.chats.marked_unread(&g));
        e.open_chat(&g);
        assert_eq!(read_open(&mut e, &g), Some(vec![]), "opened again: read, nothing reported");
        assert!(!e.chats.marked_unread(&g));
        assert!(!e.mark_chat_unread(&GroupId([9; 32])), "not a chat we have");
    }

    #[test]
    fn only_someone_elses_message_that_is_here() {
        let (mut e, g) = chat();
        assert!(!e.mark_unread_from(&r(g, "me", 20)), "ours never count as unread");
        assert!(!e.mark_unread_from(&r(g, "ada", 11)), "no such message");
        assert!(e.chats.marked.is_empty());
        assert_eq!(unread(&e, &g), (0, 0));
    }
}
