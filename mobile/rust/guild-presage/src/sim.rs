//! Simulated Signal devices for offline tests: each a libsignal store and
//! an address, no network. Clones share one store, as presage's do (its
//! clones share a database), so code that clones its store works the same
//! here. A store can be made slow (every session read and write waits a
//! turn) and can hold its next session write until let go, to reproduce
//! what interleaved tasks do to a session. A device can have a sender
//! certificate made for it and open what's sealed to it.

use async_trait::async_trait;
use futures::FutureExt as _;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::protocol::{
    kem, message_decrypt, message_encrypt, process_prekey_bundle, sealed_sender_decrypt, CiphertextMessage, DeviceId, Direction, GenericSignedPreKey as _,
    IdentityChange, IdentityKey, IdentityKeyPair, IdentityKeyStore, InMemIdentityKeyStore, InMemKyberPreKeyStore, InMemPreKeyStore, InMemSenderKeyStore,
    InMemSignedPreKeyStore, KeyPair, KyberPreKeyId, KyberPreKeyRecord, KyberPreKeyStore, PreKeyBundle, PreKeyId, PreKeyRecord, PreKeyStore, ProtocolAddress,
    PublicKey, SenderCertificate, SenderKeyRecord, SenderKeyStore, ServerCertificate, ServiceId, SessionRecord, SessionStore, SignalProtocolError,
    SignedPreKeyId, SignedPreKeyRecord, SignedPreKeyStore, Timestamp,
};
use presage::libsignal_service::session_store::SessionStoreExt;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::SystemTime;
use tokio::sync::oneshot;

type R<T> = Result<T, SignalProtocolError>;

struct Inner {
    ids: InMemIdentityKeyStore,
    pre: InMemPreKeyStore,
    signed: InMemSignedPreKeyStore,
    kyber: InMemKyberPreKeyStore,
    sender: InMemSenderKeyStore,
    sessions: BTreeMap<(String, u32), Vec<u8>>,
    slow: bool,
    hold: Option<oneshot::Receiver<()>>,
    holding: bool,
}

/// One device's libsignal store; clones share it.
#[derive(Clone)]
pub(crate) struct Store(Rc<RefCell<Inner>>);

fn now<T>(f: impl std::future::Future<Output = T>) -> T {
    f.now_or_never().expect("in-memory stores don't wait")
}

impl Store {
    fn new(ids: IdentityKeyPair, registration_id: u32) -> Self {
        Store(Rc::new(RefCell::new(Inner {
            ids: InMemIdentityKeyStore::new(ids, registration_id),
            pre: InMemPreKeyStore::new(),
            signed: InMemSignedPreKeyStore::new(),
            kyber: InMemKyberPreKeyStore::new(),
            sender: InMemSenderKeyStore::new(),
            sessions: BTreeMap::new(),
            slow: false,
            hold: None,
            holding: false,
        })))
    }

    /// Every session read and write waits a turn of the scheduler, as
    /// presage's database does.
    pub fn slow(&self) {
        self.0.borrow_mut().slow = true;
    }

    /// The next session write waits until the returned sender is used (or dropped).
    pub fn hold_next_write(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        self.0.borrow_mut().hold = Some(rx);
        tx
    }

    /// Whether a write is waiting on [`hold_next_write`].
    pub fn holding(&self) -> bool {
        self.0.borrow().holding
    }

    pub fn session(&self, a: &ProtocolAddress) -> Option<SessionRecord> {
        let key = (a.name().to_string(), u32::from(a.device_id()));
        self.0.borrow().sessions.get(&key).map(|b| SessionRecord::deserialize(b).unwrap())
    }

    async fn turn(&self) {
        if self.0.borrow().slow {
            tokio::task::yield_now().await;
        }
    }
}

#[async_trait(?Send)]
impl SessionStore for Store {
    async fn load_session(&self, a: &ProtocolAddress) -> R<Option<SessionRecord>> {
        self.turn().await;
        Ok(self.session(a))
    }

    async fn store_session(&mut self, a: &ProtocolAddress, record: &SessionRecord) -> R<()> {
        let hold = self.0.borrow_mut().hold.take();
        if let Some(rx) = hold {
            self.0.borrow_mut().holding = true;
            let _ = rx.await;
            self.0.borrow_mut().holding = false;
        }
        self.turn().await;
        let key = (a.name().to_string(), u32::from(a.device_id()));
        self.0.borrow_mut().sessions.insert(key, record.serialize()?);
        Ok(())
    }
}

#[async_trait(?Send)]
impl SessionStoreExt for Store {
    async fn get_sub_device_sessions(&self, name: &ServiceId) -> R<Vec<DeviceId>> {
        let name = name.service_id_string();
        let inner = self.0.borrow();
        Ok(inner.sessions.keys().filter(|(n, d)| *n == name && *d != 1).filter_map(|(_, d)| DeviceId::new(*d as u8).ok()).collect())
    }

