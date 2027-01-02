//! Signal's data messages that are neither text, files, a sticker nor a
//! poll, but were still sent by a person: shared contacts, payments, gift
//! badges, replies and reactions to stories, and messages from a newer
//! Signal. `map_data` used to drop them with the group updates and profile
//! keys, so they vanished (see guild_core::special and DESIGN.md, What
//! official Signal sends).

use super::{aci_from, attachment_of};
use guild_core::backend::{BackendEvent, MessageMeta};
use guild_core::ids::{Aci, GroupId};
use guild_core::special::{ContactCard, ContactField, PaymentKind, Special};
use presage::proto::data_message::{self, contact, payment, ProtocolVersion};
use presage::proto::DataMessage;

/// The newest DataMessage protocol version we show everything of (polls).
/// A message that needs a later one is a newer Signal feature: Signal's own
/// apps show "unsupported message" for it, not a part of it.
const UNDERSTOOD: u32 = ProtocolVersion::Polls as u32;

pub(super) fn needs_newer(d: &DataMessage) -> bool {
    d.required_protocol_version.is_some_and(|v| v > UNDERSTOOD)
}

/// A message from a newer Signal: its placeholder alone, as Signal Desktop
/// shows (no text or files it might mean differently).
pub(super) fn unsupported(group: GroupId, author: Aci, sent_at: u64, d: &DataMessage) -> BackendEvent {
    BackendEvent::Message {
        group,
        author,
        sent_at,
        body: String::new(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: None,
        meta: MessageMeta { expire_timer: d.expire_timer, special: Some(Special::Unsupported), ..Default::default() },
    }
}

/// A reaction to a story is no reaction to a message here: it becomes a
/// line, "Reacted ❤️ to your story". Taking one back changes nothing.
pub(super) fn story_reaction(group: GroupId, author: Aci, sent_at: u64, d: &DataMessage) -> Option<BackendEvent> {
    let r = d.reaction.as_ref()?;
    if r.remove.unwrap_or(false) {
        return None;
    }
    let emoji = r.emoji.clone().filter(|e| !e.is_empty())?;
    Some(BackendEvent::Message {
        group,
        author,
        sent_at,
        body: String::new(),
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of: None,
        meta: MessageMeta { expire_timer: d.expire_timer, special: Some(Special::StoryReaction { author: story_author(d), emoji, sent_at: story_time(d) }), ..Default::default() },
    })
}

fn story_time(d: &DataMessage) -> Option<u64> {
    d.story_context.as_ref()?.sent_timestamp
}

fn story_author(d: &DataMessage) -> Option<Aci> {
    let s = d.story_context.as_ref()?;
    aci_from(s.author_aci.as_ref(), s.author_aci_binary.as_ref())
}

/// What else the message carries, besides its text and files.
pub(super) fn of(d: &DataMessage) -> Option<Special> {
    if !d.contact.is_empty() {
        return Some(Special::Contact { cards: d.contact.iter().map(card).collect() });
    }
    if let Some(p) = &d.payment {
        let (what, note) = match &p.item {
            Some(payment::Item::Activation(a)) => match a.r#type() {
                payment::activation::Type::Request => (PaymentKind::ActivationRequest, String::new()),
                payment::activation::Type::Activated => (PaymentKind::Activated, String::new()),
            },
            Some(payment::Item::Notification(n)) => (PaymentKind::Payment, n.note.clone().unwrap_or_default()),
            // A kind of payment message newer than ours: still a payment.
            None => (PaymentKind::Payment, String::new()),
        };
        return Some(Special::Payment { what, amount: String::new(), note });
    }
    if d.gift_badge.is_some() {
        return Some(Special::GiftBadge);
    }
    // A reply to a story: its text, with whose story it answered.
    if d.story_context.is_some() {
        return Some(Special::StoryReply { author: story_author(d), sent_at: story_time(d) });
    }
    None
}

