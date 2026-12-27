//! Messages with files on their way out, on the mock network (see
//! DESIGN.md, Sending files): shown at once, progress in order, the sent
//! copy taking the pending one's place under the same timestamp, failure
//! then retry, delete, and cancel.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::engine::Change;
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::{SendStage, SendingView};
use guild_core::png::{draw_emoji, Face};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

mod support;
use support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

/// You and Ada in a plain group, and a 64×64 picture to send.
async fn pair() -> (MockNetwork, Client, Client, GroupId, String) {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let you = client(&you_b).await;
    let ada = client(&ada_b).await;
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap();
    until("Ada sees the group", || ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    let file = std::env::temp_dir().join(format!("sg-sending-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&file, draw_emoji(64, 0x3366CC, Face::Smile)).unwrap();
    (net, you, ada, g.id, file.to_string_lossy().into_owned())
}

/// Our row for `sent_at`, if it's in the newest page.
fn row(c: &Client, g: &GroupId, sent_at: u64) -> Option<guild_core::views::MessageView> {
    c.messages(g, 50, None).into_iter().find(|m| m.is_me && m.sent_at == sent_at)
}

/// Unread messages in the pair's group.
fn unread(c: &Client) -> u32 {
    c.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.name == "Friends").map(|c| c.unread).unwrap()
}

fn sending(c: &Client, g: &GroupId, sent_at: u64) -> Option<SendingView> {
    row(c, g, sent_at).and_then(|m| m.sending)
}

/// The upload changes for one message, until its row stops sending.
async fn uploads_until_done(rx: &mut broadcast::Receiver<Change>, c: &Client, g: &GroupId, sent_at: u64) -> Vec<SendingView> {
    let mut seen = vec![];
    loop {
        match tokio::time::timeout(WAIT, rx.recv()).await.expect("changes keep coming") {
            Ok(Change::Upload { group, sent_at: at, sending }) if group == *g && at == sent_at => seen.push(sending),
            Ok(Change::Messages { group }) if group == *g && sending(c, g, sent_at).is_none() => return seen,
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => panic!("lagged"),
            Err(e) => panic!("{e}"),
        }
    }
}

#[tokio::test]
async fn shows_at_once_reports_progress_in_order_then_becomes_the_sent_message() {
    let (net, you, ada, g, file) = pair().await;
    net.set_upload_delay(Duration::from_millis(600));
    let mut rx = you.subscribe();

    let at = you.start_attachment(&g, &file, "the view").await.unwrap();
    // There at once, with its picture read from disk and sized from it.
    let m = row(&you, &g, at).expect("the message shows while it uploads");
    let s = m.sending.clone().unwrap();
    assert!(s.stage <= SendStage::Uploading, "{s:?}");
    assert!(s.can_cancel);
    assert_eq!(s.total, std::fs::metadata(&file).unwrap().len());
    assert_eq!(m.body, "the view");
    let a = &m.attachments[0];
    assert!(a.id.starts_with("sending:"), "{}", a.id);
    assert_eq!((a.width, a.height, a.content_type.as_str()), (64, 64, "image/png"));
    assert_eq!(you.attachment(&a.id).await.unwrap(), std::fs::read(&file).unwrap());
    assert_eq!(you.sending(&g).len(), 1);
    assert_eq!(you.sends_going(), 1, "still going, in any chat");

    let seen = uploads_until_done(&mut rx, &you, &g, at).await;
    // Stages only go forward, bytes only grow, and Cancel goes once it's
    // past the point of no return.
    assert!(seen.windows(2).all(|w| w[0].stage <= w[1].stage && w[0].done <= w[1].done), "{seen:?}");
    let uploading: Vec<_> = seen.iter().filter(|s| s.stage == SendStage::Uploading).collect();
    assert!(uploading.len() >= 3, "a moving bar: {seen:?}");
    assert!(uploading.iter().all(|s| s.measured && s.can_cancel && s.percent().is_some()));
    let last = seen.last().unwrap();
    assert_eq!(last.stage, SendStage::Sending);
    assert!(!last.can_cancel);
    assert_eq!(last.done, last.total);

    // The sent copy takes its place: same timestamp, one row, real file.
    let mine: Vec<_> = you.messages(&g, 50, None).into_iter().filter(|m| m.is_me).collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].sent_at, at);
    assert!(mine[0].sending.is_none());
    assert!(!mine[0].attachments[0].id.starts_with("sending:"));
    assert_eq!((mine[0].attachments[0].width, mine[0].attachments[0].height), (64, 64), "our copy keeps the size");
    assert!(you.sending(&g).is_empty());
    assert_eq!(you.sends_going(), 0);
    until("Ada gets it under the same timestamp", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body == "the view")).await;
    let _ = std::fs::remove_file(&file);
}

