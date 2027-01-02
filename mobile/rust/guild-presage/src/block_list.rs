//! The phone's whole block list (docs/design/block-lists.md).

use crate::mapping;
use guild_core::backend::BackendEvent;
use guild_core::ids::Aci;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::sync_message::{Blocked, Content as SyncContent};
use presage::store::{ContentsStore, Thread};
use std::collections::BTreeSet;

/// Whom a list names.
#[derive(Debug, PartialEq)]
struct Named {
    acis: BTreeSet<Aci>,
    numbers: BTreeSet<String>,
    /// Whether we could read all of it.
    whole: bool,
}

/// Signal has the list in old fields and, since late 2026, in new ones that
/// replace them. Where the new one has anything, it alone counts, as in
/// Signal's apps: added up, somebody unblocked would stay blocked. Each kind
/// goes by itself (Android and iOS; Desktop asks of the whole list), so no
/// mix of old and new reads as nobody.
fn named(list: &Blocked) -> Named {
    let acis: Vec<Option<Aci>> = if !list.blocked_acis.is_empty() {
        list.blocked_acis.iter().map(|a| mapping::aci_from(None, a.aci_binary.as_ref())).collect()
    } else if !list.acis_binary.is_empty() {
        list.acis_binary.iter().map(|a| mapping::aci_from(None, Some(a))).collect()
    } else {
        list.acis.iter().map(|a| mapping::aci_from(Some(a), None)).collect()
    };
    let numbers: Vec<Option<String>> = if !list.blocked_e164s.is_empty() {
        list.blocked_e164s.iter().map(|n| n.e164.clone()).collect()
    } else {
        list.numbers.iter().cloned().map(Some).collect()
    };
    let whole = acis.iter().all(Option::is_some) && numbers.iter().all(Option::is_some);
    Named { acis: acis.into_iter().flatten().collect(), numbers: numbers.into_iter().flatten().collect(), whole }
}

/// The people presage has as blocked (it filters incoming messages by them).
pub(crate) async fn people<S: ContentsStore>(store: &S) -> Result<BTreeSet<Aci>, S::ContentsStoreError> {
    let blocked = store.blocked().await?.into_iter();
    Ok(blocked.filter_map(|t| if let Thread::Contact(ServiceId::Aci(a)) = t { Some(mapping::aci_of(a.into())) } else { None }).collect())
}

/// Our contacts with one of these numbers.
async fn with_numbers<S: ContentsStore>(store: &S, numbers: &BTreeSet<String>) -> Result<Vec<Aci>, S::ContentsStoreError> {
    if numbers.is_empty() {
        return Ok(vec![]);
    }
    let has = |c: &presage::model::contacts::Contact| c.phone_number.as_ref().is_some_and(|n| numbers.contains(&n.to_string()));
    Ok(store.contacts().await?.flatten().filter(has).map(|c| mapping::aci_of(c.uuid)).collect())
}

/// Takes a list from the phone into presage's: people on it are blocked, and
/// any other isn't, unless there's something in the list we couldn't read.
/// (Groups are left alone: blocked ones come with the phone's storage.) What
/// core hears of it.
pub(crate) async fn event_of<S: ContentsStore>(store: &mut S, body: &ContentBody) -> Option<BackendEvent> {
    let ContentBody::SynchronizeMessage(s) = body else { return None };
    let Some(SyncContent::Blocked(list)) = &s.content else { return None };
    let Named { acis: mut want, numbers, mut whole } = named(list);
    let had = match people(store).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("reading the blocked list: {e}");
            return None;
        }
    };
    match with_numbers(store, &numbers).await {
        Ok(people) => want.extend(people),
        Err(e) => {
            tracing::warn!("reading contacts for the blocked list: {e}");
            whole = false;
        }
    }
    if !whole {
        tracing::warn!("not all of the phone's blocked list can be read: nobody is unblocked by it");
        want.extend(had.iter().cloned());
    }
    for (who, blocked) in had.difference(&want).map(|a| (a, false)).chain(want.difference(&had).map(|a| (a, true))) {
        let Some(u) = mapping::uuid_of(who) else { continue };
        if let Err(e) = store.set_blocked(&Thread::Contact(ServiceId::Aci(u.into())), blocked).await {
            tracing::warn!("could not update the blocked list: {e}");
        }
    }
    Some(BackendEvent::BlockedList { acis: want.into_iter().collect() })
}

#[cfg(test)]
mod tests;
