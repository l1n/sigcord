//! Call links we made (client/call_links.rs): the list, changing and
//! deleting one, what goes wrong, and what our other devices say.

use guild_core::backend::{Backend, BackendEvent, SyncedLink};
use guild_core::calls::links::*;
use guild_core::calls::{CallControl, CallEvent, DemoCalls, GroupCallPhase};
use guild_core::client::{Client, ClientOptions, LinkAsk};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

async fn start(me: &MockBackend) -> Client {
    Client::start(Arc::new(me.clone()), ClientOptions::default()).await
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

fn rename(name: &str) -> LinkChange {
    LinkChange::Rename { name: name.into() }
}

#[tokio::test]
async fn made_changed_and_deleted() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link(" Book  club ").await.unwrap();
    let one = |c: &Client| c.call_links().unwrap().into_iter().find(|l| l.room == a.room);
    let v = one(&c).unwrap();
    assert_eq!((v.title.as_str(), v.approval, v.can_change, v.can_delete), ("Book club", true, true, true), "made with approval, as Signal's");
    c.change_call_link(&calls, &a.room, &rename("Chess")).await.unwrap();
    c.change_call_link(&calls, &a.room, &LinkChange::Approval { on: false }).await.unwrap();
    let v = one(&c).unwrap();
    assert_eq!((v.title.as_str(), v.approval), ("Chess", false));
    // An empty name takes it away.
    c.change_call_link(&calls, &a.room, &rename(" ")).await.unwrap();
    assert_eq!(one(&c).unwrap().title, "Call link");
    // Delete: refused while its call is on, and the passkey stays.
    calls.join_call_link(&a.link).await.unwrap();
    let e = c.change_call_link(&calls, &a.room, &LinkChange::Delete).await.unwrap_err();
    assert!(e.contains("while its call is on"), "{e}");
    assert!(one(&c).is_some() && c.link_passkey(&a.room).unwrap().is_some());
    calls.leave_group();
    c.change_call_link(&calls, &a.room, &LinkChange::Delete).await.unwrap();
    assert!(one(&c).is_none() && c.link_passkey(&a.room).unwrap().is_none());
    assert!(calls.read_call_link(&a.link).await.is_err());
    // Its button pressed again.
    assert_eq!(c.change_call_link(&calls, &a.room, &LinkChange::Delete).await.unwrap_err(), NOT_NOW.text());
    c.shutdown();
}

/// Whatever goes wrong, the link and its passkey stay as they were.
#[tokio::test]
async fn a_failure_changes_nothing() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    let before = c.call_links().unwrap();
    for fail in [LinkFail::Offline, LinkFail::Status(403), LinkFail::Status(409), LinkFail::Status(500), LinkFail::Other("x".into())] {
        for change in [rename("Chess"), LinkChange::Approval { on: false }, LinkChange::Delete] {
            calls.fail_next_link(fail.clone());
            let e = c.change_call_link(&calls, &a.room, &change).await.unwrap_err();
            assert_eq!(e, fail.change_words(&change));
            assert_eq!(c.call_links().unwrap(), before);
            assert!(c.link_passkey(&a.room).unwrap().is_some());
        }
    }
    // Offline while looking them up: as last seen, and it says so.
    c.link_read(&a.link, Err(LinkFail::Offline)).unwrap();
    let v = &c.call_links().unwrap()[0];
    assert!(v.title == "Book club" && v.warning.as_ref().unwrap().contains("Couldn't check") && v.can_change);
    // Not asked again within the minute.
    assert!(c.links_to_read().unwrap().is_empty());
    c.shutdown();
}

