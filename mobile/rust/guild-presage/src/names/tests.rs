//! With presage's real store and a made-up account; what Signal would
//! answer comes from the test, so nothing connects.

use super::*;
use crate::{emit_group, emit_store};
use guild_core::backend::BackendError;
use presage::libsignal_service::groups_v2::AccessRequired;
use presage::libsignal_service::profile_name::ProfileName;
use presage::libsignal_service::Profile;
use presage::manager::{contact_seen, ContactSaved};
use presage::model::contacts::Contact as Stored;
use presage::model::groups::{AccessControl, Member, RequestingMember};
use presage::store::StateStore;
use presage_store_sqlite::OnNewIdentity;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::LocalSet;

const ME: u128 = 0x5e1f_0000_0000_4000_8000_0000_0000_0001;
const ADA: u128 = 0xada0_0000_0000_4000_8000_0000_0000_0002;
const BO: u128 = 0xb000_0000_0000_4000_8000_0000_0000_0003;
const MK: [u8; 32] = [3; 32];

fn aci(who: u128) -> LAci {
    Uuid::from_u128(who).into()
}

fn key(n: u8) -> ProfileKey {
    ProfileKey::create([n; 32])
}

async fn store(name: &str) -> SqliteStore {
    let dir = std::env::temp_dir().join(format!("guild-names-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), OnNewIdentity::Trust).await.unwrap()
}

/// A made-up account, as presage loads one.
async fn account(name: &str) -> Mgr {
    let mut s = store(name).await;
    let data = serde_json::json!({
        "signal_servers": "Staging",
        "device_name": "test",
        "phone_number": "+12025550123".parse::<presage::libsignal_service::prelude::phonenumber::PhoneNumber>().unwrap(),
        "uuid": Uuid::from_u128(ME),
        "pni": Uuid::from_u128(9),
        "password": "made up",
        "device_id": 2,
        "registration_id": 7,
        "pni_registration_id": 8,
        "profile_key": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [5; 32]),
    });
    s.save_registration_data(&serde_json::from_str(&data.to_string()).unwrap()).await.unwrap();
    presage::Manager::load_registered(s).await.unwrap()
}

fn group(revision: u32, members: &[(u128, u8)], asking: &[(u128, u8)]) -> Group {
    Group {
        title: "Notices".into(),
        avatar: String::new(),
        disappearing_messages_timer: None,
        access_control: Some(AccessControl {
            attributes: AccessRequired::Administrator,
            members: AccessRequired::Member,
            add_from_invite_link: AccessRequired::Administrator,
            member_label: AccessRequired::Member,
        }),
        revision,
        members: members
            .iter()
            .map(|(who, k)| Member {
                aci: aci(*who),
                role: presage::libsignal_service::groups_v2::Role::Default,
                profile_key: key(*k),
                joined_at_revision: 0,
                label: None,
                label_emoji: None,
            })
            .collect(),
        pending_members: vec![],
        requesting_members: asking.iter().map(|(who, k)| RequestingMember { aci: aci(*who), profile_key: key(*k), timestamp: 0 }).collect(),
        invite_link_password: vec![],
        description: None,
        announcements_only: Some(false),
        terminated: Some(false),
    }
}

/// Signal, as far as names go: what it answers now, and who was asked for.
#[derive(Clone)]
struct Signal {
    answer: Rc<Cell<Answer>>,
    asked: Rc<RefCell<Vec<u128>>>,
}

#[derive(Clone, Copy)]
enum Answer {
    Called(&'static str),
    Gone,
    Dropped,
}
use Answer::*;

impl Answer {
    fn give(self) -> BResult<Option<String>> {
        match self {
            Called(n) => Ok(Some(n.into())),
            Gone => Err(BackendError::Other("Service error: Not found.".into())),
            Dropped => Err(BackendError::Other("websocket closed".into())),
        }
    }
}

impl Signal {
    fn of(st: &State, answer: Answer) -> Signal {
        let s = Signal { answer: Rc::new(Cell::new(answer)), asked: Default::default() };
        let me = s.clone();
        *st.names.fake.borrow_mut() = Some(Rc::new(move |who| {
            me.asked.borrow_mut().push(Uuid::from(who).as_u128());
            me.answer.get().give()
        }));
        s
    }

    fn says(&self, answer: Answer) {
        self.answer.set(answer);
    }

    /// Who was asked for since last looked.
    fn asked(&self) -> Vec<u128> {
        std::mem::take(&mut self.asked.borrow_mut())
    }
}

/// A desk to work at: the account, its events and Signal's answers.
struct Desk {
    m: Mgr,
    st: Rc<State>,
    ev: Events,
    rx: UnboundedReceiver<BackendEvent>,
    signal: Signal,
    /// The waits between tries; dropping one's sender ends it.
    pauses: UnboundedReceiver<Pause>,
}

impl Desk {
    async fn new(name: &str, answer: Answer) -> Desk {
        let st = Rc::new(State::default());
        let (ev, rx) = unbounded_channel();
        let (tx, pauses) = unbounded_channel();
        *st.names.pauses.borrow_mut() = Some(tx);
        Desk { m: account(name).await, signal: Signal::of(&st, answer), st, ev, rx, pauses }
    }

    async fn group(&self, g: Group) {
        self.m.store().save_group(MK, g).await.unwrap();
        emit_group(&self.m, &self.ev, &self.st, MK).await;
    }

    /// The queue is drained, as after every connection.
    async fn connect(&self) {
        self.st.names.connected();
        emit_store(&self.m, &self.ev, &self.st).await;
    }

    /// Once every lookup begun is done: whose names core heard.
    async fn heard(&mut self) -> Vec<(u128, String)> {
        loop {
            let asking = self.st.names.asked.borrow().values().any(|(_, w)| matches!(w, Went::Asking));
            if !asking {
                break;
            }
            tokio::task::yield_now().await;
        }
        names(&mut self.rx)
    }
}

/// The next of what's bound to come, or a failure that says it didn't.
async fn next<T>(rx: &mut UnboundedReceiver<T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(60), rx.recv()).await.expect("nothing came").expect("closed")
}

fn names(rx: &mut UnboundedReceiver<BackendEvent>) -> Vec<(u128, String)> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|e| match e {
            BackendEvent::Contact { contact } => Some((mapping::uuid_of(&contact.aci).unwrap().as_u128(), contact.name)),
            _ => None,
        })
        .collect()
}

