//! The video of a shared post's card (docs/design/card-videos.md), the
//! whole way on the mock network: whoever shares the link fetches it once,
//! it follows the words as a message of its own, and every app plays it in
//! the card. The post is invented, and its site's answer is the one core's
//! own tests read.

use guild_core::auto_download::{Connection, Kind, SMALL_VIDEO};
use guild_core::backend::*;
use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::SendStage;
use guild_core::png::{draw_emoji, Face};
use guild_core::views::MessageView;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const LINK: &str = "https://fixupx.com/owl_county_parks/status/1000000000000000021";
const ASKED: &str = "https://api.fxtwitter.com/owl_county_parks/status/1000000000000000021";
const SAID: &[u8] = include_bytes!("../../../guild-core-signal/src/card_video/fx.json");
/// The best of its files that's no bigger than 720p, and the next.
const GOOD: &str = "https://video.twimg.com/amplify_video/21/vid/avc1/1280x720/good.mp4";
const MIDDLE: &str = "https://video.twimg.com/amplify_video/21/vid/avc1/640x360/middle.mp4";
const SMALL: &str = "https://video.twimg.com/amplify_video/21/vid/avc1/480x270/small.mp4";

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }
}

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), opts(None)).await
}

/// A small video, `n` telling one from another by its size: cleaning blanks
/// what no track of it uses.
fn mp4(n: usize) -> Vec<u8> {
    let bx = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"mdat", &vec![0; 5000 + n]), bx(b"moov", &bx(b"mvhd", &[0; 100]))].concat()
}

/// Ada and Bo in a group, and the post's site.
struct World {
    net: MockNetwork,
    ada_b: MockBackend,
    ada: Client,
    bo: Client,
    g: GroupId,
}

