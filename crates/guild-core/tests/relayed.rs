//! A full copy of a server, sent on by someone other than its last editor:
//! refused, however honest (see docs/design/trust-model.md, "Copies sent
//! on"). On the mock network.

use guild_core::backend::{Backend, OutgoingMessage};
use guild_core::client::{Client, ClientOptions};
use guild_core::control::{self, ControlEvent};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

/// Ada, who may do anything but own the server, and Mo; the owner made the
/// last edit.
async fn world() -> (MockNetwork, Client, (MockBackend, Client), (MockBackend, Client), ServerId) {
    let net = MockNetwork::new();
    let (owner_b, ada_b, mo_b) = (net.account("Owner"), net.account("Ada"), net.account("Mo"));
    let owner = Client::start(Arc::new(owner_b), opts()).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts()).await;
    let mo = Client::start(Arc::new(mo_b.clone()), opts()).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    let mods = owner.create_role(&sid, "Mods", 0, Permissions::ADMINISTRATOR, false).await.unwrap();
    for c in [&ada, &mo] {
        owner.invite(&sid, &c.me(), true).await.unwrap();
    }
    owner.set_role(&sid, &ada.me(), &mods, true).await.unwrap();
    until("all agree, and Ada is a Signal admin", || {
        let m = owner.manifest(&sid);
        let control = m.as_ref().unwrap().control_group.id;
        ada.manifest(&sid) == m && mo.manifest(&sid) == m && net.group(&control).unwrap().admins.contains(&ada.me())
    })
    .await;
    (net, owner, (ada_b, ada), (mo_b, mo), sid)
}

async fn send_full(from: &MockBackend, m: &Manifest) {
    for body in control::encode(&ControlEvent::Manifest { manifest: m.clone() }) {
        from.send(&m.control_group.id, OutgoingMessage { body, ..Default::default() }).await.unwrap();
    }
}

/// Ada's app could put anything under the owner's name, and under the very
/// id of an edit of theirs: nothing in a full copy lets Mo's app tell.
#[tokio::test]
async fn a_copy_under_someone_elses_name_is_refused() {
    let (_net, owner, (ada_b, ada), (_, mo), sid) = world().await;
    let real = owner.manifest(&sid).unwrap();
    for version in [real.version, real.version + 1] {
        let mut m = real.clone();
        (m.version, m.name) = (version, "Ada's now".into());
        m.members.remove(&mo.me());
        if version > real.version {
            m.id = "made up".into();
        }
        let before = mo.rejected(&sid).len();
        send_full(&ada_b, &m).await;
        until("Mo's app refused it", || mo.rejected(&sid).len() > before).await;
        assert_eq!(mo.manifest(&sid).unwrap(), real);
    }
    assert_eq!(ada.manifest(&sid).unwrap(), real);
}

/// What refusing costs: a new device asks while the owner, who edited
/// last, is away. Ada's answer is refused, though honest; it has the server
/// once she edits it (or the owner is back).
#[tokio::test]
async fn an_honest_copy_waits_for_its_senders_next_edit() {
    let (net, owner, (_, ada), (mo_b, _mo), sid) = world().await;
    owner.shutdown();
    // Nor an answer to one of the others that was still on its way.
    net.set_offline(&owner.me(), true);
    let control = owner.manifest(&sid).unwrap().control_group.id;
    let sent = |net: &MockNetwork| net.log().iter().filter(|(g, by, _)| *g == control && *by == ada.me()).count();
    let before = sent(&net);
    let new = Client::start(Arc::new(net.link_device(&mo_b)), opts()).await;
    until("Ada's app answered", || sent(&net) > before).await;
    assert!(new.manifest(&sid).is_none());
    ada.edit_server(&sid, None, Some("Hoot".into()), None).await.unwrap();
    until("the new device has the server", || new.manifest(&sid).is_some_and(|m| m.description == "Hoot")).await;
}
