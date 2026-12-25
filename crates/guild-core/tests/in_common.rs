//! Groups in common on the mock network (see DESIGN.md, Groups in common):
//! the servers and plain Signal groups that list both of us, counted from
//! what we already hold.

use guild_core::backend::*;
use guild_core::client::{group_id, ChannelEdit, Client, ClientOptions};
use guild_core::engine::in_common::InCommon;
use guild_core::ids::*;
use guild_core::manifest::*;
use guild_core::mock::{MockBackend, MockNetwork};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

/// You run Night Owls, with Ada (a Moderator) and Cy in it; Bo isn't.
/// #mod-chat is for Moderators. Family is a plain group of You, Ada and
/// Bo.
struct World {
    you_b: MockBackend,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    bo_b: MockBackend,
    bo: Client,
    cy: Client,
    sid: ServerId,
    family: GroupId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let bo_b = net.account("Bo");
    let cy_b = net.account("Cy");
    let you = client(&you_b).await;
    let ada = client(&ada_b).await;
    let bo = client(&bo_b).await;
    let cy = client(&cy_b).await;
    let sid = you.create_server("Night Owls", Some("🦉")).await.unwrap();
    let cat = you.manifest(&sid).unwrap().categories[0].id.clone();
    you.create_channel(&sid, "memes", Some(cat.clone()), ChannelKind::Text, Visibility::Everyone).await.unwrap();
    let mods = you.create_role(&sid, "Moderator", 0x2ECC71, Permissions::NONE, true).await.unwrap();
    you.create_channel(&sid, "mod-chat", Some(cat), ChannelKind::Text, Visibility::Roles([mods.clone()].into())).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    you.invite(&sid, &cy.me(), true).await.unwrap();
    you.set_role(&sid, &ada.me(), &mods, true).await.unwrap();
    let family = you_b.create_group("Family", "", &[ada.me(), bo.me()]).await.unwrap().id;
    let v = you.manifest(&sid).unwrap().version;
    let channels = |c: &Client| c.manifest(&sid).map(|m| m.channels.len()).unwrap_or(0);
    until("everyone has the server and is in its groups", || {
        let has = |c: &Client| c.manifest(&sid).is_some_and(|m| m.version == v);
        has(&ada)
            && has(&cy)
            && you.groups_in_common(&ada.me()).servers.first().is_some_and(|s| s.channels.len() == channels(&you))
            && you.groups_in_common(&cy.me()).servers.first().is_some_and(|s| s.channels.len() == 2)
            && you.groups_in_common(&bo.me()).groups.len() == 1
    })
    .await;
    World { you_b, you, ada_b, ada, bo_b, bo, cy, sid, family }
}

fn names(c: &InCommon) -> (Vec<String>, Vec<String>) {
    (c.servers.iter().map(|s| s.name.clone()).collect(), c.groups.iter().map(|g| g.name.clone()).collect())
}

fn channels(c: &InCommon) -> Vec<String> {
    c.servers.iter().flat_map(|s| s.channels.iter().map(|c| c.name.clone())).collect()
}

/// A server whose several groups list someone counts once, with each
/// channel we share; a plain group counts beside it; the words match.
#[tokio::test]
async fn counts_a_server_once_and_plain_groups_beside_it() {
    let w = world().await;
    let ada = w.you.groups_in_common(&w.ada.me());
    assert_eq!(names(&ada), (vec!["Night Owls".to_string()], vec!["Family".to_string()]));
    assert_eq!(ada.count(), 2);
    assert_eq!(channels(&ada), ["general", "memes", "mod-chat"]);
    assert_eq!(ada.servers[0].id, w.sid.0);
    assert_eq!(ada.servers[0].icon_emoji.as_deref(), Some("🦉"));
    assert_eq!(ada.summary, "1 server and 1 group in common");
    assert_eq!(ada.member_of.as_deref(), Some("Member of Night Owls and Family"));
    // Each entry opens its chat.
    assert_eq!(group_id(&ada.groups[0].group).unwrap(), w.family);
    let general = w.you.manifest(&w.sid).unwrap().channels[0].group.id;
    assert_eq!(group_id(&ada.servers[0].channels[0].group).unwrap(), general);

    // Cy isn't a Moderator: the server, without #mod-chat.
    let cy = w.you.groups_in_common(&w.cy.me());
    assert_eq!(names(&cy), (vec!["Night Owls".to_string()], vec![]));
    assert_eq!(channels(&cy), ["general", "memes"]);
    assert_eq!(cy.summary, "1 server in common");

    // Their nickname there, as Discord's Mutual Servers shows it.
    w.ada.set_nickname(&w.sid, Some("Countess".into())).await.unwrap();
    until("Ada's nickname", || w.you.groups_in_common(&w.ada.me()).servers[0].nickname.as_deref() == Some("Countess")).await;

    // The same from the other side.
    let you = w.ada.groups_in_common(&w.you.me());
    assert_eq!(names(&you), (vec!["Night Owls".to_string()], vec!["Family".to_string()]));
}

