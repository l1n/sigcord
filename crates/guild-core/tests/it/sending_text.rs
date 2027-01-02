//! Texts from the composer on their way out, on the mock network (see
//! DESIGN.md, Sending files): `start_text` shows the message at once, then
//! sent under the same timestamp; a failure stays to retry (same
//! timestamp) or delete; quick messages go in order; refusals come at once
//! without queuing; and `send_text` is as it was.

use guild_core::backend::*;
use guild_core::client::{ChannelEdit, Client, ClientError, ClientOptions};
use guild_core::control::ReactionEmoji;
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::SendStage;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

/// You and Ada in a plain group.
async fn pair() -> (MockNetwork, Client, Client, GroupId) {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let you = client(&you_b).await;
    let ada = client(&ada_b).await;
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap();
    until("Ada sees the group", || ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    (net, you, ada, g.id)
}

fn row(c: &Client, g: &GroupId, sent_at: u64) -> Option<guild_core::views::MessageView> {
    c.messages(g, 50, None).into_iter().find(|m| m.is_me && m.sent_at == sent_at)
}

fn failed(c: &Client, g: &GroupId, sent_at: u64) -> bool {
    row(c, g, sent_at).and_then(|m| m.sending).is_some_and(|s| s.failed())
}

fn sent(c: &Client, g: &GroupId, sent_at: u64) -> bool {
    row(c, g, sent_at).is_some_and(|m| m.sending.is_none())
}

fn unread(c: &Client) -> u32 {
    c.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.name == "Friends").map(|c| c.unread).unwrap()
}

/// What we sent to `g`, in the order it reached the network.
fn arrived(net: &MockNetwork, you: &Client, g: &GroupId) -> Vec<String> {
    net.log().into_iter().filter(|(gg, who, _)| gg == g && *who == you.me()).map(|(_, _, b)| b).collect()
}

#[tokio::test]
async fn shows_at_once_then_becomes_the_sent_message() {
    let (net, you, ada, g) = pair().await;
    net.trouble_sends(&you.me(), &[(Duration::from_millis(400), false)]);
    let at = you.start_text(&g, "see you at **2am**", None).await.unwrap();

    // There at once, marked as sending, with its formatting.
    let m = row(&you, &g, at).expect("it shows at once");
    let s = m.sending.clone().expect("as sending");
    assert!(!s.failed());
    assert_eq!(m.body, "see you at 2am");
    assert_eq!(m.source, "see you at **2am**", "bold, as send_text would send it");
    assert!(m.attachments.is_empty());
    assert_eq!(you.sending(&g).len(), 1);

    until("sent", || sent(&you, &g, at)).await;
    let mine: Vec<_> = you.messages(&g, 50, None).into_iter().filter(|m| m.is_me).collect();
    assert_eq!(mine.len(), 1, "the sent copy takes its place");
    assert_eq!(mine[0].sent_at, at);
    assert!(you.sending(&g).is_empty());
    until("Ada gets it under the same timestamp", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body == "see you at 2am")).await;
}

#[tokio::test]
async fn a_failed_text_stays_to_retry_under_the_same_timestamp() {
    let (net, you, ada, g) = pair().await;
    ada.send_text(&g, "hi", None).await.unwrap();
    until("Ada's message is unread", || unread(&you) == 1).await;

    net.fail_sends(&you.me(), 1);
    let at = you.start_text(&g, "are you up?", None).await.unwrap();
    until("it fails", || failed(&you, &g, at)).await;
    let s = row(&you, &g, at).unwrap().sending.unwrap();
    assert_eq!(s.stage, SendStage::Failed);
    assert_eq!(s.label(), "Couldn't send");
    assert!(s.error.as_deref().unwrap().contains("connection lost"), "{s:?}");
    assert_eq!(unread(&you), 1, "a send that failed reads nothing");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.body == "are you up?"), "nobody got it");
    // Nothing to edit, react to or reply to yet.
    let r = MessageRef { group: g, author: you.me(), sent_at: at };
    assert!(you.edit_message(&g, at, "are you awake?").await.is_err());
    assert!(you.react(&r, ReactionEmoji::Unicode("👍".into()), true).await.is_err());
    assert!(you.start_text(&g, "?", Some(&r)).await.is_err());
    assert!(you.send_text(&g, "?", Some(&r)).await.is_err());

    you.retry_send(&g, at).unwrap();
    assert!(you.retry_send(&g, at).is_err(), "one attempt at a time");
    until("it goes", || sent(&you, &g, at)).await;
    until("Ada gets it, under the timestamp it was first sent with", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body == "are you up?")).await;
    assert_eq!(unread(&you), 0, "sent, it reads the chat");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ada.messages(&g, 50, None).iter().filter(|m| m.body == "are you up?").count(), 1);
    assert_eq!(you.messages(&g, 50, None).iter().filter(|m| m.is_me).count(), 1);
}

