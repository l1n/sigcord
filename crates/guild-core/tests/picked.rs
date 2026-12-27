//! The app's copies of what's picked, pasted or shared (client/picked.rs),
//! photos with where they were taken still in them: each goes with its
//! message, however it's sent, and none is left once that's sent or
//! deleted; a refusal leaves them to wait again; a person's own files are
//! never touched; and what earlier runs left is cleared at a start.

use guild_core::at_rest::Vault;
use guild_core::client::{ChannelEdit, Client, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::stories::{Draft, MY_STORY};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

const PLACE: &[u8] = b"+37.3349-122.0090/";

fn has(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// A phone's video, with a place in its notes.
fn video() -> Vec<u8> {
    let bx = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    let moov = bx(b"moov", &[bx(b"mvhd", &[0; 100]), bx(b"udta", &bx(b"\xA9xyz", PLACE))].concat());
    [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"mdat", &[7; 5000]), moov].concat()
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-picked-files-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    /// Where the app copies picked files, named as the phones' is.
    fn picks(&self) -> PathBuf {
        self.0.join("outgoing")
    }

    /// `b` picked as `name`: copied into a folder of its own, as the
    /// phones do.
    fn pick(&self, name: &str, b: &[u8]) -> String {
        let p = self.picks().join(uuid::Uuid::new_v4().to_string()).join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b).unwrap();
        p.to_string_lossy().into_owned()
    }

    /// What's left of them, folders too.
    fn left(&self) -> usize {
        std::fs::read_dir(self.picks()).map(|rd| rd.count()).unwrap_or(0)
    }

    /// What's in the data folder's outbox.
    fn kept(&self) -> usize {
        std::fs::read_dir(self.data().join("outbox")).map(|rd| rd.count()).unwrap_or(0)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct World {
    d: Dir,
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada: Client,
    sid: ServerId,
    g: GroupId,
}

async fn client(b: MockBackend, data_dir: Option<PathBuf>, vault: Vault) -> Client {
    let o = ClientOptions { data_dir, vault, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() };
    Client::start(Arc::new(b), o).await
}

async fn world(keeps: bool, vault: Vault) -> World {
    let (d, net) = (Dir::new(), MockNetwork::new());
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    for (b, n) in [(&you_b, "+15550100100"), (&ada_b, "+15550100101")] {
        net.set_number(b, n);
    }
    let you = client(you_b.clone(), keeps.then(|| d.data()), vault).await;
    you.picked_in(d.picks(), None);
    let ada = client(ada_b, None, Vault::plain()).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    let g = you.manifest(&sid).unwrap().channels[0].group.id;
    until("Ada is in", || ada.manifest(&sid).is_some() && ada.group_info(&g).is_some()).await;
    World { d, net, you_b, you, ada, sid, g }
}

impl World {
    /// Ours at `at` has gone, and nothing of its file is left behind.
    async fn gone(&self, g: &GroupId, at: u64, what: &str) {
        let threads = || self.you.manifest(&self.sid).map(|m| m.threads.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
        let sent = || {
            let mut all = self.you.messages(g, 100, None);
            all.extend(threads().iter().flat_map(|t| self.you.thread_messages(&self.sid, t)));
            all.iter().any(|m| m.sent_at == at && m.sending.is_none())
        };
        until(&format!("{what} is sent"), sent).await;
        until(&format!("{what}: the picked file is gone"), || self.d.left() == 0 && self.d.kept() == 0).await;
    }

    fn row(&self, at: u64) -> Option<guild_core::views::MessageView> {
        self.you.messages(&self.g, 50, None).into_iter().find(|m| m.sent_at == at)
    }

    fn failed(&self, at: u64) -> bool {
        self.row(at).and_then(|m| m.sending).is_some_and(|s| s.failed())
    }
}

/// With a data folder (plain and encrypted) and without.
#[tokio::test]
async fn a_picked_file_goes_with_its_message() {
    for (keeps, vault) in [(true, Vault::plain()), (true, Vault::made_up()), (false, Vault::plain())] {
        let w = world(keeps, vault).await;
        let (g, v) = (w.g, video());
        let png = guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes);
        let forum = w.you.create_channel(&w.sid, "roofs", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        w.you.edit_channel(&w.sid, &forum, ChannelEdit { forum: Some(true), media: Some(true), ..Default::default() }).await.unwrap();
        let fg = w.you.manifest(&w.sid).unwrap().channel(&forum).unwrap().group.id;

        let first = w.you.start_attachment(&g, &w.d.pick("clip.mp4", &v), "look").await.unwrap();
        w.gone(&g, first, "a video").await;
        let theirs = || w.ada.messages(&g, 50, None).into_iter().find(|m| m.sent_at == first);
        until("Ada has it", || theirs().is_some()).await;
        let got = w.ada.attachment(&theirs().unwrap().attachments[0].id).await.unwrap();
        assert!(got.len() > 5000 && !has(&got, PLACE), "whole, without its place");
        assert_eq!(w.you.attachment(&w.row(first).unwrap().attachments[0].id).await.unwrap(), got, "ours still shows it");

        let r = MessageRef { group: g, author: w.you.me(), sent_at: first };
        let at = w.you.start_attachment_reply(&g, &w.d.pick("owl.png", &png), "", Some(&r)).await.unwrap();
        w.gone(&g, at, "a reply").await;
        let at = w.you.send_attachment(&g, &w.d.pick("Minutes.txt", b"at the owls'"), "").await.unwrap();
        w.gone(&g, at, "one waited for").await;
        let at = w.you.start_recorded_voice(&g, &w.d.pick("voice-message.m4a", &v), None).await.unwrap();
        w.gone(&g, at, "a voice message").await;
        let at = w.you.start_view_once(&g, &w.d.pick("once.png", &png)).await.unwrap();
        w.gone(&g, at, "view-once").await;
        // Straight in the folder, as a pasted picture is.
        let pasted = w.d.picks().join("pasted-20261226-101500-001.png");
        std::fs::write(&pasted, &png).unwrap();
        let at = w.you.start_attachments(&g, &[w.d.pick("a.png", &png), pasted.to_string_lossy().into_owned()], "both", None).await.unwrap();
        for at in at {
            w.gone(&g, at, "several").await;
        }
        let t = w.you.create_thread(&r, "The video").await.unwrap();
        let at = w.you.start_attachment_in_thread(&w.sid, &t, &w.d.pick("b.png", &png), "", None).await.unwrap();
        w.gone(&g, at, "in a thread").await;
        let id = w.you.start_media_post(&fg, "Our roof", "", &[], &w.d.pick("roof.mp4", &v)).await.unwrap();
        let post = || w.you.threads(&fg).into_iter().find(|t| t.id == id && t.sending.is_none());
        until("the post is made", || post().is_some()).await;
        w.gone(&fg, post().unwrap().root_sent_at, "a media post").await;

        // A person's own file, beside the folder, stays where it is.
        let own = w.d.0.join("own.mp4");
        std::fs::write(&own, &v).unwrap();
        for path in [own.clone(), w.d.picks().join("..").join("own.mp4")] {
            let at = w.you.start_attachment(&g, path.to_str().unwrap(), "").await.unwrap();
            w.gone(&g, at, "the person's own").await;
            assert_eq!(std::fs::read(&own).unwrap(), v, "{path:?}");
        }
    }
}

/// Core refuses before it takes anything: the files wait above the
/// composer again, there to show and to send.
#[tokio::test]
async fn refused_it_waits_where_it_was() {
    let w = world(true, Vault::plain()).await;
    let (a, b) = (w.d.pick("clip.mp4", &video()), w.d.pick("notes.txt", b"hi"));
    // Age-restricted, and we haven't said we're old enough.
    let ch = w.you.manifest(&w.sid).unwrap().channels[0].id.clone();
    w.you.edit_channel(&w.sid, &ch, ChannelEdit { age_restricted: Some(true), ..Default::default() }).await.unwrap();
    assert!(w.you.start_attachment(&w.g, &a, "").await.is_err());
    assert!(w.you.start_attachments(&w.g, &[a.clone(), b.clone()], "", None).await.is_err());
    assert!(w.you.start_view_once(&w.g, &a).await.is_err());
    w.you.confirm_age();
    assert!(w.you.start_attachment_in_thread(&w.sid, "nothread", &a, "", None).await.is_err());
    assert!(w.you.start_media_post(&w.g, "", "", &[], &a).await.is_err(), "no title");
    assert!(w.you.start_view_once(&w.g, &b).await.is_err(), "not a photo or a video");
    assert_eq!(std::fs::read(&a).unwrap(), video());
    assert_eq!(std::fs::read(&b).unwrap(), b"hi");
    let at = w.you.start_attachments(&w.g, &[a, b], "", None).await.unwrap();
    for at in at {
        w.gone(&w.g, at, "sent after all").await;
    }
}

/// One that couldn't go has its file in the outbox alone, which shows it,
/// sends it on Retry, and goes on Delete.
#[tokio::test]
async fn failed_it_is_in_the_outbox_alone() {
    for vault in [Vault::plain(), Vault::made_up()] {
        let w = world(true, vault).await;
        w.net.fail_uploads(2);
        let mut at = vec![];
        for _ in 0..2 {
            at.push(w.you.start_attachment(&w.g, &w.d.pick("clip.mp4", &video()), "").await.unwrap());
        }
        until("both fail", || at.iter().all(|a| w.failed(*a))).await;
        assert_eq!((w.d.left(), w.d.kept()), (0, 2));
        let tile = w.row(at[0]).unwrap().attachments[0].clone();
        let shown = w.you.attachment(&tile.id).await.unwrap();
        assert!(shown.len() > 5000 && !has(&shown, PLACE), "it still shows, without its place");
        w.you.discard_send(&w.g, at[0]).unwrap();
        until("deleted, file and all", || w.d.kept() == 1).await;
        w.you.retry_send(&w.g, at[1]).unwrap();
        w.gone(&w.g, at[1], "tried again").await;
    }
}

/// A story isn't queued: its file goes once it's everywhere it was to go,
/// and stays for another try if it isn't.
#[tokio::test]
async fn a_story_takes_its_file_too() {
    let w = world(true, Vault::plain()).await;
    let v = video();
    let story = |path: String| Draft::File { path, caption: String::new() };
    let bad = w.d.pick("bad.mp4", &v[..v.len() - 9]);
    assert!(w.you.post_story(story(bad.clone()), &[MY_STORY.into()]).await.is_err());
    assert!(Path::new(&bad).exists(), "still in the story's composer");
    std::fs::remove_dir_all(Path::new(&bad).parent().unwrap()).unwrap();
    let to = [MY_STORY.to_string(), w.g.to_base64()];
    let at = w.you.post_story(story(w.d.pick("clip.mp4", &v)), &to).await.unwrap();
    assert_eq!((at.len(), w.d.left()), (2, 0));
    let own = w.d.0.join("own.mp4");
    std::fs::write(&own, &v).unwrap();
    w.you.post_story(story(own.to_string_lossy().into_owned()), &[MY_STORY.into()]).await.unwrap();
    assert!(own.exists(), "the person's own");
}

/// What versions before this left is cleared as the app opens; what a kept
/// message still sends from there, and a share just coming in, is not.
#[cfg(unix)]
#[tokio::test]
async fn left_from_before_is_cleared_at_a_start() {
    let w = world(true, Vault::plain()).await;
    let (v, d) = (video(), &w.d);
    // The outbox can't be written (a full disk): sent from where it is.
    std::fs::write(d.data().join("outbox"), b"in the way").unwrap();
    let needed = d.pick("needed.mp4", &v);
    w.net.fail_uploads(1);
    let at = w.you.start_attachment(&w.g, &needed, "").await.unwrap();
    until("it fails", || w.failed(at)).await;
    assert!(Path::new(&needed).exists());
    w.you.shutdown();

    let old = std::time::SystemTime::now() - Duration::from_secs(2 * 3600);
    let age = |p: &Path| std::fs::File::open(p).unwrap().set_modified(old).unwrap();
    let (left, coming) = (d.pick("left.mp4", &v), d.pick("coming.mp4", &v));
    for p in [&needed, &left] {
        age(Path::new(p));
        age(Path::new(p).parent().unwrap());
    }
    // Where the phones pasted pictures before, beside other things.
    let shared = d.0.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let (pasted, other) = (shared.join("pasted-1.png"), shared.join("owl.log"));
    for p in [&pasted, &other] {
        std::fs::write(p, b"x").unwrap();
        age(p);
    }

    let you = client(w.net.link_device(&w.you_b), Some(d.data()), Vault::plain()).await;
    you.picked_in(d.picks(), Some(shared));
    until("the old ones are gone", || !Path::new(&left).parent().unwrap().exists() && !pasted.exists()).await;
    assert!(other.exists(), "not a pasted picture");
    assert!(Path::new(&coming).exists(), "written just now");
    assert_eq!(std::fs::read(&needed).unwrap(), v, "a message waits to send it");
    you.retry_send(&w.g, at).unwrap();
    until("sent, and gone", || !Path::new(&needed).exists()).await;
    assert!(Path::new(&coming).exists());
}
