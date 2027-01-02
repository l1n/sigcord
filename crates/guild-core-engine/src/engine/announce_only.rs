//! What an announcement-only group takes from someone who isn't its admin
//! (see DESIGN.md, Announcement-only groups). Signal's servers can't refuse
//! a non-admin's message there (sealed sender): Signal's apps drop it on
//! arrival. So do we, by Signal-Android's rule, so that sigcord shows what
//! official Signal shows: a message or an edit with anything to read (text,
//! files, a quote, a link preview, formatting, a sticker or a poll) and
//! their typing are dropped; reactions, votes, deletes, pins and the like
//! are kept. Our own messages from another device are kept, as Signal's
//! sync transcripts are, and so is server control traffic, which isn't
//! shown and keeps everyone's view of a server in step.

use super::*;

impl Engine {
    /// `ev` is from someone who isn't the group's admin, in an
    /// announcement-only group, and Signal's apps would drop it.
    pub(crate) fn not_for_announcements(&self, ev: &BackendEvent) -> bool {
        let (group, author) = match ev {
            BackendEvent::Message { group, author, body, quote, sticker, attachments, meta, .. } => {
                let readable = !body.is_empty()
                    || quote.is_some()
                    || sticker.is_some()
                    || !attachments.is_empty()
                    || !meta.previews.is_empty()
                    || !meta.ranges.is_empty()
                    || meta.poll.is_some();
                if !readable || control::is_control_body(body) {
                    return false;
                }
                (group, author)
            }
            BackendEvent::Typing { group, author, .. } => (group, author),
            _ => return false,
        };
        author != &self.me && self.groups.get(group).is_some_and(|i| i.announcement_only && !i.admins.contains(author))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{MessageMeta, PollSpec, Quote};
    use crate::special::{PaymentKind, Special};

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    const G: GroupId = GroupId([3; 32]);

    fn info(announce: bool) -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: G, master_key: None },
            title: "Notices".into(),
            description: String::new(),
            members: [aci(1), aci(2), aci(3)].into(),
            admins: [aci(1)].into(),
            announcement_only: announce,
            pending: Default::default(),
            requesting: Default::default(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        }
    }

    fn msg(author: u8, sent_at: u64, body: &str) -> BackendEvent {
        BackendEvent::Message {
            group: G,
            author: aci(author),
            sent_at,
            body: body.into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: None,
            meta: Default::default(),
        }
    }

    /// `msg` with its quote, files, edit and meta set by `f`.
    fn with(mut ev: BackendEvent, f: impl FnOnce(&mut Option<Quote>, &mut Vec<Attachment>, &mut Option<u64>, &mut MessageMeta)) -> BackendEvent {
        if let BackendEvent::Message { quote, attachments, edit_of, meta, .. } = &mut ev {
            f(quote, attachments, edit_of, meta);
        }
        ev
    }

    fn shown(e: &Engine) -> Vec<(String, u64)> {
        e.messages_view(&G, 50, None).iter().map(|m| (m.author.clone(), m.sent_at)).collect()
    }

    /// Engine 3 (a member, not an admin) with the group, announcement-only.
    fn member() -> Engine {
        let mut e = Engine::new(aci(3));
        e.handle(BackendEvent::GroupUpdated { info: info(true) });
        e
    }

    /// A non-admin's posts are dropped as Signal-Android drops them; the
    /// admin's, and ours from another device, are shown.
    #[test]
    fn a_non_admins_posts_are_dropped() {
        let mut e = member();
        let (ch, cmds) = e.handle(msg(2, 10, "hi all"));
        assert!(ch.is_empty() && cmds.is_empty(), "{ch:?}");
        let poll = PollSpec { question: "pizza?".into(), options: vec!["yes".into(), "no".into()], allow_multiple: false };
        let quote = Quote { author: aci(1), sent_at: 1, text: String::new(), ranges: vec![], group: None };
        for ev in [
            with(msg(2, 11, ""), |_, _, _, m| m.poll = Some(poll)),
            with(msg(2, 12, ""), |q, _, _, _| *q = Some(quote)),
            with(msg(2, 13, ""), |_, a, _, _| a.push(Attachment::default())),
            with(msg(2, 14, "edited"), |_, _, e, _| *e = Some(10)),
        ] {
            assert!(e.not_for_announcements(&ev), "{ev:?}");
            e.handle(ev);
        }
        e.handle(msg(1, 20, "from the admin"));
        e.handle(msg(3, 21, "ours, from our phone"));
        assert_eq!(shown(&e), vec![(aci(1).0, 20), (aci(3).0, 21)]);
        // Their typing too.
        e.handle(BackendEvent::Typing { group: G, author: aci(2), started: true });
        assert!(e.typing_view(&G).is_empty());
        e.handle(BackendEvent::Typing { group: G, author: aci(1), started: true });
        assert_eq!(e.typing_view(&G).len(), 1);
    }

    /// Reactions, votes and the like aren't posts; nor is a message with
    /// nothing Signal-Android counts (a payment's line), nor control
    /// traffic. Once the group is open again, posts come through.
    #[test]
    fn the_rest_is_kept_and_an_open_group_takes_all() {
        let mut e = member();
        e.handle(msg(1, 20, "from the admin"));
        let target = MessageRef { group: G, author: aci(1), sent_at: 20 };
        let react = BackendEvent::Reaction { group: G, author: aci(2), target, emoji: "👍".into(), remove: false, at: 21 };
        assert!(!e.not_for_announcements(&react));
        e.handle(react);
        assert_eq!(e.messages_view(&G, 50, None)[0].reactions.len(), 1);
        let payment = Special::Payment { what: PaymentKind::ActivationRequest, amount: String::new(), note: String::new() };
        assert!(!e.not_for_announcements(&with(msg(2, 22, ""), |_, _, _, m| m.special = Some(payment))));
        assert!(!e.not_for_announcements(&msg(2, 23, &format!("{}1 1/1 x", control::PREFIX))));
        assert!(!e.not_for_announcements(&BackendEvent::Delete { group: G, author: aci(2), target_sent_at: 5 }));

        e.handle(BackendEvent::GroupUpdated { info: info(false) });
        e.handle(msg(2, 30, "open again"));
        assert!(shown(&e).contains(&(aci(2).0, 30)));
        // An admin, too, once made one.
        let mut made = info(true);
        made.admins.insert(aci(2));
        e.handle(BackendEvent::GroupUpdated { info: made });
        assert!(!e.not_for_announcements(&msg(2, 31, "now an admin")));
    }
}
