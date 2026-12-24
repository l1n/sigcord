//! Pure conversions between presage/libsignal-service types and guild-core's
//! backend types. No I/O here, so it is unit-tested directly.

use base64::Engine as _;
use guild_core::backend::{
    CallSignal, CallUpdate, HangupKind,
    Attachment, BackendEvent, Contact, GroupAccess, GroupInfo, GroupLink, LinkPreview, MessageMeta, PollSpec, Quote, RequestAnswer,
    Sticker, WhoMay,
};
use guild_core::ids::{dm_group, dm_peer, Aci, GroupId, GroupRef, MasterKey, MessageRef, PackRef};
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::groups_v2::{AccessRequired, GroupInviteLink, Role};
use presage::libsignal_service::prelude::{GroupMasterKey, GroupSecretParams, ProtobufMessage, Uuid};
use presage::model::groups::Group;
use presage::proto::sync_message::Content as SyncContent;
use guild_core::rich;
use presage::proto::body_range::{AssociatedValue, Style};
use presage::proto::data_message::pin_message::PinDuration;
use presage::proto::{attachment_pointer, data_message, typing_message, AttachmentPointer, BodyRange, DataMessage};
use std::collections::BTreeSet;

mod special;
pub(crate) use special::card as contact_card;
pub(crate) mod stories;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The 32-byte group identifier Signal (and signal-cli) uses for a group v2.
pub fn group_id_of(master_key: &[u8; 32]) -> GroupId {
    let params = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*master_key));
    GroupId(params.get_group_identifier())
}

pub fn group_ref_of(master_key: &[u8; 32]) -> GroupRef {
    GroupRef { id: group_id_of(master_key), master_key: Some(MasterKey(*master_key)) }
}

pub fn aci_of(uuid: Uuid) -> Aci {
    Aci(uuid.to_string())
}

/// An ACI from the string and/or 16-byte binary forms protobufs carry.
pub fn aci_from(s: Option<&String>, bin: Option<&Vec<u8>>) -> Option<Aci> {
    if let Some(b) = bin {
        if let Ok(u) = Uuid::from_slice(b) {
            return Some(aci_of(u));
        }
    }
    let s = s?;
    // Service id strings for ACIs are the bare UUID.
    Uuid::parse_str(s.trim_start_matches("ACI:")).ok().map(aci_of)
}

pub fn uuid_of(aci: &Aci) -> Option<Uuid> {
    Uuid::parse_str(aci.as_str()).ok()
}

/// Attachments are fetched later through `Backend::attachment(id)`; the id
/// is the whole encoded AttachmentPointer, which holds the CDN location and keys.
pub fn attachment_id(p: &AttachmentPointer) -> String {
    B64.encode(p.encode_to_vec())
}

pub fn pointer_from_id(id: &str) -> anyhow::Result<AttachmentPointer> {
    let bytes = B64.decode(id)?;
    Ok(AttachmentPointer::decode(bytes.as_slice())?)
}

pub fn attachment_of(p: &AttachmentPointer) -> Attachment {
    Attachment {
        id: attachment_id(p),
        content_type: p.content_type.clone().unwrap_or_else(|| "application/octet-stream".into()),
        file_name: p.file_name.clone(),
        size: p.size.unwrap_or(0) as u64,
        width: p.width.unwrap_or(0),
        height: p.height.unwrap_or(0),
        voice: p.flags.unwrap_or(0) & attachment_pointer::Flags::VoiceMessage as u32 != 0,
        gif: p.flags.unwrap_or(0) & attachment_pointer::Flags::Gif as u32 != 0,
    }
}

fn group_of(d: &DataMessage) -> Option<GroupId> {
    let mk = d.group_v2.as_ref()?.master_key.as_ref()?;
    let mk: [u8; 32] = mk.as_slice().try_into().ok()?;
    Some(group_id_of(&mk))
}

/// Master key carried by a data message, if it's a group message.
pub fn master_key_of(d: &DataMessage) -> Option<[u8; 32]> {
    d.group_v2.as_ref()?.master_key.as_ref()?.as_slice().try_into().ok()
}

/// The data message (if any) inside a content body, with whether it came
/// from one of our own devices (a sent transcript).
pub fn data_message_of(body: &ContentBody) -> Option<&DataMessage> {
    match body {
        ContentBody::DataMessage(d) => Some(d),
        ContentBody::EditMessage(e) => e.data_message.as_ref(),
        ContentBody::SynchronizeMessage(s) => match &s.content {
            Some(SyncContent::Sent(sent)) => sent
                .message
                .as_ref()
                .or_else(|| sent.edit_message.as_ref().and_then(|e| e.data_message.as_ref())),
            _ => None,
        },
        _ => None,
    }
}

