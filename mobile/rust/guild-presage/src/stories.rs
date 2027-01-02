//! Stories on Signal, sent from here (see DESIGN.md, Stories, and
//! guild_core::stories). Received ones are mapped in `mapping/stories.rs`.
//!
//! presage receives stories but can't send one: Signal's server takes a
//! story only flagged as one, which libsignal-service-rs's sender never
//! sets. So this posts them as Signal's apps' one-to-one path does
//! (Signal-Server's `MessagesAnonymous.SendStory`): to each person, sealed
//! sender (a story's envelope carries no sender), not urgent, with no
//! access key (the server checks none for a story). It encrypts as
//! libsignal-service-rs does for one person (`create_encrypted_messages`:
//! each device we have a session with, plus device 1, sessions made from
//! fetched prekeys; the server's list of missing, extra and stale devices
//! fixes them and goes again, a stale one's session archived as Signal's
//! apps do: retry.rs, `devices_changed`). Then our other devices get the
//! sent transcript (`Sent.storyMessage` with `storyMessageRecipients`), as
//! Signal Desktop sends it. Each copy is kept in the send log, marked as a
//! story, so a device that can't read it is sent it again the same way.
//!
//! A list story's delete for everyone goes the same way, as Desktop's
//! `sendDeleteStoryForEveryone`: a delete to each person, flagged as a
//! story, then a recipient update naming no list for anyone. A group
//! story's is an ordinary group delete. Viewing someone's story sends the
//! viewed sync and, with story view receipts on, a VIEWED receipt.
//!
//! Every step logs counts and timings only: never a story, a name or an id.

use crate::{mapping, other, Mgr, Reply, State};
use guild_core::tr;
use guild_core::backend::{Attachment, BResult, BackendError, LinkPreview};
use guild_core::ids::{Aci, GroupId};
use guild_core::stories::{Audience, Background, OutgoingBody, OutgoingStory, TextStory, MY_STORY};
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::grpc::proto::chat::common::{EcPreKey, EcSignedPreKey, KemSignedPreKey};
use presage::libsignal_service::grpc::proto::chat::keys::{get_pre_keys_response, keys_client::KeysClient, AccountPreKeyBundles, DevicePreKeyBundle, GetPreKeysRequest};
use presage::libsignal_service::grpc::proto::chat::messages::{
    individual_recipient_message_bundle::Message as DeviceMessage, messages_anonymous_client::MessagesAnonymousClient, send_message_response, IndividualRecipientMessageBundle, SendMessageType,
    SendStoryMessageRequest,
};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::prelude::{ProtobufMessage, SessionStoreExt, Uuid};
use presage::libsignal_service::protocol::{
    kem, process_prekey_bundle, sealed_sender_encrypt, DeviceId, IdentityKey, IdentityKeyStore, PreKeyBundle, ProtocolAddress, PublicKey, SenderCertificate, ServiceId, SessionStore,
    SessionUsabilityRequirements,
};
use presage::libsignal_service::push_service::HttpAuthOverride;
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::sender::AttachmentSpec;
use presage::proto::sync_message::{sent::StoryMessageRecipient, Content as SyncContent, Sent};
use presage::proto::{data_message, story_message, text_attachment, DataMessage, GroupContextV2, Preview, StoryMessage, SyncMessage, TextAttachment};
use presage::store::{ContentsStore, StateStore, Store};
use std::collections::BTreeSet;
use std::time::SystemTime;

/// What the presage thread is asked about stories.
pub(crate) enum StoryCmd {
    Viewed(Aci, u64, bool, Reply<()>),
    Post(Box<OutgoingStory>, Reply<Option<Attachment>>),
    Delete(u64, Option<GroupId>, Vec<Aci>, Reply<()>),
}

pub(crate) async fn handle(m: Mgr, st: &State, cmd: StoryCmd) {
    match cmd {
        StoryCmd::Viewed(author, sent_at, receipts, r) => {
            let _ = r.send(viewed(m, author, sent_at, receipts).await);
        }
        StoryCmd::Post(story, r) => {
            let _ = r.send(post(m, st, *story).await);
        }
        StoryCmd::Delete(sent_at, group, to, r) => {
            let _ = r.send(delete(m, st, sent_at, group, to).await);
        }
    }
}

// ------------------------------------------------------------- the wire

/// A text story as Signal's `TextAttachment`: a gradient carries its two
/// ends too, for older apps (Signal Desktop's `TextStoryCreator` does).
pub(crate) fn text_attachment(t: &TextStory) -> TextAttachment {
    let background = match &t.background {
        Background::Color { color } => text_attachment::Background::Color(*color),
        Background::Gradient { colors, positions, angle } => text_attachment::Background::Gradient(text_attachment::Gradient {
            start_color: colors.first().copied(),
            end_color: colors.last().copied(),
            angle: Some(*angle),
            colors: colors.clone(),
            positions: positions.clone(),
        }),
    };
    TextAttachment {
        text: (!t.text.is_empty()).then(|| t.text.clone()),
        text_style: Some(t.style.wire()),
        text_foreground_color: t.color,
        text_background_color: t.text_background,
        preview: t.preview.as_ref().map(preview),
        background: Some(background),
    }
}

