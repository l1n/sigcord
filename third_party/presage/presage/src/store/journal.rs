//! sigcord: what's been decrypted and isn't saved by the app yet.
//!
//! Decrypting a message moves its session on, so the same envelope never
//! opens again: from then on the plaintext is all there is. It's written here
//! in the transaction that moves the session on, before Signal hears that we
//! have it, and stays until the app says it has saved what became of it. See
//! sigcord's docs/design/broken-sessions.md, "Until core has saved it".

use std::future::Future;

use libsignal_service::prelude::Content;

use super::{StateStore, Thread};

/// Handed on as often as this, alone, and the app never came to save it:
/// it's what ends the app, and is left out.
pub const TRIES: u32 = 3;

/// A message in the journal, as handed on with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Journaled {
    /// Later ones have higher ids, whatever becomes of the database.
    pub id: i64,
    /// From the journal: this process, or an earlier one, didn't get to
    /// hand it on or the app didn't get to save it.
    pub again: bool,
    /// An earlier process had handed it on, so its person may have been
    /// told of it.
    pub told: bool,
}

pub trait Journal: StateStore + Sized {
    /// This store, for opening one envelope: all its protocol stores write
    /// goes into one transaction, which [`Journal::end_envelope`] commits.
    /// Dropped before that, nothing happened.
    fn begin_envelope(&self) -> impl Future<Output = Result<Self, Self::StateStoreError>>;

    /// Commits what opening it wrote, with the content in the journal. Its
    /// id there.
    fn end_envelope(
        self,
        content: Option<&Content>,
    ) -> impl Future<Output = Result<Option<i64>, Self::StateStoreError>>;

    /// What's in the journal and this process hasn't handed on, with how
    /// often it was handed on again: in order.
    fn unsaved(&self) -> impl Future<Output = Result<Vec<(i64, u32)>, Self::StateStoreError>>;

    /// One of them (none if it's been saved since), and whether an earlier
    /// process had handed it on.
    fn journaled(
        &self,
        id: i64,
    ) -> impl Future<Output = Result<Option<(Content, bool)>, Self::StateStoreError>>;

    /// Those up to `to`, from `from`, are about to be handed on again.
    fn trying(
        &self,
        from: i64,
        to: i64,
    ) -> impl Future<Output = Result<(), Self::StateStoreError>>;

    /// It's not to be handed on again.
    fn set_aside(&self, id: i64) -> impl Future<Output = Result<(), Self::StateStoreError>>;

    /// This process hands it on now (in memory).
    fn handing_on(&self, id: i64);

    /// The app is about to get it, and may tell its person: written down
    /// first. `copy`: where the store's own copy is, which goes at once.
    fn told(
        &self,
        id: i64,
        copy: Option<(&Thread, u64)>,
    ) -> impl Future<Output = Result<(), Self::StateStoreError>>;

    /// The app has saved everything up to this one.
    fn saved(&self, up_to: i64) -> impl Future<Output = Result<(), Self::StateStoreError>>;

    /// This one is of no use to the app.
    fn forget(&self, id: i64) -> impl Future<Output = Result<(), Self::StateStoreError>>;
}
