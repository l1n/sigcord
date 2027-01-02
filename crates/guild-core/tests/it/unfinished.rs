//! What a server's changes leave to do when Signal can't be reached, and
//! that it gets done (see docs/design/reconciliation.md, "Changes that
//! haven't gone out" and "Groups still to leave"). On the mock network.

use guild_core::backend::{Backend, GroupChange};
use guild_core::client::{Client, ClientOptions};
use guild_core::removals::RemovingView;
use guild_core::engine::Change;
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;

use crate::support::*;

/// Quick to look again, so a test waits on the thing itself.
fn opts() -> ClientOptions {
    ClientOptions {
        admin_reconcile_delay: Duration::from_millis(50),
        save_interval: Duration::from_millis(20),
        group_retry: Duration::from_millis(50),
        ..Default::default()
    }
}

/// Never tries again by itself while a test runs.
fn once() -> ClientOptions {
    ClientOptions { group_retry: Duration::from_secs(3600), ..opts() }
}

fn temp() -> PathBuf {
    std::env::temp_dir().join(format!("sg-unfinished-{}", uuid::Uuid::new_v4().simple()))
}

/// The owner's server, #general and #plans in it, with Ada (who may do
/// anything but own it) and Zed.
struct World {
    net: MockNetwork,
    owner_b: MockBackend,
    owner: Client,
    ada: Client,
    zed_b: MockBackend,
    zed: Client,
    sid: ServerId,
    plans: ChannelId,
}

async fn world(o: ClientOptions, ada: ClientOptions, zed: ClientOptions) -> World {
    let net = MockNetwork::new();
    let (owner_b, ada_b, zed_b) = (net.account("Owner"), net.account("Ada"), net.account("Zed"));
    let owner = Client::start(Arc::new(owner_b.clone()), o).await;
    let ada = Client::start(Arc::new(ada_b.clone()), ada).await;
    let zed = Client::start(Arc::new(zed_b.clone()), zed).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    let plans = owner.create_channel(&sid, "plans", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let mods = owner.create_role(&sid, "Mods", 0, Permissions::ADMINISTRATOR, false).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    owner.set_role(&sid, &ada.me(), &mods, true).await.unwrap();
    owner.invite(&sid, &zed.me(), true).await.unwrap();
    let w = World { net, owner_b, owner, ada, zed_b, zed, sid, plans };
    // `settled` passes over whoever isn't in.
    until("all three are in the server and its groups", || {
        let all = [w.owner.me(), w.ada.me(), w.zed.me()];
        [&w.owner, &w.ada, &w.zed].iter().all(|c| c.manifest(&w.sid).is_some_and(|m| all.iter().all(|a| m.is_member(a))))
            && w.groups().iter().all(|g| w.net.group(g).is_some_and(|i| all.iter().all(|a| i.members.contains(a))))
    })
    .await;
    w.settled().await;
    w
}

impl World {
    fn groups(&self) -> Vec<GroupId> {
        let m = self.owner.manifest(&self.sid).unwrap();
        std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).collect()
    }
    /// Everyone has the owner's copy, and nobody has anything left to do.
    async fn settled(&self) {
        until("everyone agrees, with nothing left to do", || {
            let m = self.owner.manifest(&self.sid);
            [&self.owner, &self.ada, &self.zed].iter().filter(|c| c.manifest(&self.sid).is_some_and(|x| x.is_member(&c.me()))).all(|c| c.manifest(&self.sid) == m)
                && self.owner.pending_plan(&self.sid).is_some_and(|p| p.ops.is_empty())
                && self.ada.pending_plan(&self.sid).is_some_and(|p| p.ops.is_empty())
        })
        .await;
    }
    fn is_member(&self, c: &Client, who: &Aci) -> bool {
        c.manifest(&self.sid).unwrap().is_member(who)
    }
}

/// The notices since we last looked.
fn notices(rx: &mut Receiver<Change>) -> Vec<String> {
    let mut out = vec![];
    while let Ok(c) = rx.try_recv() {
        if let Change::Notice { text } = c {
            out.push(text);
        }
    }
    out
}

/// The card on Home.
fn card(c: &Client) -> Option<RemovingView> {
    c.home("", false, None).unfinished
}

fn rows(v: &RemovingView) -> Vec<String> {
    v.people.iter().map(|p| format!("{}: {}", p.name, p.text)).collect()
}

// ------------------------------------------------ changes not sent yet

/// The kick itself doesn't go out. Nothing else happens in the server
/// afterwards: it goes once Signal can be reached.
#[tokio::test]
async fn a_kick_that_was_not_sent_is_sent_again() {
    let w = world(opts(), opts(), opts()).await;
    // His client, added back by Ada's meanwhile, would ask for the server
    // and so bring the kick to her by accident.
    w.zed.shutdown();
    w.net.lose_control(&w.owner.me(), true);
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    assert!(w.is_member(&w.ada, &w.zed.me()), "Ada hasn't heard");
    w.net.lose_control(&w.owner.me(), false);
    until("Ada hears of the kick", || !w.is_member(&w.ada, &w.zed.me())).await;
    assert_eq!(w.ada.manifest(&w.sid), w.owner.manifest(&w.sid));
}