#[tokio::test]
async fn deleted_elsewhere() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    // Found gone: it says so, and only Remove is offered.
    let v = c.link_read(&a.link, Err(LinkFail::Status(404))).unwrap();
    assert_eq!((v.state, v.can_change, v.can_delete, v.can_remove, v.can_join), (LinkState::Gone, false, false, true, false));
    c.link_remove(&a.room).unwrap();
    assert!(c.call_links().unwrap().is_empty() && c.link_passkey(&a.room).unwrap().is_none());

    // Another device says it deleted one: only the call server's word counts.
    let b = calls.create_call_link("Chess").await.unwrap();
    let key = LinkKey::parse(&b.link).unwrap();
    let said = BackendEvent::CallLinkSynced { link: SyncedLink { root_key: key.bytes().to_vec(), passkey: vec![], deleted_at: 9 } };
    c.apply(said.clone()).await;
    assert!(c.link_passkey(&b.room).unwrap().is_some());
    assert_eq!(c.links_to_read().unwrap(), [b.link.clone()], "looked up again at once");
    c.link_read(&b.link, Ok(b.clone())).unwrap();
    assert_eq!(c.call_links().unwrap()[0].state, LinkState::Live, "it hadn't gone");
    c.apply(said).await;
    assert!(c.link_read(&b.link, Err(LinkFail::Status(404))).is_err());
    assert!(c.call_links().unwrap().is_empty() && c.link_passkey(&b.room).unwrap().is_none());
    // An old record of it doesn't bring it back.
    c.apply(BackendEvent::CallLinkSynced { link: SyncedLink { root_key: key.bytes().to_vec(), passkey: vec![1; 16], deleted_at: 0 } }).await;
    assert!(c.call_links().unwrap().is_empty() && c.link_passkey(&b.room).unwrap().is_none());
    c.shutdown();
}

#[tokio::test]
async fn deleting_one_already_deleted_is_done() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    calls.fail_next_link(LinkFail::Status(404));
    c.change_call_link(&calls, &a.room, &LinkChange::Delete).await.unwrap();
    assert!(c.call_links().unwrap().is_empty() && c.link_passkey(&a.room).unwrap().is_none());
    // But a rename says it's gone, and keeps the row to say so.
    let b = calls.create_call_link("Chess").await.unwrap();
    calls.fail_next_link(LinkFail::Status(404));
    assert!(c.change_call_link(&calls, &b.room, &rename("x")).await.unwrap_err().contains("already deleted"));
    assert_eq!(c.call_links().unwrap()[0].state, LinkState::Gone);
    c.shutdown();
}