/// Someone let into a group (or asking to be) while we're connected: their
/// name is looked up then, not on the next connection.
#[tokio::test]
async fn someone_joining_while_were_connected_gets_their_name() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("joining", Called("Ada")).await;
            d.group(group(1, &[(ME, 1)], &[])).await;
            assert_eq!(d.signal.asked(), vec![], "not connected yet");
            d.connect().await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![], vec![]), "nobody but us");
            d.group(group(2, &[(ME, 1)], &[(ADA, 2)])).await;
            assert_eq!(d.heard().await, vec![(ADA, "Ada".into())], "asking to be let in");
            // Their key is known from asking, so their photo can be had too.
            assert_eq!(crate::admin::profile_key_of(&d.m, aci(ADA)).await.map(|k| k.bytes), Some([2; 32]));
            d.signal.says(Called("Bo"));
            d.group(group(3, &[(ME, 1), (ADA, 2), (BO, 3)], &[])).await;
            assert_eq!(d.heard().await, vec![(BO, "Bo".into())]);
            assert_eq!(d.signal.asked(), vec![ADA, BO], "each asked for once");
        })
        .await;
}

/// The network's failure is tried again on the next connection. Signal's
/// "no such profile" isn't, by anything, until their key changes.
#[tokio::test]
async fn a_failed_lookup_is_tried_again_and_a_missing_profile_isnt() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("failed", Dropped).await;
            d.group(group(1, &[(ME, 1), (ADA, 2)], &[])).await;
            d.connect().await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![], vec![ADA]));
            // Again at once: no, it waits for its next try.
            emit_store(&d.m, &d.ev, &d.st).await;
            spoke(&d.m, &d.ev, &d.st, MK, Uuid::from_u128(ADA)).await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![], vec![]));
            d.st.names.disconnected();
            d.signal.says(Called("Ada"));
            d.connect().await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![(ADA, "Ada".into())], vec![ADA]));

            d.signal.says(Gone);
            d.group(group(2, &[(ME, 1), (ADA, 2), (BO, 3)], &[])).await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![], vec![BO]));
            d.signal.says(Called("Bo"));
            d.connect().await;
            spoke(&d.m, &d.ev, &d.st, MK, Uuid::from_u128(BO)).await;
            d.group(group(3, &[(ME, 1), (ADA, 2), (BO, 3)], &[])).await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![], vec![]));
            d.group(group(4, &[(ME, 1), (ADA, 2), (BO, 4)], &[])).await;
            assert_eq!((d.heard().await, d.signal.asked()), (vec![(BO, "Bo".into())], vec![BO]));
        })
        .await;
}

