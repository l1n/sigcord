//! sigcord: a file of ours (see SIGCORD-PATCH.md). Our own profile key. The
//! phone makes a new one when the person blocks somebody who had it.

use std::sync::{Arc, RwLock};

use libsignal_service::prelude::ProfileKey;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::serde::serde_profile_key;
use crate::store::Store;
use crate::{Error, Manager};

use super::{Registered, RegistrationData};

/// The same one for every clone of a manager, so that a running one goes
/// over to a new key too. Stored as the bare key was.
#[derive(Clone)]
pub(crate) struct OurKey(Arc<RwLock<ProfileKey>>);

impl OurKey {
    pub(crate) fn get(&self) -> ProfileKey {
        *self.0.read().expect("our key's lock poisoned")
    }
}

impl From<ProfileKey> for OurKey {
    fn from(key: ProfileKey) -> Self {
        Self(Arc::new(RwLock::new(key)))
    }
}

impl Serialize for OurKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde_profile_key::serialize(&self.get(), serializer)
    }
}

impl<'de> Deserialize<'de> for OurKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde_profile_key::deserialize(deserializer).map(Self::from)
    }
}

impl<S: Store> Manager<S, Registered> {
    /// Keeps the key the account's record names now, for the next start, and
    /// goes over to it: all that this manager and its clones send from here
    /// on carries it. Whether it's a new one.
    pub async fn follow_profile_key(&self, key: ProfileKey) -> Result<bool, Error<S::Error>> {
        let data = self.registration_data();
        if data.profile_key().get_bytes() == key.get_bytes() {
            return Ok(false);
        }
        let kept = RegistrationData {
            profile_key: key.into(),
            ..data.clone()
        };
        self.store.clone().save_registration_data(&kept).await?;
        *data.profile_key.0.write().expect("our key's lock poisoned") = key;
        Ok(true)
    }
}
