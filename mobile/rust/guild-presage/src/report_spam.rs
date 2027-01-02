//! Signal's "Report spam" on presage (see DESIGN.md, Reporting).
//!
//! Signal's apps send `POST /v1/messages/report/{sender ACI}/{server GUID}`
//! for each of up to three of the sender's newest messages, with the body
//! `{"token": <base64 reporting token, or null>}` (Signal-Android's
//! `SpamTokenMessage`; Signal-Server's `SpamReport`). Nothing of what they
//! said goes: the GUID is the id Signal's server gave the envelope.
//!
//! The token is the envelope's `report_spam_token`, which Signal-Android
//! keeps per sender (`MessageDecryptor`). presage drops it; spam_token.rs
//! reads it off the websocket and keeps the latest per sender, and we send
//! it, or null for a sender whose messages came without one, as Signal's
//! apps do. Signal's apps send over their websocket; we send the same
//! request over HTTPS with this device's credentials, as our other REST
//! calls do: presage keeps its websocket to itself, and opening a second
//! identified one would displace presage's receiving one.
//!
//! Then our other devices are told, as Signal's apps tell theirs: a
//! MessageRequestResponse sync, SPAM or BLOCK_AND_SPAM, naming the chat.
//!
//! It also stamps each received message from someone else with its
//! envelope's server GUID, so the core can name them later, and says who
//! invited us to a group when presage's copy of the group shows it.

use crate::{other, Mgr, Reply, State};
use base64::Engine as _;
use guild_core::{lang, tr};
use guild_core::backend::{BResult, BackendError, BackendEvent, RequestAnswer};
use guild_core::ids::{dm_peer, now_ms, Aci, GroupId};
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::sync_message::{message_request_response::Type, Content as SyncContent, MessageRequestResponse};
use presage::proto::SyncMessage;
use presage::libsignal_service::configuration::Endpoint;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::push_service::{HttpAuthOverride, PushService};
use presage::store::ContentsStore;

pub(crate) enum SpamCmd {
    Report(Aci, Vec<String>, Reply<()>),
    Inviter(GroupId, Reply<Option<Aci>>),
    /// Tell our other devices (the chat, and whether we blocked).
    Sync(GroupId, bool, Reply<()>),
}

pub(crate) async fn handle(m: Mgr, st: &State, cmd: SpamCmd) {
    match cmd {
        SpamCmd::Report(sender, guids, r) => {
            let _ = r.send(report(&m, &sender, &guids).await);
        }
        SpamCmd::Inviter(g, r) => {
            let _ = r.send(inviter(&m, st, &g).await);
        }
        SpamCmd::Sync(chat, block, r) => {
            let _ = r.send(sync(m, &chat, block).await);
        }
    }
}

/// The path and body of one report, checked: an ACI and a GUID (both
/// UUIDs, so nothing else can ride in the path), and the token as Signal's
/// apps encode it (base64 with padding), or null.
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) fn request_parts(sender: &Aci, guid: &str, token: Option<&[u8]>) -> BResult<(String, Vec<u8>)> {
    let aci = Uuid::parse_str(&sender.0).map_err(|_| other("not an ACI"))?;
    let guid = Uuid::parse_str(guid).map_err(|_| other("not a server GUID"))?;
    let token = token.filter(|t| !t.is_empty()).map(|t| base64::engine::general_purpose::STANDARD.encode(t));
    let body = serde_json::to_vec(&serde_json::json!({ "token": token })).map_err(other)?;
    Ok((format!("/v1/messages/report/{aci}/{guid}"), body))
}

/// One report as a request on `push`, built but not sent.
pub(crate) fn build(push: &PushService, sender: &Aci, guid: &str, token: Option<&[u8]>) -> BResult<reqwest::RequestBuilder> {
    let (path, body) = request_parts(sender, guid, token)?;
    Ok(push
        .request(reqwest::Method::POST, Endpoint::service(path), HttpAuthOverride::NoOverride)
        .map_err(crate::admin::service_err)?
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body))
}

/// Report `sender` for these messages. Signal answers 202; a failure
/// stops there, saying how many went.
pub(crate) async fn report(m: &Mgr, sender: &Aci, guids: &[String]) -> BResult<()> {
    if guids.is_empty() || guids.len() > guild_core::report::MAX_GUIDS {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        return Err(other("a spam report names one to three messages"));
    }
    let push = crate::admin::identified_push(m)?;
    let token = crate::mapping::uuid_of(sender).and_then(crate::spam_token::of);
    for (i, g) in guids.iter().enumerate() {
        let sent = build(&push, sender, g, token.as_deref())?.send().await.map_err(|e| other(lang::because(tr!("could not reach Signal", in "why something wasn't saved or sent, and what the system says follows"), &e.to_string())));
        if let Err(e) = match sent {
            Ok(resp) => crate::admin::checked_bytes(resp).await.map(|_| ()),
            Err(e) => Err(e),
        } {
            tracing::warn!(sent = i, "spam report: Signal didn't take it: {e}");
            return Err(e);
        }
    }
    tracing::info!(messages = guids.len(), token = token.is_some(), "spam report: sent");
    Ok(())
}

