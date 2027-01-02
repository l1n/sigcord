//! The outbox across restarts, and the sends that now go through it (see
//! DESIGN.md, Sending files): a text or file still going when the app
//! closed comes back failed ("Not sent before the app closed"), never sent
//! by itself, and Retry keeps its timestamp; a failed one keeps its
//! reason; files wait in the data folder's own copy until sent or deleted;
//! thread replies go through the outbox and stay in their thread; slowmode's
//! countdown counts texts still going; and `send_outcome` says how one
//! ended, for a reply typed in a notification.

use guild_core::backend::*;
use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::INTERRUPTED;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-outbox-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// You (keeping your data in `dir`) and Ada in a plain group.
async fn pair(dir: &Path) -> (MockNetwork, MockBackend, Client, Client, GroupId) {
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let ada_b = net.account("Ada");
    let you = Client::start(Arc::new(you_b.clone()), opts(Some(dir))).await;
    let ada = Client::start(Arc::new(ada_b.clone()), opts(None)).await;
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap();
    until("Ada sees the group", || ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    until("we see the group", || you.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;
    (net, you_b, you, ada, g.id)
}

/// The app closes and opens again on the same data folder.
async fn restart(net: &MockNetwork, you_b: &MockBackend, you: Client, dir: &Path) -> Client {
    you.shutdown();
    Client::start(Arc::new(net.link_device(you_b)), opts(Some(dir))).await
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

/// The data folder's copies of files waiting to go.
fn copies(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir.join("outbox")) else { return vec![] };
    rd.flatten().flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten().map(|f| f.path())).collect()
}

#[tokio::test]
async fn a_text_still_going_comes_back_failed_and_retry_keeps_its_timestamp() {
    let dir = Dir::new("text");
    let (net, you_b, you, ada, g) = pair(&dir.0).await;
    let hi = ada.send_text(&g, "hi", None).await.unwrap();
    until("we have Ada's", || you.messages(&g, 50, None).iter().any(|m| m.sent_at == hi)).await;
    let r = MessageRef { group: g, author: ada.me(), sent_at: hi };

    // Still on its way (it would fail) when the app closes.
    net.trouble_sends(&you.me(), &[(Duration::from_millis(800), true)]);
    let text = format!("<@{}> see you **soon**", ada.me().0);
    let at = you.start_text(&g, &text, Some(&r)).await.unwrap();
    assert!(row(&you, &g, at).and_then(|m| m.sending).is_some_and(|s| !s.failed()));
    let you = restart(&net, &you_b, you, &dir.0).await;

    // Back, failed, as it was: text, mention, formatting, quote, timestamp.
    let m = row(&you, &g, at).expect("still there after the restart");
    let s = m.sending.clone().unwrap();
    assert!(s.failed());
    assert_eq!(s.error.as_deref(), Some(INTERRUPTED.text()));
    assert!(m.body.ends_with("see you soon"), "{}", m.body);
    assert!(m.source.contains("**soon**"), "{}", m.source);
    assert_eq!(m.quote.as_ref().map(|q| q.sent_at), Some(hi));
    assert_eq!(you.sending(&g).len(), 1);

    // Never sent again by itself: it may have gone before the app closed.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(failed(&you, &g, at));
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at), "nobody got it");

    // Retry: under the timestamp it had, so a copy that did go is the same message.
    you.retry_send(&g, at).unwrap();
    until("sent", || sent(&you, &g, at)).await;
    until("Ada gets it, under the first timestamp, as a reply that mentions her", || {
        ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.mentions_me && m.quote.as_ref().is_some_and(|q| q.sent_at == hi))
    })
    .await;

    // Sent, the store forgets it.
    let you = restart(&net, &you_b, you, &dir.0).await;
    assert!(you.sending(&g).is_empty());
    assert_eq!(you.messages(&g, 50, None).iter().filter(|m| m.is_me).count(), 1);
    you.shutdown();
}