/// It's tried again on the same connection too, by itself, waiting longer
/// each time and then not at all, until she writes.
#[tokio::test]
async fn a_failed_lookup_is_tried_again_by_itself_with_growing_pauses() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("pauses", Dropped).await;
            d.group(group(1, &[(ME, 1), (ADA, 2)], &[])).await;
            d.connect().await;
            let mut waited = vec![];
            for _ in PAUSES {
                let (how_long, go) = next(&mut d.pauses).await;
                assert_eq!(d.signal.asked(), vec![ADA], "one try before each pause");
                waited.push(how_long);
                drop(go);
            }
            assert!(waited.is_sorted_by(|a, b| a < b), "{waited:?}");
            while !d.st.names.gave_up(Uuid::from_u128(ADA)) {
                tokio::task::yield_now().await;
            }
            assert_eq!((d.signal.asked(), d.pauses.try_recv().is_err()), (vec![ADA], true), "the last try");
            spoke(&d.m, &d.ev, &d.st, MK, Uuid::from_u128(ADA)).await;
            let (how_long, go) = next(&mut d.pauses).await;
            assert_eq!((d.signal.asked(), how_long), (vec![ADA], PAUSES[0]), "from the start");
            d.signal.says(Called("Ada"));
            drop(go);
            while !matches!(next(&mut d.rx).await, BackendEvent::Contact { contact } if contact.name == "Ada") {}
            assert_eq!(d.signal.asked(), vec![ADA]);
        })
        .await;
}

/// A pause that outlives its connection asks nothing: the next one did.
#[tokio::test]
async fn a_pause_ends_with_its_connection() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("ends", Dropped).await;
            d.group(group(1, &[(ME, 1), (ADA, 2)], &[])).await;
            d.connect().await;
            let (_, old) = next(&mut d.pauses).await;
            d.st.names.disconnected();
            d.connect().await;
            let (_, new) = next(&mut d.pauses).await;
            assert_eq!(d.signal.asked(), vec![ADA, ADA], "once a connection");
            drop(old);
            for _ in 0..100 {
                tokio::task::yield_now().await;
            }
            assert_eq!((d.signal.asked(), d.pauses.try_recv().is_err()), (vec![], true));
            drop(new);
            assert_eq!(next(&mut d.pauses).await.0, PAUSES[1]);
            assert_eq!(d.signal.asked(), vec![ADA]);
        })
        .await;
}

