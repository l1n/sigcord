use libsignal_service::configuration::SignalServers;
use libsignal_service::master_key::MasterKey;
use libsignal_service::prelude::PushService;
use libsignal_service::protocol::IdentityKeyPair;
use libsignal_service::provisioning::{
    link_device, wait_for_scan, NewDeviceRegistration, Scanned,
};
use libsignal_service::utils::phonenumber_from_signal;
use rand::{
    distr::{Alphanumeric, SampleString},
    rng,
};
use tracing::info;
use url::Url;

use crate::manager::registered::RegistrationData;
use crate::model::settings::Settings;
use crate::store::Store;
use crate::{Error, Manager};

use super::Registered;

/// Manager state where it is possible to link a new secondary device
pub struct Linking;

impl<S: Store> Manager<S, Linking> {
    /// sigcord: gets a code from Signal, hands its URL to `on_url`, and waits
    /// for the phone to scan it. Upstream's `link_secondary_device` did this
    /// first; apart from it, several codes can wait at once, and the store
    /// is left alone until one is scanned (see SIGCORD-PATCH.md).
    pub async fn wait_for_scan(
        signal_servers: SignalServers,
        on_url: impl FnOnce(Url),
    ) -> Result<Scanned, Error<S::Error>> {
        let push_service = PushService::new(signal_servers, None, crate::USER_AGENT);
        Ok(wait_for_scan(&mut rng(), push_service, on_url).await?)
    }

    /// Links this client as a secondary device from the device used to register the account (usually a phone).
    /// sigcord: with what that device sent on scanning a code
    /// ([`Self::wait_for_scan`]). The account's Storage Service isn't read
    /// here (see `finish_linking`).
    pub async fn link_secondary_device(
        mut store: S,
        signal_servers: SignalServers,
        device_name: String,
        scanned: Scanned,
        // sigcord: called once Signal has registered this device, before
        // anything of it is saved (see SIGCORD-PATCH.md).
        on_registered: impl FnOnce(&RegistrationData),
    ) -> Result<Manager<S, Registered>, Error<S::Error>> {
        // clear the database: the moment we start the process, old API credentials are invalidated
        // and you won't be able to use this client anyways
        store.clear_registration().await?;

        // generate a random alphanumeric 24 chars password
        let mut rng = rng();
        let password = Alphanumeric.sample_string(&mut rng, 24);

        let push_service = PushService::new(signal_servers, None, crate::USER_AGENT);

        let registration = link_device(
            &mut store.aci_protocol_store(),
            &mut store.pni_protocol_store(),
            &mut rng,
            push_service,
            &password,
            &device_name,
            scanned,
        )
        .await;

        match registration {
            Ok(data) => {
                Self::finish_linking(
                    store,
                    signal_servers,
                    device_name,
                    password,
                    data,
                    on_registered,
                )
                .await
            }
            Err(e) => {
                store.clear_registration().await?;
                Err(e.into())
            }
        }
    }

    /// sigcord: what linking does once Signal has registered this device,
    /// on its own so a test can start here with a made-up registration.
    /// The Storage Service isn't read here: that took over a minute on a
    /// phone, all of it looking like a link that hadn't worked. The caller
    /// reads it ([`Manager::sync_from_storage_service`]).
    #[doc(hidden)]
    pub async fn finish_linking(
        mut store: S,
        signal_servers: SignalServers,
        device_name: String,
        password: String,
        registration: NewDeviceRegistration,
        on_registered: impl FnOnce(&RegistrationData),
    ) -> Result<Manager<S, Registered>, Error<S::Error>> {
        let NewDeviceRegistration {
            phone_number,
            device_id,
            registration_id,
            pni_registration_id,
            service_ids,
            aci_private_key,
            aci_public_key,
            pni_private_key,
            pni_public_key,
            profile_key,
            account_entropy_pool,
            ephemeral_backup_key,
            read_receipts,
        } = registration;
        let registration_data = RegistrationData {
            signal_servers,
            device_name: Some(device_name),
            phone_number: phonenumber_from_signal(&phone_number),
            service_ids,
            password,
            device_id: Some(device_id.into()),
            registration_id,
            pni_registration_id: Some(pni_registration_id),
            profile_key: profile_key.into(),
            ephemeral_backup_key,
        };
        on_registered(&registration_data);

        store
            .set_aci_identity_key_pair(IdentityKeyPair::new(aci_public_key, aci_private_key))
            .await?;
        store
            .set_pni_identity_key_pair(IdentityKeyPair::new(pni_public_key, pni_private_key))
            .await?;
        store
            .store_master_key(
                account_entropy_pool
                    .as_ref()
                    .and_then(|aep| MasterKey::from_slice(aep.derive_svr_key().as_slice()).ok())
                    .as_ref(),
            )
            .await?;
        store
            .store_account_entropy_pool(account_entropy_pool.as_ref())
            .await?;

        store.save_registration_data(&registration_data).await?;
        info!(
            "successfully registered device {}",
            &registration_data.service_ids
        );

        let settings = Settings {
            read_receipts: read_receipts.unwrap_or(Settings::default().read_receipts),
            ..Default::default()
        };
        store.save_settings(&settings).await?;

        let registered = Registered::with_data(registration_data);
        *registered.settings.write().expect("settings lock poisoned") = settings;

        Ok(Manager {
            store,
            state: registered,
        })
    }
}
