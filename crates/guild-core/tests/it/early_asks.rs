//! Somebody's given a role that opens many channels at once, and their app
//! asks for each one's past as they're let in, while the admin's app is still
//! at the others (engine/early_asks.rs).

use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::MockNetwork;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

/// The admin's Signal is signal-cli, say: it takes its time over each group,
/// and a change of our own is news to us only when we read the groups again.
#[tokio::test]
async fn a_role_that_opens_many_channels_shows_the_past_of_all() {
    const N: usize = 18;
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let owner = Client::start(Arc::new(owner_b), opts()).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    let staff = owner.create_role(&sid, "Staff", 0, Permissions::NONE, false).await.unwrap();
    for i in 0..N {
        owner.create_channel(&sid, &format!("staff-{i}"), None, ChannelKind::Text, Visibility::Roles([staff.clone()].into())).await.unwrap();
    }
    let groups: Vec<GroupId> = owner.manifest(&sid).unwrap().channels.iter().filter(|c| c.name.starts_with("staff-")).map(|c| c.group.id).collect();
    assert_eq!(groups.len(), N);
    for g in &groups {
        owner.send_text(g, "from before", None).await.unwrap();
    }
    let zed = Client::start(Arc::new(net.account("Zed")), opts()).await;
    owner.invite(&sid, &zed.me(), true).await.unwrap();
    until("Zed has the server", || zed.manifest(&sid).is_some()).await;

    net.own_changes_unheard(&owner.me(), Duration::from_millis(40));
    owner.set_role(&sid, &zed.me(), &staff, true).await.unwrap();
    let shown = || groups.iter().filter(|g| zed.messages(g, 10, None).iter().any(|m| m.body == "from before")).count();
    until("he's in all of them", || groups.iter().all(|g| net.group(g).unwrap().members.contains(&zed.me()))).await;
    until("and sees the past of all", || shown() == N).await;
}

fn opts() -> ClientOptions {
    ClientOptions { admin_reconcile_delay: Duration::from_millis(50), save_interval: Duration::from_millis(50), history_spread: Duration::ZERO, ..Default::default() }
}
