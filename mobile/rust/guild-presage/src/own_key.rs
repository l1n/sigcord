//! Our own profile key, which everything about us is encrypted with: the
//! name, the photo, and who may send to us sealed. The phone makes a new one
//! when the person blocks somebody who had it, and names it in the account's
//! record in Signal's storage, which we read at each start and whenever it
//! changes (chats.rs). See docs/design/own-profile.md, Our profile key.

use crate::{me_of, Mgr};
use guild_core::backend::BackendEvent;
use presage::libsignal_service::prelude::ProfileKey;
use presage::libsignal_service::proto::{storage_record::Record, StorageRecord};
use tokio::sync::mpsc::UnboundedSender;

/// The key the account's record names, if it's one.
fn named(records: &[StorageRecord]) -> Option<ProfileKey> {
    let key = records.iter().find_map(|r| match &r.record {
        Some(Record::Account(a)) => Some(&a.profile_key),
        _ => None,
    })?;
    Some(ProfileKey::create(key[..].try_into().ok()?))
}

/// Goes over to the phone's key, if `records` name another than ours. False
/// if it couldn't be kept: we go on with the old one until it can.
pub(crate) async fn follow(m: &Mgr, ev: &UnboundedSender<BackendEvent>, records: &[StorageRecord]) -> bool {
    let Some(key) = named(records) else { return true };
    match m.follow_profile_key(key).await {
        Ok(false) => true,
        Ok(true) => {
            tracing::info!("the phone made a new profile key: it's ours now");
            // What we show of ourselves was read with the old one.
            let _ = ev.send(BackendEvent::ProfileChanged { who: me_of(m) });
            true
        }
        Err(e) => {
            tracing::warn!("couldn't keep the phone's new profile key: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect_tests::{a_folder, linked};
    use presage::libsignal_service::proto::{AccountRecord, ContactRecord};
    use presage::Manager;
    use tokio::sync::mpsc::unbounded_channel;

    fn account(profile_key: Vec<u8>) -> Vec<StorageRecord> {
        let of = |r| StorageRecord { record: Some(r) };
        vec![of(Record::Contact(ContactRecord { profile_key: vec![9; 32], ..Default::default() })), of(Record::Account(AccountRecord { profile_key, ..Default::default() }))]
    }

    fn key(m: &Mgr) -> [u8; 32] {
        m.registration_data().profile_key().get_bytes()
    }

    /// Linked before the person blocked somebody: the record is read at the
    /// start, and a manager already running has the key at once.
    #[tokio::test]
    async fn a_new_key_is_used_at_once_and_kept() {
        let dir = a_folder();
        let m = linked(&dir).await;
        let (running, before) = (m.clone(), key(&m));
        let (ev, mut told) = unbounded_channel();
        assert!(follow(&m, &ev, &account(vec![6; 32])).await);
        assert_ne!(before, [6; 32]);
        assert_eq!((key(&m), key(&running)), ([6; 32], [6; 32]));
        assert_eq!(told.try_recv().unwrap(), BackendEvent::ProfileChanged { who: me_of(&m) });
        let opened_again: Mgr = Manager::load_registered(m.store().clone()).await.unwrap();
        assert_eq!(key(&opened_again), [6; 32]);
        // The same one again is nothing new.
        assert!(follow(&m, &ev, &account(vec![6; 32])).await);
        assert!(told.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_record_without_a_key_changes_nothing() {
        let dir = a_folder();
        let m = linked(&dir).await;
        let before = key(&m);
        let (ev, mut told) = unbounded_channel();
        for records in [account(vec![]), account(vec![6; 31]), account(vec![6; 33]), account(vec![6; 32])[..1].to_vec(), vec![]] {
            assert!(follow(&m, &ev, &records).await);
        }
        assert_eq!(key(&m), before);
        assert!(told.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