/// A link card without its picture (we don't fetch pages for a story).
fn preview(p: &LinkPreview) -> Preview {
    Preview {
        url: Some(p.url.clone()),
        title: (!p.title.is_empty()).then(|| p.title.clone()),
        description: (!p.description.is_empty()).then(|| p.description.clone()),
        ..Default::default()
    }
}

/// The `StoryMessage` itself: our profile key (so people who don't have
/// it yet can show our name), the group for a group story, the story, and
/// whether replies are on.
pub(crate) fn story_message(profile_key: [u8; 32], group: Option<GroupContextV2>, attachment: story_message::Attachment, allows_replies: bool) -> StoryMessage {
    StoryMessage { profile_key: Some(profile_key.to_vec()), group, attachment: Some(attachment), allows_replies: Some(allows_replies), body_ranges: vec![] }
}

fn recipient(u: &Uuid, lists: &[String], can_reply: bool) -> StoryMessageRecipient {
    StoryMessageRecipient {
        destination_service_id: None,
        distribution_list_ids: lists.to_vec(),
        is_allowed_to_reply: Some(can_reply),
        // Signal's apps now send the binary form only.
        destination_service_id_binary: Some(ServiceId::Aci((*u).into()).service_id_binary()),
    }
}

/// Our other devices' copy of a story we posted (Signal's sent transcript):
/// a list story names us as its destination and each person with their
/// list; a group story names no destination, and its people no list.
pub(crate) fn transcript(me: Uuid, sent_at: u64, story: StoryMessage, list: Option<&str>, to: &[Uuid], can_reply: bool) -> SyncMessage {
    let lists: Vec<String> = list.map(|l| vec![l.to_string()]).unwrap_or_default();
    let dest = list.map(|_| ServiceId::Aci(me.into()).service_id_binary());
    SyncMessage {
        content: Some(SyncContent::Sent(Sent {
            timestamp: Some(sent_at),
            destination_service_id_binary: dest,
            story_message: Some(story),
            story_message_recipients: to.iter().map(|u| recipient(u, &lists, can_reply)).collect(),
            is_recipient_update: Some(false),
            ..Default::default()
        })),
        ..Default::default()
    }
}

/// After a list story's delete for everyone: each person it went to, with
/// no list left (Signal Desktop's recipient update; then our devices drop
/// it).
pub(crate) fn delete_transcript(me: Uuid, sent_at: u64, to: &[Uuid]) -> SyncMessage {
    SyncMessage {
        content: Some(SyncContent::Sent(Sent {
            timestamp: Some(sent_at),
            destination_service_id_binary: Some(ServiceId::Aci(me.into()).service_id_binary()),
            story_message_recipients: to.iter().map(|u| recipient(u, &[], false)).collect(),
            is_recipient_update: Some(true),
            ..Default::default()
        })),
        ..Default::default()
    }
}

/// A reply or reaction to a story (Signal's `StoryContext`, and no quote);
/// a reaction is Signal's reaction naming the story, with no text.
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) fn reply_context(dm: &mut DataMessage, to: &guild_core::backend::StoryReplyTo) -> BResult<()> {
    let author = mapping::uuid_of(&to.author).ok_or_else(|| other("bad story author"))?;
    dm.story_context = Some(data_message::StoryContext {
        author_aci: None,
        sent_timestamp: Some(to.sent_at),
        author_aci_binary: Some(ServiceId::Aci(author.into()).service_id_binary()),
    });
    dm.quote = None;
    if let Some(emoji) = &to.emoji {
        dm.body = None;
        dm.body_ranges.clear();
        dm.reaction = Some(data_message::Reaction {
            emoji: Some(emoji.clone()),
            remove: Some(false),
            target_author_aci: None,
            target_author_aci_binary: Some(ServiceId::Aci(author.into()).service_id_binary()),
            target_sent_timestamp: Some(to.sent_at),
        });
    }
    Ok(())
}

/// Signal's padding before encryption (libsignal-service-rs's
/// `add_padding`): to a multiple of 160 bytes, after a 0x80.
pub(crate) fn pad(version: u32, content: &[u8]) -> Vec<u8> {
    if version <= 2 {
        return content.to_vec();
    }
    let parts = (content.len() + 1).div_ceil(160);
    let mut out = vec![0u8; parts * 160];
    out[..content.len()].copy_from_slice(content);
    out[content.len()] = 0x80;
    out
}

/// The server's prekeys for a person's devices, as libsignal takes them.
pub(crate) fn bundles(b: AccountPreKeyBundles) -> BResult<Vec<PreKeyBundle>> {
    let identity = IdentityKey::decode(&b.identity_key).map_err(other)?;
    let mut devices: Vec<(u32, DevicePreKeyBundle)> = b.device_pre_keys.into_iter().collect();
    devices.sort_by_key(|(id, _)| *id);
    devices.into_iter().map(|(id, d)| bundle(id, d, identity)).collect()
}

