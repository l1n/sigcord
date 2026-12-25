//! 1:1 disappearing timers in presage's store.
//!
//! presage puts each 1:1 chat's stored timer, with its version, on every
//! message we send there, and Signal's apps take a message whose version is
//! at least theirs as setting the chat's timer. A contact presage learned
//! from the storage service is stored as "off, version 2": a default, not
//! something the phone said. Sent as is, it turns off a chat's
//! disappearing messages (seen 2026-12-14). And since presage only takes a
//! timer with a higher version, it also keeps the real one out when it
//! arrives at version 2.

use crate::Mgr;
use guild_core::backend::BackendEvent;
use guild_core::ids::Aci;
use presage::libsignal_service::protocol::ServiceId;
use presage::store::ContentsStore;
use tokio::sync::mpsc::UnboundedSender;

/// presage's default for a contact whose timer nobody told it.
const UNKNOWN: (u32, u32) = (0, 2);

/// Timers presage holds only as its default become version 0: lower than
/// any Signal app's, so our messages there never change the chat's timer,
/// and the first real one (from a message, or the phone's history) wins.
/// Every start (cheap): the storage service can bring new contacts.
pub(crate) async fn forget_unknown(m: &Mgr) {
    let mut s = m.store().clone();
    let Ok(contacts) = m.store().contacts().await else { return };
    let mut n = 0;
    for mut c in contacts.flatten() {
        if (c.expire_timer, c.expire_timer_version) == UNKNOWN {
            c.expire_timer_version = 0;
            match s.save_contact(&c).await {
                Ok(()) => n += 1,
                Err(e) => tracing::warn!("could not reset a contact's unknown timer: {e}"),
            }
        }
    }
    if n > 0 {
        tracing::info!("reset {n} 1:1 timers presage only had as its default");
    }
}

/// The phone's own timers (from the history it sent, or a backup), where newer than
/// what presage has. Shown in the app too.
pub(crate) async fn from_phone(m: &Mgr, ev: &UnboundedSender<BackendEvent>, timers: Vec<(Aci, u32, u32)>) {
    let mut s = m.store().clone();
    for (aci, secs, version) in timers {
        let Some(uuid) = crate::mapping::uuid_of(&aci) else { continue };
        let id = ServiceId::Aci(uuid.into());
        let Ok(Some(mut c)) = s.contact_by_id(&id).await else { continue };
        // The same version with another time: ours was heard live, later.
        if version < c.expire_timer_version || (version == c.expire_timer_version && secs != c.expire_timer) {
            continue;
        }
        c.expire_timer = secs;
        c.expire_timer_version = version;
        if let Err(e) = s.save_contact(&c).await {
            tracing::warn!("could not keep a 1:1 timer from the phone: {e}");
            continue;
        }
        let _ = ev.send(BackendEvent::TimerBefore { peer: aci, timer: (secs > 0).then_some(secs) });
    }
}