/// A link made on one device is in the other's list, with its passkey.
#[tokio::test]
async fn told_to_our_other_devices() {
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let (phone, mac) = (start(&me).await, start(&net.link_device(&me)).await);
    let calls = DemoCalls::new(phone.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    until("the other device lists it", || mac.call_links().unwrap().iter().any(|l| l.room == a.room)).await;
    assert_eq!(mac.link_passkey(&a.room).unwrap(), phone.link_passkey(&a.room).unwrap());
    let v = &mac.call_links().unwrap()[0];
    assert_eq!((v.state, v.can_change, v.title.as_str()), (LinkState::Unread, true, "Call link"));
    assert_eq!(mac.links_to_read().unwrap(), [a.link.clone()]);
    assert_eq!(mac.link_read(&a.link, Ok(a.clone())).unwrap().title, "Book club");
    // Changed there: looked up again here.
    phone.change_call_link(&calls, &a.room, &rename("Chess")).await.unwrap();
    until("asked again", || mac.links_to_read().unwrap() == [a.link.clone()]).await;
    // Someone else's link (no passkey) isn't one of ours.
    let other = LinkKey::from_bytes(&(1..17).collect::<Vec<u8>>()).unwrap();
    mac.apply(BackendEvent::CallLinkSynced { link: SyncedLink { root_key: other.bytes().to_vec(), ..Default::default() } }).await;
    mac.apply(BackendEvent::CallLinkSynced { link: SyncedLink { root_key: vec![3; 5], passkey: vec![1], deleted_at: 0 } }).await;
    assert_eq!(mac.call_links().unwrap().len(), 1);
    phone.shutdown();
    mac.shutdown();
}

/// From Signal's storage, and the passkeys never reach the engine's saved
/// state.
#[tokio::test]
async fn read_from_storage() {
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let c = start(&me).await;
    let key = LinkKey::from_bytes(&(1..17).collect::<Vec<u8>>()).unwrap();
    let link = SyncedLink { root_key: key.bytes().to_vec(), passkey: b"a made-up passkey".to_vec(), deleted_at: 0 };
    net.set_chat_organisation(&me, guild_core::chats::ChatOrganisation { call_links: vec![link], ..Default::default() });
    until("listed", || c.call_links().unwrap().iter().any(|l| l.room == key.room())).await;
    assert!(c.chat_organisation().call_links.is_empty());
    c.shutdown();
}

#[tokio::test]
async fn a_lost_passkey_and_a_link_of_an_earlier_build() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    calls.seed_links();
    let l = c.call_links().unwrap();
    let states: Vec<_> = l.iter().map(|l| (l.title.as_str(), l.state)).collect();
    assert_eq!(states[..3], [("Board meeting", LinkState::Live), ("Open house", LinkState::Live), ("Summer party", LinkState::Expired)]);
    let lost = l.iter().find(|l| l.title == "Reading group").unwrap();
    assert!(!lost.can_change && !lost.can_delete && lost.can_join && lost.warning.is_some());
    assert_eq!(c.change_call_link(&calls, &lost.room, &LinkChange::Delete).await.unwrap_err(), NOT_NOW.text());
    c.link_remove(&lost.room).unwrap();
    // One we can still delete isn't just taken out of the list.
    assert_eq!(c.link_remove(&l[0].room).unwrap_err(), NOT_NOW.text());
    // The rest are found as they are.
    c.read_call_links(&calls).await;
    assert_eq!(c.call_links().unwrap().iter().find(|l| l.title == "Old planning call").unwrap().state, LinkState::Gone);
    // Someone else's link, looked up, isn't ours; one whose passkey an
    // earlier build kept is, once it's looked up.
    let theirs = guild_core::calls::their_demo_link();
    let info = calls.read_call_link(&theirs).await.unwrap();
    let v = c.link_read(&theirs, Ok(info.clone())).unwrap();
    assert!(v.can_join && !v.can_change && !v.can_remove && v.warning.is_none());
    let n = c.call_links().unwrap().len();
    c.keep_link_passkey(&info.room, b"kept by an earlier build").unwrap();
    assert!(c.link_read(&theirs, Ok(info)).unwrap().can_change);
    assert_eq!(c.call_links().unwrap().len(), n + 1);
    c.shutdown();
}

