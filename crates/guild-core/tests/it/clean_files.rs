//! What people get is without the location, camera and dates in our files
//! (crate::clean_media; see DESIGN.md, Taking the location out of what we
//! send): every way a file goes, on the mock network, read as those it's
//! sent to have it. The mock refuses one that isn't clean, so other tests
//! that send files check it too.

use guild_core::at_rest::Vault;
use guild_core::backend::*;
use guild_core::client::{ChannelEdit, Client, ClientOptions, NewEmoji};
use guild_core::gifsearch::FoundGif;
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::stories::{Draft, StoryBody, MY_STORY};
use guild_core::views::MessageView;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const PLACE: &[u8] = b"+37.3349-122.0090/";

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

fn segment(mark: u8, data: &[u8]) -> Vec<u8> {
    [&[0xFF, mark][..], &(data.len() as u16 + 2).to_be_bytes(), data].concat()
}

/// A phone's photo, held upright: turned by its EXIF, with a place in
/// that, in XMP, and in what follows the picture.
fn photo() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    let px = image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8 * 6, y as u8 * 8, 90]));
    px.write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
    let b = b.into_inner();
    let exif = [&b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"[..], PLACE].concat();
    [&b[..2], &segment(0xE1, &exif), &segment(0xE1, &[&b"http://ns.adobe.com/xap/1.0/\0"[..], PLACE].concat()), &b[2..], PLACE].concat()
}

/// A phone's video, with a place in its notes.
fn video() -> Vec<u8> {
    let bx = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    let moov = bx(b"moov", &[bx(b"mvhd", &[0; 100]), bx(b"udta", &bx(b"\xA9xyz", PLACE))].concat());
    [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"mdat", &[7; 5000]), moov].concat()
}

/// A GIF with a place in a comment, before its last byte.
fn gif() -> Vec<u8> {
    let b = guild_core::demo::blinking_owl_gif();
    let (last, rest) = b.split_last().unwrap();
    [rest, b"!\xFE", &[PLACE.len() as u8], PLACE, b"\0", &[*last]].concat()
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-cleanfiles-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn file(&self, name: &str, b: &[u8]) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, b).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten().flat_map(|e| if e.path().is_dir() { files(&e.path()) } else { vec![e.path()] }).collect()
}

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    /// On an app that sends files as they are.
    ada_b: MockBackend,
    ada: Client,
    sid: ServerId,
    general: GroupId,
}

async fn client(b: &MockBackend, data_dir: Option<PathBuf>, vault: Vault) -> Client {
    let o = ClientOptions { data_dir, vault, admin_reconcile_delay: Duration::from_millis(50), crosspost_wait: Duration::from_millis(100), ..Default::default() };
    Client::start(Arc::new(b.clone()), o).await
}

async fn world(data_dir: Option<PathBuf>, vault: Vault) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada").sending_as_is());
    for (b, n) in [(&you_b, "+15550100100"), (&ada_b, "+15550100101")] {
        net.set_number(b, n);
    }
    let you = client(&you_b, data_dir, vault).await;
    let ada = client(&ada_b, None, Vault::plain()).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    until("Ada is in", || ada.manifest(&sid).is_some() && ada.group_info(&general).is_some()).await;
    World { net, you_b, you, ada_b, ada, sid, general }
}