/// The app is closed before it could be sent.
#[tokio::test]
async fn an_unsent_kick_survives_a_restart() {
    let dir = temp();
    let kept = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let w = world(kept(), opts(), opts()).await;
    w.zed.shutdown();
    w.net.set_offline(&w.owner.me(), true);
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    w.owner.shutdown();
    w.net.set_offline(&w.owner.me(), false);
    assert!(w.is_member(&w.ada, &w.zed.me()), "Ada hasn't heard");
    let owner = Client::start(Arc::new(w.owner_b.clone()), kept()).await;
    until("Ada hears of the kick", || !w.is_member(&w.ada, &w.zed.me())).await;
    until("he's in none of its groups", || w.groups().iter().all(|g| !w.net.group(g).unwrap().members.contains(&w.zed.me()))).await;
    assert_eq!(w.ada.manifest(&w.sid), owner.manifest(&w.sid));
    owner.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// Ada kicks Zed; it isn't sent. Meanwhile the owner kicks him and lets
/// him back in. Her old kick, going out then, doesn't put him out again.
#[tokio::test]
async fn an_old_kick_does_not_undo_letting_them_back_in() {
    let w = world(opts(), opts(), opts()).await;
    let zed = w.zed.me();
    w.net.set_offline(&w.ada.me(), true);
    w.ada.kick(&w.sid, &zed).await.unwrap();
    w.owner.kick(&w.sid, &zed).await.unwrap();
    w.owner.invite(&w.sid, &zed, true).await.unwrap();
    w.net.set_offline(&w.ada.me(), false);
    until("Ada has sent what she had", || card(&w.ada).is_none()).await;
    w.owner.create_channel(&w.sid, "later", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.settled().await;
    for c in [&w.owner, &w.ada, &w.zed] {
        assert!(w.is_member(c, &zed));
    }
    assert!(w.groups().iter().all(|g| w.net.group(g).unwrap().members.contains(&zed)));
}

/// Offline, a kick fails to send and fails in each group: one notice.
#[tokio::test]
async fn kicking_offline_says_so_once() {
    let w = world(once(), opts(), opts()).await;
    let mut rx = w.owner.subscribe();
    w.net.set_offline(&w.owner.me(), true);
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("the pass is over", || w.owner.members(w.sid.as_str()).removing.is_some_and(|v| v.retry.is_some())).await;
    let said = notices(&mut rx);
    assert_eq!(said.len(), 1, "{said:#?}");
}

// --------------------------------------------- groups still to leave

/// A channel deleted offline: its group is emptied and left once we're
/// back.
#[tokio::test]
async fn a_channel_deleted_offline_is_emptied_later() {
    let w = world(opts(), opts(), opts()).await;
    let plans = w.owner.manifest(&w.sid).unwrap().channel(&w.plans).unwrap().group.id;
    w.net.set_offline(&w.owner.me(), true);
    w.owner.delete_channel(&w.sid, &w.plans).await.unwrap();
    assert_eq!(w.net.group(&plans).unwrap().members.len(), 3);
    w.net.set_offline(&w.owner.me(), false);
    until("nobody is left in #plans", || w.net.group(&plans).unwrap().members.is_empty()).await;
    until("the card is gone", || card(&w.owner).is_none()).await;
}

/// What Home shows of it: each thing left, in words, and Try Again.
#[tokio::test]
async fn home_shows_what_is_left_and_try_again_does_it() {
    let w = world(once(), opts(), opts()).await;
    let plans = w.owner.manifest(&w.sid).unwrap().channel(&w.plans).unwrap().group.id;
    let mut rx = w.owner.subscribe();
    assert_eq!(card(&w.owner), None);
    // The edit goes out, the group stays.
    w.net.trouble_groups(&w.owner.me(), Some(guild_core::mock::GroupTrouble::Down));
    w.owner.delete_channel(&w.sid, &w.plans).await.unwrap();
    let v = card(&w.owner).unwrap();
    assert_eq!(rows(&v), ["#plans: Deleted from Night Owls, but its Signal group isn’t emptied yet"]);
    assert_eq!(v.retry.as_deref(), Some("Try Again"));
    assert_eq!(notices(&mut rx).len(), 1);
    // And one that isn't sent.
    w.net.set_offline(&w.owner.me(), true);
    w.owner.kick(&w.sid, &w.zed.me()).await.unwrap();
    until("both are shown", || card(&w.owner).is_some_and(|v| rows(&v).len() == 2)).await;
    assert_eq!(rows(&card(&w.owner).unwrap())[0], "Night Owls: A change of yours hasn’t reached the others yet");
    assert_eq!(notices(&mut rx), Vec::<String>::new(), "said already");
    w.net.set_offline(&w.owner.me(), false);
    w.owner.retry_unfinished();
    until("nobody is left in #plans", || w.net.group(&plans).unwrap().members.is_empty()).await;
    until("the card is gone", || card(&w.owner).is_none()).await;
    until("Ada hears of the kick", || !w.is_member(&w.ada, &w.zed.me())).await;
}

/// Someone who joined the group since (by its link, say) is taken out of a
/// deleted channel's group too.
#[tokio::test]
async fn emptying_goes_by_who_is_there_now() {
    let w = world(opts(), opts(), opts()).await;
    let plans = w.owner.manifest(&w.sid).unwrap().channel(&w.plans).unwrap().group.id;
    let bea = w.net.account("Bea");
    w.net.set_offline(&w.owner.me(), true);
    w.owner.delete_channel(&w.sid, &w.plans).await.unwrap();
    w.net.change_group_as(&plans, &w.owner.me(), GroupChange { add_members: vec![bea.me()], ..Default::default() });
    w.net.set_offline(&w.owner.me(), false);
    until("nobody is left in #plans", || w.net.group(&plans).unwrap().members.is_empty()).await;
}

/// A server left offline: its groups are left once we're back.
#[tokio::test]
async fn a_server_left_offline_is_left_later() {
    let w = world(opts(), opts(), opts()).await;
    // Nobody else's client does it for Zed.
    w.owner.shutdown();
    w.ada.shutdown();
    w.net.set_offline(&w.zed.me(), true);
    w.zed.leave_server(&w.sid).await.unwrap();
    w.net.set_offline(&w.zed.me(), false);
    until("Zed is in none of its groups", || w.groups().iter().all(|g| !w.net.group(g).unwrap().members.contains(&w.zed.me()))).await;
}

/// An admin's app took us out of a group just before we'd have left it:
/// Signal refuses our leaving, and there's nothing left to do.
#[tokio::test]
async fn taken_out_of_a_group_while_leaving_it_is_left() {
    let w = world(opts(), opts(), once()).await;
    w.owner.shutdown();
    w.ada.shutdown();
    let zed = w.zed.me();
    for g in w.groups() {
        w.net.interpose(&g, &w.owner.me(), GroupChange { remove_members: vec![zed.clone()], ..Default::default() });
    }
    let mut rx = w.zed.subscribe();
    w.zed.leave_server(&w.sid).await.unwrap();
    until("Zed is in none of its groups", || w.groups().iter().all(|g| !w.net.group(g).unwrap().members.contains(&zed))).await;
    until("nothing is left", || card(&w.zed).is_none()).await;
    assert_eq!(notices(&mut rx), Vec::<String>::new());
}

/// The same with the app closed in between.
#[tokio::test]
async fn leaving_a_server_survives_a_restart() {
    let dir = temp();
    let kept = || ClientOptions { data_dir: Some(dir.clone()), ..opts() };
    let w = world(opts(), opts(), kept()).await;
    w.owner.shutdown();
    w.ada.shutdown();
    w.net.set_offline(&w.zed.me(), true);
    w.zed.leave_server(&w.sid).await.unwrap();
    assert!(rows(&card(&w.zed).unwrap()).contains(&"Night Owls: You left, but you’re still in 3 of its Signal groups".to_string()));
    w.zed.shutdown();
    w.net.set_offline(&w.zed.me(), false);
    let zed = Client::start(Arc::new(w.zed_b.clone()), kept()).await;
    until("Zed is in none of its groups", || w.groups().iter().all(|g| !w.net.group(g).unwrap().members.contains(&zed.me()))).await;
    until("nothing is left", || card(&zed).is_none()).await;
    zed.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// Let back in before the leaving went through: it's off.
#[tokio::test]
async fn invited_back_the_groups_are_not_left() {
    let w = world(opts(), once(), once()).await;
    let zed = w.zed.me();
    // The edit goes out, and only the groups can't be left.
    w.net.trouble_groups(&zed, Some(guild_core::mock::GroupTrouble::Down));
    w.owner.shutdown();
    w.zed.leave_server(&w.sid).await.unwrap();
    until("Ada hears he left", || !w.is_member(&w.ada, &zed)).await;
    w.ada.invite(&w.sid, &zed, true).await.unwrap();
    until("Zed is a member again", || w.is_member(&w.zed, &zed)).await;
    w.net.trouble_groups(&zed, None);
    w.zed.retry_unfinished();
    until("nothing is left", || card(&w.zed).is_none()).await;
    assert!(w.groups().iter().all(|g| w.net.group(g).unwrap().members.contains(&zed)));
}