#[tokio::test]
async fn a_failed_upload_stays_to_retry_and_goes_once() {
    let (net, you, ada, g, file) = pair().await;
    net.set_upload_delay(Duration::from_millis(100));
    net.fail_uploads(1);
    ada.send_text(&g, "hi", None).await.unwrap();
    until("Ada's message is unread", || unread(&you) == 1).await;

    // The waiting form gives the error, and the row stays, marked.
    let err = you.send_attachment(&g, &file, "second try").await.unwrap_err();
    assert!(err.to_string().contains("connection lost"), "{err}");
    let rows: Vec<_> = you.messages(&g, 50, None).into_iter().filter(|m| m.is_me).collect();
    assert_eq!(rows.len(), 1);
    let at = rows[0].sent_at;
    let s = rows[0].sending.clone().unwrap();
    assert!(s.failed());
    assert_eq!(s.label(), "Couldn't send");
    assert!(s.error.as_deref().unwrap().contains("connection lost"));
    assert!(!s.can_cancel);
    assert!(you.cancel_send(&g, at).is_err(), "nothing to cancel");
    assert_eq!(you.sends_going(), 0, "a failed one isn't going");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.body == "second try"), "nobody got it");
    assert_eq!(unread(&you), 1, "a send that failed reads nothing");

    you.retry_send(&g, at).unwrap();
    assert!(!sending(&you, &g, at).unwrap().failed(), "trying again at once");
    assert!(you.retry_send(&g, at).is_err(), "one attempt at a time");
    until("it goes", || row(&you, &g, at).is_some_and(|m| m.sending.is_none())).await;
    until("Ada gets it", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body == "second try")).await;
    assert_eq!(unread(&you), 0, "sent, it read the chat as other sends do");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ada.messages(&g, 50, None).iter().filter(|m| m.body == "second try").count(), 1);
    assert_eq!(you.messages(&g, 50, None).iter().filter(|m| m.is_me).count(), 1);
    let _ = std::fs::remove_file(&file);
}

#[tokio::test]
async fn a_failed_upload_can_be_deleted() {
    let (net, you, _ada, g, file) = pair().await;
    net.fail_uploads(1);
    let at = you.start_attachment(&g, &file, "").await.unwrap();
    until("it fails", || sending(&you, &g, at).is_some_and(|s| s.failed())).await;
    you.discard_send(&g, at).unwrap();
    assert!(row(&you, &g, at).is_none());
    assert!(you.discard_send(&g, at).is_err(), "already gone");
    assert!(you.retry_send(&g, at).is_err());
    let _ = std::fs::remove_file(&file);
}

#[tokio::test]
async fn cancel_while_uploading_sends_nothing() {
    let (net, you, ada, g, file) = pair().await;
    net.set_upload_delay(Duration::from_secs(3));
    ada.send_text(&g, "hi", None).await.unwrap();
    until("Ada's message is unread", || unread(&you) == 1).await;
    let at = you.start_recorded_voice(&g, &file, None).await.unwrap();
    until("uploading", || sending(&you, &g, at).is_some_and(|s| s.stage == SendStage::Uploading && s.done > 0)).await;
    you.cancel_send(&g, at).unwrap();
    until("it leaves the chat", || row(&you, &g, at).is_none()).await;
    assert!(you.sending(&g).is_empty());
    // Well past when it would have gone.
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!net.log().iter().any(|(gg, who, _)| *gg == g && *who == you.me()), "nothing went out");
    assert!(ada.messages(&g, 50, None).iter().all(|m| m.author != you.me().0));
    assert_eq!(unread(&you), 1, "a cancelled send reads nothing");
    let _ = std::fs::remove_file(&file);
}

#[tokio::test]
async fn messages_while_it_uploads_keep_their_order() {
    let (net, you, ada, g, file) = pair().await;
    net.set_upload_delay(Duration::from_millis(500));
    let before = you.send_text(&g, "before", None).await.unwrap();
    let at = you.start_attachment(&g, &file, "").await.unwrap();
    assert!(at > before, "after our last message, even one stamped ahead of the clock");
    // A moment later (the mock's clock would otherwise give her our millisecond).
    tokio::time::sleep(Duration::from_millis(5)).await;
    ada.send_text(&g, "meanwhile", None).await.unwrap();
    until("Ada's reply shows below it", || {
        let v = you.messages(&g, 50, None);
        let mine = v.iter().position(|m| m.sent_at == at);
        let hers = v.iter().position(|m| m.body == "meanwhile");
        matches!((mine, hers), (Some(a), Some(b)) if a < b)
    })
    .await;
    // A page that stops before it leaves it to the page after.
    assert!(you.messages(&g, 50, Some(at)).iter().all(|m| m.sent_at != at));
    until("sent", || row(&you, &g, at).is_some_and(|m| m.sending.is_none())).await;
    let order: Vec<u64> = you.messages(&g, 50, None).iter().map(|m| m.sent_at).collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]));
    let _ = std::fs::remove_file(&file);
}
