//! Retry receipts: asking for a message again, and sending one again when
//! asked (see DESIGN.md, Broken sessions and retry receipts).
//!
//! When a device can't decrypt a message, Signal's apps send the sender a
//! DecryptionErrorMessage naming the message's timestamp, the ratchet key
//! it came on, and the device it came from (sent to all of the sender's
//! devices; each answers only for itself). The sender archives its session
//! with the asking device if that key is the session's own, so the next
//! message starts a new one, and sends the message again from its send log
//! (send_log.rs), or a NullMessage to start the new session when it no
//! longer has it. presage does neither: it turns a request into
//! `Received::DecryptionError` without the device or timestamp, and asks
//! nobody when it can't decrypt. tap.rs reads what it drops from its log
//! lines.
//!
//! Only the one device's session is archived (archived states still
//! decrypt what's in flight; deleting them is what lost messages before),
//! never another device's. We post these ourselves, as stories.rs does:
//! presage's send would bump a resent message's timer version, and
//! libsignal-service deletes a session it finds archived. A message has to
//! go to every device of the person (the server refuses it otherwise), so
//! a resend reaches their other devices too, as Signal's own does; those
//! drop it as a duplicate. What went to our other devices goes again as a
//! sync, and a story (or a story's delete) only by the story endpoint, as
//! Signal Desktop's `onRetryRequest` sends it.

use crate::session_lock;
use crate::stories;
use crate::tap::Seen;
use crate::{other, Mgr};
use async_trait::async_trait;
use guild_core::backend::{BResult, BackendError, Carry};
use guild_core::ids::now_ms;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::grpc::proto::chat::keys::{get_pre_keys_response, keys_client::KeysClient, GetPreKeysRequest};
use presage::libsignal_service::grpc::proto::chat::messages::{
    individual_recipient_message_bundle::Message as DeviceMessage, messages_anonymous_client::MessagesAnonymousClient, messages_client::MessagesClient,
    send_message_authenticated_sender_response, send_message_response, send_sealed_sender_message_request::Authorization, IndividualRecipientMessageBundle,
    MismatchedDevices, SendAuthenticatedSenderMessageRequest, SendMessageType, SendSealedSenderMessageRequest, SendStoryMessageRequest, SendSyncMessageRequest,
};
use presage::libsignal_service::grpc::GrpcChannels;
use presage::libsignal_service::prelude::{ProtobufMessage, SessionStoreExt, Uuid};
use presage::libsignal_service::protocol::{
    message_encrypt, process_prekey_bundle, CiphertextMessage, DecryptionErrorMessage, DeviceId, IdentityKeyStore, PlaintextContent, PreKeyBundle,
    ProtocolAddress, PublicKey, SenderCertificate, ServiceId, SessionStore,
};
use presage::proto::NullMessage;
use presage::store::{ContentsStore, Store};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::SystemTime;

/// Archive a device's session (and so start a new one) at most this often.
const ARCHIVE_EVERY: u64 = 60_000;
/// The same message is sent again, or asked for again, at most this often.
const SAME_EVERY: u64 = 10 * 60_000;
/// At most this many resends to, or requests of, one device in that time.
const CAP: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Key {
    Archive(Uuid, u32),
    Resend(Uuid, u32, u64),
    Ask(Uuid, u32, u64),
}

/// Rate limits, per person's device.
#[derive(Clone, Default)]
pub(crate) struct Limits(Rc<RefCell<LimitState>>);

#[derive(Default)]
struct LimitState {
    last: HashMap<Key, u64>,
    recent: HashMap<(Uuid, u32, bool), Vec<u64>>,
}

impl Limits {
    /// Whether `key` may go now (not within `every` of the last time).
    fn once(&self, key: Key, every: u64, now: u64) -> bool {
        let mut s = self.0.borrow_mut();
        if s.last.len() > 1000 {
            s.last.retain(|_, at| *at + SAME_EVERY > now);
        }
        match s.last.get(&key) {
            Some(at) if *at + every > now => false,
            _ => {
                s.last.insert(key, now);
                true
            }
        }
    }

    /// Whether one more resend (or request) to this device is under the cap.
    fn under_cap(&self, who: Uuid, device: u32, asking: bool, now: u64) -> bool {
        let mut s = self.0.borrow_mut();
        let times = s.recent.entry((who, device, asking)).or_default();
        times.retain(|at| *at + SAME_EVERY > now);
        if times.len() >= CAP {
            return false;
        }
        times.push(now);
        true
    }
}

/// What came of a request or a failure (for the log and the tests).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Done {
    Ignored(&'static str),
    /// Sent again from the send log.
    Resent { archived: bool },
    /// Not in the log: a NullMessage on the new session.
    Null,
    /// Asked them to send it again.
    Asked { archived: bool },
    /// Nothing to send (and nothing archived).
    Nothing,
}

/// How a post is authorised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// Sealed sender, with their access key.
    Sealed(Vec<u8>),
    Identified,
    /// To our own other devices.
    Sync,
    /// By the story endpoint: sealed, with no access key.
    Story,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Posted {
    Done,
    Mismatched { missing: Vec<u32>, extra: Vec<u32>, stale: Vec<u32> },
    /// The access key was refused.
    Refused,
}

/// The network, as answering needs it.
#[async_trait(?Send)]
pub(crate) trait Wire {
    /// The prekeys of one device.
    async fn prekeys(&mut self, to: &ServiceId, device: u32) -> BResult<PreKeyBundle>;
    /// Our sender certificate and their access key, if we can seal to them.
    async fn access(&mut self, to: &ServiceId) -> Option<(SenderCertificate, Vec<u8>)>;
    /// Our sender certificate (a story needs no access key).
    async fn certificate(&mut self) -> Option<SenderCertificate>;
    async fn post(&mut self, to: &ServiceId, ts: u64, carry: Carry, messages: HashMap<u32, DeviceMessage>, how: How) -> BResult<Posted>;
}

/// What answering works with: who we are, our sessions, the network.
pub(crate) struct Ctx<S, W> {
    pub me: Uuid,
    pub device: u32,
    pub store: S,
    pub wire: W,
}