/// A plain Signal group outside any server.
#[tokio::test]
async fn a_plain_group_with_no_server() {
    let w = world().await;
    let bo = w.you.groups_in_common(&w.bo.me());
    assert_eq!(names(&bo), (vec![], vec!["Family".to_string()]));
    assert_eq!(bo.summary, "1 group in common");
    assert_eq!(bo.member_of.as_deref(), Some("Member of Family"));
    // A second one, by name.
    let books = w.you_b.create_group("Book Club", "", &[w.bo.me()]).await.unwrap().id;
    until("Book Club", || w.you.groups_in_common(&w.bo.me()).groups.len() == 2).await;
    let bo = w.you.groups_in_common(&w.bo.me());
    assert_eq!(names(&bo).1, ["Book Club", "Family"]);
    assert_eq!(group_id(&bo.groups[0].group).unwrap(), books);
    // Bo's DM with us isn't a group in common.
    w.you.open_dm(&w.bo.me()).unwrap();
    w.bo.send_text(&dm_group(&w.you.me()).unwrap(), "hi", None).await.unwrap();
    until("Bo's DM", || w.you.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.kind == "dm")).await;
    assert_eq!(w.you.groups_in_common(&w.bo.me()).count(), 2);
    // "Hide and mute plain Signal chats" hides them here too.
    w.you.set_hide_plain_chats(true);
    let bo = w.you.groups_in_common(&w.bo.me());
    assert_eq!(bo.count(), 0);
    assert_eq!(bo.summary, "No servers or groups in common");
    assert_eq!(bo.member_of, None);
    assert_eq!(w.you.groups_in_common(&w.ada.me()).count(), 1);
}

/// Dozens of groups: the one last written in comes first (after the
/// servers), a card shows a few, and a search finds the rest.
#[tokio::test]
async fn many_groups() {
    let w = world().await;
    for i in 0..70 {
        w.you_b.create_group(&format!("Group {i:02}"), "", &[w.ada.me()]).await.unwrap();
    }
    until("every group", || w.you.groups_in_common(&w.ada.me()).groups.len() == 71).await;
    let last = w.you.groups_in_common(&w.ada.me()).groups.last().unwrap().clone();
    w.you.send_text(&group_id(&last.group).unwrap(), "hello", None).await.unwrap();
    until("it's first", || w.you.groups_in_common(&w.ada.me()).groups[0] == last).await;

    let ada = w.you.groups_in_common(&w.ada.me());
    assert_eq!((ada.few_servers, ada.few_groups, ada.show_all.as_deref()), (1, 3, Some("Show all 72")));
    assert_eq!(ada.summary, "1 server and 71 groups in common");
    assert_eq!(ada.member_of.unwrap(), format!("Member of Night Owls, {}, {} and 69 more", last.name, ada.groups[1].name));
    let found = w.you.groups_in_common(&w.ada.me()).matching("group 4");
    assert_eq!((found.servers.len(), found.groups.len()), (0, 10));
}