/// A lookup still out when the connection drops fails only after the next
/// one is up: it's done again on that, as nothing else would.
#[tokio::test]
async fn a_lookup_that_outlived_its_connection_is_done_again() {
    let (s, st, (ev, mut rx)) = (store("outlived").await, State::default(), unbounded_channel());
    st.names.connected();
    let tries = Cell::new(0);
    let fetch = async |_: Person| {
        tries.set(tries.get() + 1);
        if tries.get() > 1 {
            return Called("Ada").give();
        }
        st.names.disconnected();
        st.names.connected();
        Dropped.give()
    };
    look_up(&s, &ev, &st, vec![(aci(ADA), key(2))], &fetch).await;
    assert_eq!((names(&mut rx), tries.get()), (vec![(ADA, "Ada".into())], 2));
}

fn profile(given: &str) -> Profile {
    Profile { name: Some(ProfileName { given_name: given.into(), family_name: None }), avatar: Some("profiles/a".into()), ..Default::default() }
}

type StoreError = <SqliteStore as presage::store::Store>::Error;

/// What presage does with a message bringing `k`, Signal answering `p`.
async fn message(s: &SqliteStore, saved: &ContactSaved, k: u8, timer: Option<(u32, u32)>, p: Profile) {
    let fetch = |_| async move { Ok::<_, presage::Error<StoreError>>(p) };
    contact_seen(s.clone(), saved, aci(ADA).into(), key(k), timer, fetch).await.unwrap();
}

async fn ada(s: &SqliteStore) -> Stored {
    s.contact_by_id(&aci(ADA).into()).await.unwrap().expect("a contact")
}

/// The user's case: a first message from someone new. presage saves them
/// seconds after we've had the message, and core is told as it does: their
/// name, and that their profile can be had after all.
#[tokio::test]
async fn a_new_persons_name_is_told_as_soon_as_its_saved() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("first", Gone).await;
            let (tx, saved) = unbounded_channel();
            d.m.contact_saved().tell(tx);
            tokio::task::spawn_local(listen(Rc::new(RefCell::new(d.m.clone())), d.ev.clone(), d.st.clone(), saved));
            let who = mapping::aci_of(Uuid::from_u128(ADA));
            // Asked before (with an older key): not there.
            d.st.misses.note(&who, &Gone.give());
            message(d.m.store(), d.m.contact_saved(), 2, Some((3600, 4)), profile("Ada")).await;
            let told = [next(&mut d.rx).await, next(&mut d.rx).await];
            assert!(matches!(&told[0], BackendEvent::Contact { contact } if contact.aci == who && contact.name == "Ada"), "{told:?}");
            assert!(matches!(&told[1], BackendEvent::ProfileChanged { who: w } if *w == who), "{told:?}");
            assert!(d.st.misses.recent::<()>(&who).is_none());
            let c = ada(d.m.store()).await;
            assert_eq!((c.expire_timer, c.expire_timer_version), (3600, 4));
            // The profile is kept: their card needs no second fetch, and a
            // new name in it can be told from one of ours.
            assert_eq!(stored(d.m.store(), (aci(ADA), key(2))).await.as_deref(), Some("Ada"));
            // Her next message, same key: nothing new.
            message(d.m.store(), d.m.contact_saved(), 2, Some((3600, 4)), profile("Ada")).await;
            assert!(d.rx.try_recv().is_err());
        })
        .await;
}

/// First met in a group: its disappearing messages aren't our 1:1 chat's.
#[tokio::test]
async fn someone_met_in_a_group_brings_no_timer() {
    let s = store("met").await;
    message(&s, &Default::default(), 2, None, profile("Ada")).await;
    let c = ada(&s).await;
    // Version 0: whatever timer the chat has wins (timers.rs).
    assert_eq!((c.expire_timer, c.expire_timer_version), (0, 0));
}

