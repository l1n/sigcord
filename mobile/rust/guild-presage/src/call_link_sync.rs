//! Call links between our own devices (docs/design/calls.md, Call links).
//! Signal's apps tell each other of a link they made or changed with a
//! `CallLinkUpdate` sync: its root key and admin passkey, and no more; each
//! device then asks the call server how the link is. They also keep a
//! `CallLinkRecord` in the storage service, the only place a deletion is
//! told. We read those (chats.rs) and write none.

use guild_core::backend::{BResult, BackendEvent, SyncedLink};
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::sync_message::{call_link_update, CallLinkUpdate, Content as SyncContent};
use presage::proto::{CallLinkRecord, SyncMessage};

use crate::{other, Mgr};

/// The sync for a link we made or changed here (padding is added as it
/// goes).
fn updated(link: &SyncedLink) -> SyncMessage {
    SyncMessage {
        content: Some(SyncContent::CallLinkUpdate(CallLinkUpdate {
            root_key: Some(link.root_key.clone()),
            admin_passkey: Some(link.passkey.clone()),
            r#type: Some(call_link_update::Type::Update as i32),
        })),
        ..Default::default()
    }
}

/// Another of our devices made or changed one.
pub(crate) fn event_of(s: &SyncMessage) -> Option<BackendEvent> {
    let Some(SyncContent::CallLinkUpdate(u)) = &s.content else { return None };
    // Type 1 was "deleted", before the storage service told of that.
    if u.r#type.unwrap_or(0) != call_link_update::Type::Update as i32 {
        return None;
    }
    let link = SyncedLink { root_key: u.root_key.clone()?, passkey: u.admin_passkey.clone().unwrap_or_default(), deleted_at: 0 };
    Some(BackendEvent::CallLinkSynced { link })
}

pub(crate) fn of_record(l: CallLinkRecord) -> SyncedLink {
    SyncedLink { root_key: l.root_key, passkey: l.admin_passkey, deleted_at: l.deleted_at_timestamp_ms }
}

/// Tell our other devices, and nobody else.
pub(crate) async fn send(mut m: Mgr, link: SyncedLink) -> BResult<()> {
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..updated(&link) };
    let me = m.registration_data().service_ids.aci;
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, guild_core::ids::now_ms()).await.map_err(other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chats, mapping};
    use guild_core::ids::Aci;
    use presage::libsignal_service::prelude::ProtobufMessage;
    use presage::proto::storage_record::Record;
    use presage::proto::StorageRecord;

    #[test]
    fn the_sync_we_send_is_signals_call_link_update() {
        let link = SyncedLink { root_key: (1..17).collect(), passkey: vec![7; 16], deleted_at: 0 };
        let s = updated(&link);
        // Nothing else in it: not the name, not who's in its call.
        assert_eq!(s, SyncMessage { content: s.content.clone(), ..Default::default() });
        // On the wire: SyncMessage.callLinkUpdate (20), then rootKey (1),
        // adminPasskey (2) and type UPDATE (3).
        let bytes = s.encode_to_vec();
        let mut want = vec![0xa2, 0x01, 38, 0x0a, 16];
        want.extend(1..17u8);
        want.extend([0x12, 16]);
        want.extend([7u8; 16]);
        want.extend([0x18, 0]);
        assert_eq!(bytes, want);
        // And back, as the receive loop maps what our phone sent.
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let body = presage::libsignal_service::content::ContentBody::SynchronizeMessage(SyncMessage::decode(bytes.as_slice()).unwrap());
        assert_eq!(mapping::map_content(&me, me.clone(), 9, &body), vec![BackendEvent::CallLinkSynced { link: link.clone() }]);
        assert!(!format!("{link:?}").contains('7'), "no keys in a log");
    }

    #[test]
    fn syncs_we_leave_alone() {
        let sync = |u: CallLinkUpdate| SyncMessage { content: Some(SyncContent::CallLinkUpdate(u)), ..Default::default() };
        // Only joined there: no passkey, which core takes for not ours.
        let joined = event_of(&sync(CallLinkUpdate { root_key: Some(vec![1; 16]), ..Default::default() }));
        assert_eq!(joined, Some(BackendEvent::CallLinkSynced { link: SyncedLink { root_key: vec![1; 16], ..Default::default() } }));
        assert_eq!(event_of(&sync(CallLinkUpdate::default())), None);
        assert_eq!(event_of(&sync(CallLinkUpdate { root_key: Some(vec![1; 16]), r#type: Some(1), ..Default::default() })), None);
        assert_eq!(event_of(&SyncMessage::default()), None);
    }

    #[test]
    fn links_in_the_storage_service() {
        let record = |l: CallLinkRecord| StorageRecord { record: Some(Record::CallLink(l)) };
        let org = chats::organise(
            &Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d"),
            [
                record(CallLinkRecord { root_key: vec![1; 16], admin_passkey: vec![2; 16], deleted_at_timestamp_ms: 0 }),
                record(CallLinkRecord { root_key: vec![3; 16], admin_passkey: vec![], deleted_at_timestamp_ms: 55 }),
            ],
        );
        assert_eq!(
            org.call_links,
            [SyncedLink { root_key: vec![1; 16], passkey: vec![2; 16], deleted_at: 0 }, SyncedLink { root_key: vec![3; 16], passkey: vec![], deleted_at: 55 }]
        );
    }
}
