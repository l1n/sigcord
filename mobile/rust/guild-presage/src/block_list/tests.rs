use super::*;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::protocol::DeviceId;
use presage::libsignal_service::zkgroup::groups::{GroupMasterKey, GroupSecretParams};
use presage::manager::block_list_answer;
use presage::model::contacts::Contact;
use presage::proto::sync_message::blocked::{BlockedAci, BlockedE164, BlockedGroup};
use presage::proto::SyncMessage;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};

const ADA: Uuid = Uuid::from_u128(0xada0000000004000800000000000000a);
const BOB: Uuid = Uuid::from_u128(0xb0b0000000004000800000000000000b);
const CYD: Uuid = Uuid::from_u128(0xc1d0000000004000800000000000000c);
const ADAS_NUMBER: &str = "+12025550101";
const GROUP: [u8; 32] = [7; 32];

fn aci(u: Uuid) -> BlockedAci {
    BlockedAci { aci_binary: Some(u.as_bytes().to_vec()), timestamp: Some(1_797_000_000_000) }
}

fn number(n: &str) -> BlockedE164 {
    BlockedE164 { e164: Some(n.into()), timestamp: Some(0) }
}

fn group_id() -> Vec<u8> {
    GroupSecretParams::derive_from_master_key(GroupMasterKey::new(GROUP)).get_group_identifier().to_vec()
}

fn old(acis: &[Uuid]) -> Blocked {
    Blocked { acis_binary: acis.iter().map(|u| u.as_bytes().to_vec()).collect(), ..Default::default() }
}

fn new(acis: &[Uuid]) -> Blocked {
    Blocked { blocked_acis: acis.iter().copied().map(aci).collect(), ..Default::default() }
}

/// presage's store, with people and a group blocked, and Ada a contact
/// whose number we know.
struct Ours(SqliteStore, std::path::PathBuf);

impl Drop for Ours {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

impl Ours {
    async fn with(name: &str, blocked: &[Uuid]) -> Self {
        let dir = std::env::temp_dir().join(format!("sg-blocks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap();
        for u in blocked {
            s.set_blocked(&Thread::Contact(ServiceId::Aci((*u).into())), true).await.unwrap();
        }
        s.set_blocked(&Thread::Group(GROUP), true).await.unwrap();
        for (uuid, n) in [(ADA, Some(ADAS_NUMBER)), (BOB, None)] {
            let c = Contact {
                uuid,
                phone_number: n.map(|n| n.parse().unwrap()),
                name: "Somebody".into(),
                verified: Default::default(),
                profile_key: vec![],
                expire_timer: 0,
                expire_timer_version: 2,
                inbox_position: 0,
                avatar: None,
            };
            s.save_contact(&c).await.unwrap();
        }
        Ours(s, dir)
    }

    /// From here on the list can't be read, as in a damaged database.
    async fn damaged(&mut self) {
        use sqlx::Connection as _;
        let mut c = sqlx::SqliteConnection::connect(&format!("sqlite://{}", self.1.join("store.db").display())).await.unwrap();
        sqlx::raw_sql("DROP TABLE blocked_contacts").execute(&mut c).await.unwrap();
        assert!(self.0.blocked().await.is_err());
    }

    /// A list comes: whom core hears is blocked, and whom presage has after.
    async fn after(&mut self, list: Blocked) -> Vec<Uuid> {
        let body = ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Blocked(list)), ..Default::default() });
        let Some(BackendEvent::BlockedList { acis }) = event_of(&mut self.0, &body).await else { panic!("no list") };
        let core: BTreeSet<Aci> = acis.into_iter().collect();
        assert_eq!(people(&self.0).await.unwrap(), core, "presage and core differ");
        // Groups come with the storage, whatever a list says of them.
        assert!(self.0.is_blocked(&Thread::Group(GROUP)).await.unwrap());
        core.iter().map(|a| mapping::uuid_of(a).unwrap()).collect()
    }
}

#[tokio::test]
async fn old_fields_new_ones_or_both() {
    let mut us = Ours::with("fields", &[CYD]).await;
    assert_eq!(us.after(old(&[ADA])).await, [ADA]);
    assert_eq!(us.after(new(&[BOB])).await, [BOB]);
    // As Signal's phones send it now.
    let both = Blocked { acis_binary: old(&[ADA, BOB]).acis_binary, ..new(&[ADA, BOB]) };
    assert_eq!(us.after(both).await, [ADA, BOB]);
    // The oldest, text.
    assert_eq!(us.after(Blocked { acis: vec![CYD.to_string()], ..Default::default() }).await, [CYD]);
}

/// The new one wins, alone: Bob was unblocked, and only an old field that
/// wasn't kept up still says otherwise.
#[tokio::test]
async fn where_they_differ_the_new_one_counts() {
    let mut us = Ours::with("differ", &[BOB]).await;
    let list = Blocked { acis_binary: old(&[BOB]).acis_binary, acis: vec![CYD.to_string()], ..new(&[ADA]) };
    assert_eq!(us.after(list).await, [ADA]);
    // And the bytes before the text.
    let list = Blocked { acis: vec![CYD.to_string()], ..old(&[BOB]) };
    assert_eq!(us.after(list).await, [BOB]);
}

