//! What a newly linked device gets from Signal's storage service, logged
//! step by step (counts only: never a name, a number or a message), so a
//! shared log says what came back and where it stopped (see DESIGN.md,
//! What a linked device restores).
//!
//! The phone's contacts, groups, pins, folders and archive come from the
//! storage service; message history only from a transfer (transfer.rs).

use crate::transfer::run::Files;
use crate::{Mgr, State};
use guild_core::backend::BackendEvent;
use presage::libsignal_service::protocol::ServiceId;
use presage::store::ContentsStore;
use std::rc::Rc;
use std::time::Instant;
use tokio::sync::mpsc::UnboundedSender;

/// Contacts in presage's store: how many, and how many with a profile key
/// (their name and photo, and sealed sender to them).
async fn contacts(m: &Mgr) -> (usize, usize) {
    let Ok(it) = m.store().contacts().await else { return (0, 0) };
    let (mut all, mut keyed) = (0, 0);
    for c in it.flatten() {
        all += 1;
        if matches!(m.store().profile_key(&ServiceId::Aci(c.uuid.into())).await, Ok(Some(_))) {
            keyed += 1;
        }
    }
    (all, keyed)
}

async fn groups(m: &Mgr) -> usize {
    m.store().groups().await.map(|it| it.flatten().count()).unwrap_or(0)
}

/// Just linked: read the phone's storage, then tell the app what it holds.
/// `files` says it's to be done, until it is: closed in the middle, or
/// with Signal's storage out of reach, it's done when next opened.
pub(crate) async fn after_link(m: Mgr, ev: UnboundedSender<BackendEvent>, st: Rc<State>, files: Files) {
    let started = Instant::now();
    tracing::info!("restore: reading Signal's storage service");
    let _ = ev.send(BackendEvent::SettingUp { on: true });
    match m.sync_from_storage_service().await {
        Ok(()) => {
            let (contacts, keyed) = contacts(&m).await;
            let groups = groups(&m).await;
            let ms = started.elapsed().as_millis() as u64;
            tracing::info!(contacts, with_profile_key = keyed, groups, ms, "restore: storage service read");
            files.set_up();
        }
        Err(e) => tracing::warn!(kind = "storage", ms = started.elapsed().as_millis() as u64, "restore: storage service sync failed: {}", crate::group_send::plain(&e.to_string())),
    }
    // The contacts it brought have presage's default timer.
    crate::timers::forget_unknown(&m).await;
    crate::emit_store(&m, &ev, &st).await;
    let _ = ev.send(BackendEvent::SettingUp { on: false });
    // Chat folders, pins, the archive and who is accepted (chats.rs).
    let _ = ev.send(BackendEvent::StorageChanged);
    // The phone's settings and installed sticker packs.
    st.asked_packs.set(true);
    crate::request_configuration(m.clone()).await;
    tracing::info!("restore: asked the phone for its settings and sticker packs");
}
