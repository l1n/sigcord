//! Viewed receipts (see DESIGN.md, Viewed receipts): what we send Signal
//! when we view or play someone's message here, and what we take from
//! others' receipts and our phone's syncs.
//!
//! As Signal's apps: one `SyncMessage.viewed` to our other devices with
//! every message, always; and, if the account sends read receipts (the
//! phone's setting, as linked), one `ReceiptMessage` of type VIEWED to
//! each author, never in a group, with their messages' times.

use std::collections::BTreeMap;

use guild_core::backend::{BResult, BackendEvent};
use guild_core::ids::{Aci, MessageRef};
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::{receipt_message, sync_message, ReceiptMessage, SyncMessage};
use uuid::Uuid;

use crate::{mapping, other, Mgr};

/// Most times in one receipt, as Signal-Android's receipt jobs chunk them.
const MAX_TIMESTAMPS: usize = 500;

/// The sync for our other devices (padding is added as it goes).
pub(crate) fn sync_of(viewed: &[MessageRef]) -> SyncMessage {
    SyncMessage {
        viewed: viewed
            .iter()
            .filter_map(|r| {
                let u = mapping::uuid_of(&r.author)?;
                Some(sync_message::Viewed { sender_aci: Some(u.to_string()), sender_aci_binary: Some(u.as_bytes().to_vec()), timestamp: Some(r.sent_at) })
            })
            .collect(),
        ..Default::default()
    }
}

