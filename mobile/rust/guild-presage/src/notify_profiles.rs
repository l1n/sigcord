//! Signal's notification profiles, as the storage service has them (see
//! DESIGN.md, Notification profiles): the profiles' own records, and on the
//! account record what was turned on by hand and "Sync across devices".
//! Read with the rest of the chat organisation (chats.rs), never written.

use crate::chats::recipient_chat;
use guild_core::notify_profiles::{Hand, Profile, Schedule, SignalProfiles, Target, FROM_SIGNAL};
use presage::proto::account_record::notification_profile_manual_override::Override;
use presage::proto::notification_profile::DayOfWeek;
use presage::proto::{AccountRecord, NotificationProfile};

fn id_of(id: &[u8]) -> String {
    format!("{FROM_SIGNAL}{}", hex::encode(id))
}

/// "Sync across devices", and the choice made by hand.
pub(crate) fn account(p: &mut SignalProfiles, a: &AccountRecord) {
    p.off = a.notification_profile_sync_disabled;
    p.hand = match a.notification_profile_manual_override.as_ref().and_then(|o| o.r#override.as_ref()) {
        Some(Override::DisabledAtTimestampMs(at)) if *at > 0 => Hand::Off { at: *at },
        Some(Override::Enabled(e)) => Hand::On { id: id_of(&e.id), until: Some(e.end_at_timestamp_ms).filter(|t| *t > 0) },
        _ => Hand::Nothing,
    };
}

/// None for a deleted one, or one Signal's apps would call invalid (no id,
/// no name).
pub(crate) fn profile(p: &NotificationProfile) -> Option<Profile> {
    if p.deleted_at_timestamp_ms > 0 || p.id.len() != 16 || p.name.is_empty() {
        return None;
    }
    // 930 is half past nine.
    let minute = |t: u32| (t / 100 * 60 + t % 100) % (24 * 60);
    // Sunday is Signal's 7 and our first; one it doesn't know is a Monday.
    let days = p.schedule_days_enabled().map(|d| 1 << if d == DayOfWeek::Unknown { 1 } else { d as i32 % 7 }).fold(0, |all: u8, d: u8| all | d);
    Some(Profile {
        id: id_of(&p.id),
        name: p.name.clone(),
        emoji: p.emoji.clone().unwrap_or_default(),
        color: p.color & 0xFF_FFFF,
        created: p.created_at_ms,
        calls: p.allow_all_calls,
        mentions: p.allow_all_mentions,
        allowed: p.allowed_members.iter().filter_map(recipient_chat).map(Target::Chat).collect(),
        schedule: Schedule { on: p.schedule_enabled, start: minute(p.schedule_start_time), end: minute(p.schedule_end_time), days },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chats::organise;
    use crate::chats::tests::{bytes, key, num};
    use guild_core::ids::{dm_group, Aci};
    use presage::proto::StorageRecord;
    use prost::Message as _;

    const ME: &str = "a9a9a9a9-0000-4000-8000-00000000a9a9";
    const BO: &str = "b0b0b0b0-0000-4000-8000-00000000b0b0";

    /// A record's bytes by hand, against Signal's StorageService.proto:
    /// StorageRecord.notificationProfile = 9.
    fn record(name: &str, more: impl FnOnce(&mut Vec<u8>)) -> StorageRecord {
        let mut p = vec![];
        bytes(1, &[0xAB; 16], &mut p);
        bytes(2, name.as_bytes(), &mut p);
        more(&mut p);
        let mut r = vec![];
        bytes(9, &p, &mut r);
        StorageRecord::decode(&r[..]).unwrap()
    }

    /// StorageRecord.account = 4, with notificationProfileManualOverride 44
    /// and notificationProfileSyncDisabled 45.
    fn account(over: &[u8], off: bool) -> StorageRecord {
        let mut a = vec![];
        bytes(44, over, &mut a);
        num(45, u64::from(off), &mut a);
        let mut r = vec![];
        bytes(4, &a, &mut r);
        StorageRecord::decode(&r[..]).unwrap()
    }

    fn read(records: impl IntoIterator<Item = StorageRecord>) -> SignalProfiles {
        organise(&Aci(ME.into()), records).profiles
    }

    #[test]
    fn a_profile_as_signal_writes_it() {
        let mk = [7u8; 32];
        let r = record("Work", |p| {
            bytes(3, "💪".as_bytes(), p);
            // fixed32, little endian: 0xFFA0B1C2.
            key(4, 5, p);
            p.extend([0xC2, 0xB1, 0xA0, 0xFF]);
            num(5, 1_700_000_000_000, p);
            num(6, 1, p);
            num(7, 1, p);
            // Recipient.contact 1 { serviceId 1 }, and groupMasterKey 3.
            let (mut contact, mut person, mut group) = (vec![], vec![], vec![]);
            bytes(1, BO.as_bytes(), &mut contact);
            bytes(1, &contact, &mut person);
            bytes(3, &mk, &mut group);
            bytes(8, &person, p);
            bytes(8, &group, p);
            num(9, 1, p);
            num(10, 2230, p);
            num(11, 15, p);
            // Packed: Monday, Saturday, Sunday.
            bytes(12, &[1, 6, 7], p);
        });
        let got = read([r]);
        let want = Profile {
            id: format!("signal:{}", "ab".repeat(16)),
            name: "Work".into(),
            emoji: "💪".into(),
            color: 0xA0B1C2,
            created: 1_700_000_000_000,
            calls: true,
            mentions: true,
            allowed: [Target::Chat(dm_group(&Aci(BO.into())).unwrap()), Target::Chat(crate::mapping::group_id_of(&mk))].into(),
            schedule: Schedule { on: true, start: 22 * 60 + 30, end: 15, days: 0b100_0011 },
        };
        assert_eq!(got.list, [want]);
        assert_eq!((got.hand, got.off), (Hand::Nothing, false));
    }

    #[test]
    fn whats_no_profile() {
        let gone = record("Gone", |p| num(13, 5, p));
        let nameless = record("", |_| {});
        let mut short = vec![];
        bytes(1, &[1; 4], &mut short);
        bytes(2, b"Odd", &mut short);
        let mut odd = vec![];
        bytes(9, &short, &mut odd);
        assert!(read([gone, nameless, StorageRecord::decode(&odd[..]).unwrap()]).list.is_empty());
        // A day it has no name for is a Monday, to Signal's apps too.
        let got = read([record("Plain", |p| bytes(12, &[0], p))]);
        assert_eq!((got.list[0].schedule.days, got.list[0].emoji.as_str()), (0b10, ""));
    }

    #[test]
    fn whats_on_by_hand() {
        let id = || format!("signal:{}", "cd".repeat(16));
        // ManuallyEnabled { id 1, endAtTimestampMs 3 } is 2, disabledAtTimestampMs 1.
        let on = |until: u64| {
            let (mut e, mut o) = (vec![], vec![]);
            bytes(1, &[0xCD; 16], &mut e);
            if until > 0 {
                num(3, until, &mut e);
            }
            bytes(2, &e, &mut o);
            o
        };
        let mut off = vec![];
        num(1, 77, &mut off);
        assert_eq!(read([account(&on(99), false)]).hand, Hand::On { id: id(), until: Some(99) });
        assert_eq!(read([account(&on(0), false)]).hand, Hand::On { id: id(), until: None }, "till it's turned off");
        assert_eq!(read([account(&off, false)]).hand, Hand::Off { at: 77 });
        let none = read([account(&[], true)]);
        assert_eq!((none.hand, none.off), (Hand::Nothing, true), "“Sync across devices” is off");
    }
}
