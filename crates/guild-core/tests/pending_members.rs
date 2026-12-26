//! People a server invited who aren't in its Signal groups: no member of
//! the server can write to them there, so the member list says so. On the
//! mock network.

use guild_core::backend::Backend;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::MockNetwork;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { admin_reconcile_delay: Duration::from_millis(50), save_interval: Duration::from_millis(20), group_retry: Duration::from_millis(50), ..Default::default() }
}

/// Which section `who` is in, and their line.
fn row(c: &Client, sid: &ServerId, who: &Aci) -> Option<(String, String)> {
    let list = c.members(sid.as_str());
    let found: Vec<(String, String)> =
        list.sections.iter().flat_map(|s| s.members.iter().filter(|m| m.aci == who.0).map(|m| (s.title.clone(), m.sub_line.clone()))).collect();
    assert!(found.len() < 2, "listed twice: {found:?}");
    found.into_iter().next()
}

fn said(section: &str, line: &str) -> Option<(String, String)> {
    Some((section.into(), line.into()))
}

/// Without their profile key Signal only lets us invite someone, or not
/// even that: both show apart from the members, to everyone, until they're
/// in.
#[tokio::test]
async fn people_signal_has_not_let_in_show_as_pending() {
    let net = MockNetwork::new();
    let (owner_b, ada_b) = (net.account("Owner"), net.account("Ada"));
    let owner = Client::start(Arc::new(owner_b.clone()), opts()).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts()).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.create_channel(&sid, "general", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let (asked, asked_app, kept_out) = (net.account("Bo").me(), net.account("Cy").me(), net.account("Di").me());
    net.invite_only(&asked);
    net.invite_only(&asked_app);
    net.refuse_adding(&kept_out, true);
    owner.invite(&sid, &asked, true).await.unwrap();
    // Not on sigcord, so only in the channels' groups.
    owner.invite(&sid, &asked_app, false).await.unwrap();
    for c in [&owner, &ada] {
        until("the invited", || row(c, &sid, &asked) == said("Pending", "Invited, hasn’t accepted in Signal yet")).await;
        until("the invited, on Signal's app", || row(c, &sid, &asked_app) == said("Pending", "Invited, hasn’t accepted in Signal yet")).await;
        until("Ada is in", || row(c, &sid, &ada.me()).is_some_and(|r| r.0 == "Members")).await;
        assert_eq!(row(c, &sid, &owner.me()).unwrap().0, "Members");
    }
    // Ada's app got the server before the next one joins, but to be sure of
    // that it needs a later millisecond: in the same one, their line would be
    // "Not seen on sigcord yet".
    let ada_had_it = std::time::SystemTime::now();
    until("the clock's next millisecond", || ada_had_it.elapsed().is_ok_and(|d| d >= Duration::from_millis(2))).await;
    // On the mock, unlike presage, they'd keep the others of the same change
    // out too.
    owner.invite(&sid, &kept_out, true).await.unwrap();
    for c in [&owner, &ada] {
        until("whom nobody could add", || row(c, &sid, &kept_out) == said("Pending", "Not in its Signal groups yet")).await;
    }
    // Signal has a key for them now.
    net.refuse_adding(&kept_out, false);
    for c in [&owner, &ada] {
        until("they're a member", || row(c, &sid, &kept_out) == said("Members", "Hasn’t started sigcord yet")).await;
    }
}