#[tokio::test]
async fn a_failed_text_keeps_its_reason_across_a_restart() {
    let dir = Dir::new("failed");
    let (net, you_b, you, _ada, g) = pair(&dir.0).await;
    net.fail_sends(&you.me(), 1);
    let at = you.start_text(&g, "kept", None).await.unwrap();
    until("it fails", || failed(&you, &g, at)).await;
    let you = restart(&net, &you_b, you, &dir.0).await;
    let s = row(&you, &g, at).unwrap().sending.unwrap();
    assert!(s.error.as_deref().unwrap().contains("connection lost"), "a failure keeps its reason: {s:?}");
    let next = you.start_text(&g, "new", None).await.unwrap();
    assert!(next > at);
    until("the new one goes", || sent(&you, &g, next)).await;
    assert!(failed(&you, &g, at), "the kept one still waits for Retry");
    you.shutdown();
}

#[tokio::test]
async fn a_file_waits_in_the_data_folder_until_sent_or_deleted() {
    let dir = Dir::new("files");
    let picked = Dir::new("picked");
    let (net, you_b, you, ada, g) = pair(&dir.0).await;
    let file = picked.0.join("notes.txt");
    std::fs::write(&file, b"the plan, in full").unwrap();

    net.fail_uploads(1);
    let at = you.start_attachment(&g, file.to_str().unwrap(), "the plan").await.unwrap();
    until("it fails", || failed(&you, &g, at)).await;
    let kept = copies(&dir.0);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].file_name().unwrap(), "notes.txt", "under its own name, which recipients see");
    // The picker's temporary file goes away.
    std::fs::remove_file(&file).unwrap();

    let you = restart(&net, &you_b, you, &dir.0).await;
    let m = row(&you, &g, at).expect("back after the restart");
    let s = m.sending.clone().unwrap();
    assert!(s.failed() && s.error.as_deref().unwrap().contains("connection lost"), "{s:?}");
    assert_eq!(m.body, "the plan");
    assert_eq!(m.attachments[0].file_name.as_deref(), Some("notes.txt"));
    assert_eq!(you.attachment(&m.attachments[0].id).await.unwrap(), b"the plan, in full", "it shows from the copy");

    you.retry_send(&g, at).unwrap();
    until("sent", || sent(&you, &g, at)).await;
    let theirs = loop {
        if let Some(m) = ada.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at) {
            break m;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(ada.attachment(&theirs.attachments[0].id).await.unwrap(), b"the plan, in full");
    assert!(copies(&dir.0).is_empty(), "the copy goes once it's sent");

    // Deleted instead: the copy goes, and a restart brings nothing back.
    let other = picked.0.join("other.txt");
    std::fs::write(&other, b"never mind").unwrap();
    net.fail_uploads(1);
    let at = you.start_attachment(&g, other.to_str().unwrap(), "").await.unwrap();
    until("it fails", || failed(&you, &g, at)).await;
    assert_eq!(copies(&dir.0).len(), 1);
    you.discard_send(&g, at).unwrap();
    assert!(copies(&dir.0).is_empty(), "deleted with it");
    assert!(other.exists(), "the picked file is the user's own");
    let you = restart(&net, &you_b, you, &dir.0).await;
    assert!(you.sending(&g).is_empty());
    assert!(row(&you, &g, at).is_none());
    you.shutdown();
}