// Not translated: ours, or Signal's, and nothing a person can mend.
fn bundle(device: u32, b: DevicePreKeyBundle, identity: IdentityKey) -> BResult<PreKeyBundle> {
    let bad = || other("a prekey bundle we can't read");
    let EcSignedPreKey { key_id, public_key, signature } = b.ec_signed_pre_key.ok_or_else(bad)?;
    let KemSignedPreKey { key_id: kem_id, public_key: kem_key, signature: kem_signature } = b.kem_one_time_pre_key.ok_or_else(bad)?;
    let one_time = match b.ec_one_time_pre_key {
        Some(EcPreKey { key_id, public_key }) => Some((u32::try_from(key_id).map_err(|_| bad())?.into(), PublicKey::deserialize(&public_key).map_err(other)?)),
        None => None,
    };
    PreKeyBundle::new(
        b.registration_id,
        DeviceId::try_from(device).map_err(other)?,
        one_time,
        u32::try_from(key_id).map_err(|_| bad())?.into(),
        PublicKey::deserialize(&public_key).map_err(other)?,
        signature,
        u32::try_from(kem_id).map_err(|_| bad())?.into(),
        kem::PublicKey::deserialize(&kem_key).map_err(other)?,
        kem_signature,
        identity,
    )
    .map_err(other)
}