    async fn delete_session(&self, a: &ProtocolAddress) -> R<()> {
        self.0.borrow_mut().sessions.remove(&(a.name().to_string(), u32::from(a.device_id())));
        Ok(())
    }

    async fn delete_all_sessions(&self, name: &ServiceId) -> R<usize> {
        let name = name.service_id_string();
        let mut inner = self.0.borrow_mut();
        let before = inner.sessions.len();
        inner.sessions.retain(|(n, _), _| *n != name);
        Ok(before - inner.sessions.len())
    }
}

#[async_trait(?Send)]
impl IdentityKeyStore for Store {
    async fn get_identity_key_pair(&self) -> R<IdentityKeyPair> {
        now(self.0.borrow().ids.get_identity_key_pair())
    }
    async fn get_local_registration_id(&self) -> R<u32> {
        now(self.0.borrow().ids.get_local_registration_id())
    }
    async fn save_identity(&mut self, a: &ProtocolAddress, k: &IdentityKey) -> R<IdentityChange> {
        now(self.0.borrow_mut().ids.save_identity(a, k))
    }
    async fn is_trusted_identity(&self, a: &ProtocolAddress, k: &IdentityKey, d: Direction) -> R<bool> {
        now(self.0.borrow().ids.is_trusted_identity(a, k, d))
    }
    async fn get_identity(&self, a: &ProtocolAddress) -> R<Option<IdentityKey>> {
        now(self.0.borrow().ids.get_identity(a))
    }
}

#[async_trait(?Send)]
impl PreKeyStore for Store {
    async fn get_pre_key(&self, id: PreKeyId) -> R<PreKeyRecord> {
        now(self.0.borrow().pre.get_pre_key(id))
    }
    async fn save_pre_key(&mut self, id: PreKeyId, r: &PreKeyRecord) -> R<()> {
        now(self.0.borrow_mut().pre.save_pre_key(id, r))
    }
    async fn remove_pre_key(&mut self, id: PreKeyId) -> R<()> {
        now(self.0.borrow_mut().pre.remove_pre_key(id))
    }
}

#[async_trait(?Send)]
impl SignedPreKeyStore for Store {
    async fn get_signed_pre_key(&self, id: SignedPreKeyId) -> R<SignedPreKeyRecord> {
        now(self.0.borrow().signed.get_signed_pre_key(id))
    }
    async fn save_signed_pre_key(&mut self, id: SignedPreKeyId, r: &SignedPreKeyRecord) -> R<()> {
        now(self.0.borrow_mut().signed.save_signed_pre_key(id, r))
    }
}

#[async_trait(?Send)]
impl KyberPreKeyStore for Store {
    async fn get_kyber_pre_key(&self, id: KyberPreKeyId) -> R<KyberPreKeyRecord> {
        now(self.0.borrow().kyber.get_kyber_pre_key(id))
    }
    async fn save_kyber_pre_key(&mut self, id: KyberPreKeyId, r: &KyberPreKeyRecord) -> R<()> {
        now(self.0.borrow_mut().kyber.save_kyber_pre_key(id, r))
    }
    async fn mark_kyber_pre_key_used(&mut self, id: KyberPreKeyId, ec: SignedPreKeyId, base: &PublicKey) -> R<()> {
        now(self.0.borrow_mut().kyber.mark_kyber_pre_key_used(id, ec, base))
    }
}

#[async_trait(?Send)]
impl SenderKeyStore for Store {
    async fn store_sender_key(&mut self, a: &ProtocolAddress, id: Uuid, r: &SenderKeyRecord) -> R<()> {
        now(self.0.borrow_mut().sender.store_sender_key(a, id, r))
    }
    async fn load_sender_key(&mut self, a: &ProtocolAddress, id: Uuid) -> R<Option<SenderKeyRecord>> {
        now(self.0.borrow_mut().sender.load_sender_key(a, id))
    }
}

/// One simulated device: its account (ACI), device id and store.
#[derive(Clone)]
pub(crate) struct Device {
    pub aci: Uuid,
    pub addr: ProtocolAddress,
    pub store: Store,
    registration_id: u32,
}

impl Device {
    pub fn new(aci: &str, device: u8) -> Self {
        let aci = Uuid::parse_str(aci).unwrap();
        let ids = IdentityKeyPair::generate(&mut rand::rng());
        let registration_id = 100 + u32::from(device) + (aci.as_bytes()[15] as u32) * 10;
        Device { aci, addr: Self::address(aci, device), store: Store::new(ids, registration_id), registration_id }
    }

    /// Another device of the same account (its identity key is the account's).
    pub fn sibling(&self, device: u8) -> Self {
        let ids = now(self.store.get_identity_key_pair()).unwrap();
        let registration_id = self.registration_id + 1000 + u32::from(device);
        Device { aci: self.aci, addr: Self::address(self.aci, device), store: Store::new(ids, registration_id), registration_id }
    }