/// The sync Signal's apps send their other devices after a report
/// (Signal-Android's `MultiDeviceMessageRequestResponseJob`): SPAM, or
/// BLOCK_AND_SPAM, for the chat's person, or for the group by its id
/// (Signal's 32-byte group identifier, which our `GroupId` is).
// Not translated: ours, or Signal's, and nothing a person can mend.
pub(crate) fn sync_message(chat: &GroupId, block: bool) -> BResult<SyncMessage> {
    let t = if block { Type::BlockAndSpam } else { Type::Spam };
    let mut r = MessageRequestResponse { r#type: Some(t as i32), ..Default::default() };
    match dm_peer(chat) {
        Some(peer) => {
            let u = crate::mapping::uuid_of(&peer).ok_or_else(|| other("bad ACI"))?;
            r.thread_aci = Some(u.to_string());
            r.thread_aci_binary = Some(u.as_bytes().to_vec());
        }
        None => r.group_id = Some(chat.0.to_vec()),
    }
    Ok(SyncMessage { content: Some(SyncContent::MessageRequestResponse(r)), ..SyncMessage::with_padding(&mut rand::rng()) })
}

/// Tell our other devices we reported `chat`. With `block`, a 1:1 chat's
/// person is blocked here first, as a Block answer does, and that one sync
/// tells the other devices of both.
async fn sync(mut m: Mgr, chat: &GroupId, block: bool) -> BResult<()> {
    let msg = sync_message(chat, block)?;
    if let (true, Some(peer)) = (block, dm_peer(chat)) {
        crate::apply_answer(&m, &peer, RequestAnswer::Block).await;
    }
    let me = m.registration_data().service_ids.aci;
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), msg, now_ms()).await.map_err(other)?;
    Ok(())
}