async fn world(dir: Option<&Path>) -> World {
    let net = MockNetwork::new();
    let (ada_b, bo_b) = (net.account("Ada"), net.account("Bo"));
    let ada = Client::start(Arc::new(ada_b.clone()), opts(dir)).await;
    let bo = client(&bo_b).await;
    let g = ada_b.create_group("Owls", "", &[bo.me()]).await.unwrap().id;
    for c in [&ada, &bo] {
        until("the group", || c.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Owls")).await;
    }
    net.set_http(ASKED, SAID.to_vec());
    net.set_http(GOOD, mp4(1));
    World { net, ada_b, ada, bo, g }
}

/// A chat's rows that aren't deleted.
fn rows(c: &Client, g: &GroupId) -> Vec<MessageView> {
    c.messages(g, 50, None).into_iter().filter(|m| !m.deleted).collect()
}

/// The video in the card of the message sent at `at`, once it's there.
fn video(c: &Client, g: &GroupId, at: u64) -> Option<MessageView> {
    c.messages(g, 50, None).into_iter().find(|m| m.sent_at == at)?.card_video.map(|v| *v)
}

fn sent(c: &Client, g: &GroupId, at: u64) -> bool {
    video(c, g, at).is_some_and(|v| v.sending.is_none())
}

fn of(c: &Client, at: u64, g: &GroupId) -> MessageRef {
    MessageRef { group: *g, author: c.me(), sent_at: at }
}

/// What the post's site, and where its files are, were asked.
fn asked(net: &MockNetwork) -> Vec<String> {
    net.http_log().into_iter().map(|u| u.split('?').next().unwrap().to_string()).filter(|u| u.contains("twi") || u.contains("x.com")).collect()
}

/// Long enough for anything that would still come.
async fn a_while() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

#[tokio::test]
async fn a_shared_posts_video_plays_in_everyones_card() {
    let w = world(None).await;
    let phone = client(&w.net.link_device(&w.ada_b)).await;
    until("the phone has the group", || phone.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Owls")).await;
    let at = w.ada.start_text(&w.g, &format!("look {LINK}"), None).await.unwrap();
    for c in [&w.ada, &phone, &w.bo] {
        until("the video is in the card", || sent(c, &w.g, at)).await;
        let all = c.messages(&w.g, 50, None);
        assert_eq!(all.len(), 1, "one row");
        let v = all[0].card_video.as_ref().unwrap();
        let f = &v.attachments[0];
        assert_eq!((f.content_type.as_str(), f.gif), ("video/mp4", false));
        assert!(f.file_name.as_deref().is_some_and(|n| n.starts_with("x-owl_county_parks-") && n.ends_with(".mp4")), "{f:?}");
        assert_eq!(c.attachment(&f.id).await.unwrap(), mp4(1));
    }
    let unread = w.bo.channels(guild_core::HOME).categories[0].channels.iter().find(|c| c.name == "Owls").unwrap().unread;
    assert_eq!(unread, 1, "one message to read");
    // Whoever reads it asks nobody, and whoever shares it asks once.
    assert_eq!(asked(&w.net), [ASKED, GOOD]);
    // To Signal's own apps it's a reply of hers, a video alone.
    let v = video(&w.bo, &w.g, at).unwrap();
    assert_eq!((v.sent_at, v.body.as_str(), v.quote.map(|q| q.sent_at)), (at + 1, "", Some(at)));
    // The next message keeps clear of it.
    let next = w.ada.start_text(&w.g, "hoot", None).await.unwrap();
    assert!(next > at + 1);
    until("both are there", || rows(&w.bo, &w.g).len() == 2).await;
}

/// The words are there first, whatever becomes of the video.
#[tokio::test]
async fn a_video_that_fails_says_so_in_the_card_and_goes_again() {
    let w = world(None).await;
    w.net.set_http(GOOD, b"<html>busy</html>".to_vec());
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("Bo has the words", || rows(&w.bo, &w.g).len() == 1).await;
    let state = || video(&w.ada, &w.g, at).and_then(|v| v.sending);
    until("it failed", || state().is_some_and(|s| s.failed())).await;
    let s = state().unwrap();
    assert_eq!((s.label().as_str(), s.error.as_deref()), ("Couldn't add the video", Some("its site didn't send it")));
    assert_eq!(rows(&w.ada, &w.g).len(), 1, "its state is the card's");
    assert_eq!(asked(&w.net), [ASKED, GOOD, MIDDLE, SMALL], "each file was tried");
    assert!(rows(&w.ada, &w.g)[0].sending.is_none(), "the words have gone");

    // The upload fails next, then it goes.
    w.net.set_http(MIDDLE, mp4(2));
    w.net.fail_uploads(1);
    w.ada.retry_send(&w.g, at + 1).unwrap();
    until("it failed again", || state().is_some_and(|s| s.failed() && s.error.as_deref() != Some("its site didn't send it"))).await;
    w.ada.retry_send(&w.g, at + 1).unwrap();
    until("Bo has it", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(w.bo.attachment(&video(&w.bo, &w.g, at).unwrap().attachments[0].id).await.unwrap(), mp4(2));
    assert_eq!(rows(&w.bo, &w.g).len(), 1);

    // Given up: the card stays as it was.
    w.net.set_http(MIDDLE, vec![]);
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("it failed", || video(&w.ada, &w.g, at).and_then(|v| v.sending).is_some_and(|s| s.failed())).await;
    w.ada.discard_send(&w.g, at + 1).unwrap();
    assert!(video(&w.ada, &w.g, at).is_none() && rows(&w.ada, &w.g).len() == 2);
}

/// Too big, it's the next smaller one; all of them, it's the still alone.
#[tokio::test]
async fn a_big_video_goes_smaller_or_not_at_all() {
    let w = world(None).await;
    let big = || [mp4(1), vec![0; guild_core::card_video::MAX_BYTES]].concat();
    w.net.set_http(GOOD, big());
    w.net.set_http(MIDDLE, mp4(3));
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("Bo has the smaller one", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(w.bo.attachment(&video(&w.bo, &w.g, at).unwrap().attachments[0].id).await.unwrap(), mp4(3));
    for url in [GOOD, MIDDLE, SMALL] {
        w.net.set_http(url, big());
    }
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("every size was tried", || asked(&w.net).last().is_some_and(|u| u == SMALL)).await;
    until("and it's let go", || w.ada.sending(&w.g).is_empty()).await;
    assert!(video(&w.ada, &w.g, at).is_none() && !rows(&w.ada, &w.g).last().unwrap().previews.is_empty());
}

/// It goes by what they let come by itself on the connection they're on, as
/// it costs them twice: a small file where videos don't, and none when
/// roaming, where not even the post's site is asked.
#[tokio::test]
async fn on_mobile_data_it_goes_small_and_not_at_all_when_roaming() {
    let w = world(None).await;
    w.net.set_http(GOOD, mp4(SMALL_VIDEO));
    w.net.set_http(MIDDLE, mp4(7));
    let share = || async { w.ada.start_text(&w.g, LINK, None).await.unwrap() };
    let size = |at: u64| video(&w.bo, &w.g, at).unwrap().attachments[0].size as usize;
    w.ada.set_connection(Connection::Mobile);
    let at = share().await;
    until("the small one", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(size(at), mp4(7).len());
    w.ada.set_auto_download(Connection::Mobile, Kind::Videos, true);
    let at = share().await;
    until("the good one: they chose so", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(size(at), mp4(SMALL_VIDEO).len());

    w.ada.set_connection(Connection::Roaming);
    let before = asked(&w.net);
    let at = share().await;
    until("the words", || rows(&w.bo, &w.g).len() == 3).await;
    a_while().await;
    assert_eq!(asked(&w.net), before, "nobody was asked");
    assert!(w.ada.sending(&w.g).is_empty() && video(&w.ada, &w.g, at).is_none());

    // One that failed goes small when they ask for it themselves.
    w.ada.set_connection(Connection::Wifi);
    for url in [GOOD, MIDDLE] {
        w.net.set_http(url, b"<html>busy</html>".to_vec());
    }
    let at = share().await;
    until("it failed", || video(&w.ada, &w.g, at).and_then(|v| v.sending).is_some_and(|s| s.failed())).await;
    w.net.set_http(GOOD, mp4(SMALL_VIDEO));
    w.net.set_http(MIDDLE, mp4(7));
    w.ada.set_connection(Connection::Roaming);
    w.ada.retry_send(&w.g, at + 1).unwrap();
    until("the small one", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(size(at), mp4(7).len());
}

/// Nobody is asked about a link to X itself, nor about one that came with
/// its card (link previews may be off); and a sensitive post has no video.
#[tokio::test]
async fn whom_it_asks_and_for_what() {
    let w = world(None).await;
    for text in ["https://x.com/owl_county_parks/status/1000000000000000021", "https://fixupx.com/owl_county_parks", "https://example.com/page"] {
        w.ada.start_text(&w.g, text, None).await.unwrap();
    }
    until("all there", || rows(&w.bo, &w.g).len() == 3).await;
    a_while().await;
    assert_eq!(asked(&w.net), [""; 0]);
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("its video", || sent(&w.bo, &w.g, at)).await;
    let before = asked(&w.net);
    let other = w.ada_b.create_group("Hides", "", &[w.bo.me()]).await.unwrap().id;
    until("Bo has the chat", || w.bo.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Hides")).await;
    w.bo.forward(&of(&w.ada, at, &w.g), &[other], "", "").await.unwrap();
    until("passed on", || !rows(&w.ada, &other).is_empty()).await;
    a_while().await;
    assert_eq!(asked(&w.net), before);
    let sensitive = String::from_utf8(SAID.to_vec()).unwrap().replace("\"possibly_sensitive\":false", "\"possibly_sensitive\":true");
    w.net.set_http(ASKED, sensitive.into_bytes());
    w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("asked", || asked(&w.net).len() == before.len() + 1).await;
    a_while().await;
    assert_eq!(asked(&w.net).len(), before.len() + 1);
    assert!(w.ada.sending(&w.g).is_empty());
}

/// A photo of hers is on its way: the video waits its turn. Then the words
/// are deleted, and nothing of it goes.
#[tokio::test]
async fn it_waits_for_her_own_files_and_goes_when_the_words_do() {
    let w = world(None).await;
    let file = std::env::temp_dir().join(format!("sg-card-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&file, draw_emoji(64, 0x8E6E53, Face::Eyes)).unwrap();
    w.net.set_upload_delay(Duration::from_secs(600));
    let photo = w.ada.start_attachment(&w.g, file.to_str().unwrap(), "").await.unwrap();
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    let state = |at: u64| video(&w.ada, &w.g, at).and_then(|v| v.sending);
    until("on its way", || state(at).is_some()).await;
    assert_eq!(state(at).unwrap().label(), "Adding the video…");
    until("Bo has the words already", || rows(&w.bo, &w.g).len() == 1).await;
    a_while().await;
    assert_eq!(asked(&w.net), [ASKED], "the photo is first");
    w.ada.delete_message(&w.g, at).await.unwrap();
    assert!(state(at).is_none() && w.ada.sending(&w.g).len() == 1);

    // With the photo out of the way, one that's uploading goes with its
    // words too.
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("waiting", || state(at).is_some()).await;
    w.ada.cancel_send(&w.g, photo).unwrap();
    until("uploading", || state(at).is_some_and(|s| s.stage == SendStage::Uploading)).await;
    w.ada.delete_message(&w.g, at).await.unwrap();
    assert!(w.ada.sending(&w.g).is_empty());
    until("Bo sees the words go", || rows(&w.bo, &w.g).is_empty()).await;
    a_while().await;
    assert_eq!(w.bo.messages(&w.g, 50, None).len(), 2, "two lines, for two messages");
    let _ = std::fs::remove_file(&file);
}

/// Deleted, by her or by an admin, or edited to another link, the message
/// takes its video along, and leaves one line at most.
#[tokio::test]
async fn the_video_goes_with_its_message() {
    let w = world(None).await;
    let post = || async {
        let at = w.ada.start_text(&w.g, &format!("look {LINK}"), None).await.unwrap();
        for c in [&w.ada, &w.bo] {
            until("the video", || sent(c, &w.g, at)).await;
        }
        at
    };
    let at = post().await;
    w.ada.edit_message(&w.g, at, &format!("look again {LINK}")).await.unwrap();
    until("edited", || rows(&w.bo, &w.g)[0].body.starts_with("look again")).await;
    a_while().await;
    assert!(sent(&w.bo, &w.g, at), "the same link, the same video");
    w.ada.edit_message(&w.g, at, "never mind").await.unwrap();
    until("edited", || rows(&w.bo, &w.g)[0].body == "never mind").await;
    a_while().await;
    assert_eq!(w.bo.messages(&w.g, 50, None).len(), 1, "no line for the video");

    let at = post().await;
    w.ada.delete_message(&w.g, at).await.unwrap();
    for c in [&w.ada, &w.bo] {
        until("one line for both", || c.messages(&w.g, 50, None).iter().filter(|m| m.deleted).count() == 1).await;
        a_while().await;
        assert_eq!(c.messages(&w.g, 50, None).len(), 2);
    }

    // Bo's, deleted by Ada, who made the group.
    let at = w.bo.start_text(&w.g, LINK, None).await.unwrap();
    until("Bo's video", || sent(&w.ada, &w.g, at)).await;
    w.ada.delete_for_everyone(&of(&w.bo, at, &w.g)).await.unwrap();
    for c in [&w.ada, &w.bo] {
        until("one more line", || c.messages(&w.g, 50, None).iter().filter(|m| m.deleted).count() == 2).await;
        a_while().await;
        assert_eq!(c.messages(&w.g, 50, None).len(), 3);
    }
}

/// The network hangs as a video goes, too late to stop it: its message is
/// deleted all the same, soon. If it gets through after all it's taken back,
/// if it's refused it's dropped, and if neither it isn't there after a
/// restart.
#[tokio::test]
async fn a_video_that_hangs_holds_no_delete_up() {
    let dir = Dir::new();
    let w = world(Some(&dir.0)).await;
    w.net.hang_files_sent();
    let mut shared = vec![];
    for _ in 0..3 {
        let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
        until("too late to stop", || video(&w.ada, &w.g, at).and_then(|v| v.sending).is_some_and(|s| s.stage == SendStage::Sending)).await;
        shared.push(at);
    }
    let (a, b, c) = (w.ada.delete_message(&w.g, shared[0]), w.ada.delete_message(&w.g, shared[1]), w.ada.delete_message(&w.g, shared[2]));
    let (a, b, c) = tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(a, b, c) }).await.expect("the video never ends");
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    until("Bo sees them go", || rows(&w.bo, &w.g).is_empty()).await;
    assert_eq!((w.ada.sending(&w.g).len(), rows(&w.ada, &w.g).len()), (3, 0), "none is through, and none shows");

    w.net.let_one_through();
    until("it's through, and taken back", || w.ada.sending(&w.g).len() == 2 && w.bo.messages(&w.g, 50, None).len() == 4 && rows(&w.bo, &w.g).is_empty()).await;
    w.net.demand_challenge(&w.ada.me());
    w.net.let_one_through();
    until("it's refused, and dropped", || w.ada.sending(&w.g).len() == 1).await;
    w.ada.shutdown();
    let ada = Client::start(Arc::new(w.net.link_device(&w.ada_b)), opts(Some(&dir.0))).await;
    assert!(ada.sending(&w.g).is_empty() && rows(&ada, &w.g).is_empty());
    ada.shutdown();
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-cardvideo-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The app closes with the video on its way: it's there after, to try
/// again or let go.
#[tokio::test]
async fn it_is_there_after_a_restart() {
    let dir = Dir::new();
    let w = world(Some(&dir.0)).await;
    w.net.set_upload_delay(Duration::from_secs(600));
    let at = w.ada.start_text(&w.g, LINK, None).await.unwrap();
    until("uploading", || video(&w.ada, &w.g, at).and_then(|v| v.sending).is_some_and(|s| s.stage == SendStage::Uploading)).await;
    w.ada.shutdown();
    w.net.set_upload_delay(Duration::ZERO);
    let ada = Client::start(Arc::new(w.net.link_device(&w.ada_b)), opts(Some(&dir.0))).await;
    let s = video(&ada, &w.g, at).and_then(|v| v.sending).expect("still in the card");
    assert_eq!((s.label().as_str(), s.failed()), ("Couldn't add the video", true));
    assert_eq!(rows(&ada, &w.g).len(), 1);
    ada.retry_send(&w.g, at + 1).unwrap();
    until("Bo has it", || sent(&w.bo, &w.g, at)).await;
    assert_eq!(asked(&w.net), [ASKED, GOOD], "it was fetched already");
    ada.shutdown();
}

/// Timed out while her video waits for a photo of hers, she sends neither.
#[tokio::test]
async fn nothing_more_from_her_once_she_may_not_post() {
    let net = MockNetwork::new();
    let (owner_b, ada_b) = (net.account("Owner"), net.account("Ada"));
    let (owner, ada) = (client(&owner_b).await, client(&ada_b).await);
    net.set_http(ASKED, SAID.to_vec());
    net.set_http(GOOD, mp4(1));
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada may post", || ada.channels(&sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.can_send)).await;
    let g = owner.manifest(&sid).unwrap().channels[0].group.id;
    let dir = Dir::new();
    let file = dir.0.join("owl.png");
    std::fs::write(&file, draw_emoji(64, 0x8E6E53, Face::Eyes)).unwrap();
    net.set_upload_delay(Duration::from_secs(600));
    let photo = ada.start_attachment(&g, file.to_str().unwrap(), "").await.unwrap();
    let at = ada.start_text(&g, LINK, None).await.unwrap();
    until("waiting", || video(&ada, &g, at).is_some_and(|v| v.sending.is_some())).await;
    until("the owner has the words", || rows(&owner, &g).len() == 1).await;

    owner.timeout_member(&sid, &ada.me(), Some(now_ms() + 3_600_000)).await.unwrap();
    until("she's timed out", || !ada.channels(&sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.can_send)).await;
    net.set_upload_delay(Duration::ZERO);
    ada.cancel_send(&g, photo).unwrap();
    until("given up", || video(&ada, &g, at).is_none()).await;
    a_while().await;
    assert_eq!(asked(&net), [ASKED], "its file isn't even fetched");
    assert!(ada.sending(&g).is_empty() && rows(&owner, &g)[0].card_video.is_none());
}

/// In a server: slowmode doesn't hold it up, a thread started from its
/// message doesn't count it, and a followed channel's copy comes alone.
#[tokio::test]
async fn in_a_servers_channels() {
    let net = MockNetwork::new();
    let (owner_b, ada_b) = (net.account("Owner"), net.account("Ada"));
    let (owner, ada) = (client(&owner_b).await, client(&ada_b).await);
    net.set_http(ASKED, SAID.to_vec());
    net.set_http(GOOD, mp4(1));
    let sid = owner.create_server("Night Owls", None).await.unwrap();
    owner.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada is in", || ada.manifest(&sid).is_some()).await;
    let cid = owner.manifest(&sid).unwrap().channels[0].id.clone();
    let g = owner.manifest(&sid).unwrap().channels[0].group.id;
    until("in the channel too", || net.group(&g).is_some_and(|i| i.members.contains(&ada.me()))).await;
    owner.edit_channel(&sid, &cid, ChannelEdit { slowmode: Some(600), ..Default::default() }).await.unwrap();
    until("slowmode", || ada.manifest(&sid).is_some_and(|m| m.channels[0].slowmode == 600)).await;
    until("Ada may post", || ada.channels(&sid.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.can_send)).await;

    let at = ada.start_text(&g, LINK, None).await.unwrap();
    until("the owner has the video", || sent(&owner, &g, at)).await;
    let root = of(&ada, at, &g);
    let t = owner.create_thread(&root, "Owls").await.unwrap();
    let thread = || owner.threads(&g).into_iter().find(|x| x.id == t);
    until("the thread", || thread().is_some()).await;
    assert_eq!(thread().unwrap().count, 0);
    let inside = owner.thread_messages(&sid, &t);
    assert!(inside.len() == 1 && inside[0].card_video.is_some());

    let news = owner.create_channel(&sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = owner.manifest(&sid).unwrap().channel(&news).unwrap().group.id;
    let place = ada.create_server("Ada's Place", None).await.unwrap();
    let here = ada.manifest(&place).unwrap().channels[0].clone();
    let (pg, pc) = (here.group.id, here.id);
    until("Ada can follow it", || !ada.follow_targets(&ng).is_empty()).await;
    ada.follow_into(&ng, &place, &pc).await.unwrap();
    let at = owner.start_text(&ng, LINK, None).await.unwrap();
    until("Ada has the video", || sent(&ada, &ng, at)).await;
    until("and the copy", || !rows(&ada, &pg).is_empty()).await;
    a_while().await;
    let copies = rows(&ada, &pg);
    assert!(copies.len() == 1 && copies[0].body == LINK && copies[0].attachments.is_empty(), "{copies:?}");
}
