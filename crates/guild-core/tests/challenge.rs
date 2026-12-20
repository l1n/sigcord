//! Signal's spam check on the mock network (see DESIGN.md, Spam checks):
//! a send that meets it fails in the outbox with Verify; answering it sends
//! every message it held up again, under the timestamps they were first
//! sent with, so nobody gets one twice; a captcha Signal turns down leaves
//! them waiting.

use guild_core::backend::*;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

const ANSWER: &str = "signal-hcaptcha.5fad97ac-7d06-4e44-b18a-b950b20148ff.challenge.P1_made-up";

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

fn sending(c: &Client, g: &GroupId, at: u64) -> Option<guild_core::outbox::SendingView> {
    c.messages(g, 50, None).into_iter().find(|m| m.is_me && m.sent_at == at).and_then(|m| m.sending)
}

fn held_up(c: &Client, g: &GroupId, at: u64) -> bool {
    sending(c, g, at).is_some_and(|s| s.failed() && s.verify)
}

fn sent(c: &Client, g: &GroupId, at: u64) -> bool {
    c.messages(g, 50, None).iter().any(|m| m.is_me && m.sent_at == at && m.sending.is_none())
}

/// Ada's copy of `body`: its timestamp.
fn adas(ada: &Client, g: &GroupId, body: &str) -> Option<u64> {
    ada.messages(g, 50, None).into_iter().find(|m| m.body == body).map(|m| m.sent_at)
}

#[tokio::test]
async fn held_up_by_the_check_then_resent_under_the_same_timestamps() {
    let (net, you, ada, g) = pair().await;
    let token = net.demand_challenge(&you.me());
    let first = you.start_text(&g, "is anyone up?", None).await.unwrap();
    let second = you.start_text(&g, "the door's stuck again", None).await.unwrap();
    until("both meet the check", || held_up(&you, &g, first) && held_up(&you, &g, second)).await;

    let s = sending(&you, &g, first).unwrap();
    assert_eq!(s.label(), "Couldn't send");
    assert_eq!(s.error.as_deref(), Some("Signal wants to check you're human"));
    let c = you.challenge().expect("the check to answer");
    assert_eq!(c.token, token);
    assert!(c.captcha());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(adas(&ada, &g, "is anyone up?"), None, "nobody got it");

    // Retry alone meets the check again.
    you.retry_send(&g, first).unwrap();
    until("still held up", || held_up(&you, &g, first)).await;

    // Not an answer: refused here, nothing sent to Signal.
    assert!(matches!(you.answer_challenge(&token, "https://signalcaptchas.org/challenge/generate.html").await, Err(ClientError::Invalid(_))));
    // Turned down by Signal: they stay, to verify again.
    net.refuse_captchas(1);
    assert!(you.answer_challenge(&token, &format!("signalcaptcha://{ANSWER}")).await.is_err());
    assert!(held_up(&you, &g, first) && held_up(&you, &g, second));
    assert!(you.challenge().is_some());
    assert!(net.captchas().is_empty());

    // Taken: both go again, in order, under their first timestamps.
    let resent = you.answer_challenge(&token, &format!("signalcaptcha://{ANSWER}/")).await.unwrap();
    assert_eq!(resent, 2);
    assert_eq!(net.captchas(), vec![(you.me(), ANSWER.to_string())], "the answer goes without its scheme");
    assert!(you.challenge().is_none());
    assert!(!net.challenged(&you.me()));
    until("both sent", || sent(&you, &g, first) && sent(&you, &g, second)).await;
    until("Ada has both", || adas(&ada, &g, "is anyone up?").is_some() && adas(&ada, &g, "the door's stuck again").is_some()).await;
    assert_eq!(adas(&ada, &g, "is anyone up?"), Some(first));
    assert_eq!(adas(&ada, &g, "the door's stuck again"), Some(second));
    let order: Vec<_> = net.log().into_iter().filter(|(gg, who, _)| *gg == g && *who == you.me()).map(|(_, _, b)| b).collect();
    assert_eq!(order, ["is anyone up?", "the door's stuck again"]);
    assert!(you.sending(&g).is_empty());
}