/// Who invited us, if we're still an invited (pending) member: presage's
/// copy of a group keeps who invited each pending member, not who added a
/// full one.
async fn inviter(m: &Mgr, st: &State, g: &GroupId) -> BResult<Option<Aci>> {
    let mk = match crate::master_key(m, st, g).await {
        Ok(k) => k,
        Err(BackendError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let me = m.registration_data().service_ids.aci;
    let group = m.store().group(mk).await.map_err(other)?;
    Ok(group.and_then(|g| g.pending_members.into_iter().find(|p| p.uuid == me)).map(|p| crate::mapping::aci_of(p.added_by_aci.into())))
}

/// Put the envelope's server GUID on a message from someone else.
pub(crate) fn stamp(e: &mut BackendEvent, me: &Aci, guid: Option<Uuid>) {
    if let (BackendEvent::Message { author, meta, edit_of: None, .. }, Some(g)) = (e, guid) {
        if author != me {
            meta.server_guid = Some(g.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::backend::MessageMeta;
    use presage::libsignal_service::configuration::{ServiceCredentials, SignalServers};

    const ADA: &str = "3f1c3b2a-9d4e-4c6b-8a7f-0e5d1c2b3a49";
    const GUID: &str = "8c5e2d1a-4b3f-4e6d-9a8c-7b6f5e4d3c2b";

    fn push() -> PushService {
        // Made-up credentials; building a request opens nothing.
        let creds = ServiceCredentials {
            aci: Some(Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap()),
            pni: None,
            phonenumber: "+15555550100".parse().unwrap(),
            password: Some("not-a-real-password".into()),
            device_id: None,
        };
        PushService::new(SignalServers::Production, Some(creds), crate::admin::USER_AGENT)
    }

    /// What Signal's server would get, built offline: nothing is sent.
    #[test]
    fn the_request_is_signals_own() {
        let req = build(&push(), &Aci::new(ADA), GUID, None).unwrap().build().unwrap();
        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(req.url().as_str(), format!("https://chat.signal.org/v1/messages/report/{ADA}/{GUID}"));
        assert_eq!(req.headers()[reqwest::header::CONTENT_TYPE], "application/json");
        assert!(req.headers()[reqwest::header::AUTHORIZATION].to_str().unwrap().starts_with("Basic "), "as this device");
        let body: serde_json::Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body, serde_json::json!({"token": null}), "no token kept for them");
        // The body holds the token alone: no message text, no other field.
        assert_eq!(body.as_object().unwrap().len(), 1);
    }

    #[test]
    fn a_token_goes_as_signals_apps_encode_it() {
        let (path, body) = request_parts(&Aci::new(ADA), GUID, Some(&[0xfb, 0xff, 0x01])).unwrap();
        assert_eq!(path, format!("/v1/messages/report/{ADA}/{GUID}"));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap(), serde_json::json!({"token": "+/8B"}));
        // An empty token is none (Signal's server ignores one, too).
        let (_, body) = request_parts(&Aci::new(ADA), GUID, Some(&[])).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap(), serde_json::json!({"token": null}));
    }

    /// What our other devices get after a report, as Signal's apps send it
    /// (`MultiDeviceMessageRequestResponseJob`: SPAM is 5, BLOCK_AND_SPAM
    /// 6), and what one of ours makes of it.
    #[test]
    fn our_other_devices_hear_it_as_signals_apps_say_it() {
        let me = Aci::new("11111111-2222-4333-8444-555555555555");
        let ada = Aci::new(ADA);
        let dm = guild_core::ids::dm_group(&ada).unwrap();
        let response = |m: &SyncMessage| match &m.content {
            Some(SyncContent::MessageRequestResponse(r)) => r.clone(),
            other => panic!("not a request response: {other:?}"),
        };
        let heard = |m: SyncMessage| crate::mapping::map_content(&me, me.clone(), 5, &presage::libsignal_service::content::ContentBody::SynchronizeMessage(m));

        let spam = sync_message(&dm, false).unwrap();
        let r = response(&spam);
        assert_eq!((r.r#type, r.thread_aci.as_deref(), r.group_id.as_ref()), (Some(5), Some(ADA), None));
        assert_eq!(r.thread_aci_binary.as_deref(), Some(Uuid::parse_str(ADA).unwrap().as_bytes().as_slice()));
        assert!(spam.padding.is_some(), "padded, as every sync message");
        assert_eq!(heard(spam), vec![], "SPAM changes nothing we show");

        let both = sync_message(&dm, true).unwrap();
        assert_eq!(response(&both).r#type, Some(6));
        assert_eq!(heard(both), vec![BackendEvent::RequestAnswered { peer: ada, answer: RequestAnswer::Block }]);

        let g = GroupId([7; 32]);
        let r = response(&sync_message(&g, false).unwrap());
        assert_eq!((r.r#type, r.group_id, r.thread_aci, r.thread_aci_binary), (Some(5), Some(vec![7; 32]), None, None));
        // And it goes on the wire as Signal's proto has it.
        let bytes = prost::Message::encode_to_vec(&sync_message(&g, true).unwrap());
        let back: SyncMessage = prost::Message::decode(bytes.as_slice()).unwrap();
        assert_eq!(response(&back).r#type, Some(Type::BlockAndSpam as i32));
    }

    #[test]
    fn only_uuids_go_in_the_path() {
        assert!(request_parts(&Aci::new("../../v1/accounts"), GUID, None).is_err());
        assert!(request_parts(&Aci::new(ADA), "x/../../y", None).is_err());
        assert!(request_parts(&Aci::new(ADA), "", None).is_err());
    }

    #[test]
    fn others_messages_keep_their_guid() {
        let me = Aci::new("11111111-2222-4333-8444-555555555555");
        let msg = |author: &str, edit: Option<u64>| BackendEvent::Message {
            group: GroupId([1; 32]),
            author: Aci::new(author),
            sent_at: 5,
            body: "hi".into(),
            quote: None,
            sticker: None,
            attachments: vec![],
            edit_of: edit,
            meta: MessageMeta::default(),
        };
        let g = Uuid::parse_str(GUID).unwrap();
        let guid_of = |e: &BackendEvent| match e {
            BackendEvent::Message { meta, .. } => meta.server_guid.clone(),
            _ => None,
        };
        let mut theirs = msg(ADA, None);
        stamp(&mut theirs, &me, Some(g));
        assert_eq!(guid_of(&theirs).as_deref(), Some(GUID));
        let mut mine = msg(&me.0, None);
        stamp(&mut mine, &me, Some(g));
        assert_eq!(guid_of(&mine), None, "ours, from another device");
        let mut edit = msg(ADA, Some(4));
        stamp(&mut edit, &me, Some(g));
        assert_eq!(guid_of(&edit), None, "an edit keeps the original's");
    }
}
