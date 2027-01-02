//! A new forum post goes through the outbox (see DESIGN.md, Sending
//! files): it and its thread show at once; the thread is made once the
//! post's message has gone, naming it; one that fails stays, across a
//! restart too, with Retry under the same timestamp and Delete, which
//! takes its thread with it. A media post goes the same way, its file
//! preparing and uploading in its tile. A post that went but whose thread
//! couldn't be made stays too: Retry makes the thread alone, Delete
//! deletes the message for everyone.

use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::engine::Change;
use guild_core::ids::*;
use guild_core::manifest::{OverrideTarget, Permissions};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::{no_thread, SendStage};
use guild_core::png::{draw_emoji, Face};
use guild_core::views::ThreadView;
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
        let d = std::env::temp_dir().join(format!("sg-posts-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A server whose #general is a forum (tags idea and bug), its owner
/// keeping data in `dir`, and Ada in it.
struct Forum {
    net: MockNetwork,
    owner_b: MockBackend,
    owner: Client,
    ada_b: MockBackend,
    ada: Client,
    sid: ServerId,
    ch: ChannelId,
    g: GroupId,
}

async fn forum(dir: &Path) -> Forum {
    forum_with(dir, None, false).await
}

/// [`forum`], with Ada keeping data in `ada_dir` too, and #general a
/// media channel if `media`.
async fn forum_with(dir: &Path, ada_dir: Option<&Path>, media: bool) -> Forum {
    let net = MockNetwork::new();
    let owner_b = net.account("Owner");
    let owner = Client::start(Arc::new(owner_b.clone()), opts(Some(dir))).await;
    let ada_b = net.account("Ada");
    let ada = Client::start(Arc::new(ada_b.clone()), opts(ada_dir)).await;
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    let ch = owner.manifest(&sid).unwrap().channels[0].clone();
    let tags = vec!["idea".to_string(), "bug".to_string()];
    let edit = ChannelEdit { forum: Some(true), media: media.then_some(true), tags: Some(tags), ..Default::default() };
    owner.edit_channel(&sid, &ch.id, edit).await.unwrap();
    until("Ada sees the forum", || ada.manifest(&sid).is_some_and(|m| m.channels.iter().any(|c| c.forum && c.media == media && c.tags.len() == 2))).await;
    Forum { net, owner_b, owner, ada_b, ada, sid, ch: ch.id, g: ch.group.id }
}

impl Forum {
    async fn restart(&mut self, dir: &Path) {
        self.owner.shutdown();
        self.owner = Client::start(Arc::new(self.net.link_device(&self.owner_b)), opts(Some(dir))).await;
    }

    async fn restart_ada(&mut self, dir: &Path) {
        self.ada.shutdown();
        self.ada = Client::start(Arc::new(self.net.link_device(&self.ada_b)), opts(Some(dir))).await;
    }

    /// Whether Ada may post in #general, as she sees it.
    fn ada_can_send(&self) -> bool {
        self.ada.channels(self.sid.as_str()).categories.iter().flat_map(|k| k.channels.iter()).any(|c| c.id == self.ch.0 && c.can_send)
    }

    /// Take Ada's send_messages in #general (or give it back), and wait
    /// until she sees it.
    async fn ada_may_send(&self, on: bool) {
        let deny = if on { Permissions::NONE } else { Permissions::SEND_MESSAGES };
        self.owner.set_channel_override(&self.sid, &self.ch, OverrideTarget::Member(self.ada.me()), Permissions::NONE, deny).await.unwrap();
        until("Ada sees her permission change", || self.ada_can_send() == on).await;
    }
}

/// A small picture to post, in `dir`.
fn picture(dir: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let bytes = draw_emoji(64, 0x3D5AFE, Face::Star);
    let path = dir.join(name);
    std::fs::write(&path, &bytes).unwrap();
    (path, bytes)
}

fn post(c: &Client, g: &GroupId, id: &str) -> Option<ThreadView> {
    c.threads(g).into_iter().find(|t| t.id == id)
}

fn failed(c: &Client, g: &GroupId, id: &str) -> bool {
    post(c, g, id).and_then(|t| t.sending).is_some_and(|s| s.failed())
}

#[tokio::test]
async fn a_new_post_shows_at_once_and_its_thread_comes_once_it_goes() {
    let dir = Dir::new("shows");
    let w = forum(&dir.0).await;
    let (owner, g, sid) = (&w.owner, w.g, &w.sid);
    w.net.trouble_sends(&owner.me(), &[(Duration::from_millis(800), false)]);
    let id = within("queued", owner.start_post(&g, "Dark mode", "please?", &["idea".into()])).await.unwrap();

    // There at once, as the thread it'll be: ours alone for now.
    let t = post(owner, &g, &id).expect("it shows at once");
    assert_eq!((t.name.as_str(), t.preview.as_str(), t.tags.as_slice()), ("Dark mode", "please?", &["idea".to_string()][..]));
    assert!(t.sending.as_ref().is_some_and(|s| !s.failed()), "{t:?}");
    assert!(!t.can_manage, "nothing to rename until it's made");
    let root = owner.thread_messages(sid, &id);
    assert_eq!(root.len(), 1, "opened: its message");
    assert_eq!(root[0].sent_at, t.root_sent_at);
    assert!(root[0].sending.is_some());
    assert!(!owner.manifest(sid).unwrap().threads.contains_key(&id), "no thread anyone else can see yet");
    let e = owner.start_in_thread(sid, &id, "me too", None).await.unwrap_err();
    assert!(e.to_string().contains("hasn't been sent yet"), "{e}");

    // Sent: the thread is made, under the same id, naming the message.
    until("sent, its thread made", || post(owner, &g, &id).is_some_and(|t| t.sending.is_none())).await;
    let made = owner.manifest(sid).unwrap().threads.get(&id).cloned().unwrap();
    assert_eq!((made.root_sent_at, made.root_author.clone()), (t.root_sent_at, owner.me()));
    assert!(owner.sending(&g).is_empty());
    assert_eq!(owner.threads(&g).iter().filter(|x| x.id == id).count(), 1, "once");
    until("Ada has the post and its thread", || {
        post(&w.ada, &g, &id).is_some_and(|x| x.root_sent_at == t.root_sent_at && x.tags == ["idea"] && x.preview == "please?")
    })
    .await;
    // Now replies go into it.
    let r = owner.start_in_thread(sid, &id, "me too", None).await.unwrap();
    until("Ada has the reply in the post", || w.ada.thread_messages(sid, &id).iter().any(|m| m.sent_at == r)).await;
}

#[tokio::test]
async fn a_failed_post_stays_across_a_restart_and_retry_keeps_its_timestamp() {
    let dir = Dir::new("retry");
    let mut w = forum(&dir.0).await;
    let g = w.g;
    w.net.fail_sends(&w.owner.me(), 1);
    let id = w.owner.start_post(&g, "Stickers don't show", "a blank square on my phone", &["bug".into()]).await.unwrap();
    until("it fails, and stays", || failed(&w.owner, &g, &id)).await;
    let at = post(&w.owner, &g, &id).unwrap().root_sent_at;
    let root = w.owner.thread_messages(&w.sid, &id);
    assert!(root[0].sending.as_ref().is_some_and(|s| s.failed() && s.error.as_deref().is_some_and(|e| e.contains("connection lost"))));

    w.restart(&dir.0).await;
    let t = post(&w.owner, &g, &id).expect("kept across the restart");
    assert!(t.sending.as_ref().is_some_and(|s| s.failed()));
    assert_eq!((t.root_sent_at, t.name.as_str(), t.tags.as_slice()), (at, "Stickers don't show", &["bug".to_string()][..]));

    w.owner.retry_send(&g, at).unwrap();
    until("sent, its thread made", || post(&w.owner, &g, &id).is_some_and(|t| t.sending.is_none() && t.root_sent_at == at)).await;
    until("Ada has it, under the first timestamp", || post(&w.ada, &g, &id).is_some_and(|t| t.root_sent_at == at)).await;
    assert!(w.ada.thread_messages(&w.sid, &id)[0].body.contains("a blank square"));
    w.restart(&dir.0).await;
    assert!(w.owner.sending(&g).is_empty(), "the store forgets it once sent");
    assert!(post(&w.owner, &g, &id).is_some_and(|t| t.sending.is_none()));
}

#[tokio::test]
async fn delete_takes_the_pending_thread_too() {
    let dir = Dir::new("delete");
    let mut w = forum(&dir.0).await;
    let g = w.g;
    w.net.fail_sends(&w.owner.me(), 1);
    let id = w.owner.start_post(&g, "Typo", "", &[]).await.unwrap();
    until("it fails", || failed(&w.owner, &g, &id)).await;
    let at = post(&w.owner, &g, &id).unwrap().root_sent_at;

    w.owner.discard_send(&g, at).unwrap();
    assert!(post(&w.owner, &g, &id).is_none(), "the thread went with it");
    assert!(w.owner.thread_messages(&w.sid, &id).is_empty());
    assert!(w.owner.sending(&g).is_empty());
    w.restart(&dir.0).await;
    assert!(post(&w.owner, &g, &id).is_none(), "and isn't kept");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(post(&w.ada, &g, &id).is_none());
    assert!(!w.ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at), "nobody got it");
}

/// What making its thread would refuse is refused at once, with nothing
/// queued.
#[tokio::test]
async fn a_post_is_refused_at_once() {
    let dir = Dir::new("refused");
    let w = forum(&dir.0).await;
    let g = w.g;
    assert!(w.owner.start_post(&g, "  ", "body", &[]).await.is_err(), "a title");
    let e = w.owner.start_post(&g, "Typo", "", &["nonsense".into()]).await.unwrap_err();
    assert!(e.to_string().contains("tags come from its forum"), "{e}");
    assert!(w.owner.sending(&g).is_empty());
    assert!(w.owner.threads(&g).is_empty());
}

/// A media post shows at once, its picture read from disk as its cover,
/// preparing and then uploading (in its tile and its open thread); once
/// it's up, its thread is made under the same id.
#[tokio::test]
async fn a_media_post_shows_at_once_uploads_and_then_its_thread_comes() {
    let dir = Dir::new("media");
    let files = Dir::new("media-files");
    let w = forum_with(&dir.0, None, true).await;
    let (owner, g, sid) = (&w.owner, w.g, &w.sid);
    let (png, bytes) = picture(&files.0, "owl.png");
    w.net.set_upload_delay(Duration::from_millis(600));
    let mut rx = owner.subscribe();
    let id = within("queued", owner.start_media_post(&g, "Owl", "first try", &["idea".into()], png.to_str().unwrap())).await.unwrap();

    let t = post(owner, &g, &id).expect("it shows at once");
    assert_eq!((t.name.as_str(), t.preview.as_str(), t.tags.as_slice()), ("Owl", "first try", &["idea".to_string()][..]));
    let s = t.sending.clone().expect("on its way");
    assert!(!s.failed() && s.stage <= SendStage::Uploading, "{s:?}");
    let cover = t.cover.clone().expect("its picture is the cover at once");
    assert!(cover.id.starts_with("sending:") && cover.content_type == "image/png", "{cover:?}");
    assert_eq!(owner.attachment(&cover.id).await.unwrap(), bytes, "read from our copy");
    let root = owner.thread_messages(sid, &id);
    assert_eq!(root.len(), 1);
    assert_eq!((root[0].sent_at, root[0].attachments.len()), (t.root_sent_at, 1));
    assert!(root[0].sending.is_some());

    // Its progress, in order, until the thread is made.
    let at = t.root_sent_at;
    let mut stages = vec![];
    let mut counted = false;
    while post(owner, &g, &id).is_some_and(|t| t.sending.is_some()) {
        match within("an upload step", rx.recv()).await {
            Ok(Change::Upload { group, sent_at, sending }) if group == g && sent_at == at => {
                counted |= sending.stage == SendStage::Uploading && sending.measured && sending.done < sending.total;
                stages.push(sending.stage);
            }
            _ => {}
        }
    }
    assert!(counted, "bytes counted as they went: {stages:?}");
    assert!(stages.windows(2).all(|p| p[0] <= p[1]), "in order: {stages:?}");

    let made = owner.manifest(sid).unwrap().threads.get(&id).cloned().expect("its thread, under the same id");
    assert_eq!((made.root_sent_at, made.tags.iter().cloned().collect::<Vec<_>>()), (at, vec!["idea".to_string()]));
    let t = post(owner, &g, &id).unwrap();
    assert!(t.cover.as_ref().is_some_and(|c| !c.id.starts_with("sending:")), "the uploaded file now");
    until("Ada has it, with its cover", || post(&w.ada, &g, &id).is_some_and(|t| t.root_sent_at == at && t.cover.is_some())).await;
}

/// A media post whose upload fails stays, with its picture, across a
/// restart (its file copied in, so the picked one may go); Retry sends it
/// under the same timestamp. Delete takes another, thread and all.
#[tokio::test]
async fn a_failed_media_post_stays_across_a_restart_to_retry_or_delete() {
    let dir = Dir::new("media-retry");
    let files = Dir::new("media-retry-files");
    let mut w = forum_with(&dir.0, None, true).await;
    let g = w.g;
    let (png, bytes) = picture(&files.0, "moon.png");
    w.net.fail_uploads(1);
    let id = w.owner.start_media_post(&g, "Moonrise", "", &["idea".into()], png.to_str().unwrap()).await.unwrap();
    until("it fails, and stays", || failed(&w.owner, &g, &id)).await;
    let t = post(&w.owner, &g, &id).unwrap();
    let s = t.sending.clone().unwrap();
    assert_eq!(s.label(), "Couldn't send");
    assert!(s.error.as_deref().is_some_and(|e| e.contains("upload stopped")), "{s:?}");
    let root = w.owner.thread_messages(&w.sid, &id);
    assert!(root[0].sending.as_ref().is_some_and(|s| s.failed()));
    // The picked file goes (a picker's temporary one): ours stays.
    std::fs::remove_file(&png).unwrap();

    w.restart(&dir.0).await;
    let t = post(&w.owner, &g, &id).expect("kept across the restart");
    assert!(t.sending.as_ref().is_some_and(|s| s.failed() && !s.file_gone), "{t:?}");
    assert_eq!(w.owner.attachment(&t.cover.clone().unwrap().id).await.unwrap(), bytes, "its picture, from our copy");
    let at = t.root_sent_at;
    w.owner.retry_send(&g, at).unwrap();
    until("sent, its thread made", || post(&w.owner, &g, &id).is_some_and(|t| t.sending.is_none() && t.root_sent_at == at)).await;
    until("Ada has it, under the first timestamp", || post(&w.ada, &g, &id).is_some_and(|t| t.root_sent_at == at && t.cover.is_some())).await;

    let (png, _) = picture(&files.0, "typo.png");
    w.net.fail_uploads(1);
    let other = w.owner.start_media_post(&g, "Typo", "", &[], png.to_str().unwrap()).await.unwrap();
    until("it fails", || failed(&w.owner, &g, &other)).await;
    let at = post(&w.owner, &g, &other).unwrap().root_sent_at;
    w.owner.discard_send(&g, at).unwrap();
    assert!(post(&w.owner, &g, &other).is_none(), "the thread went with it");
    w.restart(&dir.0).await;
    assert!(w.owner.sending(&g).is_empty(), "nothing kept");
    assert!(post(&w.owner, &g, &id).is_some_and(|t| t.sending.is_none()));
    assert!(post(&w.owner, &g, &other).is_none());
}

/// What a media post's message or thread would refuse is refused at once,
/// with nothing queued.
#[tokio::test]
async fn a_media_post_is_refused_at_once() {
    let dir = Dir::new("media-refused");
    let w = forum_with(&dir.0, None, true).await;
    let g = w.g;
    let (png, _) = picture(&dir.0, "owl.png");
    let notes = dir.0.join("notes.txt");
    std::fs::write(&notes, "not a picture").unwrap();
    assert!(w.owner.start_media_post(&g, " ", "", &[], png.to_str().unwrap()).await.is_err(), "a title");
    let e = w.owner.start_media_post(&g, "Notes", "", &[], notes.to_str().unwrap()).await.unwrap_err();
    assert!(e.to_string().contains("image or video"), "{e}");
    let e = w.owner.start_media_post(&g, "Owl", "", &["nonsense".into()], png.to_str().unwrap()).await.unwrap_err();
    assert!(e.to_string().contains("tags come from its forum"), "{e}");
    assert!(w.owner.start_post(&g, "Words only", "", &[]).await.is_err(), "a media channel's posts need media");
    assert!(w.owner.sending(&g).is_empty());
    assert!(w.owner.threads(&g).is_empty());
}

/// Ada's post goes, but by then she may no longer post in the forum, so
/// its thread can't be made. It stays, saying so, across a restart; Retry
/// makes the thread alone, never sending the message again.
#[tokio::test]
async fn a_post_whose_thread_cant_be_made_stays_to_make_it_again() {
    let dir = Dir::new("nothread");
    let ada_dir = Dir::new("nothread-ada");
    let mut w = forum_with(&dir.0, Some(&ada_dir.0), false).await;
    let g = w.g;
    // Slow enough for her permission to go while it's on its way.
    w.net.trouble_sends(&w.ada.me(), &[(Duration::from_secs(3), false)]);
    let id = w.ada.start_post(&g, "Dark mode", "please?", &["idea".into()]).await.unwrap();
    let at = post(&w.ada, &g, &id).unwrap().root_sent_at;
    w.ada_may_send(false).await;
    assert!(post(&w.ada, &g, &id).and_then(|t| t.sending).is_some_and(|s| !s.failed() && !s.posted), "still on its way");

    until("it went, but stays without its thread", || failed(&w.ada, &g, &id)).await;
    let s = post(&w.ada, &g, &id).unwrap().sending.unwrap();
    assert!(s.posted, "{s:?}");
    assert_eq!(s.label(), "Couldn't make the thread");
    let why = s.error.clone().unwrap();
    assert!(why.starts_with(&no_thread("")) && why.contains("the Send Messages permission"), "{why}");
    assert!(!w.ada.manifest(&w.sid).unwrap().threads.contains_key(&id));
    // The message itself went: the owner has it, and Ada's open post is it.
    until("the owner has the message", || w.owner.messages(&g, 50, None).iter().any(|m| m.sent_at == at && m.body.contains("please?"))).await;
    assert!(w.ada.thread_messages(&w.sid, &id)[0].sending.as_ref().is_some_and(|s| s.posted));
    let e = w.ada.send_outcome(&g, at).await.unwrap_err();
    assert!(e.to_string().contains(&no_thread("")), "{e}");

    w.restart_ada(&ada_dir.0).await;
    let s = post(&w.ada, &g, &id).expect("kept across the restart").sending.unwrap();
    assert!(s.failed() && s.posted && s.error.as_deref() == Some(why.as_str()), "{s:?}");

    // Retry while she still can't: the same, with the reason again.
    w.ada.retry_send(&g, at).unwrap();
    until("refused again", || failed(&w.ada, &g, &id)).await;
    assert!(post(&w.ada, &g, &id).unwrap().sending.unwrap().posted);

    // Allowed again, Retry makes the thread. A send now would fail: Retry
    // sends nothing, so it's still there for the next text.
    w.ada_may_send(true).await;
    w.net.fail_sends(&w.ada.me(), 1);
    w.ada.retry_send(&g, at).unwrap();
    until("its thread made", || post(&w.ada, &g, &id).is_some_and(|t| t.sending.is_none())).await;
    let made = w.ada.manifest(&w.sid).unwrap().threads.get(&id).cloned().unwrap();
    assert_eq!((made.root_sent_at, made.root_author.clone()), (at, w.ada.me()));
    until("the owner has the post", || post(&w.owner, &g, &id).is_some_and(|t| t.root_sent_at == at && t.tags == ["idea"])).await;
    assert_eq!(w.owner.thread_messages(&w.sid, &id).iter().filter(|m| m.sent_at == at).count(), 1, "once");
    let text = w.ada.start_post(&g, "Next", "", &[]).await.unwrap();
    until("the planned failure was left for it", || failed(&w.ada, &g, &text)).await;
    w.restart_ada(&ada_dir.0).await;
    assert!(post(&w.ada, &g, &id).is_some_and(|t| t.sending.is_none()), "the store forgot it once made");
}

/// Delete, for a post that went without its thread, deletes its message
/// for everyone; a media post goes the same way.
#[tokio::test]
async fn delete_takes_back_a_post_that_went_without_its_thread() {
    let dir = Dir::new("unpost");
    let ada_dir = Dir::new("unpost-ada");
    let mut w = forum_with(&dir.0, Some(&ada_dir.0), true).await;
    let g = w.g;
    let (png, _) = picture(&ada_dir.0, "owl.png");
    w.net.set_upload_delay(Duration::from_secs(3));
    let id = w.ada.start_media_post(&g, "Owl", "", &[], png.to_str().unwrap()).await.unwrap();
    let at = post(&w.ada, &g, &id).unwrap().root_sent_at;
    w.ada_may_send(false).await;
    until("it went, but stays without its thread", || post(&w.ada, &g, &id).and_then(|t| t.sending).is_some_and(|s| s.failed() && s.posted)).await;
    until("the owner has the message", || w.owner.messages(&g, 50, None).iter().any(|m| m.sent_at == at && !m.deleted)).await;
    w.restart_ada(&ada_dir.0).await;
    assert!(post(&w.ada, &g, &id).and_then(|t| t.sending).is_some_and(|s| s.posted), "kept across the restart");

    w.ada.discard_send(&g, at).unwrap();
    assert!(post(&w.ada, &g, &id).is_none(), "gone from the list at once");
    until("deleted for everyone", || !w.owner.messages(&g, 50, None).iter().any(|m| m.sent_at == at && !m.deleted)).await;
    until("the store forgets it", || w.ada.sending(&g).is_empty()).await;
    w.restart_ada(&ada_dir.0).await;
    assert!(w.ada.sending(&g).is_empty());
    assert!(post(&w.ada, &g, &id).is_none());
    assert!(!w.owner.manifest(&w.sid).unwrap().threads.contains_key(&id));
}
