//! Signal's `ViewOnceOpen` sync (see DESIGN.md, View-once media): opening
//! someone's view-once message on one of our devices tells the others,
//! which show it viewed and drop what they hold. It names the message by
//! its author and timestamp alone, as Signal's apps send it.

use guild_core::backend::{BResult, BackendEvent};
use guild_core::ids::MessageRef;
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::sync_message::{Content as SyncContent, ViewOnceOpen};
use presage::proto::SyncMessage;

use crate::{mapping, other, Mgr};

/// The sync for a view-once message we opened here (padding is added as
/// it goes).
pub(crate) fn opened(target: &MessageRef) -> BResult<SyncMessage> {
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let u = mapping::uuid_of(&target.author).ok_or_else(|| other("bad ACI"))?;
    Ok(SyncMessage {
        content: Some(SyncContent::ViewOnceOpen(ViewOnceOpen {
            sender_aci: Some(u.to_string()),
            sender_aci_binary: Some(u.as_bytes().to_vec()),
            timestamp: Some(target.sent_at),
        })),
        ..Default::default()
    })
}

/// Another of our devices opened one.
pub(crate) fn event_of(s: &SyncMessage) -> Option<BackendEvent> {
    let Some(SyncContent::ViewOnceOpen(v)) = &s.content else { return None };
    Some(BackendEvent::ViewOnceOpened {
        author: mapping::aci_from(v.sender_aci.as_ref(), v.sender_aci_binary.as_ref())?,
        sent_at: v.timestamp?,
    })
}

/// Tell our other devices.
pub(crate) async fn send_opened(mut m: Mgr, target: MessageRef) -> BResult<()> {
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..opened(&target)? };
    let me = m.registration_data().service_ids.aci;
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, guild_core::ids::now_ms()).await.map_err(other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::ids::{Aci, GroupId};
    use presage::libsignal_service::prelude::ProtobufMessage;

    #[test]
    fn the_sync_we_send_is_signals_view_once_open() {
        let ada = Aci::new("5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f");
        let target = MessageRef { group: GroupId([7; 32]), author: ada.clone(), sent_at: 1_797_000_000_123 };
        let s = opened(&target).unwrap();
        let Some(SyncContent::ViewOnceOpen(v)) = &s.content else { panic!("{s:?}") };
        assert_eq!(v.sender_aci.as_deref(), Some("5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f"));
        assert_eq!(v.sender_aci_binary.as_deref(), Some(&uuid::Uuid::parse_str(&ada.0).unwrap().as_bytes()[..]));
        assert_eq!(v.timestamp, Some(1_797_000_000_123));
        // Nothing else in it: no group, no content of the message.
        assert_eq!(s, SyncMessage { content: s.content.clone(), ..Default::default() });
        // On the wire (field 11 of SyncMessage), and back.
        let bytes = s.encode_to_vec();
        assert_eq!(bytes[0], (11 << 3) | 2, "SyncMessage.viewOnceOpen");
        let back = SyncMessage::decode(bytes.as_slice()).unwrap();
        assert_eq!(event_of(&back), Some(BackendEvent::ViewOnceOpened { author: ada, sent_at: 1_797_000_000_123 }));
        assert!(opened(&MessageRef { author: Aci::new("not-an-aci"), ..target }).is_err());
    }

    #[test]
    fn a_sync_from_our_phone_names_the_message() {
        let ada = Aci::new("5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f");
        // Older clients send only the string form, newer ones the binary.
        let by_string = SyncMessage {
            content: Some(SyncContent::ViewOnceOpen(ViewOnceOpen { sender_aci: Some(ada.0.clone()), sender_aci_binary: None, timestamp: Some(5) })),
            ..Default::default()
        };
        assert_eq!(event_of(&by_string), Some(BackendEvent::ViewOnceOpened { author: ada.clone(), sent_at: 5 }));
        // As the receive loop maps what our phone sent.
        let me = Aci::new("0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d");
        let body = presage::libsignal_service::content::ContentBody::SynchronizeMessage(by_string.clone());
        assert_eq!(mapping::map_content(&me, me.clone(), 9, &body), vec![BackendEvent::ViewOnceOpened { author: ada.clone(), sent_at: 5 }]);
        let by_bytes = SyncMessage {
            content: Some(SyncContent::ViewOnceOpen(ViewOnceOpen {
                sender_aci: None,
                sender_aci_binary: Some(uuid::Uuid::parse_str(&ada.0).unwrap().as_bytes().to_vec()),
                timestamp: Some(6),
            })),
            ..Default::default()
        };
        assert_eq!(event_of(&by_bytes), Some(BackendEvent::ViewOnceOpened { author: ada, sent_at: 6 }));
        let no_time = SyncMessage { content: Some(SyncContent::ViewOnceOpen(ViewOnceOpen::default())), ..Default::default() };
        assert_eq!(event_of(&no_time), None);
        assert_eq!(event_of(&SyncMessage::default()), None);
    }
}