enum Payload<'a> {
    /// A Content, encrypted for each device.
    Content(&'a [u8]),
    /// A PlaintextContent (a retry request), as it is.
    Plain(&'a [u8]),
}

fn address(to: &ServiceId, device: u32) -> BResult<ProtocolAddress> {
    let d = u8::try_from(device).ok().and_then(|d| DeviceId::new(d).ok()).ok_or_else(|| other("a device id out of range"))?;
    Ok(ProtocolAddress::new(to.service_id_string(), d))
}

/// Archive one device's session, if it has a current one.
async fn archive_session<S: SessionStore>(store: &mut S, to: &ServiceId, device: u32) -> BResult<bool> {
    let addr = address(to, device)?;
    let Some(mut record) = store.load_session(&addr).await.map_err(other)? else { return Ok(false) };
    if record.session_version().is_err() {
        return Ok(false);
    }
    record.archive_current_state().map_err(other)?;
    store.store_session(&addr, &record).await.map_err(other)?;
    Ok(true)
}

/// The server says some of a person's devices are gone (`extra`) or were
/// registered again (`stale`); see DESIGN.md, Broken sessions and retry
/// receipts. A stale device's session is archived, as Signal's apps do:
/// its old states still decrypt what that device sent before. A gone
/// device's is deleted, as libsignal-service does. Signal's apps archive
/// that one too, but they never send to a device with no current session;
/// presage's sender would (it lists every device with a session record),
/// delete the record it can't encrypt with, fetch prekeys for a device
/// that no longer exists, and fail the whole send.
pub(crate) async fn devices_changed<S: SessionStore + SessionStoreExt>(store: &mut S, to: &ServiceId, extra: &[u32], stale: &[u32]) -> BResult<()> {
    for d in extra {
        if let Ok(a) = address(to, *d) {
            let _ = store.delete_session(&a).await;
        }
    }
    for d in stale {
        archive_session(store, to, *d).await?;
    }
    Ok(())
}

impl<S: SessionStore + IdentityKeyStore + SessionStoreExt + Clone, W: Wire> Ctx<S, W> {
    fn my_address(&self) -> BResult<ProtocolAddress> {
        address(&ServiceId::Aci(self.me.into()), self.device)
    }

    /// Their devices we know of: device 1 and every one we've a session with.
    async fn devices(&self, to: &ServiceId) -> BResult<BTreeSet<u32>> {
        let mut d: BTreeSet<u32> = self.store.get_sub_device_sessions(to).await.map_err(other)?.into_iter().map(u32::from).collect();
        d.insert(1);
        Ok(d)
    }

    /// Archive one device's session, if it has a current one.
    async fn archive(&mut self, to: &ServiceId, device: u32) -> BResult<bool> {
        archive_session(&mut self.store, to, device).await
    }

    /// A new session with one device, from its prekeys (keeping what's archived).
    async fn fresh(&mut self, to: &ServiceId, device: u32) -> BResult<()> {
        let b = self.wire.prekeys(to, device).await?;
        let (addr, me) = (address(to, device)?, self.my_address()?);
        process_prekey_bundle(&addr, &me, &mut self.store.clone(), &mut self.store.clone(), &b, SystemTime::now(), &mut rand::rng()).await.map_err(other)
    }

    async fn ratchet_matches(&self, to: &ServiceId, device: u32, key: &PublicKey) -> bool {
        let Ok(addr) = address(to, device) else { return false };
        matches!(self.store.load_session(&addr).await, Ok(Some(r)) if r.current_ratchet_key_matches(key).unwrap_or(false))
    }

    /// One device's copy.
    async fn copy_for(&mut self, to: &ServiceId, device: u32, payload: &Payload<'_>, cert: Option<&SenderCertificate>) -> BResult<DeviceMessage> {
        let addr = address(to, device)?;
        let record = self.store.load_session(&addr).await.map_err(other)?;
        let usable = |r: &Option<presage::libsignal_service::protocol::SessionRecord>| {
            r.as_ref().is_some_and(|r| r.has_usable_sender_chain(SystemTime::now(), presage::libsignal_service::protocol::SessionUsabilityRequirements::NotStale).unwrap_or(false))
        };
        match payload {
            Payload::Plain(bytes) => {
                let registration_id = match record.as_ref().and_then(|r| r.remote_registration_id().ok()) {
                    Some(id) => id,
                    None => self.wire.prekeys(to, device).await?.registration_id().map_err(other)?,
                };
                Ok(DeviceMessage { registration_id, payload: bytes.to_vec(), r#type: SendMessageType::PlaintextContent as i32 })
            }
            Payload::Content(bytes) => {
                if !usable(&record) {
                    self.fresh(to, device).await?;
                }
                if let Some(cert) = cert {
                    return stories::seal(&self.store, &addr, cert, bytes).await?.ok_or_else(|| other("no session after fetching prekeys"));
                }
                let record = self.store.load_session(&addr).await.map_err(other)?.ok_or_else(|| other("no session after fetching prekeys"))?;
                let padded = stories::pad(record.session_version().map_err(other)?, bytes);
                let registration_id = record.remote_registration_id().map_err(other)?;
                let me = self.my_address()?;
                let ct = message_encrypt(&padded, &addr, &me, &mut self.store.clone(), &mut self.store.clone(), SystemTime::now(), &mut rand::rng()).await.map_err(other)?;
                let r#type = match ct {
                    CiphertextMessage::PreKeySignalMessage(_) => SendMessageType::PrekeyMessage,
                    _ => SendMessageType::DoubleRatchet,
                };
                Ok(DeviceMessage { registration_id, payload: ct.serialize().to_vec(), r#type: r#type as i32 })
            }
        }
    }

    /// Send to every device of `who`, fixing our idea of their devices as
    /// the server says (as libsignal-service does). A story goes only by
    /// the story endpoint, sealed with no access key.
    async fn deliver(&mut self, who: Uuid, payload: Payload<'_>, ts: u64, carry: Carry, story: bool) -> BResult<()> {
        let to = ServiceId::Aci(who.into());
        let to_self = who == self.me;
        let story = story && !to_self && matches!(payload, Payload::Content(_));
        let mut sealed = match payload {
            Payload::Content(_) if story => Some((self.wire.certificate().await.ok_or_else(|| other("no sender certificate for a story"))?, vec![])),
            Payload::Content(_) if !to_self => self.wire.access(&to).await,
            _ => None,
        };
        let mut also: BTreeSet<u32> = BTreeSet::new();
        for _ in 0..4 {
            let mut devices = self.devices(&to).await?;
            devices.extend(&also);
            if to_self {
                devices.remove(&self.device);
            }
            let mut messages = HashMap::new();
            for d in devices {
                let m = self.copy_for(&to, d, &payload, sealed.as_ref().map(|(c, _)| c)).await?;
                messages.insert(d, m);
            }
            let how = match &sealed {
                _ if to_self => How::Sync,
                _ if story => How::Story,
                Some((_, key)) => How::Sealed(key.clone()),
                None => How::Identified,
            };
            match self.wire.post(&to, ts, carry, messages, how).await? {
                Posted::Done => return Ok(()),
                Posted::Refused if sealed.is_some() && !story => sealed = None,
                Posted::Refused => return Err(BackendError::Forbidden("the server refused the message".into())),
                Posted::Mismatched { missing, extra, stale } => {
                    tracing::debug!(missing = missing.len(), extra = extra.len(), stale = stale.len(), "retry: their devices changed");
                    // A re-registered device's session is started again.
                    devices_changed(&mut self.store, &to, &extra, &stale).await?;
                    for d in extra {
                        also.remove(&d);
                    }
                    also.extend(stale);
                    also.extend(missing);
                }
            }
        }
        Err(other("their devices kept changing"))
    }

    /// They couldn't decrypt one of ours and ask for it again.
    pub async fn answer(&mut self, limits: &Limits, from: &ServiceId, seen: &Seen, now: u64) -> BResult<Done> {
        let Some(req) = &seen.retry else { return Ok(Done::Ignored("not a request")) };
        // Every device of ours gets the request; it's for the one that sent the message.
        if req.device_id != Some(self.device) {
            return Ok(Done::Ignored("for another of our devices"));
        }
        let Some(ts) = req.timestamp else { return Ok(Done::Ignored("no timestamp")) };
        let ServiceId::Aci(aci) = from else { return Ok(Done::Ignored("not from an account id")) };
        let who = Uuid::from(*aci);
        let key = match &req.ratchet_key {
            Some(k) => Some(PublicKey::deserialize(k).map_err(other)?),
            None => None,
        };
        // Which of their devices asks: the envelope says, unless it was
        // sealed; then the one whose session has that ratchet key.
        let mut device = seen.source_device.filter(|d| *d > 0);
        if let (None, Some(k)) = (device, &key) {
            for d in self.devices(from).await? {
                if self.ratchet_matches(from, d, k).await {
                    device = Some(d);
                    break;
                }
            }
        }
        // Archive only if the message came on our current session (an
        // older one's request says nothing about this one).
        let mut archived = false;
        if let Some(d) = device {
            let ours = match &key {
                Some(k) => self.ratchet_matches(from, d, k).await,
                None => true,
            };
            if ours && limits.once(Key::Archive(who, d), ARCHIVE_EVERY, now) {
                archived = self.archive(from, d).await?;
            }
        }
        let d = device.unwrap_or(0);
        if let Some(e) = crate::send_log::find(ts, who, device) {
            if !limits.once(Key::Resend(who, d, ts), SAME_EVERY, now) || !limits.under_cap(who, d, false, now) {
                return Ok(Done::Ignored("sent again lately"));
            }
            self.deliver(who, Payload::Content(&e.content), e.ts, if e.urgent { Carry::Urgent } else { Carry::Quiet }, e.story).await?;
            return Ok(Done::Resent { archived });
        }
        if archived {
            let null = ContentBody::NullMessage(NullMessage { padding: Some(rand::random::<[u8; 16]>().to_vec()) });
            self.deliver(who, Payload::Content(&null.into_proto().encode_to_vec()), now, Carry::Quiet, false).await?;
            return Ok(Done::Null);
        }
        Ok(Done::Nothing)
    }

    /// We couldn't decrypt one of theirs: ask its device for it again, and
    /// start a new session with that device.
    pub async fn ask(&mut self, limits: &Limits, seen: &Seen, now: u64) -> BResult<Done> {
        if seen.duplicate() {
            return Ok(Done::Ignored("a duplicate"));
        }
        let Some((name, device)) = &seen.failed_from else { return Ok(Done::Ignored("sender unknown")) };
        let Some(from @ ServiceId::Aci(aci)) = ServiceId::parse_from_service_id_string(name) else { return Ok(Done::Ignored("not from an account id")) };
        let (who, device) = (Uuid::from(aci), *device);
        if who == self.me && device == self.device {
            return Ok(Done::Ignored("from ourselves"));
        }
        let Some(ts) = seen.sent_at else { return Ok(Done::Ignored("no timestamp")) };
        if !limits.once(Key::Ask(who, device, ts), SAME_EVERY, now) || !limits.under_cap(who, device, true, now) {
            return Ok(Done::Ignored("asked lately"));
        }
        let proto = presage::proto::DecryptionErrorMessage { ratchet_key: seen.ratchet_key.clone(), timestamp: Some(ts), device_id: Some(device) };
        let dem = DecryptionErrorMessage::try_from(&proto.encode_to_vec()[..]).map_err(other)?;
        let plain = PlaintextContent::from(dem);
        self.deliver(who, Payload::Plain(plain.serialized()), now, Carry::Urgent, false).await?;
        let mut archived = false;
        if limits.once(Key::Archive(who, device), ARCHIVE_EVERY, now) && self.archive(&from, device).await? {
            archived = true;
            // Start the new session now, with a NullMessage (made from the
            // device's prekeys, so libsignal-service won't delete the
            // archived state to make its own). Their next message comes on
            // it even if their app can't tell which session our request
            // meant: without libsignal's failure line we can't name the
            // ratchet key.
            let null = ContentBody::NullMessage(NullMessage { padding: Some(rand::random::<[u8; 16]>().to_vec()) });
            if let Err(e) = self.deliver(who, Payload::Content(&null.into_proto().encode_to_vec()), now, Carry::Quiet, false).await {
                tracing::debug!(device, "retry: no new session yet: {e}");
            }
        }
        Ok(Done::Asked { archived })
    }
}

// ------------------------------------------------------- over the network

pub(crate) struct Grpc {
    m: Mgr,
    grpc: GrpcChannels,
    cert: Option<SenderCertificate>,
}

fn mismatched(md: MismatchedDevices) -> Posted {
    Posted::Mismatched { missing: md.missing_devices, extra: md.extra_devices, stale: md.stale_devices }
}

#[async_trait(?Send)]
impl Wire for Grpc {
    async fn prekeys(&mut self, to: &ServiceId, device: u32) -> BResult<PreKeyBundle> {
        let resp = KeysClient::new(self.grpc.authenticated().map_err(other)?)
            .get_pre_keys(GetPreKeysRequest { target_identifier: Some((*to).into()), device_id: Some(device) })
            .await
            .map_err(other)?
            .into_inner();
        let found = match resp.response {
            Some(get_pre_keys_response::Response::PreKeys(b)) => stories::bundles(b)?,
            Some(get_pre_keys_response::Response::TargetNotFound(_)) => return Err(BackendError::NotFound("no such account".into())),
            None => return Err(other("an empty prekeys answer")),
        };
        found.into_iter().find(|b| b.device_id().is_ok_and(|d| u32::from(d) == device)).ok_or_else(|| other("no prekeys for that device"))
    }

    async fn access(&mut self, to: &ServiceId) -> Option<(SenderCertificate, Vec<u8>)> {
        let key = self.m.store().profile_key(to).await.ok()??.derive_access_key().to_vec();
        Some((self.certificate().await?, key))
    }

    async fn certificate(&mut self) -> Option<SenderCertificate> {
        if self.cert.is_none() {
            self.cert = stories::certificate(&self.m).await.ok();
        }
        self.cert.clone()
    }

    async fn post(&mut self, to: &ServiceId, ts: u64, carry: Carry, messages: HashMap<u32, DeviceMessage>, how: How) -> BResult<Posted> {
        // Only the sends to a friend can say it's for now or never.
        let (urgent, ephemeral) = (carry == Carry::Urgent, carry == Carry::Now);
        let messages = Some(IndividualRecipientMessageBundle { timestamp: ts, messages });
        let authed = |r: Option<send_message_authenticated_sender_response::Response>| {
            use send_message_authenticated_sender_response::Response as R;
            match r {
                Some(R::Success(())) => Ok(Posted::Done),
                Some(R::MismatchedDevices(md)) => Ok(mismatched(md)),
                Some(R::ChallengeRequired(_)) => Err(BackendError::Forbidden("Signal wants a challenge first".into())),
                Some(R::DestinationNotFound(_)) => Err(BackendError::NotFound("no such account".into())),
                None => Err(other("an empty answer")),
            }
        };
        let sealed = |r: Option<send_message_response::Response>| {
            use send_message_response::Response as R;
            match r {
                Some(R::Success(())) => Ok(Posted::Done),
                Some(R::MismatchedDevices(md)) => Ok(mismatched(md)),
                Some(R::FailedUnidentifiedAuthorization(_)) => Ok(Posted::Refused),
                Some(R::DestinationNotFound(_)) => Err(BackendError::NotFound("no such account".into())),
                None => Err(other("an empty answer")),
            }
        };
        match how {
            How::Sync => {
                let r = MessagesClient::new(self.grpc.authenticated().map_err(other)?).send_sync_message(SendSyncMessageRequest { urgent, messages }).await.map_err(other)?;
                authed(r.into_inner().response)
            }
            How::Identified => {
                let req = SendAuthenticatedSenderMessageRequest { destination: Some((*to).into()), ephemeral, urgent, messages };
                let r = MessagesClient::new(self.grpc.authenticated().map_err(other)?).send_message(req).await.map_err(other)?;
                authed(r.into_inner().response)
            }
            How::Sealed(key) => {
                let req = SendSealedSenderMessageRequest { destination: Some((*to).into()), ephemeral, urgent, messages, authorization: Some(Authorization::UnidentifiedAccessKey(key)) };
                let r = MessagesAnonymousClient::new(self.grpc.unauthenticated()).send_single_recipient_message(req).await.map_err(other)?;
                sealed(r.into_inner().response)
            }
            How::Story => {
                let req = SendStoryMessageRequest { destination: Some((*to).into()), urgent, messages };
                let r = MessagesAnonymousClient::new(self.grpc.unauthenticated()).send_story(req).await.map_err(other)?;
                sealed(r.into_inner().response)
            }
        }
    }
}

type Live = Ctx<<presage_store_sqlite::SqliteStore as Store>::AciStore, Grpc>;

fn live(m: &Mgr) -> BResult<Live> {
    let grpc = channels(m)?;
    ctx(m, grpc)
}

fn channels(m: &Mgr) -> BResult<GrpcChannels> {
    let reg = m.registration_data();
    let cfg = reg.signal_servers.into();
    let auth = crate::admin::credentials(m)?.authorization();
    GrpcChannels::new(&cfg, auth.as_ref(), crate::admin::USER_AGENT).map_err(other)
}

fn ctx(m: &Mgr, grpc: GrpcChannels) -> BResult<Live> {
    let reg = m.registration_data();
    let device = reg.device_id.ok_or_else(|| other("no device id"))?;
    Ok(Ctx { me: reg.service_ids.aci, device, store: m.store().aci_protocol_store(), wire: Grpc { m: m.clone(), grpc, cert: None } })
}

/// How long a connection for app payloads is kept after the last: a live
/// location goes every few seconds, and shouldn't connect each time, but an
/// idle connection wakes the radio every 30 s.
const KEEP: std::time::Duration = std::time::Duration::from_secs(20);

thread_local! {
    static CHANNELS: RefCell<Option<(GrpcChannels, tokio::time::Instant)>> = const { RefCell::new(None) };
}

fn kept_channels(m: &Mgr) -> BResult<GrpcChannels> {
    let kept = CHANNELS.with(|c| c.borrow().as_ref().map(|(g, _)| g.clone()));
    let grpc = match kept {
        Some(g) => g,
        None => channels(m)?,
    };
    let until = tokio::time::Instant::now() + KEEP;
    CHANNELS.with(|c| *c.borrow_mut() = Some((grpc.clone(), until)));
    tokio::task::spawn_local(async move {
        tokio::time::sleep_until(until).await;
        CHANNELS.with(|c| {
            let mut c = c.borrow_mut();
            if c.as_ref().is_some_and(|(_, u)| *u <= until) {
                *c = None;
            }
        });
    });
    Ok(grpc)
}

/// Send an app payload that needn't wake anyone (app_payload.rs). It isn't
/// in the send log: asked for it again, we've nothing to send.
pub(crate) async fn post(m: &Mgr, who: Uuid, body: ContentBody, ts: u64, carry: Carry) -> BResult<()> {
    let content = body.into_proto().encode_to_vec();
    let _turn = session_lock::hold().await;
    // Under the lock, so never for long (see session_lock::SEND_LIMIT).
    let work = async { ctx(m, kept_channels(m)?)?.deliver(who, Payload::Content(&content), ts, carry, false).await };
    let done = tokio::time::timeout(session_lock::SEND_LIMIT, work).await.unwrap_or_else(|_| Err(other("the send took too long")));
    if done.is_err() {
        CHANNELS.with(|c| *c.borrow_mut() = None);
    }
    done
}

fn report(what: &str, done: BResult<Done>) {
    match done {
        Ok(Done::Ignored(why)) => tracing::debug!("{what}: ignored ({why})"),
        Ok(d) => tracing::info!("{what}: {d:?}"),
        Err(e) => tracing::warn!("{what}: failed: {e}"),
    }
}

/// Answer a retry request (presage's `Received::DecryptionError` with
/// what tap.rs saw of it).
pub(crate) async fn on_request(m: Mgr, limits: Limits, from: ServiceId, seen: Seen) {
    let _turn = session_lock::hold().await;
    // Under the lock, so never for long (see session_lock::SEND_LIMIT).
    let work = async {
        match live(&m) {
            Ok(mut cx) => cx.answer(&limits, &from, &seen, now_ms()).await,
            Err(e) => Err(e),
        }
    };
    match tokio::time::timeout(session_lock::SEND_LIMIT, work).await {
        Ok(done) => report("retry request", done),
        Err(_) => tracing::warn!("retry request: took too long, gave up"),
    }
}

/// Ask for a message we couldn't decrypt again.
pub(crate) async fn on_failure(m: Mgr, limits: Limits, seen: Seen) {
    if seen.duplicate() {
        // Delivered twice: we have it already.
        return;
    }
    let _turn = session_lock::hold().await;
    // Under the lock, so never for long (see session_lock::SEND_LIMIT).
    let work = async {
        match live(&m) {
            Ok(mut cx) => cx.ask(&limits, &seen, now_ms()).await,
            Err(e) => Err(e),
        }
    };
    match tokio::time::timeout(session_lock::SEND_LIMIT, work).await {
        Ok(done) => report("undecryptable message", done),
        Err(_) => tracing::warn!("undecryptable message: took too long, gave up"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::send_log::{self, Entry};
    use crate::sim::Device;
    use crate::tap::RetryRequest;
    use presage::libsignal_service::protocol::{
        extract_decryption_error_message_from_serialized_content, CiphertextMessageType, PreKeySignalMessage, SignalMessage, Timestamp,
    };
    use presage::proto::{content, DataMessage};

    const US: &str = "a0000000-0000-4000-8000-0000000000a1";
    const FRIEND: &str = "a0000000-0000-4000-8000-0000000000b2";
    const OTHER: &str = "a0000000-0000-4000-8000-0000000000c3";
    const NOW: u64 = 1_800_000_000_000;

    /// What a device got from us.
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Got {
        /// A Content we encrypted, and how.
        Content(Vec<u8>, i32),
        /// A retry request: ratchet key, timestamp, device.
        Retry(Option<Vec<u8>>, u64, u32),
        /// It couldn't decrypt it.
        Failed(i32),
    }

    /// The server and the other side's devices (and our own others).
    struct Net {
        from: ProtocolAddress,
        devices: Vec<Device>,
        got: Rc<RefCell<Vec<(Uuid, u32, Got)>>>,
        /// How each post went.
        hows: Rc<RefCell<Vec<How>>>,
        carries: Rc<RefCell<Vec<Carry>>>,
        /// Our sender certificate, and the trust root it's checked with.
        cert: Option<(SenderCertificate, PublicKey)>,
        /// Refuse story posts (as for an unusable certificate).
        refuse: bool,
    }

    fn unpad(b: &[u8]) -> Vec<u8> {
        b[..b.iter().rposition(|x| *x == 0x80).unwrap_or(b.len())].to_vec()
    }

    #[async_trait(?Send)]
    impl Wire for Net {
        async fn prekeys(&mut self, to: &ServiceId, device: u32) -> BResult<PreKeyBundle> {
            let d = self.devices.iter().find(|d| d.service_id() == *to && d.device() == device).ok_or_else(|| other("no such device"))?;
            Ok(d.bundle().await)
        }

        async fn access(&mut self, _: &ServiceId) -> Option<(SenderCertificate, Vec<u8>)> {
            None
        }

        async fn certificate(&mut self) -> Option<SenderCertificate> {
            self.cert.as_ref().map(|(c, _)| c.clone())
        }

        async fn post(&mut self, to: &ServiceId, ts: u64, carry: Carry, messages: HashMap<u32, DeviceMessage>, how: How) -> BResult<Posted> {
            assert!(!matches!(how, How::Sealed(_)), "we gave no access key");
            assert_eq!(how == How::Sync, to.service_id_string() == self.from.name(), "syncs, and only syncs, go to ourselves");
            self.hows.borrow_mut().push(how.clone());
            self.carries.borrow_mut().push(carry);
            if self.refuse && how == How::Story {
                return Ok(Posted::Refused);
            }
            let theirs: Vec<&Device> = self.devices.iter().filter(|d| d.service_id() == *to).collect();
            let missing: Vec<u32> = theirs.iter().map(|d| d.device()).filter(|d| !messages.contains_key(d)).collect();
            let extra: Vec<u32> = messages.keys().copied().filter(|k| !theirs.iter().any(|d| d.device() == *k)).collect();
            let stale: Vec<u32> = theirs.iter().filter(|d| messages.get(&d.device()).is_some_and(|m| m.registration_id != d.registration_id())).map(|d| d.device()).collect();
            if !(missing.is_empty() && extra.is_empty() && stale.is_empty()) {
                return Ok(Posted::Mismatched { missing, extra, stale });
            }
            for d in theirs {
                let m = &messages[&d.device()];
                let ct = match SendMessageType::try_from(m.r#type).unwrap() {
                    SendMessageType::PlaintextContent => {
                        let p = PlaintextContent::try_from(&m.payload[..]).unwrap();
                        let dem = extract_decryption_error_message_from_serialized_content(p.body()).unwrap();
                        let key = dem.ratchet_key().map(|k| k.serialize().to_vec());
                        self.got.borrow_mut().push((d.aci, d.device(), Got::Retry(key, dem.timestamp().epoch_millis(), dem.device_id())));
                        continue;
                    }
                    SendMessageType::UnidentifiedSender => {
                        assert_eq!(how, How::Story, "sealed only as a story here");
                        let (_, root) = self.cert.as_ref().unwrap();
                        let got = match d.open_sealed(&m.payload, root).await {
                            Ok((sender, device, p)) => {
                                assert_eq!((sender, device), (self.from.name().to_string(), u32::from(self.from.device_id())));
                                Got::Content(unpad(&p), m.r#type)
                            }
                            Err(_) => Got::Failed(m.r#type),
                        };
                        self.got.borrow_mut().push((d.aci, d.device(), got));
                        continue;
                    }
                    SendMessageType::DoubleRatchet => CiphertextMessage::SignalMessage(SignalMessage::try_from(&m.payload[..]).unwrap()),
                    SendMessageType::PrekeyMessage => CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(&m.payload[..]).unwrap()),
                    t => panic!("unexpected {t:?}"),
                };
                let got = match d.decrypt(&self.from, &ct).await {
                    Ok(p) => Got::Content(unpad(&p), m.r#type),
                    Err(_) => Got::Failed(m.r#type),
                };
                assert!(ts > 0);
                self.got.borrow_mut().push((d.aci, d.device(), got));
            }
            Ok(Posted::Done)
        }
    }

    struct World {
        us: Device,
        friend: [Device; 2],
        other: Device,
        /// Our phone (device 1) and another linked device (4).
        ours: [Device; 2],
        cx: Ctx<crate::sim::Store, Net>,
        got: Rc<RefCell<Vec<(Uuid, u32, Got)>>>,
        hows: Rc<RefCell<Vec<How>>>,
    }

    async fn exchange(a: &Device, b: &Device) {
        for (from, to) in [(a, b), (b, a), (a, b)] {
            let m = from.encrypt(&to.addr, b"hi").await.unwrap();
            to.decrypt(&from.addr, &m).await.unwrap();
        }
    }

    /// Us (device 3), a friend with devices 1 and 2, someone else, and our
    /// own other devices (1 and 4), all with sessions both ways.
    async fn world() -> World {
        let us = Device::new(US, 3);
        let f1 = Device::new(FRIEND, 1);
        let f2 = f1.sibling(2);
        let other = Device::new(OTHER, 1);
        let (o1, o4) = (us.sibling(1), us.sibling(4));
        for d in [&f1, &f2, &other, &o1, &o4] {
            us.start_session(d).await;
            exchange(&us, d).await;
        }
        let (got, hows) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(vec![])));
        let devices = vec![f1.clone(), f2.clone(), other.clone(), o1.clone(), o4.clone()];
        let net = Net { from: us.addr.clone(), devices, got: got.clone(), hows: hows.clone(), carries: Default::default(), cert: None, refuse: false };
        let cx = Ctx { me: us.aci, device: 3, store: us.store.clone(), wire: net };
        World { us, friend: [f1, f2], other, ours: [o1, o4], cx, got, hows }
    }

    fn message(text: &str, ts: u64) -> Vec<u8> {
        let d = DataMessage { body: Some(text.into()), timestamp: Some(ts), ..Default::default() };
        ContentBody::DataMessage(d).into_proto().encode_to_vec()
    }

    impl World {
        fn friend_id(&self) -> ServiceId {
            self.friend[0].service_id()
        }

        /// We sent `content` at `ts` to the friend (and `more`); device 2
        /// lost its session and couldn't decrypt it, and asks again.
        async fn lost(&self, content: &[u8], ts: u64, more: Vec<(Uuid, Vec<u32>)>, sealed: bool) -> Seen {
            let mut to = vec![(self.friend[0].aci, vec![1, 2])];
            to.extend(more);
            send_log::record(Entry { at: now_ms(), ts, to, content: content.to_vec(), urgent: true, story: false });
            self.cant_read(&self.friend[1], content, ts, sealed).await
        }

        /// `d` lost its session with us and couldn't decrypt `content`
        /// (sent at `ts`), and asks again.
        async fn cant_read(&self, d: &Device, content: &[u8], ts: u64, sealed: bool) -> Seen {
            let ct = self.us.encrypt(&d.addr, &stories::pad(4, content)).await.unwrap();
            d.store.delete_session(&self.us.addr).await.unwrap();
            assert!(d.decrypt(&self.us.addr, &ct).await.is_err());
            let dem = DecryptionErrorMessage::for_original(ct.serialize(), ct.message_type(), Timestamp::from_epoch_millis(ts), 3).unwrap();
            let retry = RetryRequest { ratchet_key: dem.ratchet_key().map(|k| k.serialize().to_vec()), timestamp: Some(ts), device_id: Some(3) };
            Seen { retry: Some(retry), source_device: (!sealed).then_some(d.device()), ..Default::default() }
        }

        fn hows(&self) -> Vec<How> {
            self.hows.take()
        }

        fn got(&self) -> Vec<(Uuid, u32, Got)> {
            self.got.take()
        }

        /// Whether our next message to `d` would start a new session.
        async fn next_starts_session(&self, d: &Device) -> bool {
            matches!(self.us.encrypt(&d.addr, b"next").await.unwrap(), CiphertextMessage::PreKeySignalMessage(_))
        }
    }

    const DR: i32 = SendMessageType::DoubleRatchet as i32;
    const PRE: i32 = SendMessageType::PrekeyMessage as i32;

    /// The friend map's payloads reach every device, and say what they may
    /// wake; ours to our own devices are syncs.
    #[tokio::test]
    async fn app_payloads_say_what_they_may_wake() {
        let mut w = world().await;
        let null = |n: u8| ContentBody::NullMessage(NullMessage { padding: Some(vec![n; 16]) }).into_proto().encode_to_vec();
        for (n, carry) in [(1, Carry::Quiet), (2, Carry::Now)] {
            w.cx.deliver(w.friend[0].aci, Payload::Content(&null(n)), 7, carry, false).await.unwrap();
            assert_eq!(w.cx.wire.carries.take(), [carry]);
            let f = w.friend[0].aci;
            assert_eq!(w.got(), vec![(f, 1, Got::Content(null(n), DR)), (f, 2, Got::Content(null(n), DR))]);
            assert_eq!(w.hows(), [How::Identified]);
        }
        w.cx.deliver(w.us.aci, Payload::Content(&null(3)), 8, Carry::Quiet, false).await.unwrap();
        assert_eq!((w.hows(), w.got().len()), (vec![How::Sync], 2));
    }

    #[tokio::test]
    async fn they_cant_decrypt_ours_so_we_send_it_again() {
        for sealed in [false, true] {
            let mut w = world().await;
            let hello = message("hello", 7);
            let seen = w.lost(&hello, 7, vec![], sealed).await;
            let done = w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap();
            assert_eq!(done, Done::Resent { archived: true }, "sealed: {sealed}");
            let f = w.friend[0].aci;
            // Device 1 on the session it had (a duplicate there); device 2
            // on a new one, and it reads it.
            assert_eq!(w.got(), vec![(f, 1, Got::Content(hello.clone(), DR)), (f, 2, Got::Content(hello.clone(), PRE))]);
            // The new session works both ways.
            let reply = w.friend[1].encrypt(&w.us.addr, b"thanks").await.unwrap();
            assert_eq!(w.us.decrypt(&w.friend[1].addr, &reply).await.unwrap(), b"thanks");
            // Device 1's session wasn't touched.
            assert!(!w.next_starts_session(&w.friend[0]).await);
        }
    }

    /// sigcord sends group messages one by one (no sender keys), so a group
    /// message goes again to the one who asked, alone, and needs no sender
    /// key distribution message first.
    #[tokio::test]
    async fn a_group_message_goes_again_only_to_the_one_who_asked() {
        let mut w = world().await;
        let group = message("to the group", 9);
        let seen = w.lost(&group, 9, vec![(w.other.aci, vec![1])], false).await;
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Resent { archived: true });
        let got = w.got();
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|(u, _, g)| *u == w.friend[0].aci && matches!(g, Got::Content(c, _) if *c == group)), "{got:?}");
        assert!(!w.next_starts_session(&w.other).await);
    }

    #[tokio::test]
    async fn not_in_the_log_gets_a_null_message() {
        let mut w = world().await;
        let mut seen = w.lost(&message("x", 11), 11, vec![], false).await;
        seen.retry.as_mut().unwrap().timestamp = Some(12);
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Null);
        let got = w.got();
        let to_2 = got.iter().find(|(_, d, _)| *d == 2).unwrap();
        let Got::Content(c, PRE) = &to_2.2 else { panic!("{got:?}") };
        let c = presage::proto::Content::decode(&c[..]).unwrap();
        assert!(matches!(c.content, Some(content::Content::NullMessage(_))));
    }

    #[tokio::test]
    async fn a_ratchet_key_not_ours_archives_nothing() {
        let mut w = world().await;
        let hello = message("hello", 13);
        let mut seen = w.lost(&hello, 13, vec![], false).await;
        let stranger = presage::libsignal_service::protocol::KeyPair::generate(&mut rand::rng()).public_key;
        seen.retry.as_mut().unwrap().ratchet_key = Some(stranger.serialize().to_vec());
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Resent { archived: false });
        // Sent again on the same session, which device 2 no longer has.
        let got = w.got();
        assert_eq!(got[1], (w.friend[0].aci, 2, Got::Failed(DR)));
        assert!(!w.next_starts_session(&w.friend[1]).await);
        // Sealed, nothing matches: we can't tell who asks, so nothing is archived.
        seen.source_device = None;
        seen.retry.as_mut().unwrap().timestamp = Some(14);
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Nothing);
        assert!(!w.next_starts_session(&w.friend[1]).await);
    }

    /// Each of our devices gets every request sent to us; one naming
    /// another device (here the phone, 4, while we're 3) is its to answer.
    #[tokio::test]
    async fn a_request_for_another_of_our_devices_is_ignored() {
        let mut w = world().await;
        let mut seen = w.lost(&message("hello", 15), 15, vec![], false).await;
        seen.retry.as_mut().unwrap().device_id = Some(4);
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Ignored("for another of our devices"));
        seen.retry.as_mut().unwrap().device_id = None;
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Ignored("for another of our devices"));
        assert!(w.got().is_empty());
        assert!(!w.next_starts_session(&w.friend[1]).await, "nothing archived");
    }

    #[tokio::test]
    async fn their_new_device_gets_it_too() {
        let mut w = world().await;
        let f5 = w.friend[0].sibling(5);
        w.cx.wire.devices.push(f5.clone());
        let hello = message("hello", 17);
        let seen = w.lost(&hello, 17, vec![], false).await;
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Resent { archived: true });
        let got = w.got();
        assert!(got.contains(&(f5.aci, 5, Got::Content(hello, PRE))), "{got:?}");
    }

    /// What tap.rs gives for a message of the friend's device 2 we couldn't decrypt.
    async fn failed_from_2(w: &World, ts: u64) -> (Seen, Vec<u8>) {
        let ct = w.friend[1].encrypt(&w.us.addr, b"theirs").await.unwrap();
        let dem = DecryptionErrorMessage::for_original(ct.serialize(), CiphertextMessageType::Whisper, Timestamp::from_epoch_millis(ts), 2).unwrap();
        let key = dem.ratchet_key().unwrap().serialize().to_vec();
        let seen = Seen {
            sent_at: Some(ts),
            error: Some("invalid Whisper message: decryption failed".into()),
            failed_from: Some((w.friend_id().service_id_string(), 2)),
            ratchet_key: Some(key.clone()),
            ..Default::default()
        };
        (seen, key)
    }

    #[tokio::test]
    async fn we_ask_the_device_whose_message_we_cant_decrypt() {
        let mut w = world().await;
        let (seen, key) = failed_from_2(&w, 21).await;
        assert_eq!(w.cx.ask(&Limits::default(), &seen, NOW).await.unwrap(), Done::Asked { archived: true });
        let f = w.friend[0].aci;
        // To all of their devices (each checks the device named is its own),
        // then a NullMessage: on a new session for device 2 only.
        let ask = Got::Retry(Some(key), 21, 2);
        let got = w.got();
        assert_eq!(got[..2], [(f, 1, ask.clone()), (f, 2, ask)]);
        assert!(matches!(&got[2], (_, 1, Got::Content(_, DR))) && matches!(&got[3], (_, 2, Got::Content(_, PRE))), "{got:?}");
        let reply = w.friend[1].encrypt(&w.us.addr, b"again").await.unwrap();
        assert_eq!(w.us.decrypt(&w.friend[1].addr, &reply).await.unwrap(), b"again");
        // Device 1's session wasn't touched.
        assert!(!w.next_starts_session(&w.friend[0]).await);
    }

    #[tokio::test]
    async fn duplicates_and_unknown_senders_ask_nothing() {
        let mut w = world().await;
        let (mut seen, _) = failed_from_2(&w, 23).await;
        seen.error = Some("message with old counter 3 / 1".into());
        assert_eq!(w.cx.ask(&Limits::default(), &seen, NOW).await.unwrap(), Done::Ignored("a duplicate"));
        seen.error = Some("decryption failed".into());
        seen.failed_from = None;
        assert_eq!(w.cx.ask(&Limits::default(), &seen, NOW).await.unwrap(), Done::Ignored("sender unknown"));
        assert!(w.got().is_empty());
        assert!(!w.next_starts_session(&w.friend[1]).await);
    }

    #[tokio::test]
    async fn rate_limited() {
        let mut w = world().await;
        let limits = Limits::default();
        let seen = w.lost(&message("hello", 31), 31, vec![], false).await;
        assert_eq!(w.cx.answer(&limits, &w.friend_id(), &seen, NOW).await.unwrap(), Done::Resent { archived: true });
        // The same request again: once is enough.
        assert_eq!(w.cx.answer(&limits, &w.friend_id(), &seen, NOW + 1000).await.unwrap(), Done::Ignored("sent again lately"));
        // Another message lost within the minute: resent, but no second new session.
        let seen = w.lost(&message("again", 32), 32, vec![], false).await;
        assert_eq!(w.cx.answer(&limits, &w.friend_id(), &seen, NOW + 2000).await.unwrap(), Done::Resent { archived: false });
        // Asking: once per message, and a bounded number.
        let (mut w, limits) = (world().await, Limits::default());
        let (seen, _) = failed_from_2(&w, 40).await;
        assert_eq!(w.cx.ask(&limits, &seen, NOW).await.unwrap(), Done::Asked { archived: true });
        assert_eq!(w.cx.ask(&limits, &seen, NOW + 1).await.unwrap(), Done::Ignored("asked lately"));
        for ts in 41..41 + CAP as u64 - 1 {
            let (seen, _) = failed_from_2(&w, ts).await;
            assert_eq!(w.cx.ask(&limits, &seen, NOW + 2).await.unwrap(), Done::Asked { archived: false });
        }
        let (seen, _) = failed_from_2(&w, 100).await;
        assert_eq!(w.cx.ask(&limits, &seen, NOW + 3).await.unwrap(), Done::Ignored("asked lately"));
        assert_eq!(w.cx.ask(&limits, &seen, NOW + SAME_EVERY + 3).await.unwrap(), Done::Asked { archived: true });
    }

    /// Our phone (or another linked device) couldn't read the transcript
    /// of a message we sent someone: the transcript goes again, as a sync
    /// to our other devices, not the message to them.
    #[tokio::test]
    async fn a_transcript_our_device_cant_read_goes_again_as_a_sync() {
        let mut w = world().await;
        let (f, us) = (w.friend[0].aci, w.us.aci);
        let body = ContentBody::DataMessage(DataMessage { body: Some("hello".into()), timestamp: Some(51), ..Default::default() });
        let sync = send_log::transcript(&body, Some(f), 51, &[(f, true)]).unwrap();
        send_log::record(Entry { at: now_ms(), ts: 51, to: vec![(f, vec![1, 2])], content: body.into_proto().encode_to_vec(), urgent: true, story: false });
        send_log::record(Entry { at: now_ms(), ts: 51, to: vec![(us, vec![1, 4])], content: sync.clone(), urgent: false, story: false });
        let seen = w.cant_read(&w.ours[1], &sync, 51, false).await;
        let done = w.cx.answer(&Limits::default(), &ServiceId::Aci(us.into()), &seen, NOW).await.unwrap();
        assert_eq!(done, Done::Resent { archived: true });
        assert_eq!(w.hows(), vec![How::Sync]);
        // The phone on the session it had (a duplicate there); device 4 on a new one.
        assert_eq!(w.got(), vec![(us, 1, Got::Content(sync.clone(), DR)), (us, 4, Got::Content(sync, PRE))]);
        let reply = w.ours[1].encrypt(&w.us.addr, b"thanks").await.unwrap();
        assert_eq!(w.us.decrypt(&w.ours[1].addr, &reply).await.unwrap(), b"thanks");
        assert!(!w.next_starts_session(&w.ours[0]).await, "the phone's session wasn't touched");
    }

    /// A story (or a story's delete) goes again only by the story endpoint,
    /// sealed with no access key: refused there, or with no certificate to
    /// seal with, it doesn't go as a normal message instead.
    #[tokio::test]
    async fn a_story_goes_again_only_by_the_story_endpoint() {
        let mut w = world().await;
        w.cx.wire.cert = Some(w.us.certificate());
        let f = w.friend[0].aci;
        let story = ContentBody::StoryMessage(presage::proto::StoryMessage { allows_replies: Some(true), ..Default::default() }).into_proto().encode_to_vec();
        const SEALED: i32 = SendMessageType::UnidentifiedSender as i32;
        let lost = |ts: u64| Entry { at: now_ms(), ts, to: vec![(f, vec![1, 2])], content: story.clone(), urgent: false, story: true };
        send_log::record(lost(61));
        let seen = w.cant_read(&w.friend[1], &story, 61, true).await;
        assert_eq!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.unwrap(), Done::Resent { archived: true });
        assert_eq!(w.hows(), vec![How::Story]);
        assert_eq!(w.got(), vec![(f, 1, Got::Content(story.clone(), SEALED)), (f, 2, Got::Content(story.clone(), SEALED))]);
        let reply = w.friend[1].encrypt(&w.us.addr, b"nice").await.unwrap();
        assert_eq!(w.us.decrypt(&w.friend[1].addr, &reply).await.unwrap(), b"nice");

        w.cx.wire.refuse = true;
        send_log::record(lost(62));
        let seen = w.cant_read(&w.friend[1], &story, 62, true).await;
        assert!(matches!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await, Err(BackendError::Forbidden(_))));
        assert_eq!(w.hows(), vec![How::Story], "tried again some other way");
        assert!(w.got().is_empty());

        w.cx.wire.refuse = false;
        w.cx.wire.cert = None;
        send_log::record(lost(63));
        let retry = RetryRequest { ratchet_key: None, timestamp: Some(63), device_id: Some(3) };
        let seen = Seen { retry: Some(retry), source_device: Some(2), ..Default::default() };
        assert!(w.cx.answer(&Limits::default(), &w.friend_id(), &seen, NOW).await.is_err());
        assert!(w.hows().is_empty() && w.got().is_empty(), "sent without a certificate");
    }

    /// The server says a device was registered again (stale) or is gone
    /// (extra). The stale one's session is archived, so what it sent
    /// before still decrypts; deleting it, as stories.rs did, lost that.
    /// The gone one's is deleted (see `devices_changed`).
    #[tokio::test]
    async fn a_stale_device_is_archived_and_a_gone_one_deleted() {
        let w = world().await;
        let f5 = w.friend[0].sibling(5);
        w.us.start_session(&f5).await;
        exchange(&w.us, &f5).await;
        let in_flight = w.friend[1].encrypt(&w.us.addr, b"sent before").await.unwrap();
        devices_changed(&mut w.us.store.clone(), &w.friend_id(), &[5], &[2]).await.unwrap();
        assert!(w.us.store.session(&f5.addr).is_none(), "the gone device's session is still there");
        let archived = w.us.store.session(&w.friend[1].addr).expect("the stale device's session was deleted");
        let usable = archived.has_usable_sender_chain(SystemTime::now(), presage::libsignal_service::protocol::SessionUsabilityRequirements::NotStale);
        assert!(!usable.unwrap_or(false), "not archived");
        assert_eq!(w.us.decrypt(&w.friend[1].addr, &in_flight).await.unwrap(), b"sent before");
        let again = w.friend[1].encrypt(&w.us.addr, b"sent before").await.unwrap();
        w.us.store.delete_session(&w.friend[1].addr).await.unwrap();
        assert!(w.us.decrypt(&w.friend[1].addr, &again).await.is_err());
    }
}