/// The receipts for the authors: one per author (never us) and up to
/// [`MAX_TIMESTAMPS`] messages, in author order.
pub(crate) fn receipts_of(me: &Uuid, viewed: &[MessageRef]) -> Vec<(Uuid, ReceiptMessage)> {
    let mut by_author: BTreeMap<Uuid, Vec<u64>> = BTreeMap::new();
    for r in viewed {
        match mapping::uuid_of(&r.author) {
            Some(u) if &u != me => by_author.entry(u).or_default().push(r.sent_at),
            _ => {}
        }
    }
    let mut out = vec![];
    for (u, times) in by_author {
        for chunk in times.chunks(MAX_TIMESTAMPS) {
            out.push((u, ReceiptMessage { r#type: Some(receipt_message::Type::Viewed as i32), timestamp: chunk.to_vec() }));
        }
    }
    out
}

/// Someone's VIEWED receipt for messages of ours; delivery and read
/// receipts aren't shown, so they're dropped here.
pub(crate) fn receipt_event(me: &Aci, sender: &Aci, r: &ReceiptMessage) -> Option<BackendEvent> {
    if sender == me || r.r#type != Some(receipt_message::Type::Viewed as i32) || r.timestamp.is_empty() {
        return None;
    }
    Some(BackendEvent::Viewed { by: sender.clone(), sent_at: r.timestamp.clone() })
}

/// Another of our devices viewed these.
pub(crate) fn sync_event(s: &SyncMessage) -> Option<BackendEvent> {
    let viewed: Vec<(Aci, u64)> = s.viewed.iter().filter_map(|v| Some((mapping::aci_from(v.sender_aci.as_ref(), v.sender_aci_binary.as_ref())?, v.timestamp?))).collect();
    (!viewed.is_empty()).then_some(BackendEvent::ViewedSync { viewed })
}

/// Tell our other devices, and the authors if the account allows.
pub(crate) async fn send(mut m: Mgr, viewed: Vec<MessageRef>, receipts: bool) -> BResult<()> {
    let sync = sync_of(&viewed);
    if sync.viewed.is_empty() {
        return Ok(());
    }
    let me = m.registration_data().service_ids.aci;
    let sync = SyncMessage { padding: SyncMessage::with_padding(&mut rand::rng()).padding, ..sync };
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, guild_core::ids::now_ms()).await.map_err(other)?;
    if receipts && m.settings().read_receipts {
        for (u, receipt) in receipts_of(&Uuid::from(me), &viewed) {
            if let Err(e) = crate::session_lock::send(&mut m, ServiceId::Aci(u.into()), receipt, guild_core::ids::now_ms()).await {
                tracing::debug!("could not send a viewed receipt: {e}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::ids::GroupId;
    use presage::libsignal_service::content::ContentBody;
    use presage::libsignal_service::prelude::ProtobufMessage;

    const ADA: &str = "5d1f0c2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";
    const BO: &str = "6e2f1d3f-4b5c-4d6e-9f0a-1b2c3d4e5f60";
    const ME: &str = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";

    fn r(author: &str, sent_at: u64) -> MessageRef {
        MessageRef { group: GroupId([7; 32]), author: Aci::new(author), sent_at }
    }

    #[test]
    fn the_sync_we_send_is_signals_viewed() {
        let s = sync_of(&[r(ADA, 1_797_000_000_123), r(BO, 5)]);
        assert_eq!(s.viewed.len(), 2);
        let v = &s.viewed[0];
        assert_eq!(v.sender_aci.as_deref(), Some(ADA));
        assert_eq!(v.sender_aci_binary.as_deref(), Some(&Uuid::parse_str(ADA).unwrap().as_bytes()[..]));
        assert_eq!(v.timestamp, Some(1_797_000_000_123));
        // Nothing else: no group, no content of the message.
        assert_eq!(s, SyncMessage { viewed: s.viewed.clone(), ..Default::default() });
        // On the wire, SyncMessage.viewed is field 16, and it reads back.
        let bytes = s.encode_to_vec();
        assert_eq!(&bytes[..2], &[(16 << 3 | 2) as u8 | 0x80, 1], "SyncMessage.viewed");
        let back = SyncMessage::decode(bytes.as_slice()).unwrap();
        assert_eq!(sync_event(&back), Some(BackendEvent::ViewedSync { viewed: vec![(Aci::new(ADA), 1_797_000_000_123), (Aci::new(BO), 5)] }));
        // A bad ACI is left out, not sent.
        assert!(sync_of(&[r("not-an-aci", 1)]).viewed.is_empty());
    }

    #[test]
    fn receipts_go_to_each_author_as_viewed_never_to_us() {
        let me = Uuid::parse_str(ME).unwrap();
        let out = receipts_of(&me, &[r(ADA, 1), r(BO, 2), r(ADA, 3), r(ME, 4)]);
        let (ada, bo) = (Uuid::parse_str(ADA).unwrap(), Uuid::parse_str(BO).unwrap());
        let want = |t: Vec<u64>| ReceiptMessage { r#type: Some(receipt_message::Type::Viewed as i32), timestamp: t };
        let mut expect = vec![(ada, want(vec![1, 3])), (bo, want(vec![2]))];
        expect.sort_by_key(|(u, _)| *u);
        assert_eq!(out, expect);
        // On the wire: type VIEWED (2), then the times.
        let bytes = out[0].1.encode_to_vec();
        assert_eq!(&bytes[..2], &[1 << 3, 2], "ReceiptMessage.type = VIEWED");
        // Big batches are split, as Signal's are.
        let many: Vec<MessageRef> = (0..1001).map(|t| r(ADA, t)).collect();
        assert_eq!(receipts_of(&me, &many).iter().map(|(_, m)| m.timestamp.len()).collect::<Vec<_>>(), vec![500, 500, 1]);
    }

    #[test]
    fn only_viewed_receipts_from_others_count() {
        let (me, ada) = (Aci::new(ME), Aci::new(ADA));
        let viewed = ReceiptMessage { r#type: Some(receipt_message::Type::Viewed as i32), timestamp: vec![10, 11] };
        assert_eq!(receipt_event(&me, &ada, &viewed), Some(BackendEvent::Viewed { by: ada.clone(), sent_at: vec![10, 11] }));
        for t in [receipt_message::Type::Delivery, receipt_message::Type::Read] {
            assert_eq!(receipt_event(&me, &ada, &ReceiptMessage { r#type: Some(t as i32), ..viewed.clone() }), None);
        }
        assert_eq!(receipt_event(&me, &me, &viewed), None, "ours never come as receipts");
        assert_eq!(receipt_event(&me, &ada, &ReceiptMessage { timestamp: vec![], ..viewed.clone() }), None);
        // As the receive loop maps them.
        assert_eq!(mapping::map_content(&me, ada.clone(), 9, &ContentBody::ReceiptMessage(viewed)), vec![BackendEvent::Viewed { by: ada, sent_at: vec![10, 11] }]);
    }

    #[test]
    fn a_viewed_sync_from_our_phone_names_the_messages() {
        let me = Aci::new(ME);
        // Older clients send only the string form, newer ones the binary.
        let s = SyncMessage {
            viewed: vec![
                sync_message::Viewed { sender_aci: Some(ADA.into()), sender_aci_binary: None, timestamp: Some(5) },
                sync_message::Viewed { sender_aci: None, sender_aci_binary: Some(Uuid::parse_str(BO).unwrap().as_bytes().to_vec()), timestamp: Some(6) },
                sync_message::Viewed { sender_aci: Some(ADA.into()), sender_aci_binary: None, timestamp: None },
            ],
            ..Default::default()
        };
        let want = BackendEvent::ViewedSync { viewed: vec![(Aci::new(ADA), 5), (Aci::new(BO), 6)] };
        assert_eq!(mapping::map_content(&me, me.clone(), 9, &ContentBody::SynchronizeMessage(s)), vec![want]);
        assert_eq!(sync_event(&SyncMessage::default()), None);
    }
}