/// `peer`: who the chat is with if it's a 1:1 message (the sender, or for
/// one we sent from another device, its recipient).
fn map_data(author: Aci, client_ts: u64, d: &DataMessage, edit_of: Option<u64>, peer: Option<&Aci>) -> Option<BackendEvent> {
    let group = match (&d.group_v2, group_of(d)) {
        (_, Some(g)) => g,
        // No group context at all: a 1:1 message.
        (None, None) => dm_group(peer?)?,
        // A group message we can't place: not a DM either.
        (Some(_), None) => return None,
    };
    let sent_at = d.timestamp.unwrap_or(client_ts);
    // A newer Signal's message: a placeholder, not nothing (special.rs).
    if special::needs_newer(d) && edit_of.is_none() {
        return Some(special::unsupported(group, author, sent_at, d));
    }
    // Someone started or joined a group call: one line per call (era).
    if let Some(u) = &d.group_call_update {
        if dm_peer(&group).is_some() {
            return None;
        }
        let id = fnv64(u.era_id.as_deref().unwrap_or("").as_bytes());
        return Some(BackendEvent::Call { group, peer: author, at: sent_at, id, update: CallUpdate::GroupCall });
    }
    // A 1:1 chat's timer changed. (A group's changes with the group.)
    if dm_peer(&group).is_some() && d.flags.unwrap_or(0) & data_message::Flags::ExpirationTimerUpdate as u32 != 0 {
        return Some(BackendEvent::DmTimer { group, author, timer: d.expire_timer.filter(|t| *t > 0) });
    }
    // A reaction to a story: a line of its own, not a lost reaction.
    if d.reaction.is_some() && d.story_context.is_some() {
        return special::story_reaction(group, author, sent_at, d);
    }
    if let Some(r) = &d.reaction {
        let target_author = aci_from(r.target_author_aci.as_ref(), r.target_author_aci_binary.as_ref())?;
        return Some(BackendEvent::Reaction {
            group,
            author,
            target: MessageRef { group, author: target_author, sent_at: r.target_sent_timestamp? },
            emoji: r.emoji.clone().unwrap_or_default(),
            remove: r.remove.unwrap_or(false),
            at: sent_at,
        });
    }
    if let Some(del) = &d.delete {
        return Some(BackendEvent::Delete { group, author, target_sent_at: del.target_sent_timestamp? });
    }
    let target_of = |bin: Option<&Vec<u8>>, ts: Option<u64>| Some(MessageRef { group, author: aci_from(None, bin)?, sent_at: ts? });
    if let Some(v) = &d.poll_vote {
        return Some(BackendEvent::PollVote {
            group,
            author,
            target: target_of(v.target_author_aci_binary.as_ref(), v.target_sent_timestamp)?,
            options: v.option_indexes.clone(),
            count: v.vote_count.unwrap_or(0),
        });
    }
    if let Some(t) = &d.poll_terminate {
        return Some(BackendEvent::PollEnd { group, author, target_sent_at: t.target_sent_timestamp? });
    }
    if let Some(p) = &d.pin_message {
        let until = match p.pin_duration {
            Some(PinDuration::PinDurationSeconds(s)) => Some(sent_at + u64::from(s) * 1000),
            _ => None,
        };
        let target = target_of(p.target_author_aci_binary.as_ref(), p.target_sent_timestamp)?;
        return Some(BackendEvent::Pin { group, author, target, pinned: true, until });
    }
    if let Some(u) = &d.unpin_message {
        let target = target_of(u.target_author_aci_binary.as_ref(), u.target_sent_timestamp)?;
        return Some(BackendEvent::Pin { group, author, target, pinned: false, until: None });
    }
    if let Some(a) = &d.admin_delete {
        let target = target_of(a.target_author_aci_binary.as_ref(), a.target_sent_timestamp)?;
        return Some(BackendEvent::AdminDelete { group, author, target });
    }
    let quote = d.quote.as_ref().and_then(|q| {
        Some(Quote {
            author: aci_from(q.author_aci.as_ref(), q.author_aci_binary.as_ref())?,
            sent_at: q.id?,
            text: q.text.clone().unwrap_or_default(),
            ranges: ranges_of(&q.body_ranges),
        })
    });
    let sticker = d.sticker.as_ref().and_then(sticker_of);
    let attachments: Vec<Attachment> = d.attachments.iter().map(attachment_of).collect();
    let body = d.body.clone().unwrap_or_default();
    let poll = d.poll_create.as_ref().map(|p| PollSpec {
        question: p.question.clone().unwrap_or_default(),
        options: p.options.clone(),
        allow_multiple: p.allow_multiple.unwrap_or(false),
    });
    // Shared contacts, payments, gift badges, story replies (special.rs).
    let special = special::of(d);
    if body.is_empty() && sticker.is_none() && attachments.is_empty() && poll.is_none() && special.is_none() {
        // Group updates, timer changes, profile key updates and the like.
        return None;
    }
    let meta = MessageMeta {
        expire_timer: d.expire_timer,
        view_once: d.is_view_once.unwrap_or(false),
        ranges: ranges_of(&d.body_ranges),
        poll,
        previews: d.preview.iter().filter_map(preview_of).collect(),
        call: None,
        special,
        // Set from the envelope by the receive loop (report_spam.rs).
        server_guid: None,
    };
    Some(BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, meta })
}

pub fn preview_of(p: &presage::proto::Preview) -> Option<LinkPreview> {
    Some(LinkPreview {
        url: p.url.clone().filter(|u| !u.is_empty())?,
        title: p.title.clone().unwrap_or_default(),
        description: p.description.clone().unwrap_or_default(),
        image: p.image.as_ref().map(attachment_of),
    })
}

/// Signal's body ranges → ours. Unknown styles and malformed mentions are
/// dropped.
pub fn ranges_of(rs: &[BodyRange]) -> Vec<rich::BodyRange> {
    rs.iter()
        .filter_map(|r| {
            let kind = match r.associated_value.as_ref()? {
                AssociatedValue::MentionAci(s) => rich::RangeKind::Mention { aci: aci_from(Some(s), None)? },
                AssociatedValue::MentionAciBinary(b) => rich::RangeKind::Mention { aci: aci_from(None, Some(b))? },
                AssociatedValue::Style(s) => match Style::try_from(*s).ok()? {
                    Style::Bold => rich::RangeKind::Bold,
                    Style::Italic => rich::RangeKind::Italic,
                    Style::Spoiler => rich::RangeKind::Spoiler,
                    Style::Strikethrough => rich::RangeKind::Strikethrough,
                    Style::Monospace => rich::RangeKind::Monospace,
                    Style::None => return None,
                },
            };
            Some(rich::BodyRange { start: r.start?, length: r.length?, kind })
        })
        .collect()
}