/// An iPhone may give the app's data another path when the app is updated:
/// a file waiting there still shows and goes, or is deleted, copy and all.
#[tokio::test]
async fn files_waiting_move_with_the_data_folder() {
    let root = Dir::new("moved");
    let (was, now) = (root.0.join("was"), root.0.join("now"));
    std::fs::create_dir_all(&was).unwrap();
    let (net, you_b, you, ada, g) = pair(&was).await;
    net.fail_uploads(2);
    let mut at = vec![];
    for name in ["goes.txt", "deleted.txt"] {
        let file = root.0.join(name);
        std::fs::write(&file, name).unwrap();
        at.push(you.start_attachment(&g, file.to_str().unwrap(), "").await.unwrap());
        until("it fails", || failed(&you, &g, at[at.len() - 1])).await;
        std::fs::remove_file(&file).unwrap();
    }
    assert_eq!(copies(&was).len(), 2);

    you.shutdown();
    std::fs::rename(&was, &now).unwrap();
    let you = Client::start(Arc::new(net.link_device(&you_b)), opts(Some(&now))).await;
    for t in &at {
        let m = row(&you, &g, *t).expect("back after the update");
        assert!(m.sending.as_ref().is_some_and(|s| s.failed() && !s.file_gone), "{:?}", m.sending);
    }

    you.retry_send(&g, at[0]).unwrap();
    until("sent", || sent(&you, &g, at[0])).await;
    until("Ada has it", || ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at[0])).await;
    let theirs = ada.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at[0]).unwrap();
    assert_eq!(ada.attachment(&theirs.attachments[0].id).await.unwrap(), b"goes.txt");
    you.discard_send(&g, at[1]).unwrap();
    assert!(copies(&now).is_empty(), "{:?}", copies(&now));
    you.shutdown();
}

#[tokio::test]
async fn the_debug_log_handed_over_goes_once_sent() {
    let dir = Dir::new("log");
    let (_net, _you_b, you, ada, _g) = pair(&dir.0).await;
    let log = dir.0.join("sigcord-debug.log");
    std::fs::write(&log, b"02:00 all quiet").unwrap();
    you.send_debug_log(&ada.me(), log.to_str().unwrap(), "sigcord debug log").await.unwrap();
    assert!(!log.exists(), "it was the outbox's");
    assert!(copies(&dir.0).is_empty());
    you.shutdown();
}

#[tokio::test]
async fn send_outcome_says_how_it_ended() {
    let dir = Dir::new("outcome");
    let (net, _you_b, you, _ada, g) = pair(&dir.0).await;
    net.trouble_sends(&you.me(), &[(Duration::from_millis(200), false), (Duration::ZERO, true)]);
    let at = you.start_text(&g, "on my way", None).await.unwrap();
    within("the outcome", you.send_outcome(&g, at)).await.unwrap();
    assert!(sent(&you, &g, at));
    let at = you.start_text(&g, "lost", None).await.unwrap();
    let e = within("the outcome", you.send_outcome(&g, at)).await.unwrap_err();
    assert!(e.to_string().contains("connection lost"), "{e}");
    assert!(failed(&you, &g, at), "it stays, to retry");
    you.shutdown();
}

/// A server with a text channel and a thread on the owner's message in it.
struct Threaded {
    net: MockNetwork,
    owner: Client,
    ada: Client,
    sid: ServerId,
    g: GroupId,
    thread: String,
}

async fn threaded() -> Threaded {
    let net = MockNetwork::new();
    let owner = Client::start(Arc::new(net.account("Owner")), opts(None)).await;
    let ada = Client::start(Arc::new(net.account("Ada")), opts(None)).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let g = owner.manifest(&sid).unwrap().channels[0].group.id;
    let root = owner.send_text(&g, "picnic saturday?", None).await.unwrap();
    let thread = owner.create_thread(&MessageRef { group: g, author: owner.me(), sent_at: root }, "Picnic").await.unwrap();
    until("Ada sees the thread", || ada.threads(&g).iter().any(|t| t.id == thread)).await;
    Threaded { net, owner, ada, sid, g, thread }
}

fn in_thread(c: &Client, sid: &ServerId, id: &str, sent_at: u64) -> Option<guild_core::views::MessageView> {
    c.thread_messages(sid, id).into_iter().find(|m| m.sent_at == sent_at)
}