/// Also for the phone's history (transfer.rs).
// Not translated: Signal's kinds, by the names a card of ours is matched with as it's sent.
pub(crate) fn card(c: &data_message::Contact) -> ContactCard {
    let organization = c.organization.clone().unwrap_or_default();
    ContactCard {
        name: c.name.as_ref().map(full_name).filter(|n| !n.is_empty()).unwrap_or_else(|| organization.clone()),
        organization,
        numbers: c
            .number
            .iter()
            .filter_map(|p| {
                use contact::phone::Type;
                let label = match p.r#type() {
                    Type::Home => "Home",
                    Type::Mobile => "Mobile",
                    Type::Work => "Work",
                    Type::Custom => "",
                };
                field(p.value.as_deref(), label, p.label.as_deref())
            })
            .collect(),
        emails: c
            .email
            .iter()
            .filter_map(|e| {
                use contact::email::Type;
                let label = match e.r#type() {
                    Type::Home => "Home",
                    Type::Mobile => "Mobile",
                    Type::Work => "Work",
                    Type::Custom => "",
                };
                field(e.value.as_deref(), label, e.label.as_deref())
            })
            .collect(),
        addresses: c
            .address
            .iter()
            .filter_map(|a| {
                use contact::postal_address::Type;
                let label = match a.r#type() {
                    Type::Home => "Home",
                    Type::Work => "Work",
                    Type::Custom => "",
                };
                let parts = [&a.street, &a.pobox, &a.neighborhood, &a.city, &a.region, &a.postcode, &a.country];
                let value = parts.iter().filter_map(|p| p.as_deref().map(str::trim)).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
                field(Some(&value), label, a.label.as_deref())
            })
            .collect(),
        aci: aci_from(None, c.aci_binary.as_ref()).filter(|a| super::uuid_of(a).is_some_and(|u| !u.is_nil())),
        avatar: c.avatar.as_ref().and_then(|a| a.avatar.as_ref()).map(attachment_of),
    }
}

/// A non-empty value, labelled by its kind, or by the sender's own label
/// for a custom one (none, as Signal sends an account's number).
fn field(value: Option<&str>, kind: &str, custom: Option<&str>) -> Option<ContactField> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }
    let label = if kind.is_empty() { custom.map(str::trim).unwrap_or("") } else { kind };
    Some(ContactField { value: value.into(), label: label.into() })
}

