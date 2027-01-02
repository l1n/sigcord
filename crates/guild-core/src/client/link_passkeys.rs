//! The admin passkeys of the call links we made (docs/design/calls.md, Call
//! links), by room. Without one its link can't be changed, deleted or run as
//! its admin ever again, and Signal gives none out twice. So they're in
//! messages.redb, for every app: written as the rest is, kept over a
//! restart, and in our own backups.

use super::{CResult, Client, ClientError};
use crate::ids::GroupId;
use crate::tr;

impl Client {
    /// Keep a new link's passkey, on the disk when this returns. Call it
    /// before the link is made: a room without its link costs nothing, a
    /// link without its passkey is out of its maker's hands.
    pub fn keep_link_passkey(&self, room: &GroupId, passkey: &[u8]) -> CResult<()> {
        let kept = self.keep_link_passkeys(&[(room.clone(), passkey.to_vec())])?;
        if kept != [true] {
            return Err(ClientError::Io(tr!("the call link's key couldn't be saved").into()));
        }
        Ok(())
    }

    /// Keep passkeys an earlier build had somewhere else. For each, whether
    /// it was read back from here the same: only those may go from there.
    pub fn keep_link_passkeys(&self, keys: &[(GroupId, Vec<u8>)]) -> CResult<Vec<bool>> {
        let store = self.inner.store.lock().unwrap().clone();
        let Some(store) = store else {
            if self.inner.opts.data_dir.is_some() {
                return Err(ClientError::Io(tr!("the message store isn't open", in "the file messages are kept in on this device").into()));
            }
            // Nothing of this client's is on disk: for this run only.
            let mut held = self.inner.link_passkeys.lock().unwrap();
            return Ok(keys.iter().map(|(room, p)| held.entry(room.clone()).or_insert_with(|| p.clone()) == p).collect());
        };
        let io = |e: crate::store::StoreError| ClientError::Io(e.to_string());
        store.put_link_passkeys(keys).map_err(io)?;
        keys.iter().map(|(room, p)| Ok(store.link_passkey(room).map_err(io)?.as_ref() == Some(p))).collect()
    }

    /// The passkey of the link whose room this is, if we made it.
    pub fn link_passkey(&self, room: &GroupId) -> CResult<Option<Vec<u8>>> {
        let store = self.inner.store.lock().unwrap().clone();
        match store {
            Some(s) => s.link_passkey(room).map_err(|e| ClientError::Io(e.to_string())),
            None => Ok(self.inner.link_passkeys.lock().unwrap().get(room).cloned()),
        }
    }
}
