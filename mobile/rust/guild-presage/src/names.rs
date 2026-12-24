//! What people are called, found while we're connected (docs/design/names.md).
//!
//! Signal gives a name only with the person's profile key, so it comes
//! after they do: with their first message (presage saves the contact some
//! seconds later, `ContactSaved`), or with the group they're in (looked up
//! here). Core is told as soon as there's a name.
//!
//! Each person is asked about once per profile key. One Signal has no
//! profile for isn't asked again (there are hundreds, on every start); one
//! whose lookup failed on the way is: after each of `PAUSES`, and on the
//! next connection. After the last, only when they speak or their group
//! changes.

use crate::{mapping, other, Mgr, State};
use guild_core::backend::{BResult, BackendEvent, Contact};
use presage::libsignal_service::prelude::{ProfileKey, Uuid};
use presage::libsignal_service::protocol::{Aci as LAci, ServiceId};
use presage::model::groups::Group;
use presage::store::ContentsStore;
use presage_store_sqlite::SqliteStore;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

type Events = UnboundedSender<BackendEvent>;
pub(crate) type Person = (LAci, ProfileKey);

/// How long to wait before each new try on the same connection.
const PAUSES: [Duration; 4] = [Duration::from_secs(60), Duration::from_secs(5 * 60), Duration::from_secs(30 * 60), Duration::from_secs(2 * 3600)];

#[derive(Clone, Copy, PartialEq)]
enum Went {
    Asking,
    /// They have a name, or Signal says there's none to be had.
    Answered,
    /// The network's failure, not an answer: to be tried again by itself.
    Failed,
    /// It failed each time, after every pause.
    GaveUp,
}

/// For the tests: each pause, and what ends it.
#[cfg(test)]
type Pause = (Duration, tokio::sync::oneshot::Sender<()>);

#[derive(Default)]
pub(crate) struct Names {
    /// Whom we asked about, with which key.
    asked: RefCell<HashMap<Uuid, ([u8; 32], Went)>>,
    online: Cell<bool>,
    /// Counts connections: a lookup that failed on an earlier one is tried
    /// again on this.
    connection: Cell<u32>,
    #[cfg(test)]
    fake: RefCell<Option<Rc<dyn Fn(LAci) -> BResult<Option<String>>>>>,
    #[cfg(test)]
    pauses: RefCell<Option<UnboundedSender<Pause>>>,
}

impl Names {
    /// Signal's queue is drained: lookups go through from here on.
    pub(crate) fn connected(&self) {
        self.online.set(true);
        self.connection.set(self.connection.get().wrapping_add(1));
        self.asked.borrow_mut().retain(|_, (_, went)| !matches!(went, Went::Failed | Went::GaveUp));
    }

    pub(crate) fn disconnected(&self) {
        self.online.set(false);
    }

    /// Whether to ask about `who` now; if so, it's ours to do.
    fn take(&self, st: &State, (who, key): &Person) -> bool {
        let uuid = Uuid::from(*who);
        let mut asked = self.asked.borrow_mut();
        match asked.get(&uuid) {
            Some((k, _)) if *k != key.bytes => st.misses.forget(&mapping::aci_of(uuid)),
            Some((_, Went::GaveUp)) => {}
            Some(_) => return false,
            None => {}
        }
        asked.insert(uuid, (key.bytes, Went::Asking));
        true
    }

    /// How asking about them went, if it's still about this key.
    fn went(&self, (who, key): &Person, went: Went) {
        if let Some((k, w)) = self.asked.borrow_mut().get_mut(&Uuid::from(*who)) {
            if *k == key.bytes {
                *w = went;
            }
        }
    }

    /// Those of `people` whose lookup failed are to be `went` now.
    fn failed(&self, mut people: Vec<Person>, went: Went) -> Vec<Person> {
        people.retain(|(who, key)| matches!(self.asked.borrow().get(&Uuid::from(*who)), Some((k, Went::Failed)) if *k == key.bytes));
        people.iter().for_each(|p| self.went(p, went));
        people
    }

    fn gave_up(&self, who: Uuid) -> bool {
        matches!(self.asked.borrow().get(&who), Some((_, Went::GaveUp)))
    }

    async fn pause(&self, how_long: Duration) {
        #[cfg(test)]
        if let Some(tx) = self.pauses.borrow().clone() {
            let (go, gone) = tokio::sync::oneshot::channel();
            let _ = tx.send((how_long, go));
            let _ = gone.await;
            return;
        }
        tokio::time::sleep(how_long).await;
    }
}

/// Everyone in a group we have a key for: its members, and those asking to
/// be let in (whom an admin is shown by name).
pub(crate) fn people_of(g: &Group) -> Vec<Person> {
    let asking = g.requesting_members.iter().map(|r| (r.aci, r.profile_key));
    g.members.iter().map(|x| (x.aci, x.profile_key)).chain(asking).collect()
}

/// A contact with a key but no name (the phone's list has some).
pub(crate) fn nameless(c: &presage::model::contacts::Contact) -> Option<Person> {
    let key = <[u8; 32]>::try_from(c.profile_key.as_slice()).ok()?;
    c.name.trim().is_empty().then(|| (c.uuid.into(), ProfileKey::create(key)))
}