/// One device's sealed-sender copy, for an existing usable session; None
/// when we need a (new) session first.
pub(crate) async fn seal<S: SessionStore + IdentityKeyStore + Clone>(store: &S, to: &ProtocolAddress, cert: &SenderCertificate, content: &[u8]) -> BResult<Option<DeviceMessage>> {
    let Some(record) = store.load_session(to).await.map_err(other)? else { return Ok(None) };
    if !record.has_usable_sender_chain(SystemTime::now(), SessionUsabilityRequirements::NotStale).unwrap_or(false) {
        return Ok(None);
    }
    let padded = pad(record.session_version().map_err(other)?, content);
    let registration_id = record.remote_registration_id().map_err(other)?;
    let payload = sealed_sender_encrypt(to, cert, &padded, &mut store.clone(), &mut store.clone(), SystemTime::now(), &mut rand::rng()).await.map_err(other)?;
    Ok(Some(DeviceMessage { registration_id, payload, r#type: SendMessageType::UnidentifiedSender as i32 }))
}

// ------------------------------------------------- Signal's settings

/// Stories' settings on Signal's account record: "Turn off stories",
/// story view receipts (unset follows read receipts), read receipts.
pub(crate) fn account(org: &mut guild_core::chats::ChatOrganisation, a: &presage::proto::AccountRecord) {
    use presage::proto::OptionalBool;
    org.stories_off = a.stories_disabled;
    org.story_view_receipts = match a.story_view_receipts_enabled() {
        OptionalBool::Enabled => Some(true),
        OptionalBool::Disabled => Some(false),
        _ => None,
    };
    org.read_receipts = Some(a.read_receipts);
}

/// A story distribution list record (My Story, or a custom list); none
/// if deleted. Members are ACIs; a block list's are those left out.
pub(crate) fn list(l: &presage::proto::StoryDistributionListRecord) -> Option<guild_core::chats::StoryList> {
    let id = Uuid::from_slice(&l.identifier).ok()?.to_string();
    // Signal Desktop ignores a deletion of My Story.
    if l.deleted_at_timestamp != 0 && id != MY_STORY {
        return None;
    }
    let mut members: Vec<Aci> = l.recipient_service_ids_binary.iter().filter_map(|b| mapping::aci_from(None, Some(b))).collect();
    members.extend(l.recipient_service_ids.iter().filter_map(|s| mapping::aci_from(Some(s), None)));
    members.sort();
    members.dedup();
    Some(guild_core::chats::StoryList { id, name: l.name.clone(), members, block_list: l.is_block_list, allows_replies: l.allows_replies })
}

// --------------------------------------------------------- the sending

/// What sending stories needs, made once for a post.
struct Sender<S> {
    me: Uuid,
    device: DeviceId,
    cert: SenderCertificate,
    grpc: GrpcChannels,
    store: S,
}

const DEVICE_1: u8 = 1;

impl<S: SessionStore + IdentityKeyStore + SessionStoreExt + Clone> Sender<S> {
    /// Story copies for each of a person's devices we know of, making a
    /// session first where we have none.
    // Not translated: for the log: one person not reached.
    async fn bundle(&mut self, to: &ServiceId, content: &[u8], ts: u64) -> BResult<IndividualRecipientMessageBundle> {
        let mut devices: BTreeSet<DeviceId> = self.store.get_usable_sub_devices(to).await.map_err(other)?.into_iter().collect();
        devices.insert(DeviceId::new(DEVICE_1).map_err(other)?);
        let mut messages = std::collections::HashMap::new();
        for d in devices {
            let addr = ProtocolAddress::new(to.service_id_string(), d);
            let msg = match seal(&self.store, &addr, &self.cert, content).await? {
                Some(m) => m,
                None => {
                    self.new_session(to, d).await?;
                    seal(&self.store, &addr, &self.cert, content).await?.ok_or_else(|| other("no session after fetching prekeys"))?
                }
            };
            messages.insert(u32::from(u8::from(d)), msg);
        }
        Ok(IndividualRecipientMessageBundle { timestamp: ts, messages })
    }

    /// Fetch a person's prekeys (all devices for device 1, as
    /// libsignal-service-rs asks) and start sessions with them.
    // Not translated: for the log: one person not reached.
    async fn new_session(&mut self, to: &ServiceId, device: DeviceId) -> BResult<()> {
        let device_id = (u8::from(device) != DEVICE_1).then(|| u32::from(u8::from(device)));
        let resp = KeysClient::new(self.grpc.authenticated().map_err(other)?)
            .get_pre_keys(GetPreKeysRequest { target_identifier: Some((*to).into()), device_id })
            .await
            .map_err(other)?
            .into_inner();
        let found = match resp.response {
            Some(get_pre_keys_response::Response::PreKeys(b)) => bundles(b)?,
            Some(get_pre_keys_response::Response::TargetNotFound(_)) => return Err(BackendError::NotFound("no such account".into())),
            None => return Err(other("an empty prekeys answer")),
        };
        let me = ProtocolAddress::new(ServiceId::Aci(self.me.into()).service_id_string(), self.device);
        for b in found {
            let addr = ProtocolAddress::new(to.service_id_string(), b.device_id().map_err(other)?);
            process_prekey_bundle(&addr, &me, &mut self.store.clone(), &mut self.store.clone(), &b, SystemTime::now(), &mut rand::rng()).await.map_err(other)?;
        }
        Ok(())
    }

    /// Send `body` to one person as a story (sealed sender, no access
    /// key), fixing our idea of their devices as the server says.
    async fn send(&mut self, to: Uuid, body: &ContentBody, ts: u64, urgent: bool) -> BResult<()> {
        // Sealing for each device reads and writes our sessions with them.
        let _turn = crate::session_lock::hold().await;
        tokio::time::timeout(crate::session_lock::SEND_LIMIT, self.send_locked(to, body, ts, urgent))
            .await
            // Not translated: for the log: one person not reached.
            .map_err(|_| other("the story send took too long"))?
    }

    // Not translated: for the log: one person not reached.
    async fn send_locked(&mut self, to: Uuid, body: &ContentBody, ts: u64, urgent: bool) -> BResult<()> {
        use send_message_response::Response;
        let dest = ServiceId::Aci(to.into());
        let content = body.clone().into_proto().encode_to_vec();
        for _ in 0..4 {
            let messages = self.bundle(&dest, &content, ts).await?;
            let mut devices: Vec<u32> = messages.messages.keys().copied().collect();
            devices.sort_unstable();
            let resp = MessagesAnonymousClient::new(self.grpc.unauthenticated())
                .send_story(SendStoryMessageRequest { destination: Some(dest.into()), urgent, messages: Some(messages) })
                .await
                .map_err(other)?
                .into_inner();
            match resp.response {
                Some(Response::Success(())) => {
                    let at = guild_core::ids::now_ms();
                    crate::send_log::record(crate::send_log::Entry { at, ts, to: vec![(to, devices)], content, urgent, story: true });
                    return Ok(());
                }
                Some(Response::MismatchedDevices(md)) => {
                    tracing::debug!(missing = md.missing_devices.len(), extra = md.extra_devices.len(), stale = md.stale_devices.len(), "story: devices changed");
                    crate::retry::devices_changed(&mut self.store, &dest, md.extra_devices.iter().chain(&md.stale_devices)).await?;
                    for d in md.missing_devices.iter().chain(&md.stale_devices) {
                        let d = u8::try_from(*d).map_err(other).and_then(|d| DeviceId::new(d).map_err(other))?;
                        self.new_session(&dest, d).await?;
                    }
                }
                Some(Response::DestinationNotFound(_)) => return Err(BackendError::NotFound("no such account".into())),
                Some(Response::FailedUnidentifiedAuthorization(_)) => return Err(BackendError::Forbidden("the server refused the story".into())),
                None => return Err(other("an empty answer to a story")),
            }
        }
        Err(other("their devices kept changing"))
    }
}

/// Our sender certificate (presage keeps one; fetched if it has none or
/// it's nearly out of date), without our number in it.
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) async fn certificate(m: &Mgr) -> BResult<SenderCertificate> {
    let fresh = |c: &SenderCertificate| c.expiration().is_ok_and(|e| e.epoch_millis() > guild_core::ids::now_ms() + 10 * 60_000);
    if let Ok(Some(c)) = m.store().sender_certificate().await {
        if fresh(&c) {
            return Ok(c);
        }
    }
    let push = crate::admin::identified_push(m)?;
    let resp = push
        .request(reqwest::Method::GET, Endpoint::service("/v1/certificate/delivery?includeE164=false"), HttpAuthOverride::NoOverride)
        .map_err(crate::admin::service_err)?
        .send()
        .await
        .map_err(other)?;
    let body = crate::admin::checked_bytes(resp).await?;
    let a: serde_json::Value = serde_json::from_slice(&body).map_err(other)?;
    let b64 = a.get("certificate").and_then(|c| c.as_str()).ok_or_else(|| other("no certificate in the answer"))?;
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(other)?;
    let c = SenderCertificate::deserialize(&bytes).map_err(other)?;
    let _ = m.store().save_sender_certificate(&c).await;
    Ok(c)
}

// Not translated: ours, or Signal's, and nothing a person can mend.
async fn sender(m: &Mgr) -> BResult<Sender<<presage_store_sqlite::SqliteStore as Store>::AciStore>> {
    let reg = m.registration_data();
    let cfg = reg.signal_servers.into();
    let auth = crate::admin::credentials(m)?.authorization();
    let grpc = GrpcChannels::new(&cfg, auth.as_ref(), crate::admin::USER_AGENT).map_err(other)?;
    let device = reg.device_id.and_then(|d| u8::try_from(d).ok()).and_then(|d| DeviceId::new(d).ok()).ok_or_else(|| other("no device id"))?;
    Ok(Sender { me: reg.service_ids.aci, device, cert: certificate(m).await?, grpc, store: m.store().aci_protocol_store() })
}

/// Post a story to its audience, then tell our other devices.
async fn post(mut m: Mgr, st: &State, story: OutgoingStory) -> BResult<Option<Attachment>> {
    let _going = crate::group_send::message_going();
    let me = m.registration_data().service_ids.aci;
    let (attachment, file) = match &story.body {
        OutgoingBody::Text(t) => (story_message::Attachment::TextAttachment(text_attachment(t)), None),
        OutgoingBody::File { path, caption, content_type } => {
            let bytes = guild_core::at_rest::read(path).map_err(other)?;
            let (width, height) = guild_core::outbox::image_size(path).unzip();
            let spec = AttachmentSpec {
                content_type: content_type.clone(),
                length: bytes.len(),
                file_name: None,
                preview: None,
                voice_note: None,
                borderless: None,
                width,
                height,
                caption: (!caption.is_empty()).then(|| caption.clone()),
                blur_hash: None,
            };
            let len = bytes.len() as u64;
            let p = crate::cdn::within(crate::cdn::limit(Some(len)), crate::upload::put(&m, spec, bytes)).await?;
            let a = mapping::attachment_of(&p);
            (story_message::Attachment::FileAttachment(p), Some(a))
        }
    };
    let (group, to, list): (Option<GroupContextV2>, Vec<Uuid>, Option<&str>) = match &story.audience {
        Audience::Group { group } => {
            let mk = crate::master_key(&m, st, group).await?;
            let members = m.store().group(mk).await.map_err(other)?.map(|g| g.members).unwrap_or_default();
            let to = members.iter().map(|mem| Uuid::from(mem.aci)).filter(|u| *u != me).collect();
            (Some(GroupContextV2 { master_key: Some(mk.to_vec()), revision: Some(crate::revision(&m, mk).await), group_change: None }), to, None)
        }
        Audience::List { id, recipients } => (None, recipients.iter().filter_map(mapping::uuid_of).filter(|u| *u != me).collect(), Some(id.as_str())),
    };
    let msg = story_message(m.registration_data().profile_key().get_bytes(), group, attachment, story.allows_replies);
    let mut s = sender(&m).await?;
    let body = ContentBody::StoryMessage(msg.clone());
    let started = std::time::Instant::now();
    let mut sent = vec![];
    for u in &to {
        match s.send(*u, &body, story.sent_at, false).await {
            Ok(()) => sent.push(*u),
            Err(e) => tracing::info!("story: one person not reached: {}", crate::group_send::plain(&e.to_string())),
        }
    }
    tracing::info!(to = to.len(), reached = sent.len(), ms = started.elapsed().as_millis() as u64, list = list == Some(MY_STORY), "story posted");
    if sent.is_empty() && !to.is_empty() {
        return Err(other(tr!("the story reached no one")));
    }
    let sync = transcript(me, story.sent_at, msg, list, &sent, story.allows_replies);
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..sync };
    if let Err(e) = crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, story.sent_at).await {
        tracing::info!("story: our other devices weren't told: {}", crate::group_send::plain(&e.to_string()));
    }
    Ok(file)
}