/// Ours → Signal's. A mention names its person by the ACI string, which
/// every Signal client reads.
pub fn body_ranges(rs: &[rich::BodyRange]) -> Vec<BodyRange> {
    rs.iter()
        .filter_map(|r| {
            let style = |s: Style| AssociatedValue::Style(s as i32);
            let value = match &r.kind {
                rich::RangeKind::Mention { aci } => AssociatedValue::MentionAci(uuid_of(aci)?.to_string()),
                rich::RangeKind::Bold => style(Style::Bold),
                rich::RangeKind::Italic => style(Style::Italic),
                rich::RangeKind::Spoiler => style(Style::Spoiler),
                rich::RangeKind::Strikethrough => style(Style::Strikethrough),
                rich::RangeKind::Monospace => style(Style::Monospace),
            };
            Some(BodyRange { start: Some(r.start), length: Some(r.length), associated_value: Some(value) })
        })
        .collect()
}

pub fn sticker_of(s: &data_message::Sticker) -> Option<Sticker> {
    Some(Sticker {
        pack: PackRef { pack_id: hex::encode(s.pack_id.as_ref()?), pack_key: hex::encode(s.pack_key.as_ref()?) },
        sticker_id: s.sticker_id?,
        emoji: s.emoji.clone().unwrap_or_default(),
    })
}