/// Find the names of those we don't know yet, in the background, trying
/// again what fails.
pub(crate) fn resolve(m: &Mgr, ev: &Events, st: &Rc<State>, mut people: Vec<Person>) {
    if !st.names.online.get() {
        return;
    }
    let me = m.registration_data().service_ids.aci();
    people.retain(|p| p.0 != me && st.names.take(st, p));
    if people.is_empty() {
        return;
    }
    let (m, ev, st) = (m.clone(), ev.clone(), st.clone());
    tokio::task::spawn_local(async move {
        let fetch = async |(who, key): Person| {
            #[cfg(test)]
            if let Some(f) = st.names.fake.borrow().clone() {
                return f(who);
            }
            let p = m.clone().retrieve_profile_by_uuid(who, key).await.map_err(other)?;
            Ok(p.name.map(|n| n.to_string()))
        };
        look_up(m.store(), &ev, &st, people.clone(), &fetch).await;
        for pause in PAUSES {
            people = st.names.failed(people, Went::Failed);
            if people.is_empty() {
                return;
            }
            let connection = st.names.connection.get();
            st.names.pause(pause).await;
            // The next connection asks about them itself.
            if !st.names.online.get() || st.names.connection.get() != connection {
                return;
            }
            people = st.names.failed(people, Went::Asking);
            look_up(m.store(), &ev, &st, people.clone(), &fetch).await;
        }
        st.names.failed(people, Went::GaveUp);
    });
}

async fn look_up(store: &SqliteStore, ev: &Events, st: &State, people: Vec<Person>, fetch: &impl AsyncFn(Person) -> BResult<Option<String>>) {
    for p in people {
        let id = ServiceId::from(p.0);
        let who = mapping::aci_of(p.0.into());
        let named = matches!(store.contact_by_id(&id).await, Ok(Some(c)) if !c.name.trim().is_empty());
        if named || st.misses.recent::<()>(&who).is_some() {
            st.names.went(&p, Went::Answered);
            continue;
        }
        loop {
            let connection = st.names.connection.get();
            if !st.names.online.get() {
                st.names.went(&p, Went::Failed);
                break;
            }
            let r = fetch(p).await;
            st.misses.note(&who, &r);
            match r {
                Ok(name) => {
                    st.names.went(&p, Went::Answered);
                    if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
                        let _ = ev.send(BackendEvent::Contact { contact: Contact { aci: who, name, number: None } });
                    }
                    break;
                }
                Err(_) if st.misses.recent::<()>(&who).is_some() => {
                    st.names.went(&p, Went::Answered);
                    break;
                }
                // The connection it was on dropped, and we have another.
                Err(_) if st.names.connection.get() != connection => {}
                Err(e) => {
                    tracing::debug!("profile lookup failed: {e}");
                    st.names.went(&p, Went::Failed);
                    break;
                }
            }
        }
    }
}

/// Someone wrote in a group: if we gave up on finding their name, start over.
pub(crate) async fn spoke(m: &Mgr, ev: &Events, st: &Rc<State>, mk: [u8; 32], who: Uuid) {
    if !st.names.gave_up(who) {
        return;
    }
    if let Ok(Some(g)) = m.store().group(mk).await {
        resolve(m, ev, st, people_of(&g).into_iter().filter(|p| Uuid::from(p.0) == who).collect());
    }
}

/// Pass on the contacts presage saves in the background, as they come.
pub(crate) async fn listen(cur: Rc<RefCell<Mgr>>, ev: Events, st: Rc<State>, mut saved: UnboundedReceiver<Uuid>) {
    while let Some(who) = saved.recv().await {
        let m = cur.borrow().clone();
        if who != m.registration_data().service_ids.aci {
            contact_saved(m.store(), &ev, &st, who).await;
        }
    }
}

/// Someone's first message, or their new profile key: their name is known
/// now, and their photo and About can be fetched, whatever we were told
/// when we had no key (or the old one).
async fn contact_saved(store: &SqliteStore, ev: &Events, st: &State, who: Uuid) {
    let Ok(Some(c)) = store.contact_by_id(&ServiceId::Aci(who.into())).await else { return };
    let aci = mapping::aci_of(who);
    st.misses.forget(&aci);
    let _ = ev.send(BackendEvent::Contact { contact: mapping::contact_of(&c) });
    let _ = ev.send(BackendEvent::ProfileChanged { who: aci });
}

/// Their profile's name as we last had it, before asking for it again.
pub(crate) async fn stored(store: &SqliteStore, (who, key): Person) -> Option<String> {
    store.profile(who.into(), key).await.ok().flatten()?.name.map(|n| n.to_string())
}

/// Their profile was fetched. A new name in it (nobody announces one) is
/// theirs everywhere, unless we call them something else (the phone's
/// address book, a nickname).
pub(crate) async fn renamed(store: &SqliteStore, ev: &Events, who: LAci, before: Option<String>, now: Option<String>) {
    let (Some(before), Some(now)) = (before, now) else { return };
    if before == now || now.trim().is_empty() {
        return;
    }
    let contact = match store.contact_by_id(&ServiceId::from(who)).await {
        Ok(Some(mut c)) if c.name == before || c.name.trim().is_empty() => {
            c.name = now;
            if let Err(e) = store.clone().save_contact(&c).await {
                tracing::warn!("could not keep a contact's new name: {e}");
            }
            mapping::contact_of(&c)
        }
        Ok(None) => Contact { aci: mapping::aci_of(who.into()), name: now, number: None },
        _ => return,
    };
    let _ = ev.send(BackendEvent::Contact { contact });
}

#[cfg(test)]
mod tests;
