//! What follows from a chat's own fields, worked out once for every app:
//! whether Mark As Read does anything, for a chat and for a whole server,
//! whether Mark Unread is offered instead,
//! and what a disappearing timer says where it can't be changed here (see
//! docs/design/shared-logic.md, the batches, Polish).

use super::{CategoryView, ChannelView};
use crate::fmt::long_duration;
use crate::{lang, tr};

/// Mark As Read is in its menu: something in it is unread, or it's marked
/// unread, so reading it does something (as Signal's menu has it).
pub fn can_mark_read(c: &ChannelView) -> bool {
    c.unread > 0 || c.mentions > 0 || c.marked_unread
}

/// Mark Unread is in its menu: a chat we're in with nothing to read, so
/// one or the other is offered, as in Signal's menu (see DESIGN.md,
/// Navigation: Mark Unread).
pub fn can_mark_unread(c: &ChannelView) -> bool {
    c.joined && !c.age_gate && !can_mark_read(c)
}

/// The channels a whole server's Mark As Read reads: those we're in with
/// something to read. One rule for the server menus' item
/// ([`super::ChannelTree::can_mark_read`]: any at all) and
/// [`crate::client::Client::mark_server_read`].
pub fn server_to_read(categories: &[CategoryView]) -> impl Iterator<Item = &ChannelView> {
    categories.iter().flat_map(|c| &c.channels).filter(|c| c.joined && can_mark_read(c))
}

/// A disappearing timer we can't change here (`can_set_timer` false), in
/// words: how long, and what would let us. Someone blocked has to be
/// unblocked first and a request accepted (a change is a message to them);
/// a group's or a server channel's is changed in Signal's app. None
/// without a timer, or where we may change it.
pub fn timer_note(c: &ChannelView) -> Option<String> {
    let secs = c.disappearing.filter(|s| *s > 0)?;
    if c.can_set_timer {
        return None;
    }
    let how = if c.blocked {
        tr!("Unblock {name} to change it.", in "after: Disappearing messages are on", name = c.name)
    } else if c.request {
        tr!("Accept the message request to change it.", in "after: Disappearing messages are on").to_string()
    } else {
        tr!("Change it in the Signal app.", in "after: Disappearing messages are on").to_string()
    };
    Some(lang::sentences([tr!("Disappearing messages are on: each message disappears {time} after it's seen.", time = long_duration(secs as u64)), how]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(kind: &str) -> ChannelView {
        ChannelView { kind: kind.into(), name: "Sam".into(), ..Default::default() }
    }

    #[test]
    fn mark_read_only_with_something_to_read() {
        assert!(!can_mark_read(&chat("dm")));
        assert!(can_mark_read(&ChannelView { unread: 2, ..chat("text") }));
        assert!(can_mark_read(&ChannelView { mentions: 1, ..chat("text") }));
        assert!(can_mark_read(&ChannelView { marked_unread: true, ..chat("dm") }), "marked unread in Signal");
    }

    #[test]
    fn mark_unread_where_mark_read_isnt() {
        let joined = |c: ChannelView| ChannelView { joined: true, ..c };
        assert!(can_mark_unread(&joined(chat("dm"))), "nothing to read");
        assert!(!can_mark_unread(&joined(ChannelView { unread: 2, ..chat("text") })), "Mark As Read instead");
        assert!(!can_mark_unread(&joined(ChannelView { marked_unread: true, ..chat("dm") })), "marked already");
        assert!(!can_mark_unread(&chat("text")), "not in its group");
        assert!(!can_mark_unread(&joined(ChannelView { age_gate: true, ..chat("text") })), "its messages aren't shown");
    }

    #[test]
    fn a_server_reads_the_channels_were_in_with_something_to_read() {
        let ch = |name: &str, joined: bool, unread: u32, mentions: u32| ChannelView { name: name.into(), joined, unread, mentions, ..chat("text") };
        let cats = |chans: Vec<ChannelView>| vec![CategoryView { channels: chans.into_iter().map(crate::admin_view::with_badge).collect(), ..Default::default() }];
        let read = |c: &[CategoryView]| server_to_read(c).map(|c| c.name.clone()).collect::<Vec<_>>();
        assert!(read(&cats(vec![ch("general", true, 0, 0)])).is_empty(), "nothing to read");
        assert_eq!(read(&cats(vec![ch("general", true, 3, 0), ch("news", true, 0, 1), ch("quiet", true, 0, 0)])), ["general", "news"]);
        assert!(read(&cats(vec![ch("gated", false, 4, 1)])).is_empty(), "not in its group: opening it wouldn't read it");
    }

    #[test]
    fn a_timer_says_what_would_let_us_change_it() {
        let on = |c: ChannelView| ChannelView { disappearing: Some(3_600), ..c };
        assert_eq!(timer_note(&chat("dm")), None, "no timer");
        assert_eq!(timer_note(&on(ChannelView { can_set_timer: true, ..chat("dm") })), None, "ours to change");
        let tail = |c: ChannelView| timer_note(&on(c)).map(|t| t.split(". ").last().unwrap().to_string());
        assert_eq!(tail(ChannelView { blocked: true, ..chat("dm") }).as_deref(), Some("Unblock Sam to change it."));
        assert_eq!(tail(ChannelView { request: true, ..chat("dm") }).as_deref(), Some("Accept the message request to change it."));
        assert_eq!(tail(chat("group")).as_deref(), Some("Change it in the Signal app."));
        assert_eq!(
            timer_note(&on(chat("text"))).as_deref(),
            Some("Disappearing messages are on: each message disappears 1 hour after it's seen. Change it in the Signal app.")
        );
        assert_eq!(timer_note(&ChannelView { disappearing: Some(0), ..chat("text") }), None, "0 is off");
    }
}
