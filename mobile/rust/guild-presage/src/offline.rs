//! Tests only: an account that never reaches Signal. One whose database is
//! named here links to a made-up account when told the phone said yes,
//! gets its history from a server of the test's, and never connects.

use crate::Mgr;
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::prelude::{ProfileKey, Uuid};
use presage::libsignal_service::protocol::{IdentityKey, KeyPair};
use presage::libsignal_service::provisioning::NewDeviceRegistration;
use presage::libsignal_service::push_service::ServiceIds;
use presage::manager::RegistrationData;
use presage::Manager;
use presage_store_sqlite::SqliteStore;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::Notify;

#[derive(Clone)]
pub(crate) struct Offline {
    /// Where the history comes from (`http://…`).
    pub server: String,
    /// The phone said yes.
    pub scanned: Arc<Notify>,
    /// Who it links to, and the key the phone sends.
    pub aci: Uuid,
    pub key: Option<[u8; 32]>,
    /// The account's entropy pool, if the phone sends that.
    pub pool: Option<String>,
}

static HERE: LazyLock<Mutex<HashMap<PathBuf, Offline>>> = LazyLock::new(Default::default);

pub(crate) fn at(db: &Path) -> Option<Offline> {
    HERE.lock().unwrap().get(db).cloned()
}

pub(crate) fn put(db: &Path, o: Offline) {
    HERE.lock().unwrap().insert(db.to_owned(), o);
}

/// In place of presage's `wait_for_scan`: a made-up code, scanned when the
/// test says so.
pub(crate) async fn wait(o: Offline, on_url: impl FnOnce(url::Url)) -> Result<(), std::convert::Infallible> {
    on_url("sgnl://linkdevice?uuid=made-up&pub_key=made-up".parse().expect("a URL"));
    o.scanned.notified().await;
    Ok(())
}

/// In place of presage's `link_secondary_device`: the same from where
/// Signal has registered the device.
pub(crate) async fn link(
    o: Offline,
    store: SqliteStore,
    name: String,
    on_registered: impl FnOnce(&RegistrationData),
) -> Result<Mgr, presage::Error<<SqliteStore as presage::store::Store>::Error>> {
    let mut rng = rand::rng();
    let (a, p) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng));
    let data = NewDeviceRegistration {
        phone_number: "+12025550123".parse().expect("a number"),
        device_id: 2.try_into().expect("a device"),
        registration_id: 7,
        pni_registration_id: 8,
        service_ids: ServiceIds { aci: o.aci, pni: Uuid::from_u128(9) },
        aci_private_key: a.private_key,
        aci_public_key: IdentityKey::new(a.public_key),
        pni_private_key: p.private_key,
        pni_public_key: IdentityKey::new(p.public_key),
        profile_key: ProfileKey::create([5; 32]),
        account_entropy_pool: o.pool.map(|p| p.parse().expect("a pool")),
        ephemeral_backup_key: o.key,
        read_receipts: Some(true),
    };
    // Not translated: made up, for tests.
    Manager::finish_linking(store, SignalServers::Production, name, "made up".into(), data, on_registered).await
}
