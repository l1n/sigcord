//! The app's badge (engine/app_badge.rs; DESIGN.md, The app badge): the
//! Dock's, the launcher's and the home screen's one number, and each
//! chat's share of it, which Android's notifications carry and its
//! launchers add up.

use guild_core::client::{group_id, Client};
use guild_core::views::NotifySetting;
use guild_core::HOME;

mod support;
use support::*;

/// Every chat the rail counts: Home's, and each server's channels.
fn chats(c: &Client) -> Vec<String> {
    c.servers().iter().flat_map(|s| c.channels(&s.id).categories.into_iter().flat_map(|k| k.channels).map(|ch| ch.group)).collect()
}

fn shares(c: &Client) -> u32 {
    chats(c).iter().map(|g| c.chat_badge(&group_id(g).unwrap())).sum()
}

#[tokio::test]
async fn the_badge_is_homes_unread_and_servers_mentions_and_each_chat_has_its_share() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    let home = || you.servers().into_iter().find(|s| s.id == HOME).unwrap();
    until("the demo's unread messages", || home().unread > 0).await;
    let mentions = || you.servers().iter().filter(|s| s.id != HOME).map(|s| s.mentions).sum::<u32>();
    assert_eq!(you.app_badge(), home().unread + mentions());
    assert_eq!(shares(you), you.app_badge(), "the chats' shares add up to it");

    // A Home chat muted: its unread leave the badge, and its share is none.
    let loud = you.channels(HOME).categories.into_iter().flat_map(|k| k.channels).find(|c| c.unread > 0).expect("a Home chat with unread");
    let g = group_id(&loud.group).unwrap();
    assert_eq!(you.chat_badge(&g), loud.unread);
    let before = you.app_badge();
    you.set_notify(&loud.group, NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
    assert_eq!(you.chat_badge(&g), 0);
    assert_eq!(you.app_badge(), before - loud.unread);
    assert_eq!(shares(you), you.app_badge());

    // A server channel's share is its mentions, read or not otherwise.
    for s in you.servers().iter().filter(|s| s.id != HOME) {
        for c in you.channels(&s.id).categories.into_iter().flat_map(|k| k.channels) {
            assert_eq!(you.chat_badge(&group_id(&c.group).unwrap()), c.mentions, "{}", c.name);
        }
    }

    // Plain chats hidden: servers' mentions alone.
    you.set_hide_plain_chats(true);
    assert_eq!(you.app_badge(), mentions());
    assert_eq!(shares(you), you.app_badge());
}

#[test]
fn counted_from_the_rail() {
    use guild_core::engine::app_badge::count;
    use guild_core::views::ServerView;
    let s = |id: &str, unread, mentions| ServerView { id: id.into(), unread, mentions, ..Default::default() };
    // Home's unread; a server's mentions, not its unread.
    assert_eq!(count(&[s(HOME, 5, 1), s("a", 40, 2), s("b", 3, 0)]), 7);
    assert_eq!(count(&[]), 0);
}