/// Nothing for ourselves, or for someone we share nothing with.
#[tokio::test]
async fn nothing_for_ourselves_or_strangers() {
    let w = world().await;
    assert_eq!(w.you.groups_in_common(&w.you.me()), InCommon { summary: "No servers or groups in common".into(), ..Default::default() });
    assert_eq!(w.bo.groups_in_common(&w.cy.me()).count(), 0);
    assert_eq!(w.cy.groups_in_common(&w.bo.me()).count(), 0);
}

/// Left: out of a plain group, and out of the server.
#[tokio::test]
async fn people_who_left_are_left_out() {
    let w = world().await;
    w.bo_b.leave_group(&w.family).await.unwrap();
    until("Bo left Family", || w.you.groups_in_common(&w.bo.me()).count() == 0).await;
    w.ada.leave_server(&w.sid).await.unwrap();
    until("Ada left Night Owls", || w.you.groups_in_common(&w.ada.me()).servers.is_empty()).await;
    assert_eq!(names(&w.you.groups_in_common(&w.ada.me())).1, ["Family"]);
}

/// Banned: gone from the server at once, before reconciliation takes them
/// out of its Signal groups.
#[tokio::test]
async fn banned_members_are_left_out() {
    let w = world().await;
    w.you.ban(&w.sid, &w.cy.me()).await.unwrap();
    assert_eq!(w.you.groups_in_common(&w.cy.me()).count(), 0);
    // And from Cy's side, once Cy learns of it.
    until("Cy sees the ban", || w.cy.groups_in_common(&w.you.me()).count() == 0).await;
}

/// Invited but not yet in (Signal's pending members), or asking to join:
/// not in common yet.
#[tokio::test]
async fn pending_and_requesting_members_are_left_out() {
    let w = world().await;
    let mut info = w.you.group_info(&w.family).unwrap();
    info.members.remove(&w.bo.me());
    info.pending.insert(w.bo.me());
    info.members.remove(&w.ada.me());
    info.requesting.insert(w.ada.me());
    w.you.apply(BackendEvent::GroupUpdated { info }).await;
    assert_eq!(w.you.groups_in_common(&w.bo.me()).count(), 0);
    assert_eq!(names(&w.you.groups_in_common(&w.ada.me())), (vec!["Night Owls".to_string()], vec![]));
    // We're the one pending: nothing either.
    let mut info = w.ada.group_info(&w.family).unwrap();
    info.members.remove(&w.ada.me());
    info.pending.insert(w.ada.me());
    w.ada.apply(BackendEvent::GroupUpdated { info }).await;
    assert!(w.ada.groups_in_common(&w.bo.me()).groups.is_empty());
}

/// An age-restricted channel stays out until we've said we're 18 or over;
/// a channel we're not in (role-gated) never shows.
#[tokio::test]
async fn age_gated_and_hidden_channels_stay_out() {
    let w = world().await;
    let late = w.you.create_channel(&w.sid, "late-night", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    w.you.edit_channel(&w.sid, &late, ChannelEdit { age_restricted: Some(true), ..Default::default() }).await.unwrap();
    let late_group = w.you.manifest(&w.sid).unwrap().channel(&late).unwrap().group.id;
    let both_in = |c: &Client| c.group_info(&late_group).is_some_and(|i| i.members.contains(&w.ada.me()) && i.members.contains(&w.cy.me()));
    until("Ada and Cy are in #late-night", || both_in(&w.ada) && both_in(&w.cy)).await;
    // Cy hasn't said they're 18 or over: not listed, though Cy is in it.
    let cy_sees = channels(&w.cy.groups_in_common(&w.ada.me()));
    assert!(!cy_sees.contains(&"late-night".to_string()), "{cy_sees:?}");
    // #mod-chat is Moderators': Cy isn't in it.
    assert!(!cy_sees.contains(&"mod-chat".to_string()), "{cy_sees:?}");
    w.cy.confirm_age();
    assert!(channels(&w.cy.groups_in_common(&w.ada.me())).contains(&"late-night".to_string()));
    // Ada, a Moderator, sees #mod-chat shared with You.
    assert!(channels(&w.ada.groups_in_common(&w.you.me())).contains(&"mod-chat".to_string()));
    let _ = &w.ada_b;
}
