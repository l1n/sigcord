//! Viewed receipts on the mock network (see DESIGN.md, Viewed receipts):
//! opening view-once media or playing a voice message tells our other
//! devices and, with read receipts on, its author; the author's copy then
//! shows "Viewed" or "Played"; a sync from our phone marks it here.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::views::ViewedView;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

fn opts() -> ClientOptions {
    ClientOptions { data_dir: None, ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts()).await
}

/// You, Ada and Bo in a plain group, and a voice note and photo to send.
struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada_b: MockBackend,
    ada: Client,
    bo: Client,
    g: GroupId,
    voice: String,
    photo: String,
    dir: std::path::PathBuf,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let bo_b = net.account("Bo");
    let you = client(&you_b).await;
    let ada = client(&ada_b).await;
    let bo = client(&bo_b).await;
    let g = you_b.create_group("Friends", "", &[ada.me(), bo.me()]).await.unwrap().id;
    let sees = |c: &Client| c.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends");
    until("everyone sees the group", || sees(&ada) && sees(&bo)).await;
    let dir = std::env::temp_dir().join(format!("sg-viewed-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let voice = dir.join("voice-note.m4a");
    std::fs::write(&voice, b"not really aac").unwrap();
    let photo = dir.join("once.jpg");
    std::fs::write(&photo, b"\xff\xd8\xff\xda\0\x02 not really a jpeg\xff\xd9").unwrap();
    World {
        net,
        you_b,
        you,
        ada_b,
        ada,
        bo,
        g,
        voice: voice.to_string_lossy().into_owned(),
        photo: photo.to_string_lossy().into_owned(),
        dir,
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn viewed(c: &Client, g: &GroupId, at: u64) -> Option<ViewedView> {
    c.messages(g, 50, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.viewed)
}

fn has(c: &Client, g: &GroupId, at: u64) -> bool {
    c.messages(g, 50, None).iter().any(|m| m.sent_at == at)
}

/// Nothing more comes for a moment (what isn't sent can't be waited for).
async fn quiet() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

/// Playing someone's voice message sends their viewed receipt and our
/// devices' sync, once; their copy says "Played by …" in a group.
#[tokio::test]
async fn playing_a_voice_message_tells_its_author_and_our_devices_once() {
    let w = world().await;
    let at = w.ada.send_voice(&w.g, &w.voice).await.unwrap();
    until("you have it", || has(&w.you, &w.g, at)).await;
    let r = MessageRef { group: w.g, author: w.ada.me(), sent_at: at };

    w.you.viewed(&r);
    until("the sync goes to our devices", || w.net.viewed_syncs() == vec![(w.you.me(), vec![(w.ada.me(), at)])]).await;
    until("the receipt goes to Ada alone", || w.net.viewed_receipts() == vec![(w.you.me(), w.ada.me(), vec![at])]).await;
    until("Ada's copy is played", || viewed(&w.ada, &w.g, at).is_some()).await;
    let v = viewed(&w.ada, &w.g, at).unwrap();
    assert_eq!((v.played, v.label.as_str(), v.by.clone()), (true, "Played by You", vec!["You".to_string()]));
    assert_eq!(viewed(&w.bo, &w.g, at), None, "only its author sees it");
    assert_eq!(viewed(&w.you, &w.g, at), None, "nothing shows on someone else's");

    // Played again, nothing more is said; Bo playing it adds Bo.
    w.you.viewed(&r);
    w.bo.viewed(&r);
    until("Bo's receipt comes", || viewed(&w.ada, &w.g, at).is_some_and(|v| v.by.len() == 2)).await;
    assert_eq!(viewed(&w.ada, &w.g, at).unwrap().label, "Played by Bo and You");
    quiet().await;
    assert_eq!(w.net.viewed_syncs().len(), 2, "one each: {:?}", w.net.viewed_syncs());
    assert_eq!(w.net.viewed_receipts().len(), 2);

    // Ours, a text and a photo are never "viewed": nothing is sent.
    let text = w.ada.send_text(&w.g, "hello", None).await.unwrap();
    until("you have the text", || has(&w.you, &w.g, text)).await;
    w.you.viewed(&MessageRef { group: w.g, author: w.ada.me(), sent_at: text });
    w.ada.viewed(&r);
    quiet().await;
    assert_eq!(w.net.viewed_syncs().len(), 2);
}

/// Opening view-once media views it, as Signal-Android and iOS do: the
/// ViewOnceOpen sync, a viewed sync and the sender's receipt; their copy
/// says who viewed it.
#[tokio::test]
async fn opening_view_once_sends_a_viewed_receipt_and_the_sync() {
    let w = world().await;
    let at = w.ada.send_view_once(&w.g, &w.photo).await.unwrap();
    let r = MessageRef { group: w.g, author: w.ada.me(), sent_at: at };
    until("you have it", || has(&w.you, &w.g, at)).await;
    w.you.open_view_once(&r).await.unwrap();
    w.you.close_view_once();
    until("our devices hear it was opened", || w.net.once_log() == vec![(w.you.me(), w.ada.me(), at)]).await;
    until("and viewed", || w.net.viewed_syncs() == vec![(w.you.me(), vec![(w.ada.me(), at)])]).await;
    until("Ada's view-once shows it viewed", || viewed(&w.ada, &w.g, at).is_some()).await;
    let v = viewed(&w.ada, &w.g, at).unwrap();
    assert_eq!((v.played, v.label.as_str()), (false, "Viewed by You"));
    assert_eq!(w.net.viewed_receipts(), vec![(w.you.me(), w.ada.me(), vec![at])]);
}

/// With the account's read receipts off, the author hears nothing (our
/// devices still do); and an account with them off ignores others'.
#[tokio::test]
async fn read_receipts_off_sends_none_and_shows_none() {
    let w = world().await;
    w.net.set_read_receipts(&w.you_b, false);
    let at = w.ada.send_voice(&w.g, &w.voice).await.unwrap();
    until("you have it", || has(&w.you, &w.g, at)).await;
    w.you.viewed(&MessageRef { group: w.g, author: w.ada.me(), sent_at: at });
    until("the sync still goes", || w.net.viewed_syncs().len() == 1).await;
    quiet().await;
    assert!(w.net.viewed_receipts().is_empty(), "no receipt with read receipts off");
    assert_eq!(viewed(&w.ada, &w.g, at), None);

    // Ada turns hers off: Bo's receipt is sent, and ignored.
    w.net.set_read_receipts(&w.ada_b, false);
    w.bo.viewed(&MessageRef { group: w.g, author: w.ada.me(), sent_at: at });
    until("Bo's receipt is sent", || w.net.viewed_receipts().len() == 1).await;
    quiet().await;
    assert_eq!(viewed(&w.ada, &w.g, at), None);
}

/// Our phone played it: viewed here too, so playing it here tells no one
/// again.
#[tokio::test]
async fn a_viewed_sync_from_our_phone_marks_it_here() {
    let w = world().await;
    let phone = client(&w.net.link_device(&w.you_b)).await;
    let at = w.ada.send_voice(&w.g, &w.voice).await.unwrap();
    let r = MessageRef { group: w.g, author: w.ada.me(), sent_at: at };
    until("both our devices have it", || has(&w.you, &w.g, at) && has(&phone, &w.g, at)).await;
    phone.viewed(&r);
    until("the receipt goes", || w.net.viewed_receipts().len() == 1).await;
    // Events come in order: once a later message is here, so is the sync.
    let later = w.ada.send_text(&w.g, "did you hear it?", None).await.unwrap();
    until("the sync has landed here", || has(&w.you, &w.g, later)).await;
    w.you.viewed(&r);
    quiet().await;
    assert_eq!(w.net.viewed_syncs().len(), 1, "{:?}", w.net.viewed_syncs());
    assert_eq!(w.net.viewed_receipts().len(), 1);
}

/// A receipt counts only from someone in the chat, can come before our
/// message (sent from another device), and in a 1:1 chat reads "Played".
#[tokio::test]
async fn receipts_count_from_the_chat_early_ones_wait_and_one_to_one_reads_played() {
    let w = world().await;
    let stranger = w.net.account("Eve");
    let at = w.you.send_voice(&w.g, &w.voice).await.unwrap();
    w.you.apply(BackendEvent::Viewed { by: stranger.me(), sent_at: vec![at] }).await;
    assert_eq!(viewed(&w.you, &w.g, at), None, "Eve isn't in the group");
    w.you.apply(BackendEvent::Viewed { by: w.you.me(), sent_at: vec![at] }).await;
    assert_eq!(viewed(&w.you, &w.g, at), None, "our own devices sync instead");

    // Ada's receipt for a voice note our phone is still sending here.
    let later = at + 10_000;
    w.you.apply(BackendEvent::Viewed { by: w.ada.me(), sent_at: vec![later] }).await;
    let voice = w.net.put_attachment(b"aac".to_vec(), "audio/aac");
    let voice = Attachment { voice: true, ..voice };
    w.you
        .apply(BackendEvent::Message {
            group: w.g,
            author: w.you.me(),
            sent_at: later,
            body: String::new(),
            quote: None,
            sticker: None,
            attachments: vec![voice],
            edit_of: None,
            meta: Default::default(),
        })
        .await;
    assert_eq!(viewed(&w.you, &w.g, later).map(|v| v.label), Some("Played by Ada".into()));

    // 1:1: no names, as there's only one person it could be.
    let dm = dm_group(&w.ada.me()).unwrap();
    let theirs = dm_group(&w.you.me()).unwrap();
    w.ada.answer_request(&theirs, RequestAnswer::Accept).await.unwrap();
    let one = w.you.send_voice(&dm, &w.voice).await.unwrap();
    until("Ada has it", || has(&w.ada, &theirs, one)).await;
    w.ada.viewed(&MessageRef { group: theirs, author: w.you.me(), sent_at: one });
    until("ours is played", || viewed(&w.you, &dm, one).is_some()).await;
    assert_eq!(viewed(&w.you, &dm, one).unwrap(), ViewedView { played: true, label: "Played".into(), spoken: "Played by Ada".into(), by: vec!["Ada".into()], people: vec![guild_core::views::PersonRef::new(&w.ada.me(), "Ada".into(), false)] });
}

/// A message request gets no receipt (as no read receipt), though our
/// devices hear it was played.
#[tokio::test]
async fn a_message_request_gets_no_receipt() {
    let w = world().await;
    // Ada writes to you first: a request on your side.
    let at = w.ada.send_voice(&dm_group(&w.you.me()).unwrap(), &w.voice).await.unwrap();
    let request = dm_group(&w.ada.me()).unwrap();
    until("the request is here", || has(&w.you, &request, at)).await;
    w.you.viewed(&MessageRef { group: request, author: w.ada.me(), sent_at: at });
    until("our devices hear", || w.net.viewed_syncs().len() == 1).await;
    quiet().await;
    assert!(w.net.viewed_receipts().is_empty());
}

/// Both kinds of mark are kept: ours viewed, and theirs played (so a play
/// after a restart tells no one again).
#[tokio::test]
async fn viewed_marks_survive_a_restart() {
    let w = world().await;
    let data = w.dir.join("you-data");
    let you = Client::start(Arc::new(w.net.link_device(&w.you_b)), ClientOptions { data_dir: Some(data.clone()), ..opts() }).await;
    let mine = you.send_voice(&w.g, &w.voice).await.unwrap();
    let theirs = w.ada.send_voice(&w.g, &w.voice).await.unwrap();
    until("Ada and this device have both", || has(&w.ada, &w.g, mine) && has(&you, &w.g, theirs)).await;
    w.ada.viewed(&MessageRef { group: w.g, author: you.me(), sent_at: mine });
    let r = MessageRef { group: w.g, author: w.ada.me(), sent_at: theirs };
    you.viewed(&r);
    until("ours is played", || viewed(&you, &w.g, mine).is_some()).await;
    until("ours went out", || w.net.viewed_syncs().len() == 2).await;
    you.save_now();
    you.shutdown();

    let again = Client::start(Arc::new(w.net.link_device(&w.you_b)), ClientOptions { data_dir: Some(data), ..opts() }).await;
    assert_eq!(viewed(&again, &w.g, mine).map(|v| v.label), Some("Played by Ada".into()));
    again.viewed(&r);
    quiet().await;
    assert_eq!(w.net.viewed_syncs().len(), 2, "{:?}", w.net.viewed_syncs());
}
