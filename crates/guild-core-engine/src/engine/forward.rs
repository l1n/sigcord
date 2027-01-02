//! Which messages may be forwarded, and what each brings (crate::forward,
//! docs/design/forwarding.md): decided from the message alone, so the menu
//! never offers one the client then refuses.

use super::*;
use crate::special::{ContactCard, Special};

/// What goes on from a message: its content and nothing about it. Its
/// author, time, quote, thread, story and ids stay behind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub body: String,
    pub ranges: Vec<rich::BodyRange>,
    pub sticker: Option<Sticker>,
    pub attachments: Vec<Attachment>,
    /// Its link's card, its picture as it came.
    pub card: Option<LinkPreview>,
    pub contacts: Vec<ContactCard>,
}

impl Engine {
    /// Not a view-once, a deleted one, a call's line, a poll, a payment, a
    /// gift or something only a newer Signal shows: Signal's own rule,
    /// but for polls, which it doesn't offer to forward either.
    pub(super) fn forwards(msg: &StoredMessage) -> bool {
        !msg.deleted
            && !msg.view_once
            && msg.call.is_none()
            && msg.poll.is_none()
            && match &msg.special {
                None => !msg.body.trim().is_empty() || msg.sticker.is_some() || !msg.attachments.is_empty(),
                Some(Special::Contact { cards }) => !cards.is_empty(),
                // Its words, without whose story they answered.
                Some(Special::StoryReply { .. }) => !msg.body.trim().is_empty(),
                Some(_) => false,
            }
    }

    /// What `r` brings, if it may be forwarded.
    pub fn forward_parts(&self, r: &MessageRef) -> Option<Parts> {
        if self.age_gated(&r.group) {
            return None;
        }
        let msg = self.lookup(r).filter(Self::forwards)?;
        let manifest = self.server_of_group(&r.group);
        // A webhook's or a followed channel's post starts with who and
        // where it's from: that's the message's head, not its text.
        let headed = manifest.is_some_and(|m| self.crosspost_of(m, &r.group, &msg).is_some() || self.webhook_of(m, &r.group, &msg).is_some());
        let discord = manifest.and_then(|m| Self::discord_post(m, &r.group, &msg.author, &msg.body, &msg.ranges));
        let (body, ranges) = match headed {
            // Discord's as Signal shows it: whoever gets it has no bridge.
            _ if discord.is_some() => discord.map(|d| crate::discord::shown(&d)).unwrap_or_default(),
            true => (msg.body.split_once('\n').map(|x| x.1).unwrap_or("").to_string(), vec![]),
            false => crate::forward::named(&msg.body, &msg.ranges, &|a| self.forwarded_name(a)),
        };
        let card = msg.previews.into_iter().find(|p| body.contains(&p.url));
        let contacts = match msg.special {
            Some(Special::Contact { cards }) => cards,
            _ => vec![],
        };
        let parts = Parts { body, ranges, sticker: msg.sticker, attachments: msg.attachments, card, contacts };
        let empty = parts.body.trim().is_empty() && parts.sticker.is_none() && parts.attachments.is_empty() && parts.contacts.is_empty();
        (!empty).then_some(parts)
    }

    /// Someone's name in a forwarded message: Signal's, not their nickname
    /// in the server it's from, and for someone we've no name for, not the
    /// piece of their id we show in its place.
    fn forwarded_name(&self, who: &Aci) -> String {
        match who == &self.me || self.contacts.get(who).is_some_and(|c| !c.name.is_empty()) {
            true => self.display_name(who, None),
            false => "someone".into(),
        }
    }
}