#[tokio::test]
async fn thread_replies_go_through_the_outbox_and_stay_in_their_thread() {
    let w = threaded().await;
    let (owner, sid, g, id) = (&w.owner, &w.sid, w.g, w.thread.as_str());
    w.net.trouble_sends(&owner.me(), &[(Duration::from_millis(300), true)]);
    let at = owner.start_in_thread(sid, id, "count me in", None).await.unwrap();

    // At once, in the thread, faded; never in the channel.
    let m = in_thread(owner, sid, id, at).expect("in the thread at once");
    assert!(m.sending.as_ref().is_some_and(|s| !s.failed()));
    assert!(row(owner, &g, at).is_none(), "replies stay out of the channel");
    assert_eq!(owner.thread_messages(sid, id)[0].body, "picnic saturday?", "the root still comes first");

    until("it fails, in the thread", || in_thread(owner, sid, id, at).and_then(|m| m.sending).is_some_and(|s| s.failed())).await;
    assert!(row(owner, &g, at).is_none());
    owner.retry_send(&g, at).unwrap();
    until("sent", || in_thread(owner, sid, id, at).is_some_and(|m| m.sending.is_none())).await;
    until("Ada has it in the thread", || in_thread(&w.ada, sid, id, at).is_some_and(|m| m.body == "count me in")).await;

    // A reply to a reply in the thread stays in it too.
    let r = MessageRef { group: g, author: owner.me(), sent_at: at };
    w.net.fail_sends(&owner.me(), 1);
    let again = owner.start_in_thread(sid, id, "bringing cake", Some(&r)).await.unwrap();
    until("fails in the thread", || in_thread(owner, sid, id, again).and_then(|m| m.sending).is_some_and(|s| s.failed())).await;
    let t = owner.thread_messages(sid, id);
    assert_eq!(t.iter().map(|m| m.sent_at).collect::<Vec<_>>().last(), Some(&again), "in time order");
    owner.discard_send(&g, again).unwrap();
    assert!(in_thread(owner, sid, id, again).is_none());
}

/// A small picture to send, in a file of its own.
fn picture(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("sg-outbox-{name}-{}-{}.png", std::process::id(), now_ms()));
    std::fs::write(&f, guild_core::png::draw_emoji(32, 0x3366CC, guild_core::png::Face::Smile)).unwrap();
    f
}

/// A file from a thread's composer (pasted or picked) goes in the thread,
/// as its text replies do, caption and all; one in reply to a message in
/// the channel carries the quote, as Signal's apps send a picture in reply.
#[tokio::test]
async fn files_go_in_their_thread_and_in_reply() {
    let w = threaded().await;
    let (owner, ada, sid, g, id) = (&w.owner, &w.ada, &w.sid, w.g, w.thread.as_str());
    let pic = picture("thread");
    let at = owner.start_attachment_in_thread(sid, id, pic.to_str().unwrap(), "the hill", None).await.unwrap();
    let m = in_thread(owner, sid, id, at).expect("in the thread at once");
    assert!(m.sending.is_some());
    assert_eq!((m.body.as_str(), m.attachments.len()), ("the hill", 1));
    assert!(row(owner, &g, at).is_none(), "it stays out of the channel");
    until("Ada has it in the thread", || in_thread(ada, sid, id, at).is_some_and(|m| m.attachments.len() == 1 && m.body == "the hill")).await;
    assert!(row(ada, &g, at).is_none());

    // In reply to a message in the thread: still in it, quoting that one.
    let r = MessageRef { group: g, author: owner.me(), sent_at: at };
    let again = owner.start_attachment_in_thread(sid, id, pic.to_str().unwrap(), "", Some(&r)).await.unwrap();
    until("Ada has the second", || in_thread(ada, sid, id, again).is_some_and(|m| m.quote.as_ref().is_some_and(|q| q.sent_at == at))).await;

    // In the channel, in reply to Ada: one message, the picture quoting hers.
    let hers = ada.send_text(&g, "who's bringing the map?", None).await.unwrap();
    until("we have hers", || owner.messages(&g, 50, None).iter().any(|m| m.sent_at == hers)).await;
    let to = MessageRef { group: g, author: ada.me(), sent_at: hers };
    let reply = owner.start_attachment_reply(&g, pic.to_str().unwrap(), "this one", Some(&to)).await.unwrap();
    let mine = row(owner, &g, reply).expect("in the channel at once");
    assert_eq!(mine.quote.as_ref().map(|q| q.sent_at), Some(hers));
    until("Ada has the reply with its picture", || {
        ada.messages(&g, 50, None).iter().any(|m| m.sent_at == reply && m.attachments.len() == 1 && m.body == "this one" && m.quote.as_ref().is_some_and(|q| q.sent_at == hers))
    })
    .await;
    let _ = std::fs::remove_file(&pic);
}

