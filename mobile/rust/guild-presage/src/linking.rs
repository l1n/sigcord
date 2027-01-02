//! Linking: several codes wait at once (guild_core::linking::codes says
//! when), and what the phone sends for the one it scans is linked with.

#[cfg(test)]
use crate::offline;
use crate::{group_send, transfer, Mgr};
use guild_core::linking::codes::{scanned, OnUrl};
use guild_core::linking::{Fresh, Trouble, Waiting};
use presage::libsignal_service::configuration::SignalServers;
use presage::libsignal_service::push_service::ServiceError;
use presage::libsignal_service::provisioning::ProvisioningError;
use presage::manager::RegistrationData;
use presage::Manager;
use presage_store_sqlite::SqliteStore;
use std::path::Path;

type Failed = presage::Error<<SqliteStore as presage::store::Store>::Error>;

/// Show codes until one is scanned, then link with it. Nothing in `store`
/// changes before that.
pub(crate) async fn link(
    _db: &Path,
    store: SqliteStore,
    name: String,
    fresh: &Fresh,
    say: impl Fn(Waiting),
    on_registered: impl FnOnce(&RegistrationData),
) -> Result<Mgr, Trouble> {
    #[cfg(test)]
    if let Some(o) = offline::at(_db) {
        scanned(fresh, say, |on_url| offline::wait(o.clone(), |url| on_url(shown(url)))).await?;
        return offline::link(o, store, name, on_registered).await.map_err(trouble);
    }
    let by = scanned(fresh, say, |on_url: OnUrl| {
        Manager::<SqliteStore, presage::manager::Linking>::wait_for_scan(SignalServers::Production, |url| on_url(shown(url)))
    })
    .await?;
    Manager::link_secondary_device(store, SignalServers::Production, name, by, on_registered).await.map_err(trouble)
}

/// The code as shown: with it, the phone offers to send our message history.
fn shown(mut url: url::Url) -> String {
    url.query_pairs_mut().append_pair("capabilities", transfer::LINK_CAPABILITIES);
    url.to_string()
}

/// What came of it. Signal's own app checks for room before it answers a
/// code, so that one is rare here: somebody linked another meanwhile.
fn trouble(e: Failed) -> Trouble {
    use presage::Error::ProvisioningError as P;
    match &e {
        P(ProvisioningError::ServiceError(ServiceError::DeviceLimitReached { .. })) => Trouble::NoRoom,
        P(ProvisioningError::MissingPhoneNumber) => Trouble::NoNumber,
        P(ProvisioningError::ServiceError(ServiceError::InvalidDeviceVerificationCode)) => Trouble::RanOut,
        _ => Trouble::of(&anyhow::anyhow!("{}", group_send::plain(&e.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::proto::ProvisionMessage;
    use presage::libsignal_service::provisioning::Scanned;

    /// Signal allows an account without a phone number, and its phone then
    /// sends neither that nor the keys that go with it.
    #[tokio::test]
    async fn an_account_without_a_number_is_told_so() {
        let store = SqliteStore::open("sqlite::memory:", presage_store_sqlite::OnNewIdentity::Trust).await.unwrap();
        let sent = ProvisionMessage { provisioning_code: Some("made up".into()), ..Default::default() };
        let e = Manager::link_secondary_device(store, SignalServers::Production, "test".into(), Scanned::made_up(sent), |_| panic!("not linked")).await;
        assert_eq!(e.err().map(trouble), Some(Trouble::NoNumber));
    }
}