/// The list and its passkeys come back after a restart and with a backup.
#[tokio::test]
async fn kept_on_disk() {
    let dir = std::env::temp_dir().join(format!("sg-call-links-{}-{}", std::process::id(), now_ms()));
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let opts = |d: &str| ClientOptions { data_dir: Some(dir.join(d)), ..Default::default() };
    let c = Client::start(Arc::new(me.clone()), opts("a")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    let b = calls.create_call_link("Chess").await.unwrap();
    c.change_call_link(&calls, &b.room, &LinkChange::Delete).await.unwrap();
    let was = c.call_links().unwrap();
    let key = c.export_backup(&dir.join("b.sgbackup")).await.unwrap();
    c.shutdown();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    Client::restore_backup(&dir.join("b.sgbackup"), &key, &dir.join("b"), &me.me(), &guild_core::at_rest::Vault::plain()).unwrap();
    for d in ["a", "b"] {
        let c = Client::start(Arc::new(net.link_device(&me)), opts(d)).await;
        assert_eq!(c.call_links().unwrap(), was, "{d}");
        assert!(c.link_passkey(&a.room).unwrap().is_some() && c.link_passkey(&b.room).unwrap().is_none());
        c.shutdown();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The phones' way through the same steps.
#[tokio::test]
async fn asked_in_json() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let ask = |v: serde_json::Value| c.link_ask(serde_json::from_value::<LinkAsk>(v).unwrap());
    let key = LinkKey::from_bytes(&(1..17).collect::<Vec<u8>>()).unwrap();
    c.keep_link_passkey(&key.room(), &[7; 16]).unwrap();
    let info = |name: &str| json!({"link": key.link(), "name": name, "approval": true, "revoked": false, "expires_at": now_ms() + 100_000});
    assert!(ask(json!({"ask": "made", "info": info(""), "asked": "Book club"})).unwrap()["note"].as_str().unwrap().contains("Rename"));
    assert_eq!(ask(json!({"ask": "made", "info": info("Book club"), "asked": "Book club"})).unwrap()["note"], json!(null));
    let l = ask(json!({"ask": "list"})).unwrap();
    assert_eq!((&l[0]["title"], &l[0]["state"]), (&json!("Book club"), &json!("live")));
    let room = l[0]["room"].clone();
    let change = json!({"change": "rename", "name": " Chess  club "});
    let job = ask(json!({"ask": "start", "room": room, "change": change})).unwrap();
    assert_eq!(job, json!({"link": key.link(), "admin": "BwcHBwcHBwcHBwcHBwcHBw==", "change": {"change": "rename", "name": "Chess club"}}));
    let done = |answer: serde_json::Value| ask(json!({"ask": "done", "room": room, "change": job["change"], "answer": answer}));
    assert!(done(json!({"fail": {"status": 409}})).unwrap_err().contains("call is on"));
    assert!(done(json!({"fail": "offline"})).unwrap_err().contains("connection"));
    assert_eq!(ask(json!({"ask": "list"})).unwrap()[0]["title"], "Book club");
    done(json!({"info": info("Chess club")})).unwrap();
    assert_eq!(ask(json!({"ask": "list"})).unwrap()[0]["title"], "Chess club");
    assert_eq!(ask(json!({"ask": "start", "room": room, "change": job["change"]})).unwrap(), json!(null), "it's that already");
    assert!(ask(json!({"ask": "remove", "room": room})).is_err());
    ask(json!({"ask": "done", "room": room, "change": {"change": "delete"}, "answer": {"deleted": true}})).unwrap();
    assert_eq!(ask(json!({"ask": "list"})).unwrap(), json!([]));
    c.shutdown();
}

/// A call on our link: who asks, let in or refused, and put out.
#[tokio::test]
async fn people_ask_to_join() {
    let c = start(&MockNetwork::new().account("Owner")).await;
    let calls = DemoCalls::new(c.clone());
    let a = calls.create_call_link("Book club").await.unwrap();
    let mut ev = calls.events();
    calls.join_call_link(&a.link).await.unwrap();
    let (ada, bo) = (Aci("ada".into()), Aci("bo".into()));
    calls.ask_to_join(&ada);
    calls.ask_to_join(&bo);
    calls.answer_request(&ada, true);
    calls.answer_request(&bo, false);
    calls.remove_from_call(&ada, true);
    let mut asked = vec![];
    let mut people = vec![];
    while let Ok(e) = ev.try_recv() {
        match e {
            CallEvent::JoinRequests { who, .. } => asked.push(who),
            CallEvent::GroupPeople { people: p, .. } => people.push(p.len()),
            _ => {}
        }
    }
    assert_eq!(asked, [vec![], vec![ada.clone()], vec![ada, bo.clone()], vec![bo], vec![]]);
    assert_eq!(people, [0, 1, 0]);
    calls.leave_group();
    // Someone else's link that asks: at the door until its admin says.
    calls.seed_links();
    let mut ev = calls.events();
    calls.join_call_link(&guild_core::calls::their_demo_link()).await.unwrap();
    let mut phases = vec![];
    while let Ok(e) = ev.try_recv() {
        if let CallEvent::Group { phase, .. } = e {
            phases.push(phase);
        }
    }
    assert_eq!(phases, [GroupCallPhase::Connecting, GroupCallPhase::Joining, GroupCallPhase::Waiting]);
    c.shutdown();
}