/// Map one received content to backend events. `sender` is the envelope
/// sender, `me` our own ACI, `client_ts` the envelope timestamp in ms.
pub fn map_content(me: &Aci, sender: Aci, client_ts: u64, body: &ContentBody) -> Vec<BackendEvent> {
    let mut out = vec![];
    match body {
        ContentBody::DataMessage(d) => out.extend(map_data(sender.clone(), client_ts, d, None, Some(&sender))),
        ContentBody::EditMessage(e) => {
            if let (Some(d), Some(target)) = (&e.data_message, e.target_sent_timestamp) {
                out.extend(map_data(sender.clone(), client_ts, d, Some(target), Some(&sender)));
            }
        }
        ContentBody::SynchronizeMessage(s) => {
            let reads: Vec<(Aci, u64)> = s
                .read
                .iter()
                .filter_map(|r| Some((aci_from(r.sender_aci.as_ref(), r.sender_aci_binary.as_ref())?, r.timestamp?)))
                .collect();
            if !reads.is_empty() {
                out.push(BackendEvent::ReadSync { reads });
            }
            // Our phone opened a view-once message.
            out.extend(crate::view_once::event_of(s));
            // Our phone made or changed a call link.
            out.extend(crate::call_link_sync::event_of(s));
            // Our phone viewed or played something (DESIGN.md, Viewed receipts).
            out.extend(crate::viewed::sync_event(s));
            // The phone's whole blocked list (people only; we don't block
            // groups).
            if let Some(SyncContent::Blocked(b)) = &s.content {
                let mut acis: BTreeSet<Aci> = b.acis.iter().filter_map(|a| aci_from(Some(a), None)).collect();
                acis.extend(b.acis_binary.iter().filter_map(|a| aci_from(None, Some(a))));
                out.push(BackendEvent::BlockedList { acis: acis.into_iter().collect() });
            }
            // How we answered a 1:1 message request on another device.
            // A report there (see DESIGN.md, Reporting) does what it does in
            // Signal's apps, less their chat event: BLOCK_AND_SPAM blocks,
            // and SPAM changes nothing we show. One naming a group changes
            // nothing either: we don't block groups, and a group left there
            // reaches us as the group's own change.
            if let Some(SyncContent::MessageRequestResponse(r)) = &s.content {
                use presage::proto::sync_message::message_request_response::Type;
                let answer = match r.r#type.and_then(|t| Type::try_from(t).ok()) {
                    Some(Type::Accept) => Some(RequestAnswer::Accept),
                    Some(Type::Delete) => Some(RequestAnswer::Delete),
                    Some(Type::Block | Type::BlockAndSpam) => Some(RequestAnswer::Block),
                    Some(Type::BlockAndDelete) => Some(RequestAnswer::BlockAndDelete),
                    Some(Type::Spam | Type::Unknown) | None => None,
                };
                if let (Some(peer), Some(answer)) = (aci_from(r.thread_aci.as_ref(), r.thread_aci_binary.as_ref()), answer) {
                    out.push(BackendEvent::RequestAnswered { peer, answer });
                }
            }
            // Our phone's call log: how a 1:1 call went.
            if let Some(SyncContent::CallEvent(e)) = &s.content {
                use presage::proto::sync_message::call_event::{Direction, Event, Type};
                let kind = e.r#type();
                let peer = e.conversation_id.as_ref().and_then(|c| uuid::Uuid::from_slice(c).ok()).map(|u| Aci(u.to_string()));
                let accepted = match e.event() {
                    Event::Accepted => Some(true),
                    Event::NotAccepted => Some(false),
                    _ => None,
                };
                if let (Some(peer), Some(id), Some(accepted), true) = (peer, e.call_id, accepted, matches!(kind, Type::AudioCall | Type::VideoCall)) {
                    if let Some(group) = dm_group(&peer) {
                        let update = CallUpdate::Logged { video: kind == Type::VideoCall, outgoing: e.direction() == Direction::Outgoing, accepted };
                        out.push(BackendEvent::Call { group, peer, at: e.timestamp.unwrap_or(client_ts), id, update });
                    }
                }
            }
            if let Some(SyncContent::Sent(sent)) = &s.content {
                // One of our stories, or who has one (DESIGN.md, Stories).
                out.extend(stories::sent_event(sent, client_ts));
                let ts = sent.timestamp.unwrap_or(client_ts);
                // To whom, for a 1:1 message sent from another device.
                let to = aci_from(sent.destination_service_id.as_ref(), sent.destination_service_id_binary.as_ref());
                if let Some(d) = &sent.message {
                    out.extend(map_data(me.clone(), ts, d, None, to.as_ref()));
                }
                if let Some(e) = &sent.edit_message {
                    if let (Some(d), Some(target)) = (&e.data_message, e.target_sent_timestamp) {
                        out.extend(map_data(me.clone(), ts, d, Some(target), to.as_ref()));
                    }
                }
            }
        }
        // Calls: we can't take them, but show them (and ring) like Signal
        // Desktop without a camera. Our own devices' are for the phone.
        ContentBody::CallMessage(c) if &sender != me => {
            use presage::proto::call_message::{hangup, offer};
            let Some(group) = dm_group(&sender) else { return out };
            let update = if let Some(o) = &c.offer {
                o.id.map(|id| (id, CallUpdate::Ringing { video: o.r#type() == offer::Type::OfferVideoCall }))
            } else if let Some(h) = &c.hangup {
                h.id.map(|id| (id, CallUpdate::Ended { accepted: h.r#type() == hangup::Type::HangupAccepted }))
            } else {
                c.busy.as_ref().and_then(|b| b.id).map(|id| (id, CallUpdate::Ended { accepted: false }))
            };
            if let Some((id, update)) = update {
                out.push(BackendEvent::Call { group, peer: sender, at: client_ts, id, update });
            }
        }
        // Someone's story (ours come as sent transcripts).
        ContentBody::StoryMessage(st) if &sender != me => out.extend(stories::story_event(sender, client_ts, st)),
        // Someone viewed or played messages of ours.
        ContentBody::ReceiptMessage(r) => out.extend(crate::viewed::receipt_event(me, &sender, r)),
        ContentBody::TypingMessage(t) => {
            let group = match &t.group_id {
                Some(g) => <[u8; 32]>::try_from(g.as_slice()).ok().map(GroupId),
                None => dm_group(&sender),
            };
            if let Some(group) = group {
                out.push(BackendEvent::Typing { group, author: sender, started: t.action() == typing_message::Action::Started });
            }
        }
        _ => {}
    }
    out
}

pub fn group_info(master_key: &[u8; 32], g: &Group) -> GroupInfo {
    let members: BTreeSet<Aci> = g.members.iter().map(|m| aci_of(m.aci.into())).collect();
    let admins: BTreeSet<Aci> =
        g.members.iter().filter(|m| m.role == Role::Administrator).map(|m| aci_of(m.aci.into())).collect();
    let pending: BTreeSet<Aci> = g.pending_members.iter().map(|p| aci_of(p.uuid)).collect();
    let requesting: BTreeSet<Aci> = g.requesting_members.iter().map(|r| aci_of(r.aci.into())).collect();
    let access = g.access_control.as_ref().map(|a| a.add_from_invite_link);
    let invite_link = matches!(access, Some(AccessRequired::Any | AccessRequired::Administrator))
        .then_some(())
        .filter(|_| !g.invite_link_password.is_empty())
        .map(|_| GroupLink {
            url: GroupInviteLink { master_key: *master_key, password: g.invite_link_password.clone() }.to_url(),
            approval: access == Some(AccessRequired::Administrator),
        });
    GroupInfo {
        group: group_ref_of(master_key),
        title: g.title.clone(),
        description: g.description.clone().unwrap_or_default(),
        members,
        admins,
        // Our presage keeps it (third_party/presage/SIGCORD-PATCH.md). A
        // group stored before it did reads as unknown, taken as off until
        // lib.rs has fetched it (stored_group.rs).
        announcement_only: g.announcements_only.unwrap_or(false),
        pending,
        requesting,
        invite_link,
        disappearing_timer: g.disappearing_messages_timer.as_ref().map(|t| t.duration).filter(|d| *d > 0),
        access: g.access_control.as_ref().map(access_of).unwrap_or_default(),
        avatar: g.avatar.clone(),
    }
}

/// Who may edit details and add people: Member (or Any) is everyone.
fn access_of(a: &presage::model::groups::AccessControl) -> GroupAccess {
    let who = |r: AccessRequired| if matches!(r, AccessRequired::Member | AccessRequired::Any) { WhoMay::Members } else { WhoMay::Admins };
    GroupAccess { details: who(a.attributes), members: who(a.members) }
}

pub fn contact_of(c: &presage::model::contacts::Contact) -> Contact {
    Contact {
        aci: aci_of(c.uuid),
        name: c.name.clone(),
        number: c.phone_number.as_ref().map(|p| p.format().mode(presage::libsignal_service::prelude::phonenumber::Mode::E164).to_string()),
    }
}

/// Best-effort content type from a file name.
pub fn mime_of(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/aac",
        "ogg" | "oga" => "audio/ogg",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// Content type of an image from its magic bytes (sticker uploads).
pub fn sniff_image(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "image/webp"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::proto::{EditMessage, GroupContextV2, SyncMessage, TypingMessage};

    fn mk() -> [u8; 32] {
        [7u8; 32]
    }
    fn ctx() -> Option<GroupContextV2> {
        Some(GroupContextV2 { master_key: Some(mk().to_vec()), revision: Some(3), group_change: None })
    }
    fn alice() -> Uuid {
        Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap()
    }
    fn me() -> Aci {
        Aci("99999999-2222-4333-8444-555555555555".into())
    }

    /// Signal's GIF flag makes a video loop silently in the chat (see
    /// DESIGN.md, Videos and GIFs); a plain video gets a poster.
    #[test]
    fn a_gif_sent_as_video_keeps_its_flag() {
        let p = |flags| AttachmentPointer { content_type: Some("video/mp4".into()), flags, width: Some(240), height: Some(240), ..Default::default() };
        let gif = attachment_of(&p(Some(attachment_pointer::Flags::Gif as u32)));
        assert!(gif.gif && !gif.voice);
        assert_eq!(guild_core::media::play_kind(&gif), Some(guild_core::media::Play::Gif));
        assert_eq!((gif.width, gif.height), (240, 240));
        let video = attachment_of(&p(None));
        assert!(!video.gif);
        assert_eq!(guild_core::media::play_kind(&video), Some(guild_core::media::Play::Video));
    }

    #[test]
    fn invite_links_and_join_requests_in_group_info() {
        use presage::model::groups::{AccessControl, RequestingMember};
        let bob = Uuid::parse_str("22222222-2222-4333-8444-555555555555").unwrap();
        let ac = |link| AccessControl {
            attributes: AccessRequired::Administrator,
            members: AccessRequired::Administrator,
            add_from_invite_link: link,
            member_label: AccessRequired::Member,
        };
        let group = |link, password: Vec<u8>| Group {
            title: "⚙ Night Owls".into(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(ac(link)),
            revision: 4,
            members: vec![],
            pending_members: vec![],
            requesting_members: vec![RequestingMember {
                aci: presage::libsignal_service::protocol::Aci::from(bob),
                profile_key: presage::libsignal_service::prelude::ProfileKey::create([7; 32]),
                timestamp: 0,
            }],
            invite_link_password: password,
            description: None,
            announcements_only: Some(false),
        };
        let info = group_info(&mk(), &group(AccessRequired::Administrator, vec![5; 16]));
        assert_eq!(info.requesting, [aci_of(bob)].into());
        assert!(info.pending.is_empty());
        let link = info.invite_link.unwrap();
        assert!(link.approval);
        let parsed = GroupInviteLink::parse(&link.url).unwrap();
        assert_eq!((parsed.master_key, parsed.password), (mk(), vec![5; 16]));
        assert!(!group_info(&mk(), &group(AccessRequired::Any, vec![5; 16])).invite_link.unwrap().approval);
        assert!(group_info(&mk(), &group(AccessRequired::Unsatisfiable, vec![5; 16])).invite_link.is_none());
        assert!(group_info(&mk(), &group(AccessRequired::Administrator, vec![])).invite_link.is_none());
        // Who may edit details and add people, and the photo's key.
        assert_eq!(info.access, GroupAccess { details: WhoMay::Admins, members: WhoMay::Admins });
        let mut open = group(AccessRequired::Any, vec![5; 16]);
        open.access_control.as_mut().unwrap().members = AccessRequired::Member;
        open.avatar = "groups/xyz".into();
        let info = group_info(&mk(), &open);
        assert_eq!((info.access.members, info.access.details, info.avatar.as_str()), (WhoMay::Members, WhoMay::Admins, "groups/xyz"));
    }

    #[test]
    fn blocks_and_message_requests_from_the_phone() {
        use presage::proto::sync_message::{message_request_response::Type, Blocked, MessageRequestResponse};
        let sync = |c: SyncContent| ContentBody::SynchronizeMessage(SyncMessage { content: Some(c), ..Default::default() });
        let a = aci_of(alice());
        let blocked = sync(SyncContent::Blocked(Blocked {
            acis: vec![alice().to_string(), "not an aci".into()],
            acis_binary: vec![alice().as_bytes().to_vec()],
            ..Default::default()
        }));
        assert_eq!(map_content(&me(), me(), 1, &blocked), vec![BackendEvent::BlockedList { acis: vec![a.clone()] }]);
        let answer = |t: Type| {
            map_content(&me(), me(), 1, &sync(SyncContent::MessageRequestResponse(MessageRequestResponse {
                thread_aci_binary: Some(alice().as_bytes().to_vec()),
                r#type: Some(t as i32),
                ..Default::default()
            })))
        };
        assert_eq!(answer(Type::Accept), vec![BackendEvent::RequestAnswered { peer: a.clone(), answer: RequestAnswer::Accept }]);
        assert_eq!(answer(Type::BlockAndSpam), vec![BackendEvent::RequestAnswered { peer: a.clone(), answer: RequestAnswer::Block }]);
        assert_eq!(answer(Type::Spam), vec![]);
        // A group's answer (Signal's own report in a group) changes nothing.
        for t in [Type::Spam, Type::BlockAndSpam, Type::Block, Type::Accept] {
            let group = sync(SyncContent::MessageRequestResponse(MessageRequestResponse { group_id: Some(vec![7; 32]), r#type: Some(t as i32), ..Default::default() }));
            assert_eq!(map_content(&me(), me(), 1, &group), vec![], "{t:?}");
        }
    }

    #[test]
    fn link_previews() {
        use presage::proto::Preview;
        let p = |url: &str| Preview { url: Some(url.into()), title: Some("T".into()), ..Default::default() };
        let d = DataMessage {
            body: Some("see https://a.example".into()),
            preview: vec![p("https://a.example"), p("")],
            group_v2: ctx(),
            timestamp: Some(1),
            ..Default::default()
        };
        let evs = map_content(&me(), aci_of(alice()), 1, &ContentBody::DataMessage(d));
        let Some(BackendEvent::Message { meta, .. }) = evs.first() else { panic!() };
        assert_eq!(meta.previews, vec![LinkPreview { url: "https://a.example".into(), title: "T".into(), ..Default::default() }]);
    }

    #[test]
    fn direct_messages() {
        use presage::proto::sync_message::Sent;
        let alice_dm = dm_group(&aci_of(alice())).unwrap();
        // From Alice to us: the chat is named after her.
        let d = DataMessage { body: Some("psst".into()), timestamp: Some(7), expire_timer: Some(60), ..Default::default() };
        let evs = map_content(&me(), aci_of(alice()), 7, &ContentBody::DataMessage(d));
        let Some(BackendEvent::Message { group, author, body, meta, .. }) = evs.first() else { panic!("{evs:?}") };
        assert_eq!((group, author, body.as_str(), meta.expire_timer), (&alice_dm, &aci_of(alice()), "psst", Some(60)));
        // We wrote to Alice from the phone: the same chat, written by us.
        let sent = SyncMessage {
            content: Some(SyncContent::Sent(Sent {
                destination_service_id: Some(alice().to_string()),
                timestamp: Some(8),
                message: Some(DataMessage { body: Some("hi back".into()), timestamp: Some(8), ..Default::default() }),
                ..Default::default()
            })),
            ..Default::default()
        };
        let evs = map_content(&me(), me(), 8, &ContentBody::SynchronizeMessage(sent));
        let Some(BackendEvent::Message { group, author, .. }) = evs.first() else { panic!("{evs:?}") };
        assert_eq!((group, author), (&alice_dm, &me()));
        // Typing with no group is typing in the 1:1 chat.
        let t = TypingMessage { timestamp: Some(9), action: Some(typing_message::Action::Started as i32), group_id: None };
        assert_eq!(
            map_content(&me(), aci_of(alice()), 9, &ContentBody::TypingMessage(t)),
            vec![BackendEvent::Typing { group: alice_dm, author: aci_of(alice()), started: true }]
        );
        // Alice turned the timer off.
        let flags = Some(data_message::Flags::ExpirationTimerUpdate as u32);
        let d = DataMessage { flags, expire_timer: Some(0), timestamp: Some(10), ..Default::default() };
        assert_eq!(
            map_content(&me(), aci_of(alice()), 10, &ContentBody::DataMessage(d)),
            vec![BackendEvent::DmTimer { group: alice_dm, author: aci_of(alice()), timer: None }]
        );
    }

    #[test]
    fn polls_pins_and_admin_deletes() {
        use presage::proto::data_message::{AdminDelete, PinMessage, PollCreate, PollTerminate, PollVote, UnpinMessage};
        let ev = |d: DataMessage| map_content(&me(), aci_of(alice()), 50, &ContentBody::DataMessage(DataMessage { group_v2: ctx(), timestamp: Some(50), ..d }));
        let target = MessageRef { group: group_id_of(&mk()), author: me(), sent_at: 9 };
        let bin = || Some(Uuid::parse_str(&me().0).unwrap().as_bytes().to_vec());
        let poll = ev(DataMessage {
            poll_create: Some(PollCreate { question: Some("Q?".into()), allow_multiple: Some(true), options: vec!["a".into(), "b".into()] }),
            ..Default::default()
        });
        let Some(BackendEvent::Message { meta, body, .. }) = poll.first() else { panic!("{poll:?}") };
        assert_eq!(body, "");
        assert_eq!(meta.poll, Some(PollSpec { question: "Q?".into(), options: vec!["a".into(), "b".into()], allow_multiple: true }));
        assert_eq!(
            ev(DataMessage {
                poll_vote: Some(PollVote { target_author_aci_binary: bin(), target_sent_timestamp: Some(9), option_indexes: vec![1], vote_count: Some(3) }),
                ..Default::default()
            }),
            vec![BackendEvent::PollVote { group: target.group, author: aci_of(alice()), target: target.clone(), options: vec![1], count: 3 }]
        );
        assert_eq!(
            ev(DataMessage { poll_terminate: Some(PollTerminate { target_sent_timestamp: Some(9) }), ..Default::default() }),
            vec![BackendEvent::PollEnd { group: target.group, author: aci_of(alice()), target_sent_at: 9 }]
        );
        assert_eq!(
            ev(DataMessage {
                pin_message: Some(PinMessage {
                    target_author_aci_binary: bin(),
                    target_sent_timestamp: Some(9),
                    pin_duration: Some(PinDuration::PinDurationSeconds(60)),
                }),
                ..Default::default()
            }),
            vec![BackendEvent::Pin { group: target.group, author: aci_of(alice()), target: target.clone(), pinned: true, until: Some(60_050) }]
        );
        assert_eq!(
            ev(DataMessage {
                unpin_message: Some(UnpinMessage { target_author_aci_binary: bin(), target_sent_timestamp: Some(9) }),
                ..Default::default()
            }),
            vec![BackendEvent::Pin { group: target.group, author: aci_of(alice()), target: target.clone(), pinned: false, until: None }]
        );
        assert_eq!(
            ev(DataMessage {
                admin_delete: Some(AdminDelete { target_author_aci_binary: bin(), target_sent_timestamp: Some(9) }),
                ..Default::default()
            }),
            vec![BackendEvent::AdminDelete { group: target.group, author: aci_of(alice()), target }]
        );
    }

    #[test]
    fn mentions_and_styles_both_ways() {
        let (body, ranges) = rich::compose(&format!("hi <@{}> **now** ||x||", alice()));
        let wire = body_ranges(&ranges);
        assert_eq!(wire[0].associated_value, Some(AssociatedValue::MentionAci(alice().to_string())));
        let d = DataMessage { body: Some(body.clone()), body_ranges: wire, group_v2: ctx(), timestamp: Some(5), ..Default::default() };
        let evs = map_content(&me(), aci_of(alice()), 5, &ContentBody::DataMessage(d));
        let Some(BackendEvent::Message { meta, body: b, .. }) = evs.first() else { panic!("{evs:?}") };
        assert_eq!((b, &meta.ranges), (&body, &ranges));
        // Binary mentions (newer clients) and unknown styles.
        let odd = vec![
            BodyRange { start: Some(0), length: Some(1), associated_value: Some(AssociatedValue::MentionAciBinary(alice().as_bytes().to_vec())) },
            BodyRange { start: Some(0), length: Some(1), associated_value: Some(AssociatedValue::Style(99)) },
            BodyRange { start: None, length: Some(1), associated_value: Some(AssociatedValue::Style(1)) },
        ];
        assert_eq!(ranges_of(&odd), vec![rich::BodyRange { start: 0, length: 1, kind: rich::RangeKind::Mention { aci: aci_of(alice()) } }]);
    }

    #[test]
    fn group_id_matches_zkgroup_derivation_and_is_stable() {
        let a = group_id_of(&mk());
        let b = group_id_of(&mk());
        assert_eq!(a, b);
        assert_ne!(a.0, mk());
    }

    #[test]
    fn text_message_with_quote_sticker_and_attachment() {
        let pointer = AttachmentPointer {
            content_type: Some("image/png".into()),
            file_name: Some("cat.png".into()),
            size: Some(1234),
            width: Some(10),
            height: Some(20),
            ..Default::default()
        };
        let d = DataMessage {
            body: Some("hello".into()),
            group_v2: ctx(),
            timestamp: Some(1000),
            quote: Some(data_message::Quote {
                id: Some(900),
                author_aci: Some(alice().to_string()),
                text: Some("earlier".into()),
                ..Default::default()
            }),
            sticker: Some(data_message::Sticker {
                pack_id: Some(vec![0xab; 16]),
                pack_key: Some(vec![0xcd; 32]),
                sticker_id: Some(4),
                emoji: Some("🦜".into()),
                data: None,
            }),
            attachments: vec![pointer.clone()],
            ..Default::default()
        };
        let ev = map_content(&me(), aci_of(alice()), 5, &ContentBody::DataMessage(d));
        assert_eq!(ev.len(), 1);
        let BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, .. } = &ev[0] else {
            panic!("{ev:?}")
        };
        assert_eq!(*group, group_id_of(&mk()));
        assert_eq!(author, &aci_of(alice()));
        assert_eq!(*sent_at, 1000);
        assert_eq!(body, "hello");
        assert_eq!(quote.as_ref().unwrap().sent_at, 900);
        assert_eq!(sticker.as_ref().unwrap().pack.pack_id, "ab".repeat(16));
        assert_eq!(attachments[0].file_name.as_deref(), Some("cat.png"));
        assert_eq!(pointer_from_id(&attachments[0].id).unwrap(), pointer);
        assert_eq!(*edit_of, None);
    }

    #[test]
    fn reactions_deletes_and_binary_acis() {
        let r = DataMessage {
            group_v2: ctx(),
            timestamp: Some(2000),
            reaction: Some(data_message::Reaction {
                emoji: Some("👍".into()),
                remove: Some(false),
                target_author_aci: None,
                target_author_aci_binary: Some(alice().as_bytes().to_vec()),
                target_sent_timestamp: Some(1000),
            }),
            ..Default::default()
        };
        let ev = map_content(&me(), me(), 0, &ContentBody::DataMessage(r));
        let BackendEvent::Reaction { target, emoji, remove, .. } = &ev[0] else { panic!() };
        assert_eq!(target.author, aci_of(alice()));
        assert_eq!(target.sent_at, 1000);
        assert_eq!(emoji, "👍");
        assert!(!remove);

        let del = DataMessage {
            group_v2: ctx(),
            delete: Some(data_message::Delete { target_sent_timestamp: Some(1000) }),
            ..Default::default()
        };
        let ev = map_content(&me(), aci_of(alice()), 0, &ContentBody::DataMessage(del));
        assert!(matches!(ev[0], BackendEvent::Delete { target_sent_at: 1000, .. }));
    }

    #[test]
    fn edits_sent_transcripts_typing_and_ignored_messages() {
        let inner = DataMessage { body: Some("fixed".into()), group_v2: ctx(), timestamp: Some(3000), ..Default::default() };
        let e = EditMessage { target_sent_timestamp: Some(1000), data_message: Some(inner.clone()) };
        let ev = map_content(&me(), aci_of(alice()), 0, &ContentBody::EditMessage(e));
        assert!(matches!(&ev[0], BackendEvent::Message { edit_of: Some(1000), body, .. } if body == "fixed"));

        // Sent from our phone: author is us.
        let sync = SyncMessage {
            content: Some(SyncContent::Sent(presage::proto::sync_message::Sent {
                timestamp: Some(3000),
                message: Some(inner),
                ..Default::default()
            })),
            ..Default::default()
        };
        let ev = map_content(&me(), me(), 0, &ContentBody::SynchronizeMessage(sync));
        assert!(matches!(&ev[0], BackendEvent::Message { author, .. } if author == &me()));

        let gid = group_id_of(&mk());
        let t = TypingMessage { timestamp: Some(1), action: Some(typing_message::Action::Started as i32), group_id: Some(gid.0.to_vec()) };
        let ev = map_content(&me(), aci_of(alice()), 0, &ContentBody::TypingMessage(t));
        assert!(matches!(&ev[0], BackendEvent::Typing { started: true, group, .. } if *group == gid));

        // An empty group update, or a group message with a broken group
        // context, produce nothing (the latter isn't a 1:1 message either).
        let broken = DataMessage {
            body: Some("hi".into()),
            group_v2: Some(GroupContextV2 { master_key: Some(vec![1, 2]), revision: None, group_change: None }),
            ..Default::default()
        };
        assert!(map_content(&me(), aci_of(alice()), 0, &ContentBody::DataMessage(broken)).is_empty());
        let update = DataMessage { group_v2: ctx(), ..Default::default() };
        assert!(map_content(&me(), aci_of(alice()), 0, &ContentBody::DataMessage(update)).is_empty());
    }

    #[test]
    fn calls() {
        use presage::proto::call_message::{hangup, offer, Hangup, Offer};
        use presage::proto::CallMessage;
        let call = |c: CallMessage| map_content(&me(), aci_of(alice()), 60, &ContentBody::CallMessage(c));
        let ring = call(CallMessage { offer: Some(Offer { id: Some(5), r#type: Some(offer::Type::OfferVideoCall as i32), ..Default::default() }), ..Default::default() });
        assert!(matches!(&ring[..], [BackendEvent::Call { id: 5, update: CallUpdate::Ringing { video: true }, .. }]), "{ring:?}");
        let end = call(CallMessage { hangup: Some(Hangup { id: Some(5), r#type: Some(hangup::Type::HangupAccepted as i32), ..Default::default() }), ..Default::default() });
        assert!(matches!(&end[..], [BackendEvent::Call { id: 5, update: CallUpdate::Ended { accepted: true }, .. }]), "{end:?}");
        // Our own devices' call messages are for the phone.
        let own = map_content(&me(), me(), 61, &ContentBody::CallMessage(CallMessage { offer: Some(Offer { id: Some(6), ..Default::default() }), ..Default::default() }));
        assert!(own.is_empty());
        assert_eq!(fnv64(b"era-1"), fnv64(b"era-1"));
        assert_ne!(fnv64(b"era-1"), fnv64(b"era-2"));
    }

    #[test]
    fn call_signals_round_trip() {
        let all = [
            CallSignal::Offer { id: 1, video: true, opaque: vec![1] },
            CallSignal::Offer { id: 2, video: false, opaque: vec![2] },
            CallSignal::Answer { id: 1, opaque: vec![3] },
            CallSignal::Ice { id: 1, candidates: vec![vec![4], vec![5]] },
            CallSignal::Busy { id: 1 },
            CallSignal::Hangup { id: 1, kind: HangupKind::Accepted, device: 3 },
            CallSignal::Hangup { id: 1, kind: HangupKind::NeedPermission, device: 0 },
            CallSignal::Opaque { data: vec![6, 7], urgent: true },
            CallSignal::Opaque { data: vec![8], urgent: false },
        ];
        for s in all {
            let back = call_signals(&aci_of(alice()), 2, 70, &call_message_of(&s, Some(5)));
            match &back[..] {
                [BackendEvent::CallSignal { device: 2, at: 70, to_device: Some(5), signal, .. }] => assert_eq!(signal, &s),
                other => panic!("{s:?} came back as {other:?}"),
            }
        }
    }

}

/// A call message's signaling, for a calling engine: from `sender`'s
/// device `device`.
pub fn call_signals(sender: &Aci, device: u32, at: u64, c: &presage::proto::CallMessage) -> Vec<BackendEvent> {
    use presage::proto::call_message::{hangup, offer, opaque};
    let mut signals = vec![];
    if let Some(o) = &c.offer {
        if let Some(id) = o.id {
            signals.push(CallSignal::Offer { id, video: o.r#type() == offer::Type::OfferVideoCall, opaque: o.opaque.clone().unwrap_or_default() });
        }
    }
    if let Some(a) = &c.answer {
        if let Some(id) = a.id {
            signals.push(CallSignal::Answer { id, opaque: a.opaque.clone().unwrap_or_default() });
        }
    }
    // Candidates come several to a message, by call.
    let mut ice: Vec<(u64, Vec<Vec<u8>>)> = vec![];
    for u in &c.ice_update {
        let (Some(id), Some(o)) = (u.id, &u.opaque) else { continue };
        match ice.iter_mut().find(|(i, _)| *i == id) {
            Some((_, list)) => list.push(o.clone()),
            None => ice.push((id, vec![o.clone()])),
        }
    }
    signals.extend(ice.into_iter().map(|(id, candidates)| CallSignal::Ice { id, candidates }));
    if let Some(id) = c.busy.as_ref().and_then(|b| b.id) {
        signals.push(CallSignal::Busy { id });
    }
    if let Some(h) = &c.hangup {
        if let Some(id) = h.id {
            let kind = match h.r#type() {
                hangup::Type::HangupNormal => HangupKind::Normal,
                hangup::Type::HangupAccepted => HangupKind::Accepted,
                hangup::Type::HangupDeclined => HangupKind::Declined,
                hangup::Type::HangupBusy => HangupKind::Busy,
                hangup::Type::HangupNeedPermission => HangupKind::NeedPermission,
            };
            signals.push(CallSignal::Hangup { id, kind, device: h.device_id.unwrap_or(0) });
        }
    }
    if let Some(data) = c.opaque.as_ref().and_then(|o| o.data.clone()) {
        let urgent = c.opaque.as_ref().is_some_and(|o| o.urgency() == opaque::Urgency::HandleImmediately);
        signals.push(CallSignal::Opaque { data, urgent });
    }
    signals
        .into_iter()
        .map(|signal| BackendEvent::CallSignal { peer: sender.clone(), device, at, to_device: c.destination_device_id, signal })
        .collect()
}

/// The call message carrying `signal` (for `to_device` only, if given).
pub fn call_message_of(signal: &CallSignal, to_device: Option<u32>) -> presage::proto::CallMessage {
    use presage::proto::call_message::{hangup, offer, opaque, Answer, Busy, Hangup, IceUpdate, Offer, Opaque};
    let mut c = presage::proto::CallMessage { destination_device_id: to_device, ..Default::default() };
    match signal.clone() {
        CallSignal::Offer { id, video, opaque } => {
            let t = if video { offer::Type::OfferVideoCall } else { offer::Type::OfferAudioCall };
            c.offer = Some(Offer { id: Some(id), r#type: Some(t as i32), opaque: Some(opaque) });
        }
        CallSignal::Answer { id, opaque } => c.answer = Some(Answer { id: Some(id), opaque: Some(opaque) }),
        CallSignal::Ice { id, candidates } => {
            c.ice_update = candidates.into_iter().map(|o| IceUpdate { id: Some(id), opaque: Some(o) }).collect();
        }
        CallSignal::Busy { id } => c.busy = Some(Busy { id: Some(id) }),
        CallSignal::Hangup { id, kind, device } => {
            let t = match kind {
                HangupKind::Normal => hangup::Type::HangupNormal,
                HangupKind::Accepted => hangup::Type::HangupAccepted,
                HangupKind::Declined => hangup::Type::HangupDeclined,
                HangupKind::Busy => hangup::Type::HangupBusy,
                HangupKind::NeedPermission => hangup::Type::HangupNeedPermission,
            };
            c.hangup = Some(Hangup { id: Some(id), r#type: Some(t as i32), device_id: Some(device) });
        }
        CallSignal::Opaque { data, urgent } => {
            let u = if urgent { opaque::Urgency::HandleImmediately } else { opaque::Urgency::Droppable };
            c.opaque = Some(Opaque { data: Some(data), urgency: Some(u as i32) });
        }
    }
    c
}

/// FNV-1a: a stable 64-bit hash (a group call's era id → its call id).
fn fnv64(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x100000001b3))
}