/// Delete one of ours for everyone (see the module's comment).
async fn delete(mut m: Mgr, st: &State, sent_at: u64, group: Option<GroupId>, to: Vec<Aci>) -> BResult<()> {
    let dm = DataMessage { delete: Some(data_message::Delete { target_sent_timestamp: Some(sent_at) }), ..Default::default() };
    if let Some(g) = group {
        return crate::send_data(m, st, g, dm).await.map(|_| ());
    }
    let _going = crate::group_send::message_going();
    let me = m.registration_data().service_ids.aci;
    let ts = guild_core::ids::now_ms();
    let dm = DataMessage { timestamp: Some(ts), ..dm };
    let people: Vec<Uuid> = to.iter().filter_map(mapping::uuid_of).filter(|u| *u != me).collect();
    let mut s = sender(&m).await?;
    let body = ContentBody::DataMessage(dm);
    let mut reached = 0;
    for u in &people {
        match s.send(*u, &body, ts, true).await {
            Ok(()) => reached += 1,
            Err(e) => tracing::info!("story delete: one person not reached: {}", crate::group_send::plain(&e.to_string())),
        }
    }
    tracing::info!(to = people.len(), reached, "story deleted for everyone");
    let sync = delete_transcript(me, sent_at, &people);
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..sync };
    if let Err(e) = crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, ts).await {
        tracing::info!("story delete: our other devices weren't told: {}", crate::group_send::plain(&e.to_string()));
    }
    Ok(())
}