#[tokio::test]
async fn a_file_held_up_goes_again_too() {
    let (net, you, ada, g) = pair().await;
    let dir = std::env::temp_dir().join(format!("guild-challenge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("plan.txt");
    std::fs::write(&path, b"water the plants").unwrap();

    let token = net.demand_challenge(&you.me());
    let at = you.start_attachment(&g, &path.to_string_lossy(), "the plan").await.unwrap();
    until("it meets the check", || held_up(&you, &g, at)).await;
    assert_eq!(you.answer_challenge(&token, ANSWER).await.unwrap(), 1, "the answer pasted alone works too");
    until("sent", || sent(&you, &g, at)).await;
    until("Ada has it, same timestamp, with its file", || {
        ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body == "the plan" && m.attachments.len() == 1)
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn other_failures_have_no_verify_and_a_stale_check_is_turned_down() {
    let (net, you, _ada, g) = pair().await;
    net.fail_sends(&you.me(), 1);
    let at = you.start_text(&g, "hello?", None).await.unwrap();
    until("it fails", || sending(&you, &g, at).is_some_and(|s| s.failed())).await;
    assert!(!sending(&you, &g, at).unwrap().verify, "a dropped connection isn't the check");
    assert!(you.challenge().is_none());

    // Nothing asked: nothing to answer.
    assert!(you.answer_challenge("", ANSWER).await.is_err());
    let old = net.demand_challenge(&you.me());
    let new = net.demand_challenge(&you.me());
    assert!(you.answer_challenge(&old, ANSWER).await.is_err(), "an older token isn't the one asked for");
    assert_eq!(you.answer_challenge(&new, ANSWER).await.unwrap(), 0, "nothing was held up by it");
    // The failed one is as it was: Retry sends it.
    you.retry_send(&g, at).unwrap();
    until("sent", || sent(&you, &g, at)).await;
}

/// The outbox is kept across restarts (DESIGN.md, Sending files): one held
/// up by the check comes back still offering Verify, with the check to
/// answer, and answering then sends it under its first timestamp.
#[tokio::test]
async fn held_up_ones_still_offer_verify_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("sg-challenge-restart-{}-{}", std::process::id(), now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let keep = |d: &std::path::Path| ClientOptions { data_dir: Some(d.to_path_buf()), ..opts() };
    let you = Client::start(Arc::new(you_b.clone()), keep(&dir)).await;
    let ada = client(&ada_b).await;
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap().id;
    until("we see the group", || you.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    until("Ada sees the group", || ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;

    net.fail_sends(&you.me(), 1);
    let lost = you.start_text(&g, "lost on the way", None).await.unwrap();
    until("it fails", || sending(&you, &g, lost).is_some_and(|s| s.failed())).await;
    let token = net.demand_challenge(&you.me());
    let at = you.start_text(&g, "still there after?", None).await.unwrap();
    until("it meets the check", || held_up(&you, &g, at)).await;

    you.shutdown();
    let you = Client::start(Arc::new(net.link_device(&you_b)), keep(&dir)).await;
    until("back, held up", || held_up(&you, &g, at)).await;
    assert_eq!(sending(&you, &g, at).unwrap().error.as_deref(), Some("Signal wants to check you're human"));
    assert_eq!(you.challenge().map(|c| c.token), Some(token.clone()), "the check to answer is kept too");
    let s = sending(&you, &g, lost).expect("the other failure is back");
    assert!(s.failed() && !s.verify, "a dropped connection still offers Retry");

    assert_eq!(you.answer_challenge(&token, ANSWER).await.unwrap(), 1);
    until("sent", || sent(&you, &g, at)).await;
    until("Ada has it, same timestamp", || adas(&ada, &g, "still there after?") == Some(at)).await;
    assert!(you.challenge().is_none());
    assert!(failed_plain(&you, &g, lost), "not resent: it wasn't the check's");

    // Once answered, nothing kept brings Verify back.
    you.shutdown();
    let you = Client::start(Arc::new(net.link_device(&you_b)), keep(&dir)).await;
    until("back", || sending(&you, &g, lost).is_some()).await;
    assert!(you.challenge().is_none());
    assert!(failed_plain(&you, &g, lost));
    you.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

fn failed_plain(c: &Client, g: &GroupId, at: u64) -> bool {
    sending(c, g, at).is_some_and(|s| s.failed() && !s.verify)
}
