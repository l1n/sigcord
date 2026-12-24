//! sigcord: a file of ours (see SIGCORD-PATCH.md). The contact a message's
//! profile key gives us, moved here from `registered.rs` so it can say when
//! it's saved, and be tested without a connection.

use std::future::Future;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use libsignal_service::prelude::{phonenumber::Mode, Uuid};
use libsignal_service::protocol::{Aci, ServiceId};
use libsignal_service::zkgroup::profiles::ProfileKey;
use libsignal_service::{Profile, ServiceIdExt};
use tokio::sync::mpsc::UnboundedSender;
use tracing::{debug, info};

use crate::model::contacts::Contact;
use crate::store::ContentsStore;

/// Whom to tell of contacts saved in the background, some time after the
/// message that brought their profile key was handed out.
#[derive(Clone, Default)]
pub struct ContactSaved(Arc<RwLock<Option<UnboundedSender<Uuid>>>>);

impl ContactSaved {
    /// From now on, to `tx` (and no longer to whoever was told before).
    pub fn tell(&self, tx: UnboundedSender<Uuid>) {
        *self.0.write().expect("poisoned") = Some(tx);
    }

    fn saved(&self, who: Uuid) {
        if let Some(tx) = &*self.0.read().expect("poisoned") {
            let _ = tx.send(who);
        }
    }
}

/// Save `sender` as a contact, by the profile `fetch` gets, if they're new
/// or their profile key is, and tell `saved`. `timer`: the 1:1 chat's
/// (seconds, version), if the message was in it. A contact we had keeps
/// what it had: only the key is new, and the name if it was the profile's.
pub async fn contact_seen<S, F, Fut, E>(
    mut store: S,
    saved: &ContactSaved,
    sender: ServiceId,
    profile_key: ProfileKey,
    timer: Option<(u32, u32)>,
    fetch: F,
) -> Result<(), E>
where
    S: ContentsStore,
    F: FnOnce(Aci) -> Fut,
    Fut: Future<Output = Result<Profile, E>>,
    E: From<S::ContentsStoreError>,
{
    let old_key = store.profile_key(&sender).await?;
    if store.contact_by_id(&sender).await?.is_some()
        && old_key.is_some_and(|p| p.bytes == profile_key.bytes)
    {
        return Ok(());
    }
    let Some(aci) = sender.aci() else {
        debug!("not storing profile for PNI contact");
        return Ok(());
    };
    let profile = fetch(aci).await?;
    let uuid: Uuid = aci.into();
    let name = |p: &Profile| p.name.as_ref().map(|n| n.to_string()).unwrap_or_default();
    let new_name = name(&profile);
    // Read again: the fetch takes seconds, and a sync may have saved them.
    let contact = match store.contact_by_id(&sender).await? {
        Some(mut contact) => {
            let old_profile = match old_key {
                Some(key) => store.profile(uuid, key).await?,
                None => None,
            };
            // The name was their own, or a stand-in for one: not the
            // address book's, nor a nickname.
            let was_theirs = contact.name.trim().is_empty()
                || old_profile.is_some_and(|p| name(&p) == contact.name)
                || contact
                    .phone_number
                    .as_ref()
                    .is_some_and(|n| n.format().mode(Mode::E164).to_string() == contact.name);
            if was_theirs && !new_name.trim().is_empty() {
                contact.name = new_name;
            }
            contact.profile_key = profile_key.bytes.to_vec();
            contact
        }
        None => {
            // Version 0: whatever timer the chat turns out to have wins.
            let (expire_timer, expire_timer_version) = timer.unwrap_or_default();
            Contact {
                uuid,
                phone_number: None,
                name: new_name,
                profile_key: profile_key.bytes.to_vec(),
                expire_timer,
                expire_timer_version,
                inbox_position: 0,
                avatar: None,
                verified: Default::default(),
            }
        }
    };
    store.save_contact(&contact).await?;
    // With the key, which has to be there before anyone hears of it.
    store
        .save_profile(uuid, profile_key, profile, Utc::now())
        .await?;
    info!("saved a contact by their profile key");
    saved.saved(uuid);
    Ok(())
}