/// Signal Desktop's: given and family name, or with a prefix, middle name
/// or suffix, all of them in order; a nickname if that's all there is.
fn full_name(n: &contact::Name) -> String {
    fn part(p: &Option<String>) -> Option<&str> {
        p.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
    let full = [&n.prefix, &n.given_name, &n.middle_name, &n.family_name, &n.suffix].into_iter().filter_map(part).collect::<Vec<_>>().join(" ");
    if full.is_empty() {
        part(&n.nickname).unwrap_or_default().to_string()
    } else {
        full
    }
}

#[cfg(test)]
mod tests {
    use super::super::{aci_of, group_id_of, map_content};
    use super::*;
    use guild_core::ids::dm_group;
    use presage::libsignal_service::content::ContentBody;
    use presage::libsignal_service::prelude::Uuid;
    use presage::proto::sync_message::{Content as SyncContent, Sent};
    use presage::proto::{AttachmentPointer, GroupContextV2, SyncMessage};

    fn grace() -> Uuid {
        Uuid::from_u128(0x6a)
    }
    fn me() -> Aci {
        aci_of(Uuid::from_u128(0x11))
    }
    fn group() -> Option<GroupContextV2> {
        Some(GroupContextV2 { master_key: Some(vec![7; 32]), revision: Some(3), group_change: None })
    }

    /// The one message Grace's data message becomes, and its `special`.
    fn one(d: DataMessage) -> (BackendEvent, Option<Special>) {
        let ev = map_content(&me(), aci_of(grace()), 5, &ContentBody::DataMessage(d));
        assert_eq!(ev.len(), 1, "{ev:?}");
        let special = match &ev[0] {
            BackendEvent::Message { meta, .. } => meta.special.clone(),
            other => panic!("{other:?}"),
        };
        (ev[0].clone(), special)
    }

    #[test]
    fn a_shared_contact_is_a_card() {
        let d = DataMessage {
            timestamp: Some(100),
            contact: vec![data_message::Contact {
                name: Some(contact::Name { given_name: Some("Ada".into()), family_name: Some("Lovelace".into()), ..Default::default() }),
                number: vec![
                    contact::Phone { value: Some("+1 555 010 0199".into()), r#type: Some(contact::phone::Type::Mobile as i32), label: None },
                    contact::Phone { value: Some("555 010 0100".into()), r#type: Some(contact::phone::Type::Custom as i32), label: Some("Lab".into()) },
                    contact::Phone { value: Some(" ".into()), r#type: None, label: None },
                ],
                email: vec![contact::Email { value: Some("ada@example.org".into()), r#type: Some(contact::email::Type::Work as i32), label: None }],
                address: vec![contact::PostalAddress {
                    r#type: Some(contact::postal_address::Type::Home as i32),
                    street: Some("12 Engine Row".into()),
                    city: Some("London".into()),
                    ..Default::default()
                }],
                avatar: Some(contact::Avatar { avatar: Some(AttachmentPointer { content_type: Some("image/jpeg".into()), ..Default::default() }), is_profile: Some(false) }),
                organization: Some("Analytical Engines".into()),
                aci_binary: Some(uuid::Uuid::from_u128(0xada).as_bytes().to_vec()),
                nickname: None,
                note: None,
            }],
            ..Default::default()
        };
        let (ev, special) = one(d);
        let BackendEvent::Message { group, body, sent_at, .. } = &ev else { unreachable!() };
        assert_eq!((*group, body.as_str(), *sent_at), (dm_group(&aci_of(grace())).unwrap(), "", 100));
        let Some(Special::Contact { cards }) = special else { panic!("{special:?}") };
        let c = &cards[0];
        assert_eq!((c.name.as_str(), c.organization.as_str()), ("Ada Lovelace", "Analytical Engines"));
        let numbers: Vec<(&str, &str)> = c.numbers.iter().map(|f| (f.value.as_str(), f.label.as_str())).collect();
        assert_eq!(numbers, [("+1 555 010 0199", "Mobile"), ("555 010 0100", "Lab")], "a blank one is left out");
        assert_eq!((c.emails[0].value.as_str(), c.emails[0].label.as_str()), ("ada@example.org", "Work"));
        assert_eq!((c.addresses[0].value.as_str(), c.addresses[0].label.as_str()), ("12 Engine Row, London", "Home"));
        assert_eq!(c.avatar.as_ref().map(|a| a.content_type.as_str()), Some("image/jpeg"));
        assert_eq!(c.aci, Some(aci_of(uuid::Uuid::from_u128(0xada))));
        // Only an organisation: that's its name, as in Signal Desktop.
        let org = DataMessage { contact: vec![data_message::Contact { organization: Some("Moth Club".into()), ..Default::default() }], ..Default::default() };
        let Some(Special::Contact { cards }) = one(org).1 else { panic!() };
        assert_eq!(cards[0].name, "Moth Club");
    }

    #[test]
    fn payments_are_a_notice() {
        let note = payment::Notification { note: Some("pizza".into()), transaction: None };
        let d = DataMessage { payment: Some(data_message::Payment { item: Some(payment::Item::Notification(note)) }), ..Default::default() };
        assert_eq!(one(d).1, Some(Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: "pizza".into() }));
        let ask = payment::Activation { r#type: Some(payment::activation::Type::Request as i32) };
        let d = DataMessage { payment: Some(data_message::Payment { item: Some(payment::Item::Activation(ask)) }), ..Default::default() };
        assert_eq!(one(d).1, Some(Special::Payment { what: PaymentKind::ActivationRequest, amount: String::new(), note: String::new() }));
        let on = payment::Activation { r#type: Some(payment::activation::Type::Activated as i32) };
        let d = DataMessage { payment: Some(data_message::Payment { item: Some(payment::Item::Activation(on)) }), ..Default::default() };
        assert_eq!(one(d).1, Some(Special::Payment { what: PaymentKind::Activated, amount: String::new(), note: String::new() }));
    }

    #[test]
    fn a_gift_badge_is_a_notice() {
        let d = DataMessage { gift_badge: Some(data_message::GiftBadge { receipt_credential_presentation: Some(vec![1, 2, 3]) }), ..Default::default() };
        assert_eq!(one(d).1, Some(Special::GiftBadge));
    }

    #[test]
    fn story_replies_and_reactions() {
        let mine = data_message::StoryContext { author_aci_binary: Some(Uuid::from_u128(0x11).as_bytes().to_vec()), sent_timestamp: Some(40), ..Default::default() };
        // A reply keeps its text, and says it answered our story.
        let d = DataMessage { body: Some("love this".into()), story_context: Some(mine.clone()), ..Default::default() };
        let (ev, special) = one(d);
        assert!(matches!(&ev, BackendEvent::Message { body, .. } if body == "love this"));
        assert_eq!(special, Some(Special::StoryReply { author: Some(me()), sent_at: Some(40) }));
        // A reaction to it is a line, not a reaction to a message we lack.
        let react = |remove| DataMessage {
            timestamp: Some(50),
            story_context: Some(mine.clone()),
            reaction: Some(data_message::Reaction { emoji: Some("❤️".into()), remove: Some(remove), target_author_aci: Some(me().0), target_sent_timestamp: Some(40), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(one(react(false)).1, Some(Special::StoryReaction { author: Some(me()), emoji: "❤️".into(), sent_at: Some(40) }));
        assert!(map_content(&me(), aci_of(grace()), 5, &ContentBody::DataMessage(react(true))).is_empty(), "taking it back changes nothing");
        // A reply in a group to someone else's story.
        let theirs = data_message::StoryContext { author_aci: Some(grace().to_string()), sent_timestamp: Some(41), ..Default::default() };
        let d = DataMessage { body: Some("ha".into()), group_v2: group(), story_context: Some(theirs), ..Default::default() };
        let (ev, special) = one(d);
        assert!(matches!(&ev, BackendEvent::Message { group, .. } if *group == group_id_of(&[7; 32])));
        assert_eq!(special, Some(Special::StoryReply { author: Some(aci_of(grace())), sent_at: Some(41) }));
    }

    #[test]
    fn a_newer_signals_message_is_a_placeholder() {
        let d = DataMessage {
            body: Some("text a newer feature might mean otherwise".into()),
            required_protocol_version: Some(UNDERSTOOD + 1),
            expire_timer: Some(60),
            ..Default::default()
        };
        let (ev, special) = one(d);
        assert_eq!(special, Some(Special::Unsupported));
        let BackendEvent::Message { body, meta, .. } = &ev else { unreachable!() };
        assert_eq!((body.as_str(), meta.expire_timer), ("", Some(60)), "the placeholder alone, with its timer");
        // One we understand is shown as usual.
        let d = DataMessage { body: Some("a poll era message".into()), required_protocol_version: Some(UNDERSTOOD), ..Default::default() };
        assert_eq!(one(d).1, None);
    }

    #[test]
    fn our_own_from_the_phone_too() {
        let d = DataMessage { gift_badge: Some(data_message::GiftBadge::default()), timestamp: Some(70), ..Default::default() };
        let sent = Sent { message: Some(d), destination_service_id: Some(grace().to_string()), timestamp: Some(70), ..Default::default() };
        let body = ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Sent(sent)), ..Default::default() });
        let ev = map_content(&me(), me(), 5, &body);
        assert!(
            matches!(&ev[..], [BackendEvent::Message { group, author, meta, .. }] if *group == dm_group(&aci_of(grace())).unwrap() && *author == me() && meta.special == Some(Special::GiftBadge)),
            "{ev:?}"
        );
    }

    #[test]
    fn control_messages_are_still_dropped() {
        let drops = [
            // A group update.
            DataMessage { group_v2: Some(GroupContextV2 { group_change: Some(vec![1, 2, 3]), ..group().unwrap() }), ..Default::default() },
            // A group update too large to carry its change.
            DataMessage { group_v2: group(), ..Default::default() },
            // A profile key update.
            DataMessage { flags: Some(data_message::Flags::ProfileKeyUpdate as u32), profile_key: Some(vec![9; 32]), ..Default::default() },
            // A bare profile key (sent to people we accept).
            DataMessage { profile_key: Some(vec![9; 32]), timestamp: Some(80), ..Default::default() },
            // A group's timer change (it comes with the group).
            DataMessage { group_v2: group(), flags: Some(data_message::Flags::ExpirationTimerUpdate as u32), expire_timer: Some(60), ..Default::default() },
        ];
        for d in drops {
            assert!(map_content(&me(), aci_of(grace()), 5, &ContentBody::DataMessage(d.clone())).is_empty(), "{d:?}");
        }
    }
}