#[tokio::test]
async fn a_failed_text_can_be_deleted() {
    let (net, you, ada, g) = pair().await;
    net.fail_sends(&you.me(), 1);
    let at = you.start_text(&g, "oops", None).await.unwrap();
    until("it fails", || failed(&you, &g, at)).await;
    you.discard_send(&g, at).unwrap();
    assert!(row(&you, &g, at).is_none());
    assert!(you.discard_send(&g, at).is_err(), "already gone");
    assert!(you.retry_send(&g, at).is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(ada.messages(&g, 50, None).iter().all(|m| m.body != "oops"));
}

#[tokio::test]
async fn quick_texts_go_out_in_order() {
    let (net, you, ada, g) = pair().await;
    // The first is slow: the others mustn't overtake it.
    net.trouble_sends(&you.me(), &[(Duration::from_millis(400), false)]);
    let mut ats = vec![];
    for t in ["one", "two", "three"] {
        ats.push(you.start_text(&g, t, None).await.unwrap());
    }
    assert!(ats.windows(2).all(|w| w[0] < w[1]), "stamped in order: {ats:?}");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(arrived(&net, &you, &g).is_empty(), "the second waits for the first");
    assert_eq!(you.sending(&g).len(), 3);
    until("all three sent", || ats.iter().all(|at| sent(&you, &g, *at))).await;
    assert_eq!(arrived(&net, &you, &g), ["one", "two", "three"]);
    until("Ada has them in order", || ada.messages(&g, 50, None).iter().filter(|m| m.author == you.me().0).map(|m| m.body.clone()).collect::<Vec<_>>() == ["one", "two", "three"]).await;

    // Another chat has a line of its own.
    let solo = you.open_dm(&ada.me()).unwrap();
    net.trouble_sends(&you.me(), &[(Duration::from_millis(600), false)]);
    let slow = you.start_text(&g, "slow", None).await.unwrap();
    let other = you.start_text(&solo, "elsewhere", None).await.unwrap();
    until("the other chat's goes first", || sent(&you, &solo, other)).await;
    assert!(!sent(&you, &g, slow));
    until("then the slow one", || sent(&you, &g, slow)).await;
}

#[tokio::test]
async fn a_failure_in_line_lets_the_next_go_and_retries_after_it() {
    let (net, you, _ada, g) = pair().await;
    net.trouble_sends(&you.me(), &[(Duration::from_millis(200), true)]);
    let a = you.start_text(&g, "first", None).await.unwrap();
    let b = you.start_text(&g, "second", None).await.unwrap();
    until("the first fails", || failed(&you, &g, a)).await;
    until("the second goes all the same", || sent(&you, &g, b)).await;
    assert_eq!(arrived(&net, &you, &g), ["second"]);
    you.retry_send(&g, a).unwrap();
    until("the first goes on retry", || sent(&you, &g, a)).await;
    assert_eq!(arrived(&net, &you, &g), ["second", "first"]);
    // Our view keeps them by timestamp, as recipients sort them.
    let order: Vec<_> = you.messages(&g, 50, None).into_iter().filter(|m| m.is_me).map(|m| m.body).collect();
    assert_eq!(order, ["first", "second"]);
}

#[tokio::test]
async fn send_text_waits_and_keeps_nothing_on_failure() {
    let (net, you, ada, g) = pair().await;
    // Ours, through the outbox only: send_text doesn't take them up.
    net.fail_sends(&you.me(), 1);
    // A send the network refuses (a group we were never in).
    let theirs = net.account("Bea").create_group("Bea's own", "", &[]).await.unwrap().id;
    assert!(you.send_text(&theirs, "from a bot", None).await.is_err());
    assert!(you.sending(&theirs).is_empty(), "no row left for no one to retry");
    assert!(you.messages(&theirs, 50, None).iter().all(|m| !m.is_me));
    let at = you.send_text(&g, "from a bot", None).await.unwrap();
    assert!(sent(&you, &g, at), "recorded by the time it returns");
    until("Ada gets it", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at)).await;
    let failing = you.start_text(&g, "from the composer", None).await.unwrap();
    until("the outbox's one fails", || failed(&you, &g, failing)).await;
}

