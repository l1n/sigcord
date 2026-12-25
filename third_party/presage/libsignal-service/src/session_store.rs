use async_trait::async_trait;
use libsignal_core::DeviceId;
use libsignal_protocol::{
    ProtocolAddress, ServiceId, SessionStore, SessionUsabilityRequirements,
    SignalProtocolError,
};

use crate::{content::ServiceError, push_service::DEFAULT_DEVICE_ID};

/// This is additional functions required to handle
/// session deletion. It might be a candidate for inclusion into
/// the bigger `SessionStore` trait.
#[async_trait(?Send)]
pub trait SessionStoreExt: SessionStore {
    /// Get the IDs of all known sub devices with active sessions for a recipient.
    ///
    /// This should return every device except for the main device [DEFAULT_DEVICE_ID].
    async fn get_sub_device_sessions(
        &self,
        name: &ServiceId,
    ) -> Result<Vec<DeviceId>, SignalProtocolError>;

    /// Remove a session record for a recipient ID + device ID tuple.
    async fn delete_session(
        &self,
        address: &ProtocolAddress,
    ) -> Result<(), SignalProtocolError>;

    /// Remove the session records corresponding to all devices of a recipient
    /// ID.
    ///
    /// Returns the number of deleted sessions.
    async fn delete_all_sessions(
        &self,
        address: &ServiceId,
    ) -> Result<usize, SignalProtocolError>;

    /// Remove a session record for a recipient ID + device ID tuple.
    async fn delete_service_addr_device_session(
        &self,
        address: &ProtocolAddress,
    ) -> Result<usize, SignalProtocolError> {
        let mut count = 0;
        match self.delete_session(address).await {
            Ok(()) => {
                count += 1;
            },
            Err(SignalProtocolError::SessionNotFound(_)) => (),
            Err(e) => return Err(e),
        }

        Ok(count)
    }

    /// sigcord: whether we can write to a device as things are. Its record
    /// may hold archived sessions only, which just open what comes.
    /// (Signal-Android's `containsSession`.)
    async fn has_usable_session(
        &self,
        address: &ProtocolAddress,
    ) -> Result<bool, SignalProtocolError> {
        Ok(self.load_session(address).await?.is_some_and(|s| {
            s.has_usable_sender_chain(
                std::time::SystemTime::now(),
                SessionUsabilityRequirements::NotStale,
            )
            .unwrap_or(false)
        }))
    }

    /// sigcord: the sub devices to write to, as Signal's apps have it: those
    /// with a session we can use. The server names any we leave out that are
    /// still there; asking for the keys of one that's gone would fail.
    async fn get_usable_sub_devices(
        &self,
        name: &ServiceId,
    ) -> Result<Vec<DeviceId>, SignalProtocolError> {
        let mut usable = vec![];
        for device in self.get_sub_device_sessions(name).await? {
            let address =
                ProtocolAddress::new(name.service_id_string(), device);
            if self.has_usable_session(&address).await? {
                usable.push(device);
            }
        }
        Ok(usable)
    }

    /// sigcord: archives a device's active session, if it has one, as
    /// Signal's apps do where upstream deleted the record: what the device
    /// sent before still opens. Whether there was one.
    async fn archive_session(
        &mut self,
        address: &ProtocolAddress,
    ) -> Result<bool, SignalProtocolError> {
        let Some(mut session) = self.load_session(address).await? else {
            return Ok(false);
        };
        if session.session_version().is_err() {
            return Ok(false);
        }
        session.archive_current_state()?;
        self.store_session(address, &session).await?;
        Ok(true)
    }

    async fn compute_safety_number(
        &self,
        local_address: &ServiceId,
        address: &ServiceId,
    ) -> Result<String, ServiceError>
    where
        Self: Sized + libsignal_protocol::IdentityKeyStore,
    {
        let addr = crate::cipher::get_preferred_protocol_address(
            self,
            address,
            *DEFAULT_DEVICE_ID,
        )
        .await?;
        let ident = self
            .get_identity(&addr)
            .await?
            .ok_or(SignalProtocolError::UntrustedIdentity(addr))?;
        let local = self
            .get_identity_key_pair()
            .await
            .expect("valid local identity");
        let fp = libsignal_protocol::Fingerprint::new(
            2,
            5200,
            local_address.raw_uuid().as_bytes(),
            local.identity_key(),
            address.raw_uuid().as_bytes(),
            &ident,
        )?;
        Ok(fp.display_string()?)
    }
}
