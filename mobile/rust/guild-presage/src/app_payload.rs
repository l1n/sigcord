//! Our apps' own payloads (the friend map's, reports, server folders),
//! carried invisibly.
//!
//! They ride in a 1:1 NullMessage's padding. Signal sends NullMessages to
//! mend sessions (see retry.rs) and every Signal app drops them without
//! showing anything, so neither the person's official apps nor their
//! friends' ever display this traffic. libsignal-service doesn't sync
//! NullMessages to our own other devices either, so a payload for those
//! (which of them sends our location) rides in the padding of a sync
//! message with nothing else in it, which Signal's apps ignore as well (as
//! they do any sync message with nothing they know in it). Padding that
//! doesn't start with one of our magics (`guild_core::backend::
//! is_app_payload`) is Signal's own random padding and is ignored.

use guild_core::backend::{is_app_payload, BResult, BackendError, BackendEvent, Carry};
use guild_core::ids::Aci;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::{NullMessage, SyncMessage};
use presage::store::{ContentsStore, Thread};

use crate::{other, Mgr};

/// An app payload in a received message, if it is one: in a
/// NullMessage, or (from another of our own devices) in an otherwise empty
/// sync message. `at`: when the server took it.
pub(crate) fn event_of(me: &Aci, sender: &Aci, device: u32, at: u64, body: &ContentBody) -> Option<BackendEvent> {
    let p = match body {
        ContentBody::NullMessage(NullMessage { padding: Some(p) }) => p,
        ContentBody::SynchronizeMessage(s) if sender == me && is_bare(s) => s.padding.as_ref()?,
        _ => return None,
    };
    is_app_payload(p).then(|| BackendEvent::AppPayload { from: sender.clone(), device, at, bytes: p.clone() })
}

/// A sync message carrying nothing but padding.
fn is_bare(s: &SyncMessage) -> bool {
    s == &SyncMessage { padding: s.padding.clone(), ..Default::default() }
}

/// Send one to every device of `to` (to ourselves: our other devices).
pub(crate) async fn send(m: &mut Mgr, to: &Aci, bytes: Vec<u8>, carry: Carry) -> BResult<()> {
    if !is_app_payload(&bytes) {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        return Err(BackendError::Other("not an app payload".into()));
    }
    let u = uuid::Uuid::parse_str(&to.0).map_err(other)?;
    let me = m.registration_data().service_ids.aci();
    let who = ServiceId::Aci(u.into());
    let ts = guild_core::ids::now_ms();
    // To ourselves a NullMessage can't go (libsignal-service turns what we
    // send ourselves into sync messages); a bare sync message can.
    let body = if uuid::Uuid::from(me) == u {
        ContentBody::SynchronizeMessage(SyncMessage { padding: Some(bytes), ..Default::default() })
    } else {
        ContentBody::NullMessage(NullMessage { padding: Some(bytes) })
    };
    // libsignal-service sends everything as urgent.
    if carry != Carry::Urgent {
        return crate::retry::post(m, u, body, ts, carry).await;
    }
    crate::session_lock::send(m, who, body, ts).await.map_err(other)?;
    // presage keeps a copy of what it sends; a location trail has no
    // business sitting in its database.
    if let Err(e) = m.store().clone().delete_message(&Thread::Contact(who), ts).await {
        tracing::debug!("could not drop presage's copy of an app payload: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_payloads_surface() {
        let ada = Aci::new("5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f");
        let ours = guild_core_all::friend_map::wire::encode(&guild_core_all::friend_map::wire::Payload::Buzz).unwrap();
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let ev = event_of(&me, &ada, 3, 7, &ContentBody::NullMessage(NullMessage { padding: Some(ours.clone()) }));
        assert_eq!(ev, Some(BackendEvent::AppPayload { from: ada.clone(), device: 3, at: 7, bytes: ours.clone() }));
        // Signal's own null messages: random padding, or none.
        let random = NullMessage::generate(&mut rand::rng());
        assert_eq!(event_of(&me, &ada, 1, 7, &ContentBody::NullMessage(random)), None);
        assert_eq!(event_of(&me, &ada, 1, 7, &ContentBody::NullMessage(NullMessage { padding: None })), None);
        assert_eq!(event_of(&me, &ada, 1, 7, &ContentBody::NullMessage(NullMessage { padding: Some(vec![b's'; 70000]) })), None);
        // From our own other devices: in a bare sync message, and only from us.
        let bare = ContentBody::SynchronizeMessage(SyncMessage { padding: Some(ours.clone()), ..Default::default() });
        assert_eq!(event_of(&me, &me, 2, 7, &bare), Some(BackendEvent::AppPayload { from: me.clone(), device: 2, at: 7, bytes: ours.clone() }));
        assert_eq!(event_of(&me, &ada, 2, 7, &bare), None, "someone else's sync message");
        // Signal's own sync messages (random padding, or real content) aren't ours.
        assert_eq!(event_of(&me, &me, 2, 7, &ContentBody::SynchronizeMessage(SyncMessage::with_padding(&mut rand::rng()))), None);
        let busy = SyncMessage { padding: Some(ours), read: vec![Default::default()], ..Default::default() };
        assert_eq!(event_of(&me, &me, 2, 7, &ContentBody::SynchronizeMessage(busy)), None);
    }

    /// A kind of payload only a newer sigcord knows, from another of our
    /// devices or a friend: nothing at all comes of it (so a new kind needs
    /// no word with the versions before it).
    #[test]
    fn a_newer_versions_payload_passes_unseen() {
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let ada = Aci::new("5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f");
        let new = [&b"sgnew9"[..], &[0; 506]].concat();
        let sync = ContentBody::SynchronizeMessage(SyncMessage { padding: Some(new.clone()), ..Default::default() });
        let null = ContentBody::NullMessage(NullMessage { padding: Some(new) });
        for (from, body) in [(&me, &sync), (&ada, &null)] {
            assert_eq!(event_of(&me, from, 2, 7, body), None);
            assert_eq!(crate::mapping::map_content(&me, from.clone(), 7, body), vec![]);
        }
    }

    /// Our servers' order and folders go to our own devices as this does.
    #[test]
    fn server_folders_are_ours() {
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let bytes = guild_core::server_folders::encode(&Default::default());
        let sync = ContentBody::SynchronizeMessage(SyncMessage { padding: Some(bytes.clone()), ..Default::default() });
        assert_eq!(event_of(&me, &me, 2, 7, &sync), Some(BackendEvent::AppPayload { from: me.clone(), device: 2, at: 7, bytes }));
        // The send log leaves out what this says yes to.
        assert!(is_app_payload(&guild_core::server_folders::encode(&Default::default())));
    }

    /// Nor do our notification profiles look like anything of Signal's.
    #[test]
    fn notification_profiles_are_ours() {
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let bytes = guild_core::notify_profiles::encode(&Default::default());
        let sync = ContentBody::SynchronizeMessage(SyncMessage { padding: Some(bytes.clone()), ..Default::default() });
        assert_eq!(event_of(&me, &me, 2, 7, &sync), Some(BackendEvent::AppPayload { from: me.clone(), device: 2, at: 7, bytes }));
    }
}