#[tokio::test]
async fn a_file_reply_to_ours_still_going_is_refused() {
    let w = threaded().await;
    let (owner, g) = (&w.owner, w.g);
    w.net.trouble_sends(&owner.me(), &[(Duration::from_millis(400), false)]);
    let going = owner.start_text(&g, "on its way", None).await.unwrap();
    let pic = picture("refused");
    let r = MessageRef { group: g, author: owner.me(), sent_at: going };
    let e = owner.start_attachment_reply(&g, pic.to_str().unwrap(), "", Some(&r)).await.unwrap_err();
    assert!(e.to_string().contains("hasn't been sent yet"), "{e}");
    let _ = std::fs::remove_file(&pic);
}

#[tokio::test]
async fn forum_replies_go_through_the_outbox() {
    let w = threaded().await;
    let (owner, sid) = (&w.owner, &w.sid);
    let ch = owner.manifest(sid).unwrap().channels[0].clone();
    owner.edit_channel(sid, &ch.id, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    let post = owner.create_post(&w.g, "Stickers don't show", "a blank square on my phone", &[]).await.unwrap();
    w.net.fail_sends(&owner.me(), 1);
    let at = owner.start_in_thread(sid, &post, "update the app?", None).await.unwrap();
    until("it fails, in the post", || in_thread(owner, sid, &post, at).and_then(|m| m.sending).is_some_and(|s| s.failed())).await;
    owner.retry_send(&w.g, at).unwrap();
    until("Ada has it in the post", || in_thread(&w.ada, sid, &post, at).is_some_and(|m| m.body == "update the app?")).await;
}

#[tokio::test]
async fn the_slowmode_countdown_counts_texts_still_going() {
    let w = threaded().await;
    let (owner, ada, sid, g) = (&w.owner, &w.ada, &w.sid, w.g);
    let ch = owner.manifest(sid).unwrap().channels[0].clone();
    owner.edit_channel(sid, &ch.id, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
    let view = |c: &Client| c.channels(sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == ch.id.0).unwrap();
    until("Ada sees slowmode", || view(ada).slowmode == 30).await;
    assert_eq!(view(ada).slowmode_wait, 0);

    w.net.trouble_sends(&ada.me(), &[(Duration::from_millis(1500), false)]);
    let at = ada.start_text(&g, "first", None).await.unwrap();
    // Still on its way, not yet recorded as posted: the countdown runs already.
    assert!(row(ada, &g, at).and_then(|m| m.sending).is_some());
    let wait = view(ada).slowmode_wait;
    assert!((28..=30).contains(&wait), "{wait}");
    until("sent", || sent(ada, &g, at)).await;
    assert!(view(ada).slowmode_wait > 0);
    // Managers aren't held.
    assert_eq!(view(owner).slowmode_wait, 0);

    // A failed one doesn't hold the channel.
    let other = owner.create_channel(sid, "slow", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await.unwrap();
    owner.edit_channel(sid, &other, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
    let og = owner.manifest(sid).unwrap().channel(&other).unwrap().group.id;
    let slow = |c: &Client| c.channels(sid.as_str()).categories.iter().flat_map(|k| k.channels.clone()).find(|v| v.id == other.0);
    until("Ada can post there", || slow(ada).is_some_and(|v| v.can_send && v.slowmode == 30)).await;
    w.net.fail_sends(&ada.me(), 1);
    let lost = ada.start_text(&og, "lost", None).await.unwrap();
    until("it fails", || failed(ada, &og, lost)).await;
    assert_eq!(slow(ada).unwrap().slowmode_wait, 0);
}

/// Several files staged together (DESIGN.md, Sending files: Several files
/// at once): a message each, the caption and the reply on the first, in
/// the order staged; in a thread, every one in the thread. A refusal
/// queues none, so what waited can wait again whole (the computer's loop
/// had queued the first before the second was refused).
#[tokio::test]
async fn several_files_go_as_a_message_each() {
    let w = threaded().await;
    let (owner, ada, sid, g, id) = (&w.owner, &w.ada, &w.sid, w.g, w.thread.as_str());
    let pics: Vec<String> = (0..3).map(|i| picture(&format!("several{i}")).to_string_lossy().into_owned()).collect();
    let hers = ada.send_text(&g, "pictures from the hill?", None).await.unwrap();
    until("we have hers", || owner.messages(&g, 50, None).iter().any(|m| m.sent_at == hers)).await;
    let to = MessageRef { group: g, author: ada.me(), sent_at: hers };

    let at = owner.start_attachments(&g, &pics, "the hill", Some(&to)).await.unwrap();
    assert_eq!(at.len(), 3);
    assert!(at.windows(2).all(|p| p[0] < p[1]), "in the order staged: {at:?}");
    let rows: Vec<_> = at.iter().map(|t| row(owner, &g, *t).expect("each shows at once")).collect();
    assert_eq!(rows.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(), ["the hill", "", ""]);
    assert_eq!(rows.iter().map(|m| m.quote.as_ref().map(|q| q.sent_at)).collect::<Vec<_>>(), [Some(hers), None, None]);
    assert!(rows.iter().all(|m| m.attachments.len() == 1));
    until("Ada has all three", || at.iter().all(|t| ada.messages(&g, 50, None).iter().any(|m| m.sent_at == *t && m.attachments.len() == 1))).await;

    // In a thread: each in it, none in the channel.
    let tat = owner.start_attachments_in_thread(sid, id, &pics[..2], "from the top", None).await.unwrap();
    for t in &tat {
        assert!(in_thread(owner, sid, id, *t).is_some(), "in the thread");
        assert!(row(owner, &g, *t).is_none(), "not in the channel");
    }
    assert_eq!(in_thread(owner, sid, id, tat[0]).unwrap().body, "from the top");
    until("Ada has both in the thread", || tat.iter().all(|t| in_thread(ada, sid, id, *t).is_some_and(|m| m.attachments.len() == 1))).await;

    // Timed out, Ada's three are refused whole: none queued.
    let until_t = now_ms() + 60_000;
    owner.timeout_member(sid, &ada.me(), Some(until_t)).await.unwrap();
    until("Ada sees the timeout", || ada.channels(sid.as_str()).timed_out_until == Some(until_t)).await;
    assert!(matches!(ada.start_attachments(&g, &pics, "mine", None).await, Err(guild_core::ClientError::TimedOut { .. })));
    assert!(ada.sending(&g).is_empty(), "none of them queued");
    // Nothing, or more than ten, is refused.
    assert!(owner.start_attachments(&g, &[], "", None).await.is_err());
    let eleven = vec![pics[0].clone(); 11];
    assert!(owner.start_attachments(&g, &eleven, "", None).await.is_err());
    for p in &pics {
        let _ = std::fs::remove_file(p);
    }
}