    pub fn address(aci: Uuid, device: u8) -> ProtocolAddress {
        ProtocolAddress::new(ServiceId::Aci(aci.into()).service_id_string(), DeviceId::new(device).unwrap())
    }

    pub fn service_id(&self) -> ServiceId {
        ServiceId::Aci(self.aci.into())
    }

    pub fn device(&self) -> u32 {
        u32::from(self.addr.device_id())
    }

    pub fn registration_id(&self) -> u32 {
        self.registration_id
    }

    /// Fresh prekeys, as the server would hand them out for this device.
    pub async fn bundle(&self) -> PreKeyBundle {
        bundle_of(&self.store, self.registration_id, self.addr.device_id()).await
    }

    /// Start a session with `other` from its prekeys (we're the one to write first).
    pub async fn start_session(&self, other: &Device) {
        let b = other.bundle().await;
        process_prekey_bundle(&other.addr, &self.addr, &mut self.store.clone(), &mut self.store.clone(), &b, SystemTime::now(), &mut rand::rng()).await.unwrap();
    }

    pub async fn encrypt(&self, to: &ProtocolAddress, ptext: &[u8]) -> R<CiphertextMessage> {
        message_encrypt(ptext, to, &self.addr, &mut self.store.clone(), &mut self.store.clone(), SystemTime::now(), &mut rand::rng()).await
    }

    pub async fn decrypt(&self, from: &ProtocolAddress, msg: &CiphertextMessage) -> R<Vec<u8>> {
        let s = self.store.clone();
        message_decrypt(msg, from, &self.addr, &mut s.clone(), &mut s.clone(), &mut s.clone(), &s.clone(), &mut s.clone(), &mut rand::rng()).await
    }

    /// A sender certificate for this device, from a server of its own; and
    /// that server's trust root, to check it with.
    pub fn certificate(&self) -> (SenderCertificate, PublicKey) {
        let mut rng = rand::rng();
        let (root, server) = (KeyPair::generate(&mut rng), KeyPair::generate(&mut rng));
        let server_cert = ServerCertificate::new(1, server.public_key, &root.private_key, &mut rng).unwrap();
        let ids = now(self.store.get_identity_key_pair()).unwrap();
        let expires = Timestamp::from_epoch_millis(guild_core::ids::now_ms() + 3_600_000);
        let cert = SenderCertificate::new(self.aci.to_string(), None, *ids.public_key(), self.addr.device_id(), expires, server_cert, &server.private_key, &mut rng).unwrap();
        (cert, root.public_key)
    }

    /// Open a sealed-sender message to this device: who sent it (account,
    /// device) and what (padded).
    pub async fn open_sealed(&self, payload: &[u8], root: &PublicKey) -> R<(String, u32, Vec<u8>)> {
        let s = self.store.clone();
        let at = Timestamp::from_epoch_millis(guild_core::ids::now_ms());
        let r = sealed_sender_decrypt(payload, root, at, None, self.aci.to_string(), self.addr.device_id(), &mut s.clone(), &mut s.clone(), &mut s.clone(), &s.clone(), &mut s.clone()).await?;
        Ok((r.sender_uuid, u32::from(r.device_id), r.message))
    }
}

/// Fresh prekeys for the device with this store, kept in it.
pub(crate) async fn bundle_of<S>(store: &S, registration_id: u32, device: DeviceId) -> PreKeyBundle
where
    S: IdentityKeyStore + PreKeyStore + SignedPreKeyStore + KyberPreKeyStore + Clone,
{
    let mut rng = rand::rng();
    let ids = store.get_identity_key_pair().await.unwrap();
    let mut s = store.clone();
    let n: u32 = rand::random::<u32>() % 100_000 + 1;
    let pre = KeyPair::generate(&mut rng);
    let signed = KeyPair::generate(&mut rng);
    let sig = ids.private_key().calculate_signature(&signed.public_key.serialize(), &mut rng).unwrap();
    let kyber = KyberPreKeyRecord::generate(kem::KeyType::Kyber1024, n.into(), ids.private_key()).unwrap();
    let at = Timestamp::from_epoch_millis(guild_core::ids::now_ms());
    s.save_pre_key(n.into(), &PreKeyRecord::new(n.into(), &pre)).await.unwrap();
    s.save_signed_pre_key(n.into(), &SignedPreKeyRecord::new(n.into(), at, &signed, &sig)).await.unwrap();
    s.save_kyber_pre_key(n.into(), &kyber).await.unwrap();
    PreKeyBundle::new(
        registration_id,
        device,
        Some((n.into(), pre.public_key)),
        n.into(),
        signed.public_key,
        sig.to_vec(),
        n.into(),
        kyber.public_key().unwrap(),
        kyber.signature().unwrap(),
        *ids.identity_key(),
    )
    .unwrap()
}