impl World {
    /// `c`'s messages in `g`, those in the server's threads too.
    fn all(&self, c: &Client, g: &GroupId) -> Vec<MessageView> {
        let threads = c.manifest(&self.sid).map(|m| m.threads.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
        c.messages(g, 100, None).into_iter().chain(threads.iter().flat_map(|t| c.thread_messages(&self.sid, t))).collect()
    }

    /// What Ada has of our message at `at`, once she has it.
    async fn adas(&self, g: &GroupId, at: u64, what: &str) -> MessageView {
        let find = || self.all(&self.ada, g).into_iter().find(|m| m.sent_at == at);
        until(&format!("Ada has {what}"), || find().is_some()).await;
        find().unwrap()
    }

    /// Our message's file, as she gets it and as our own shows it.
    async fn went(&self, g: &GroupId, at: u64, what: &str) -> Vec<u8> {
        let m = self.adas(g, at, what).await;
        assert!(!m.attachments.is_empty(), "{what}: with a file");
        let a = &m.attachments[0];
        let got = self.ada.attachment(&a.id).await.unwrap();
        assert!(!has(&got, PLACE), "{what}: no place in what she gets");
        assert_eq!(a.size, got.len() as u64, "{what}: the size it says");
        let mine = || self.all(&self.you, g).into_iter().find(|m| m.sent_at == at && m.sending.is_none());
        until("ours is sent", || mine().is_some()).await;
        assert_eq!(self.you.attachment(&mine().unwrap().attachments[0].id).await.unwrap(), got, "{what}: ours shows the same");
        got
    }
}

fn turned(b: &[u8]) -> bool {
    has(b, b"\x01\x12\0\x03\0\0\0\x01\0\x06")
}

/// Every way to attach one, with a data folder (plain and encrypted) and
/// without: the outbox's copy is cleaned, or a passing one.
#[tokio::test]
async fn every_way_to_send_a_file() {
    for (keeps, vault) in [(true, Vault::plain()), (true, Vault::made_up()), (false, Vault::plain())] {
        let d = Dir::new();
        let w = world(keeps.then(|| d.data()), vault).await;
        let g = w.general;
        let forum = w.you.create_channel(&w.sid, "roofs", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        w.you.edit_channel(&w.sid, &forum, ChannelEdit { forum: Some(true), media: Some(true), ..Default::default() }).await.unwrap();
        let fg = w.you.manifest(&w.sid).unwrap().channel(&forum).unwrap().group.id;
        until("Ada is in the forum", || w.ada.group_info(&fg).is_some() && w.ada.manifest(&w.sid).unwrap().channel(&forum).is_some_and(|c| c.media)).await;
        let (p, v) = (d.file("IMG_0001.JPG", &photo()), d.file("clip.mp4", &video()));

        let first = w.you.start_attachment(&g, &p, "look").await.unwrap();
        let got = w.went(&g, first, "a photo").await;
        assert!(turned(&got), "it still stands upright");
        assert_eq!(image::load_from_memory(&got).unwrap(), image::load_from_memory(&photo()).unwrap());
        assert_eq!(w.adas(&g, first, "the photo").await.attachments[0].file_name, None, "a phone names them by when they were taken");
        let notes = w.you.start_attachment(&g, &d.file("Minutes.txt", b"at the owls'"), "").await.unwrap();
        assert_eq!(w.adas(&g, notes, "a document").await.attachments[0].file_name.as_deref(), Some("Minutes.txt"));

        let r = MessageRef { group: g, author: w.you.me(), sent_at: first };
        w.net.set_http("https://media.giphy.com/media/owl1/", gif());
        let found = FoundGif { id: "owl".into(), url: "https://media.giphy.com/media/owl1/200w.gif".into(), ..Default::default() };
        let saved = w.you.save_found_gif(&found).await.unwrap().id;
        for (what, at) in [
            ("a video", w.you.start_attachment(&g, &v, "").await.unwrap()),
            ("in reply", w.you.start_attachment_reply(&g, &p, "", Some(&r)).await.unwrap()),
            ("waited for", w.you.send_attachment(&g, &p, "").await.unwrap()),
            // (One just recorded goes with its message: a file each.)
            ("a voice message", w.you.start_recorded_voice(&g, &d.file("voice.mp4", &video()), None).await.unwrap()),
            ("a voice message in reply", w.you.start_recorded_voice(&g, &d.file("voice2.mp4", &video()), Some(&r)).await.unwrap()),
            ("a saved GIF in reply", w.you.start_gif_reply(&g, &saved, Some(&r)).await.unwrap()),
            ("a found GIF in reply", w.you.start_found_gif_reply(&g, &found, Some(&r)).await.unwrap()),
            ("a GIF", w.you.send_gif_file(&g, &v).await.unwrap()),
        ] {
            w.went(&g, at, what).await;
        }
        let t = w.you.create_thread(&r, "The photo").await.unwrap();
        until("Ada has the thread", || w.ada.manifest(&w.sid).is_some_and(|m| m.threads.contains_key(&t))).await;
        let at = w.you.start_attachment_in_thread(&w.sid, &t, &p, "", None).await.unwrap();
        w.went(&g, at, "in a thread").await;
        let id = w.you.start_media_post(&fg, "Our roof", "", &[], &p).await.unwrap();
        let post = || w.you.threads(&fg).into_iter().find(|t| t.id == id && t.sending.is_none());
        until("the post is made", || post().is_some()).await;
        w.went(&fg, post().unwrap().root_sent_at, "a media post").await;

        let at = w.you.start_view_once(&g, &p).await.unwrap();
        w.adas(&g, at, "view-once").await;
        let seen = w.ada.open_view_once(&MessageRef { group: g, author: w.you.me(), sent_at: at }).await.unwrap();
        assert!(!has(&seen.bytes, PLACE) && turned(&seen.bytes), "view-once");

        // Theirs as they were, and no copy left behind.
        assert!(std::fs::read(&p).unwrap() == photo() && std::fs::read(&v).unwrap() == video());
        until("nothing waits in the outbox", || files(&d.data().join("outbox")).is_empty() && files(&d.data().join("outgoing")).is_empty()).await;
    }
}

#[tokio::test]
async fn a_story() {
    let d = Dir::new();
    let w = world(Some(d.data()), Vault::plain()).await;
    for (name, b) in [("p.jpg", photo()), ("v.mp4", video())] {
        let p = d.file(name, &b);
        let at = w.you.post_story(Draft::File { path: p.clone(), caption: String::new() }, &[MY_STORY.into()]).await.unwrap()[0];
        let find = |c: &Client| {
            let v = c.stories();
            v.rows.iter().flat_map(|r| r.stories.iter()).chain(v.mine.iter()).find(|s| s.sent_at == at).cloned()
        };
        until("Ada has it", || find(&w.ada).is_some()).await;
        for c in [&w.ada, &w.you] {
            let StoryBody::File { attachment, .. } = find(c).unwrap().body else { panic!("a file") };
            assert!(!has(&c.attachment(&attachment.id).await.unwrap(), PLACE), "{name}");
        }
        assert_eq!(std::fs::read(&p).unwrap(), b, "theirs is as it was");
    }
    assert!(files(&d.data().join("outgoing")).is_empty());
}

/// Ada's app left the place in hers: it stops with us.
#[tokio::test]
async fn forwarding_and_following() {
    let d = Dir::new();
    let w = world(Some(d.data()), Vault::plain()).await;
    let g = w.general;
    let news = w.you.create_channel(&w.sid, "news", None, ChannelKind::Announcement, Visibility::Everyone).await.unwrap();
    let ng = w.you.manifest(&w.sid).unwrap().channel(&news).unwrap().group.id;
    let theirs = w.ada_b.send(&g, OutgoingMessage { attachments: vec![d.file("a.jpg", &photo()), d.file("b.mp4", &video())], ..Default::default() }).await.unwrap();
    let r = MessageRef { group: g, author: w.ada.me(), sent_at: theirs };
    let ours = |g: GroupId, at: u64| w.you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at);
    until("we have Ada's", || ours(g, theirs).is_some()).await;
    assert!(has(&w.you.attachment(&ours(g, theirs).unwrap().attachments[0].id).await.unwrap(), PLACE), "hers has it");
    let friends = w.you_b.create_group("Friends", "", &[w.ada.me()]).await.unwrap().id;
    until("we see Friends", || w.you.group_info(&friends).is_some()).await;
    w.you.forward(&r, &[friends], "", "").await.unwrap();
    let copy = || w.ada.messages(&friends, 10, None).into_iter().find(|m| m.attachments.len() == 2);
    until("it's forwarded", || copy().is_some()).await;
    for a in copy().unwrap().attachments {
        assert!(!has(&w.ada.attachment(&a.id).await.unwrap(), PLACE), "forwarded");
        assert_eq!(a.file_name, None, "nor a name for it");
    }

    // An announcement passed on into another server.
    let place = w.you.create_server("Our Place", None).await.unwrap();
    w.you.invite(&place, &w.ada.me(), true).await.unwrap();
    let c = w.you.manifest(&place).unwrap().channels[0].clone();
    until("Ada is in both", || w.ada.group_info(&c.group.id).is_some() && w.ada.group_info(&ng).is_some()).await;
    until("we can follow", || !w.you.follow_targets(&ng).is_empty()).await;
    w.you.follow_into(&ng, &place, &c.id).await.unwrap();
    w.you.start_attachment(&ng, &d.file("n.jpg", &photo()), "news").await.unwrap();
    let copy = || w.ada.messages(&c.group.id, 10, None).into_iter().find(|m| !m.attachments.is_empty());
    until("it's passed on", || copy().is_some()).await;
    let a = copy().unwrap().attachments[0].clone();
    assert!(!has(&w.ada.attachment(&a.id).await.unwrap(), PLACE), "passed on");
    assert_eq!((a.file_name, a.content_type.as_str()), (None, "image/jpeg"), "still known as a photo");
}

/// One queued by a version that left the place in: its copy waits in the
/// outbox as it was, and Retry cleans it.
#[tokio::test]
async fn one_queued_by_an_older_version() {
    let d = Dir::new();
    let w = world(Some(d.data()), Vault::plain()).await;
    let g = w.general;
    w.net.fail_uploads(1);
    let at = w.you.start_attachment(&g, &d.file("a.jpg", &photo()), "").await.unwrap();
    let failed = |c: &Client| c.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.sending).is_some_and(|s| s.failed());
    until("it fails", || failed(&w.you)).await;
    let waiting = files(&d.data().join("outbox"));
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert!(!has(&std::fs::read(&waiting[0]).unwrap(), PLACE));
    std::fs::write(&waiting[0], photo()).unwrap();
    w.you.shutdown();
    let you = client(&w.net.link_device(&w.you_b), Some(d.data()), Vault::plain()).await;
    assert!(failed(&you));
    you.retry_send(&g, at).unwrap();
    let w = World { you, ..w };
    w.went(&g, at, "tried again").await;
}