/// A new profile key brings a new profile, not a new person: their number
/// (without it they'd be a message request again), our name for them, the
/// chat's timer and what we checked of their safety number stay.
#[tokio::test]
async fn a_new_profile_key_keeps_the_rest_of_the_contact() {
    use presage::proto::{verified, Verified};
    let mut s = store("rekey").await;
    let number = || "+12025550100".parse().ok();
    let mut c = Stored {
        uuid: Uuid::from_u128(ADA),
        phone_number: number(),
        name: "Aunt Ada".into(),
        verified: Verified { identity_key: Some(vec![5; 33]), state: Some(verified::State::Verified.into()), ..Default::default() },
        profile_key: vec![2; 32],
        expire_timer: 60,
        expire_timer_version: 7,
        inbox_position: 3,
        avatar: None,
    };
    s.save_contact(&c).await.unwrap();
    s.save_profile(c.uuid, key(2), profile("Ada"), chrono::Utc::now()).await.unwrap();
    let told = ContactSaved::default();
    let (tx, mut rx) = unbounded_channel();
    told.tell(tx);
    message(&s, &told, 4, Some((0, 1)), profile("Ada L")).await;
    let now = ada(&s).await;
    assert_eq!((now.name.as_str(), &now.phone_number, now.profile_key.as_slice()), ("Aunt Ada", &number(), &[4; 32][..]));
    assert_eq!((now.expire_timer, now.expire_timer_version, now.inbox_position), (60, 7, 3));
    assert_eq!((now.verified.identity_key, now.verified.state), (Some(vec![5; 33]), Some(verified::State::Verified.into())));
    assert_eq!(rx.try_recv(), Ok(c.uuid), "their photo may be new");

    // Called by their own profile's name: that follows it.
    for (was, k) in [("Ada L", 5), ("+12025550100", 6), ("", 7)] {
        c.name = was.into();
        s.save_contact(&c).await.unwrap();
        message(&s, &told, k, None, profile(&format!("Ada {k}"))).await;
        assert_eq!(ada(&s).await.name, format!("Ada {k}"), "was {was:?}");
        if k == 5 {
            s.save_profile(c.uuid, key(5), profile("Ada 5"), chrono::Utc::now()).await.unwrap();
        }
    }
    // One with no name in it takes nothing away.
    message(&s, &told, 8, None, Profile::default()).await;
    assert_eq!(ada(&s).await.name, "Ada 7");
}

/// Nobody announces a new profile name. It's seen when their profile is
/// fetched again (daily, when shown), and is their name here then, unless
/// we call them something else.
#[tokio::test]
async fn a_new_profile_name_is_theirs_everywhere() {
    let (mut s, (ev, mut rx)) = (store("renamed").await, unbounded_channel());
    let some = |n: &str| Some(n.to_string());
    renamed(&s, &ev, aci(ADA), some("Ada"), some("Ada")).await;
    renamed(&s, &ev, aci(ADA), None, some("Ada")).await;
    renamed(&s, &ev, aci(ADA), some("Ada"), None).await;
    assert_eq!(names(&mut rx), vec![]);
    renamed(&s, &ev, aci(ADA), some("Ada"), some("Grace")).await;
    assert_eq!(names(&mut rx), vec![(ADA, "Grace".into())], "only met in a group: no contact");
    message(&s, &Default::default(), 2, None, profile("Ada")).await;
    renamed(&s, &ev, aci(ADA), some("Ada"), some("Grace")).await;
    assert_eq!((names(&mut rx), ada(&s).await.name.as_str()), (vec![(ADA, "Grace".into())], "Grace"));
    let mut c = ada(&s).await;
    c.name = "Aunt Ada".into();
    s.save_contact(&c).await.unwrap();
    renamed(&s, &ev, aci(ADA), some("Grace"), some("Ada")).await;
    assert_eq!((names(&mut rx), ada(&s).await.name.as_str()), (vec![], "Aunt Ada"));
}

/// A contact the phone's list has no name for is looked up as well.
#[tokio::test]
async fn a_contact_without_a_name_is_looked_up() {
    LocalSet::new()
        .run_until(async {
            let mut d = Desk::new("nameless", Called("Ada")).await;
            message(d.m.store(), &Default::default(), 2, None, Profile::default()).await;
            d.connect().await;
            assert_eq!(d.heard().await.pop(), Some((ADA, "Ada".into())));
        })
        .await;
}