#[tokio::test]
async fn refusals_come_at_once_without_queuing() {
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let ada_b = net.account("Ada");
    let owner = client(&owner_b).await;
    let ada = client(&ada_b).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let ch = owner.manifest(&sid).unwrap().channels[0].clone();
    let g = ch.group.id;
    let can_send = |c: &Client| c.channels(sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).any(|v| v.id == ch.id.0 && v.can_send);
    until("Ada can post", || can_send(&ada)).await;

    // Slowmode: a quick second message is refused while the first is
    // still on its way, not queued behind it.
    owner.edit_channel(&sid, &ch.id, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
    until("Ada sees slowmode", || ada.channels(sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).any(|v| v.id == ch.id.0 && v.slowmode == 30)).await;
    net.trouble_sends(&ada.me(), &[(Duration::from_millis(500), false)]);
    let first = ada.start_text(&g, "first", None).await.unwrap();
    assert!(matches!(ada.start_text(&g, "second", None).await, Err(ClientError::Slowmode { wait }) if wait > 0 && wait <= 30));
    assert_eq!(ada.sending(&g).len(), 1, "only the first");
    until("the first goes", || sent(&ada, &g, first)).await;
    assert!(matches!(ada.start_text(&g, "second", None).await, Err(ClientError::Slowmode { .. })));

    // Timed out: refused at once.
    let until_t = now_ms() + 60_000;
    owner.timeout_member(&sid, &ada.me(), Some(until_t)).await.unwrap();
    until("Ada sees the timeout", || ada.channels(sid.as_str()).timed_out_until == Some(until_t)).await;
    assert!(matches!(ada.start_text(&g, "let me speak", None).await, Err(ClientError::TimedOut { .. })));
    assert!(ada.sending(&g).is_empty());
    // A forum takes posts.
    owner.edit_channel(&sid, &ch.id, ChannelEdit { forum: Some(true), slowmode: Some(0), ..Default::default() }).await.unwrap();
    until("the owner sees the forum", || owner.channels(sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).any(|v| v.id == ch.id.0 && v.kind == "forum")).await;
    assert!(owner.start_text(&g, "loose message", None).await.is_err());
    assert!(owner.sending(&g).is_empty());
}

#[tokio::test]
async fn mentions_and_replies_go_as_send_text_sends_them() {
    let (_net, you, ada, g) = pair().await;
    let hi = ada.send_text(&g, "hi", None).await.unwrap();
    until("we have Ada's", || you.messages(&g, 50, None).iter().any(|m| m.sent_at == hi)).await;
    let r = MessageRef { group: g, author: ada.me(), sent_at: hi };
    let at = you.start_text(&g, &format!("<@{}> hello", ada.me().0), Some(&r)).await.unwrap();
    until("sent", || sent(&you, &g, at)).await;
    until("Ada gets a reply that mentions her", || {
        ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.mentions_me && m.quote.as_ref().is_some_and(|q| q.sent_at == hi))
    })
    .await;
}

proptest::proptest! {
    // Each case runs a small mock network, so a few dozen, whatever
    // PROPTEST_CASES says.
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 16, ..Default::default() })]

    /// However slow or failing each one is, the texts that go reach the
    /// network in the order they were typed, and exactly the ones that
    /// failed stay failed.
    #[test]
    fn texts_go_in_the_order_typed(plan in proptest::collection::vec((0u64..40, proptest::bool::ANY), 1..6)) {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (net, you, _ada, g) = pair().await;
            net.trouble_sends(&you.me(), &plan.iter().map(|(ms, fail)| (Duration::from_millis(*ms), *fail)).collect::<Vec<_>>());
            let mut ats = vec![];
            for i in 0..plan.len() {
                ats.push(you.start_text(&g, &format!("m{i}"), None).await.unwrap());
            }
            until("every one sent or failed", || ats.iter().all(|at| sent(&you, &g, *at) || failed(&you, &g, *at))).await;
            let went: Vec<String> = plan.iter().enumerate().filter(|(_, (_, fail))| !fail).map(|(i, _)| format!("m{i}")).collect();
            assert_eq!(arrived(&net, &you, &g), went, "{plan:?}");
            for (at, (_, fail)) in ats.iter().zip(&plan) {
                assert_eq!(failed(&you, &g, *at), *fail, "{plan:?}");
            }
        });
    }
}

/// A new message's time is after our newest one's here, also when that one
/// shows in a thread: two with one time would be one message.
#[tokio::test]
async fn its_time_is_after_our_newest_in_a_thread() {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let you = client(&you_b).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    let g = you.manifest(&sid).unwrap().channels[0].group.id;
    let root = you.send_text(&g, "the roof", None).await.unwrap();
    let t = you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: root }, "Roof").await.unwrap();
    // The network's clock is a minute ahead from here on.
    let chat = ada_b.create_group("Ahead", "", &[]).await.unwrap().id;
    let ahead = now_ms() + 60_000;
    ada_b.send(&chat, OutgoingMessage { body: "hoot".into(), sent_at: Some(ahead), ..Default::default() }).await.unwrap();
    let inside = you.send_in_thread(&sid, &t, "it leaks", None).await.unwrap();
    assert!(inside > ahead);
    let at = you.start_text(&g, "a new subject", None).await.unwrap();
    assert!(at > inside, "{at} after {inside}");
    until("both are there", || sent(&you, &g, at) && you.thread_messages(&sid, &t).len() == 2).await;
}