/// One we can't follow doesn't go, and says why; the next one does.
#[tokio::test]
async fn a_damaged_one_does_not_go() {
    let d = Dir::new();
    let w = world(Some(d.data()), Vault::plain()).await;
    let g = w.general;
    let whole = video();
    let bad = d.file("bad.mp4", &whole[..whole.len() - 9]);
    let at = w.you.start_attachment(&g, &bad, "").await.unwrap();
    let row = |at: u64| w.you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).and_then(|m| m.sending);
    until("it fails", || row(at).is_some_and(|s| s.failed())).await;
    let s = row(at).unwrap();
    assert!(s.file_gone && s.error.as_deref() == Some(guild_core::clean_media::DAMAGED.text()), "only Delete is offered: {s:?}");
    assert!(w.you.retry_send(&g, at).is_err_and(|e| e.to_string().contains(guild_core::clean_media::DAMAGED.text())));
    let next = w.you.start_attachment(&g, &d.file("good.mp4", &whole), "").await.unwrap();
    w.went(&g, next, "the next").await;
    assert!(!w.ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at));
    assert!(w.you.post_story(Draft::File { path: bad, caption: String::new() }, &[MY_STORY.into()]).await.is_err_and(|e| e.to_string().contains("damaged")));
}

/// Custom emoji go up as stickers do.
#[tokio::test]
async fn emoji() {
    let w = world(None, Vault::plain()).await;
    let png = guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes);
    let mut told = png[..33].to_vec();
    let text = [&b"Comment\0"[..], PLACE].concat();
    // Its checksum isn't looked at: it goes.
    told.extend([&(text.len() as u32).to_be_bytes()[..], b"tEXt", &text, &[0; 4]].concat());
    told.extend(&png[33..]);
    w.you.upload_emoji(&w.sid, vec![NewEmoji { name: "owl".into(), image: told, fallback: "🦉".into() }]).await.unwrap();
    let pack = w.you.manifest(&w.sid).unwrap().emoji[0].pack.clone();
    assert_eq!(w.ada_b.sticker_image(&pack, 0).await.unwrap(), png);
}

/// The mock's own check: a file that came some way that forgets is refused.
#[tokio::test]
async fn the_mock_refuses_one_that_is_not_clean() {
    let d = Dir::new();
    let w = world(None, Vault::plain()).await;
    let files = vec![d.file("a.jpg", &photo())];
    let e = w.you_b.send(&w.general, OutgoingMessage { attachments: files, ..Default::default() }).await.unwrap_err();
    assert!(e.to_string().contains("location"), "{e}");
}
