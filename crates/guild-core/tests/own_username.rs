//! Our own Signal username in My Profile (docs/design/own-profile.md, Our
//! username): an account linked before we read it gets it as the app next
//! starts, and it follows the phone.

use guild_core::chats::ChatOrganisation;
use guild_core::client::{username_link, Client, ClientOptions};
use guild_core::engine::Change;
use guild_core::mock::MockNetwork;
use guild_core::own_username::OwnUsername;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

fn org(username: Option<OwnUsername>) -> ChatOrganisation {
    ChatOrganisation { preferred_reactions: vec!["🔥".into()], username, ..Default::default() }
}

#[tokio::test]
async fn read_after_an_update_and_follows_the_phone() {
    let dir = std::env::temp_dir().join(format!("sg-own-username-{}-{}", std::process::id(), guild_core::ids::now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let opts = || ClientOptions { data_dir: Some(dir.clone()), ..Default::default() };
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let ada = Client::start(Arc::new(ada_b), ClientOptions::default()).await;

    // An older build read the account record, but not this.
    net.set_chat_organisation(&you_b, org(None));
    let you = Client::start(Arc::new(you_b.clone()), opts()).await;
    until("read", || !you.chat_organisation().preferred_reactions.is_empty()).await;
    assert_eq!(you.own_username().none, Some("Not read from Signal yet"));
    you.shutdown();

    // The update restarts the app, which reads storage once: there it is,
    // with no change on the phone and no new link.
    net.set_chat_organisation(&you_b, org(Some(OwnUsername::of_record("moth.27", &[5; 32], &[6; 16]))));
    let you = Client::start(Arc::new(you_b.clone()), opts()).await;
    until("the username", || you.own_username().name.as_deref() == Some("moth.27")).await;
    let link = you.own_username().link.unwrap();
    assert_eq!(username_link(&link), Some(link.clone()));
    // It's what someone else finds us by.
    net.set_username(&you_b, "moth.27");
    net.set_username_link(&you_b, &link);
    assert_eq!(ada.find_by_username(&link).await.unwrap(), Some(you.me()));
    assert_eq!(ada.find_by_username("moth.27").await.unwrap(), Some(you.me()));

    // The link reset on the phone, and the apps told.
    let mut changes = you.subscribe();
    net.set_chat_organisation(&you_b, org(Some(OwnUsername::of_record("moth.27", &[7; 32], &[8; 16]))));
    until("the new link", || you.own_username().link.is_some_and(|l| l != link)).await;
    let told = tokio::time::timeout(Duration::from_secs(20), async {
        while !matches!(changes.recv().await.unwrap(), Change::Servers) {}
    });
    told.await.expect("the apps are told");

    // Another username, with no link; then none at all.
    net.set_chat_organisation(&you_b, org(Some(OwnUsername::of_record("owl.31", &[], &[]))));
    until("the new username", || you.own_username().name.as_deref() == Some("owl.31")).await;
    assert_eq!(you.own_username().link, None);
    net.set_chat_organisation(&you_b, org(Some(OwnUsername::default())));
    until("removed", || you.own_username().none == Some("No username yet")).await;
    you.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
