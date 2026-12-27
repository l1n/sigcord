//! Notification profiles (see DESIGN.md, Notification profiles): what the
//! apps draw and do, and telling our other devices of ours.

use super::*;
use crate::notify_profiles::page::{Allowed, List, Naming, Page, Sign};
use crate::notify_profiles::{Kind, Op, Shared};

impl Client {
    /// The clock where this device is, where the demo's start couldn't be
    /// given it (`ClientOptions::zone`).
    pub fn set_zone(&self, zone: crate::local_clock::Zone) {
        self.inner.engine.lock().unwrap().set_zone(zone);
    }

    /// Every profile: the menu's list, and Settings'. [`Change::NotifyProfiles`]
    /// says when to ask again.
    pub fn notify_profiles(&self, clock24: bool) -> List {
        self.inner.engine.lock().unwrap().profile_list(clock24)
    }

    /// The one that's on, for the sign by our name.
    pub fn notify_profile_on(&self, clock24: bool) -> Option<Sign> {
        self.inner.engine.lock().unwrap().profile_sign(clock24)
    }

    /// One's page; None once it's deleted.
    pub fn notify_profile(&self, id: &str, clock24: bool) -> Option<Page> {
        self.inner.engine.lock().unwrap().profile_page(id, clock24)
    }

    /// The box for a name: a new one's, or `id`'s.
    pub fn notify_profile_naming(&self, id: Option<&str>) -> Naming {
        self.inner.engine.lock().unwrap().profile_naming(id)
    }

    /// Whom `id` can let through, by a search.
    pub fn notify_profile_places(&self, id: &str, query: &str) -> Vec<Allowed> {
        self.inner.engine.lock().unwrap().profile_places_for(id, query)
    }

    /// Do what was pressed. The profile it made, if it did.
    pub fn change_notify_profile(&self, op: &Op) -> CResult<Option<String>> {
        let made = self.inner.engine.lock().unwrap().change_profile(op).map_err(|e| ClientError::Invalid(e.into()))?;
        self.inner.profiles_telling.lock().unwrap().fresh = true;
        self.emit(vec![Change::NotifyProfiles]);
        Ok(made)
    }

    /// Whether a call from this chat rings here: the notification profile
    /// that's on may hold it back. Asked as it comes.
    pub fn call_rings(&self, group: &GroupId) -> bool {
        self.inner.engine.lock().unwrap().profile_lets(group, Kind::Call)
    }

    /// Tell our other devices what changed, as with the folders
    /// (client/server_folders.rs).
    pub(super) fn tell_profiles(&self) {
        let told: Option<Shared> = {
            let e = self.inner.engine.lock().unwrap();
            e.profiles_to_tell().filter(|_| e.is_connected())
        };
        let Some(told) = told else { return };
        if !self.inner.profiles_telling.lock().unwrap().now() {
            return;
        }
        let c = self.clone();
        self.inner.rt.spawn(async move {
            let sent = c.inner.backend.send_app_payload_as(&c.me(), crate::notify_profiles::encode(&told), crate::backend::Carry::Quiet).await;
            let know = server_folders::they_know(sent);
            if know {
                c.inner.engine.lock().unwrap().profiles_told(&told);
            }
            c.inner.profiles_telling.lock().unwrap().done(know);
        });
    }

    /// Another of our devices tells us what it knows.
    pub(super) fn profiles_payload(&self, e: &mut Engine, from: &Aci, bytes: &[u8]) -> Vec<Change> {
        if from != e.me() {
            return vec![];
        }
        match crate::notify_profiles::decode(bytes) {
            Some(theirs) => e.profiles_heard(&theirs),
            None => {
                tracing::info!("notification profiles: couldn't read what another of our devices sent");
                vec![]
            }
        }
    }
}