/// We viewed someone's story here: the viewed sync, and a VIEWED receipt
/// if both the app and presage's copy of Signal's settings say so.
async fn viewed(mut m: Mgr, author: Aci, sent_at: u64, receipts: bool) -> BResult<()> {
    let me = m.registration_data().service_ids.aci;
    let Some(u) = mapping::uuid_of(&author) else { return Ok(()) };
    let r = guild_core::ids::MessageRef { group: GroupId([0; 32]), author, sent_at };
    let sync = crate::viewed::sync_of(std::slice::from_ref(&r));
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..sync };
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, guild_core::ids::now_ms()).await.map_err(other)?;
    if receipts && m.settings().story_view_receipts() && u != me {
        for (to, receipt) in crate::viewed::receipts_of(&me, &[r]) {
            if let Err(e) = crate::session_lock::send(&mut m, ServiceId::Aci(to.into()), receipt, guild_core::ids::now_ms()).await {
                tracing::debug!("could not send a story's viewed receipt: {e}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Who a story went to, by list.
    fn sent_of(sync: &SyncMessage) -> &Sent {
        match &sync.content {
            Some(SyncContent::Sent(s)) => s,
            _ => panic!("a sent transcript"),
        }
    }

    fn lists_of(sync: &SyncMessage) -> BTreeMap<Vec<u8>, Vec<String>> {
        std::iter::once(sent_of(sync)).flat_map(|s| &s.story_message_recipients).map(|r| (r.destination_service_id_binary.clone().unwrap_or_default(), r.distribution_list_ids.clone())).collect()
    }

    use guild_core::backend::{BackendEvent, StoryReplyTo};
    use guild_core::stories::{backgrounds, StoryBody, StoryContent, TextStyle};
    use presage::libsignal_service::protocol::{
        sealed_sender_decrypt, GenericSignedPreKey, IdentityKeyPair, InMemSignalProtocolStore, KeyPair, KyberPreKeyRecord, KyberPreKeyStore, PreKeyRecord, PreKeyStore, ServerCertificate, SignedPreKeyRecord,
        SignedPreKeyStore, Timestamp,
    };

    const ME: &str = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
    const ADA: &str = "5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";
    const BO: &str = "6e2f1d3f-4b5c-4d6e-9f0a-1b2c3d4e5f60";

    fn u(s: &str) -> Uuid {
        Uuid::parse_str(s).unwrap()
    }

    fn text() -> TextStory {
        TextStory { text: "2am build party".into(), style: TextStyle::Script, color: Some(0xFF00_0000), background: backgrounds()[6].clone(), ..Default::default() }
    }

    #[test]
    fn a_text_story_is_signals_story_message_and_reads_back() {
        let msg = story_message([7; 32], None, story_message::Attachment::TextAttachment(text_attachment(&text())), true);
        let bytes = ContentBody::StoryMessage(msg.clone()).into_proto().encode_to_vec();
        // Content.storyMessage is field 9.
        assert_eq!(bytes[0], 9 << 3 | 2);
        let back = match presage::proto::Content::decode(bytes.as_slice()).unwrap().content {
            Some(presage::proto::content::Content::StoryMessage(m)) => m,
            other => panic!("{other:?}"),
        };
        assert_eq!(back, msg);
        assert_eq!(back.profile_key.as_deref(), Some(&[7u8; 32][..]));
        let t = match &back.attachment {
            Some(story_message::Attachment::TextAttachment(t)) => t.clone(),
            _ => panic!("a text attachment"),
        };
        assert_eq!(t.text_style, Some(4), "SCRIPT");
        let Some(text_attachment::Background::Gradient(g)) = &t.background else { panic!("a gradient") };
        assert_eq!((g.angle, g.colors.len(), g.start_color, g.end_color), (Some(180), 4, g.colors.first().copied(), g.colors.last().copied()));
        // What we send is what we'd show had it come to us.
        let ev = mapping::stories::story_event(Aci::new(ADA), 5, &back).unwrap();
        let BackendEvent::Story { story: StoryContent { body: StoryBody::Text(shown), allows_replies }, group: None, .. } = ev else { panic!("{ev:?}") };
        assert!(allows_replies);
        assert_eq!(shown, text());
    }

    #[test]
    fn the_transcript_names_each_person_and_their_list() {
        let msg = story_message([7; 32], None, story_message::Attachment::TextAttachment(text_attachment(&text())), true);
        let sync = transcript(u(ME), 42, msg.clone(), Some(MY_STORY), &[u(ADA), u(BO)], true);
        let sent = sent_of(&sync);
        assert_eq!((sent.timestamp, sent.is_recipient_update), (Some(42), Some(false)));
        assert_eq!(sent.destination_service_id_binary.as_deref(), Some(&u(ME).as_bytes()[..]), "a list story's destination is us");
        assert!(sent.message.is_none());
        let lists = lists_of(&sync);
        assert_eq!(lists.get(&u(ADA).as_bytes().to_vec()), Some(&vec![MY_STORY.to_string()]));
        assert!(sent.story_message_recipients.iter().all(|r| r.is_allowed_to_reply == Some(true) && r.destination_service_id.is_none()));
        // SyncMessage.sent is field 1; Sent.storyMessage 8, recipients 9.
        let bytes = sync.encode_to_vec();
        assert_eq!(bytes[0], 1 << 3 | 2);
        let inner = sent.encode_to_vec();
        assert!(inner.windows(1).any(|w| w[0] == 8 << 3 | 2) && inner.windows(1).any(|w| w[0] == 9 << 3 | 2));
        // Our other devices read it as ours, with who has it.
        let ev = mapping::stories::sent_event(sent, 0).unwrap();
        let BackendEvent::StorySent { sent_at: 42, group: None, recipients, .. } = ev else { panic!("{ev:?}") };
        assert_eq!(recipients.len(), 2);
        assert_eq!(recipients[0].lists, [MY_STORY]);

        // A group story: no destination, no lists.
        let g = GroupContextV2 { master_key: Some(vec![3; 32]), revision: Some(2), group_change: None };
        let gmsg = story_message([7; 32], Some(g), story_message::Attachment::TextAttachment(text_attachment(&text())), true);
        let gsync = transcript(u(ME), 43, gmsg, None, &[u(ADA)], true);
        let gs = sent_of(&gsync);
        assert!(gs.destination_service_id_binary.is_none());
        assert!(gs.story_message_recipients[0].distribution_list_ids.is_empty());
        let BackendEvent::StorySent { group: Some(_), .. } = mapping::stories::sent_event(gs, 0).unwrap() else { panic!("a group story") };
    }

    #[test]
    fn a_delete_for_everyone_leaves_no_list_for_anyone() {
        let sync = delete_transcript(u(ME), 42, &[u(ADA), u(BO)]);
        let sent = sent_of(&sync);
        assert_eq!((sent.timestamp, sent.is_recipient_update), (Some(42), Some(true)));
        assert!(sent.story_message.is_none());
        assert!(lists_of(&sync).values().all(|l| l.is_empty()));
        let ev = mapping::stories::sent_event(sent, 0).unwrap();
        assert_eq!(ev, BackendEvent::StoryRecipients { sent_at: 42, recipients: ev_recipients(&ev) });
        assert!(ev_recipients(&ev).iter().all(|r| r.lists.is_empty()));
    }

    fn ev_recipients(ev: &BackendEvent) -> Vec<guild_core::stories::StoryRecipient> {
        match ev {
            BackendEvent::StoryRecipients { recipients, .. } => recipients.clone(),
            _ => panic!("{ev:?}"),
        }
    }

    #[test]
    fn replies_and_reactions_name_the_story_and_quote_nothing() {
        let mut dm = DataMessage { body: Some("count me in".into()), ..Default::default() };
        reply_context(&mut dm, &StoryReplyTo { author: Aci::new(ADA), sent_at: 40, emoji: None }).unwrap();
        let ctx = dm.story_context.clone().unwrap();
        assert_eq!((ctx.sent_timestamp, ctx.author_aci_binary.as_deref()), (Some(40), Some(&u(ADA).as_bytes()[..])));
        assert!(dm.quote.is_none() && dm.reaction.is_none());
        assert_eq!(dm.body.as_deref(), Some("count me in"));
        // DataMessage.storyContext is field 21.
        assert!(dm.encode_to_vec().windows(2).any(|w| w == [(21 << 3 | 2) as u8 | 0x80, 1]));
        // Read back as Signal's apps' would be.
        let ev = mapping::map_content(&Aci::new(ME), Aci::new(BO), 41, &ContentBody::DataMessage(dm.clone()));
        let special = ev.iter().find_map(|e| match e {
            BackendEvent::Message { meta, .. } => meta.special.clone(),
            _ => None,
        });
        assert_eq!(special, Some(guild_core::special::Special::StoryReply { author: Some(Aci::new(ADA)), sent_at: Some(40) }));

        let mut react = DataMessage { body: Some("x".into()), ..Default::default() };
        reply_context(&mut react, &StoryReplyTo { author: Aci::new(ADA), sent_at: 40, emoji: Some("❤️".into()) }).unwrap();
        assert!(react.body.is_none());
        let r = react.reaction.unwrap();
        assert_eq!((r.emoji.as_deref(), r.target_sent_timestamp, r.remove), (Some("❤️"), Some(40), Some(false)));
    }

    #[test]
    fn signals_story_settings_and_lists_are_read_from_storage() {
        use presage::proto::storage_record::Record;
        use presage::proto::{AccountRecord, ContactRecord, OptionalBool, StorageRecord, StoryDistributionListRecord};
        let rec = |r: Record| StorageRecord { record: Some(r) };
        let account = AccountRecord { stories_disabled: true, story_view_receipts_enabled: OptionalBool::Disabled as i32, read_receipts: true, ..Default::default() };
        let ada = ContactRecord { aci: ADA.into(), hide_story: true, ..Default::default() };
        let my_story = StoryDistributionListRecord {
            identifier: Uuid::nil().as_bytes().to_vec(),
            is_block_list: true,
            allows_replies: true,
            recipient_service_ids_binary: vec![u(BO).as_bytes().to_vec()],
            // Desktop ignores a deleted My Story.
            deleted_at_timestamp: 5,
            ..Default::default()
        };
        let gone = StoryDistributionListRecord { identifier: u(ADA).as_bytes().to_vec(), name: "Close friends".into(), deleted_at_timestamp: 5, ..Default::default() };
        let close = StoryDistributionListRecord { identifier: u(BO).as_bytes().to_vec(), name: "Owls".into(), recipient_service_ids: vec![ADA.into()], ..Default::default() };
        let org = crate::chats::organise(&Aci::new(ME), [Record::Account(account), Record::Contact(ada), Record::StoryDistributionList(my_story), Record::StoryDistributionList(gone), Record::StoryDistributionList(close)].map(rec));
        assert!(org.stories_off);
        assert_eq!((org.story_view_receipts, org.read_receipts), (Some(false), Some(true)));
        assert_eq!(org.hidden_stories, [guild_core::ids::dm_group(&Aci::new(ADA)).unwrap()]);
        assert_eq!(org.story_lists.len(), 2);
        let mine = &org.story_lists[0];
        assert_eq!((mine.id.as_str(), mine.block_list, mine.members.clone()), (MY_STORY, true, vec![Aci::new(BO)]));
        assert_eq!((org.story_lists[1].name.as_str(), org.story_lists[1].members.clone()), ("Owls", vec![Aci::new(ADA)]));
    }

    #[test]
    fn padding_is_signals() {
        assert_eq!(pad(2, b"abc"), b"abc");
        let p = pad(3, b"abc");
        assert_eq!(p.len(), 160);
        assert_eq!(&p[..4], b"abc\x80");
        assert!(p[4..].iter().all(|b| *b == 0));
        assert_eq!(pad(3, &[1; 159]).len(), 160);
        assert_eq!(pad(3, &[1; 160]).len(), 320);
    }

    /// A story sealed for Ada's device opens there, with our certificate,
    /// and unpads to the story: the whole path but the server.
    #[tokio::test]
    async fn sealed_for_a_device_it_opens_there() {
        let mut rng = rand::rng();
        let trust_root = KeyPair::generate(&mut rng);
        let server_key = KeyPair::generate(&mut rng);
        let server_cert = ServerCertificate::new(1, server_key.public_key, &trust_root.private_key, &mut rng).unwrap();
        let mine = IdentityKeyPair::generate(&mut rng);
        let theirs = IdentityKeyPair::generate(&mut rng);
        let mut my_store = InMemSignalProtocolStore::new(mine, 11).unwrap();
        let mut ada_store = InMemSignalProtocolStore::new(theirs, 22).unwrap();
        let device = DeviceId::new(1).unwrap();
        let cert = SenderCertificate::new(
            ME.into(),
            None,
            *mine.public_key(),
            device,
            Timestamp::from_epoch_millis(guild_core::ids::now_ms() + 3_600_000),
            server_cert,
            &server_key.private_key,
            &mut rng,
        )
        .unwrap();

        // Ada's prekeys, as the server would hand them out.
        let (pre, signed, kyber) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng), kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng));
        let signed_sig = theirs.private_key().calculate_signature(&signed.public_key.serialize(), &mut rng).unwrap();
        let kyber_sig = theirs.private_key().calculate_signature(&kyber.public_key.serialize(), &mut rng).unwrap();
        let now = Timestamp::from_epoch_millis(guild_core::ids::now_ms());
        ada_store.save_pre_key(1.into(), &PreKeyRecord::new(1.into(), &pre)).await.unwrap();
        ada_store.save_signed_pre_key(2.into(), &SignedPreKeyRecord::new(2.into(), now, &signed, &signed_sig)).await.unwrap();
        ada_store.save_kyber_pre_key(3.into(), &KyberPreKeyRecord::new(3.into(), now, &kyber, &kyber_sig)).await.unwrap();
        let answer = AccountPreKeyBundles {
            identity_key: theirs.identity_key().serialize().to_vec(),
            device_pre_keys: [(
                1,
                DevicePreKeyBundle {
                    ec_signed_pre_key: Some(EcSignedPreKey { key_id: 2, public_key: signed.public_key.serialize().to_vec(), signature: signed_sig.to_vec() }),
                    ec_one_time_pre_key: Some(EcPreKey { key_id: 1, public_key: pre.public_key.serialize().to_vec() }),
                    kem_one_time_pre_key: Some(KemSignedPreKey { key_id: 3, public_key: kyber.public_key.serialize().to_vec(), signature: kyber_sig.to_vec() }),
                    registration_id: 22,
                },
            )]
            .into(),
            ..Default::default()
        };
        let found = bundles(answer).unwrap();
        assert_eq!(found.len(), 1);
        let ada = ProtocolAddress::new(ServiceId::Aci(u(ADA).into()).service_id_string(), device);
        let me = ProtocolAddress::new(ServiceId::Aci(u(ME).into()).service_id_string(), device);
        assert!(seal(&my_store, &ada, &cert, b"x").await.unwrap().is_none(), "no session yet");
        // (The in-memory store copies on clone; presage's shares its database.)
        process_prekey_bundle(&ada, &me, &mut my_store.session_store, &mut my_store.identity_store, &found[0], SystemTime::now(), &mut rng).await.unwrap();

        let msg = story_message([7; 32], None, story_message::Attachment::TextAttachment(text_attachment(&text())), true);
        let content = ContentBody::StoryMessage(msg.clone()).into_proto().encode_to_vec();
        let sealed = seal(&my_store, &ada, &cert, &content).await.unwrap().expect("a session");
        assert_eq!((sealed.registration_id, sealed.r#type), (22, SendMessageType::UnidentifiedSender as i32));

        let opened = sealed_sender_decrypt(
            &sealed.payload,
            &trust_root.public_key,
            Timestamp::from_epoch_millis(guild_core::ids::now_ms()),
            None,
            ServiceId::Aci(u(ADA).into()).service_id_string(),
            device,
            &mut ada_store.identity_store,
            &mut ada_store.session_store,
            &mut ada_store.pre_key_store,
            &ada_store.signed_pre_key_store,
            &mut ada_store.kyber_pre_key_store,
        )
        .await
        .unwrap();
        assert_eq!(opened.sender_uuid, ME);
        let body = &opened.message;
        let end = body.iter().rposition(|b| *b == 0x80).unwrap();
        let back = presage::proto::Content::decode(&body[..end]).unwrap();
        assert_eq!(back.content, Some(presage::proto::content::Content::StoryMessage(msg)));
    }
}