#[tokio::test]
async fn a_number_blocks_the_contact_who_has_it() {
    for (i, list) in [
        Blocked { numbers: vec![ADAS_NUMBER.into()], ..Default::default() },
        Blocked { blocked_e164s: vec![number(ADAS_NUMBER)], ..Default::default() },
        Blocked { numbers: vec!["+12025550199".into()], blocked_e164s: vec![number(ADAS_NUMBER)], ..Default::default() },
    ]
    .into_iter()
    .enumerate()
    {
        let mut us = Ours::with(&format!("number-{i}"), &[BOB]).await;
        assert_eq!(us.after(list).await, [ADA], "{i}");
    }
    // Beside somebody else by their ACI, and one nobody here has.
    let mut us = Ours::with("numbers", &[]).await;
    let list = Blocked { blocked_e164s: vec![number(ADAS_NUMBER), number("+12025550199")], ..new(&[BOB]) };
    assert_eq!(us.after(list).await, [ADA, BOB]);
}

/// Everybody unblocked: an empty list is what phones send then, and one
/// with groups alone says it of people too.
#[tokio::test]
async fn a_list_without_people_unblocks_them() {
    for (i, list) in [
        Blocked::default(),
        Blocked { group_ids: vec![group_id()], ..Default::default() },
        Blocked { blocked_groups: vec![BlockedGroup { group_id: Some(group_id()), timestamp: Some(1) }], ..Default::default() },
    ]
    .into_iter()
    .enumerate()
    {
        let mut us = Ours::with(&format!("nobody-{i}"), &[ADA, BOB]).await;
        assert!(us.after(list).await.is_empty(), "{i}");
    }
}

#[tokio::test]
async fn nobody_is_unblocked_by_a_list_we_cant_all_read() {
    let unread = BlockedAci { aci_binary: Some(vec![1, 2, 3]), timestamp: None };
    for (i, (list, want)) in [
        (Blocked { blocked_acis: vec![unread.clone()], ..Default::default() }, vec![ADA]),
        (Blocked { blocked_acis: vec![BlockedAci::default(), aci(BOB)], ..Default::default() }, vec![ADA, BOB]),
        (Blocked { acis_binary: vec![vec![]], ..Default::default() }, vec![ADA]),
        (Blocked { acis: vec!["not one".into()], ..Default::default() }, vec![ADA]),
        (Blocked { blocked_e164s: vec![BlockedE164::default()], ..new(&[BOB]) }, vec![ADA, BOB]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut us = Ours::with(&format!("unread-{i}"), &[ADA]).await;
        assert_eq!(us.after(list).await, want, "{i}");
    }
}

/// Sent as an empty one, it would unblock everybody on the phone too; told
/// to core as one, everybody here.
#[tokio::test]
async fn a_list_we_cant_read_from_our_own_database_says_nothing() {
    let mut us = Ours::with("damaged", &[ADA]).await;
    for device in [1, 2] {
        let device = DeviceId::new(device).unwrap();
        assert!(us.0.is_blocked(&Thread::Contact(ServiceId::Aci(ADA.into()))).await.unwrap());
        assert_eq!(block_list_answer(device, us.0.blocked().await).is_some(), device == DeviceId::new(1).unwrap());
    }
    us.damaged().await;
    for device in [1, 2] {
        assert_eq!(block_list_answer(DeviceId::new(device).unwrap(), us.0.blocked().await), None);
    }
    for list in [Blocked::default(), new(&[BOB])] {
        let body = ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::Blocked(list)), ..Default::default() });
        assert!(event_of(&mut us.0, &body).await.is_none());
    }
}

#[tokio::test]
async fn other_messages_say_nothing_of_it() {
    let mut us = Ours::with("others", &[ADA]).await;
    for body in [ContentBody::SynchronizeMessage(SyncMessage::default()), ContentBody::DataMessage(Default::default())] {
        assert!(event_of(&mut us.0, &body).await.is_none());
    }
    assert_eq!(people(&us.0).await.unwrap(), [mapping::aci_of(ADA)].into());
}

/// presage's answer to another device that asks. Ours is a linked device:
/// it says nothing, as the list would replace the phone's.
#[tokio::test]
async fn only_a_primary_device_answers_with_a_list() {
    let blocked = || Ok::<_, String>(vec![Thread::Contact(ServiceId::Aci(ADA.into())), Thread::Group(GROUP)]);
    let device = |d: u8| DeviceId::new(d).unwrap();
    assert_eq!(block_list_answer(device(2), blocked()), None);
    let list = block_list_answer(device(1), blocked()).unwrap();
    // In both formats, for Signal's apps of before and after.
    assert_eq!((&list.acis, &list.acis_binary), (&vec![ADA.to_string()], &vec![ADA.as_bytes().to_vec()]));
    assert_eq!(list.blocked_acis, [BlockedAci { timestamp: None, ..aci(ADA) }]);
    assert_eq!((&list.group_ids, &list.blocked_groups), (&vec![group_id()], &vec![BlockedGroup { group_id: Some(group_id()), timestamp: None }]));
    // And one of ours reads it.
    let mut us = Ours::with("answer", &[BOB]).await;
    assert_eq!(us.after(list).await, [ADA]);
}
