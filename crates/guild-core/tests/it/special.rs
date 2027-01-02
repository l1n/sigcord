//! What only official Signal sends (crate::special): shared contacts,
//! payments, gift badges, story replies and reactions, and a newer
//! Signal's messages. Each shows, notifies, quotes and searches as the
//! apps need, on the mock network.

use guild_core::backend::{Backend, OutgoingMessage, Quote, RequestAnswer};
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::dm_group;
use guild_core::mock::MockNetwork;
use guild_core::special::{ContactCard, ContactField, PaymentKind, Special};
use std::sync::Arc;

use crate::support::*;

#[tokio::test]
async fn what_only_signal_sends_shows_notifies_quotes_and_searches() {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let grace = net.account("Grace");
    let ada = net.account("Ada");
    // Made-up numbers (555-01xx is fictional).
    net.set_number(&ada, "+15550100101");
    let you = Client::start(Arc::new(you_b.clone()), ClientOptions { data_dir: None, ..Default::default() }).await;
    let mut notes = you.notifications();
    let (to_you, chat) = (dm_group(&you.me()).unwrap(), dm_group(&grace.me()).unwrap());
    you.answer_request(&chat, RequestAnswer::Accept).await.unwrap();

    let at = guild_core::now_ms();
    let card = ContactCard {
        name: "Ada Lovelace".into(),
        numbers: vec![ContactField { value: "(555) 010-0101".into(), label: "Mobile".into() }],
        ..Default::default()
    };
    let sent = [
        ("", Special::Contact { cards: vec![card] }),
        ("", Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: "pizza".into() }),
        ("", Special::GiftBadge),
        ("", Special::StoryReaction { author: Some(you.me()), emoji: "❤️".into(), sent_at: None }),
        ("love this one", Special::StoryReply { author: Some(you.me()), sent_at: None }),
        ("", Special::Unsupported),
    ];
    for (i, (body, s)) in sent.iter().enumerate() {
        net.signal_only(&grace, &to_you, at + i as u64, body, s.clone());
    }
    until("all six", || you.messages(&chat, 50, None).len() == 6).await;
    let msgs = you.messages(&chat, 50, None);
    let views: Vec<_> = msgs.iter().map(|m| m.special.clone().expect("a special view")).collect();
    let texts: Vec<&str> = views.iter().map(|v| v.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Ada Lovelace",
            "Grace sent you a payment",
            "Grace sent you a gift badge",
            "Reacted ❤️ to your story",
            "Replied to your story",
            "This message can't be shown in sigcord yet."
        ]
    );
    assert_eq!(views[1].note, "pizza");
    assert_eq!(msgs[4].body, "love this one", "a story reply keeps its text");
    // The card's number is Ada's account: Message opens a chat with her.
    assert_eq!(views[0].contacts[0].aci.as_deref(), Some(ada.me().0.as_str()));

    // Notifications say what each is.
    let mut bodies = vec![];
    for _ in 0..6 {
        let n = tokio::time::timeout(WAIT, notes.recv()).await.expect("a notification").unwrap();
        bodies.push(n.body);
    }
    assert_eq!(
        bodies,
        ["👤 Contact: Ada Lovelace", "💳 Payment received: pizza", "🎁 Gift badge", "Reacted ❤️ to your story", "love this one", "Unsupported message"]
    );

    // Search finds a shared contact by name.
    let hits = you.search("lovelace", None, 10).await;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message.special.as_ref().map(|s| s.kind.as_str()), Some("contact"));

    // A reply to the card quotes no text (Signal sends none): its line.
    let reply = OutgoingMessage {
        body: "that's her".into(),
        quote: Some(Quote { author: grace.me(), sent_at: at, text: String::new(), ranges: vec![], group: None }),
        ..Default::default()
    };
    grace.send(&to_you, reply).await.unwrap();
    until("the reply", || you.messages(&chat, 50, None).len() == 7).await;
    let q = you.messages(&chat, 50, None).into_iter().find_map(|m| m.quote).unwrap();
    assert_eq!(q.text, "👤 Contact: Ada Lovelace");
}

#[tokio::test]
async fn our_own_from_the_phone_say_you() {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let grace = net.account("Grace");
    let you = Client::start(Arc::new(you_b.clone()), ClientOptions { data_dir: None, ..Default::default() }).await;
    // Our phone is another device of ours: what it sends reaches us too.
    let phone = net.link_device(&you_b);
    let chat = dm_group(&grace.me()).unwrap();
    let at = guild_core::now_ms();
    net.signal_only(&phone, &chat, at, "", Special::GiftBadge);
    net.signal_only(&phone, &chat, at + 1, "", Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: String::new() });
    until("both", || you.messages(&chat, 50, None).len() == 2).await;
    let texts: Vec<String> = you.messages(&chat, 50, None).into_iter().map(|m| m.special.unwrap().text).collect();
    assert_eq!(texts, ["You sent Grace a gift badge", "You sent Grace a payment"]);
}

/// The demo shows each kind, for the apps' screenshots.
#[tokio::test]
async fn the_demo_has_each_kind() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let kinds = |g| demo.you.messages(&g, 50, None).into_iter().filter_map(|m| m.special.map(|s| s.kind)).collect::<Vec<_>>();
    let grace = dm_group(&demo.bots[1].me()).unwrap();
    until("Grace's", || kinds(grace).len() == 4).await;
    assert_eq!(kinds(grace), ["story_reply", "story_reaction", "gift_badge", "payment"]);
    let family = demo.you.home(guild_core::chats::ALL, false, None).chats.into_iter().find(|c| c.name == "Family").unwrap();
    let family = guild_core::client::group_id(&family.group).unwrap();
    until("Linus's", || kinds(family).len() == 2).await;
    let card = demo.you.messages(&family, 50, None).into_iter().find_map(|m| m.special.filter(|s| s.kind == "contact")).unwrap();
    assert_eq!(card.contacts[0].aci.as_deref(), Some(demo.bots[0].me().0.as_str()), "Message finds Ada");
    assert!(card.contacts[0].avatar.is_some());
}
