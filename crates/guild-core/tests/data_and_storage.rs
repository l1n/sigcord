//! Data and storage on the mock network (docs/design/storage-and-downloads.md):
//! which files come by themselves, what the storage page finds and
//! deletes, the chat limits, and the size our photos go at.

use guild_core::auto_download::{Connection, Kind};
use guild_core::client::data_settings::Elsewhere;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::ids::*;
use guild_core::keep_messages::{Keep, Limits};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::photo_quality::Quality;
use guild_core::scheduled::Draft;
use guild_core::storage_use::Which;
use guild_core::views::MessageView;
use guild_core::Change;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-data-storage-{}", uuid::Uuid::new_v4().simple()));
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

struct World {
    d: Dir,
    net: MockNetwork,
    you_b: MockBackend,
    you: Client,
    ada: Client,
    sid: ServerId,
    general: GroupId,
}

async fn client(b: &MockBackend, data_dir: Option<PathBuf>) -> Client {
    let o = ClientOptions { data_dir, save_interval: Duration::from_millis(50), ..Default::default() };
    Client::start(Arc::new(b.clone()), o).await
}

async fn world() -> World {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada").sending_as_is());
    let you = client(&you_b, Some(d.data())).await;
    let ada = client(&ada_b, None).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    until("Ada is in", || ada.manifest(&sid).is_some() && ada.group_info(&general).is_some()).await;
    World { d, net, you_b, you, ada, sid, general }
}

/// `c`'s message with a file at `at`, once it's there and sent.
async fn with_file(c: &Client, g: &GroupId, at: u64) -> MessageView {
    let find = || c.messages(g, 100, None).into_iter().find(|m| m.sent_at == at && m.sending.is_none() && !m.attachments.is_empty());
    until("the message", || find().is_some()).await;
    find().unwrap()
}

fn waits<T: std::fmt::Debug>(r: Result<T, ClientError>) {
    let e = r.unwrap_err();
    assert!(matches!(e, ClientError::NotDownloaded) && e.code() == Some("not_downloaded"), "{e:?}");
}

#[tokio::test]
async fn a_file_comes_by_itself_only_where_its_chosen() {
    let w = world().await;
    let (you, g) = (&w.you, Some(&w.general));
    let send = |name: &str, n: usize| {
        let (p, w) = (w.d.file(name, &vec![7; n]), &w);
        async move { w.ada.send_attachment(&w.general, &p, "").await.unwrap() }
    };
    let photo = with_file(you, &w.general, send("owl.png", 5_000).await).await.attachments[0].clone();
    let clip = with_file(you, &w.general, send("clip.mp4", 6_000).await).await.attachments[0].clone();
    let notes = with_file(you, &w.general, send("notes.pdf", 7_000).await).await.attachments[0].clone();

    // Mobile data: a photo comes, a video waits.
    let mut heard = you.subscribe();
    you.set_connection(Connection::Mobile);
    within("word of it", async { while !matches!(heard.recv().await, Ok(Change::Downloads)) {} }).await;
    waits(you.play_file_by_itself(&clip, g).await);
    waits(you.fetch_ahead(&notes, g).await);
    assert!(!you.is_here(&notes.id) && w.net.fetch_log().iter().all(|(_, id)| *id != clip.id && *id != notes.id), "nothing was asked for");
    assert_eq!(you.attachment_by_itself(&photo, g).await.unwrap().len(), 5_000);

    // Asked for it's fetched, and shows from then on, whatever's chosen.
    you.set_connection(Connection::Roaming);
    waits(you.attachment_by_itself(&notes, g).await);
    assert_eq!(you.attachment(&notes.id).await.unwrap().len(), 7_000);
    you.fetch_ahead(&notes, g).await.unwrap();
    assert_eq!(you.attachment_by_itself(&photo, g).await.unwrap().len(), 5_000);

    you.set_auto_download(Connection::Roaming, Kind::Videos, true);
    assert_eq!(std::fs::read(you.play_file_by_itself(&clip, g).await.unwrap()).unwrap().len(), 6_000);

    // Kept with the rest of the settings.
    you.shutdown();
    let you = client(&w.net.link_device(&w.you_b), Some(w.d.data())).await;
    assert!(you.data_settings().auto_download.on(Connection::Roaming).contains(&Kind::Videos));
}

/// Nothing comes from someone we haven't accepted, till we do.
#[tokio::test]
async fn a_message_requests_files_wait() {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, eve_b) = (net.account("You"), net.stranger("Eve"));
    let (you, eve) = (client(&you_b, None).await, client(&eve_b, None).await);
    let at = eve.send_attachment(&dm_group(&you.me()).unwrap(), &d.file("hello.png", &[7; 900]), "").await.unwrap();
    let chat = dm_group(&eve.me()).unwrap();
    let a = with_file(&you, &chat, at).await.attachments[0].clone();
    waits(you.attachment_by_itself(&a, Some(&chat)).await);
    assert!(net.fetch_log().is_empty());
    you.answer_request(&chat, guild_core::backend::RequestAnswer::Accept).await.unwrap();
    assert_eq!(you.attachment_by_itself(&a, Some(&chat)).await.unwrap().len(), 900);
}

#[tokio::test]
async fn the_storage_page_finds_and_deletes() {
    let w = world().await;
    let you = &w.you;
    let photo = with_file(you, &w.general, w.ada.send_attachment(&w.general, &w.d.file("owl.png", &[7; 50_000]), "").await.unwrap()).await;
    let ours = with_file(you, &w.general, you.start_attachment(&w.general, &w.d.file("roof.pdf", &[8; 80_000]), "").await.unwrap()).await;
    let clip = with_file(you, &w.general, w.ada.send_attachment(&w.general, &w.d.file("hoots.mp4", &[9; 20_000]), "").await.unwrap()).await;
    for m in [&photo, &clip] {
        you.attachment(&m.attachments[0].id).await.unwrap();
    }
    std::fs::create_dir_all(w.d.0.join("tiles/3")).unwrap();
    w.d.file("tiles/3/1.png", &[1; 4_000]);
    let elsewhere = Elsewhere { maps: Some(w.d.0.join("tiles")), other: vec![w.d.0.join("nothing-here")] };
    let page = |c: &Client| c.storage_use(&elsewhere).unwrap();
    let kind = |c: &Client, label: &str| page(c).kinds.iter().find(|k| k.label == label).map_or(0, |k| k.bytes);
    assert_eq!((kind(you, "Photos"), kind(you, "Files"), kind(you, "Videos"), kind(you, "Maps")), (50_000, 80_000, 20_000, 4_000));
    let u = page(you);
    assert_eq!(u.bytes, u.kinds.iter().map(|k| k.bytes).sum::<u64>());
    assert!(u.kinds.iter().any(|k| k.label == "Messages") && (u.kinds.iter().map(|k| k.share).sum::<f64>() - 1.0).abs() < 1e-9);
    assert_eq!(u.chats.len(), 1);
    assert_eq!((u.chats[0].title.as_str(), u.chats[0].files.as_str(), u.chats[0].bytes), ("#general · Night Owls", "3 files", 150_000));

    let all = Which::default();
    let list = you.storage_files(&all, 0);
    assert_eq!(list.items.iter().map(|i| (i.name.as_str(), i.from.as_str())).collect::<Vec<_>>(), [("roof.pdf", "You in #general · Night Owls"), ("owl.png", "Ada in #general · Night Owls"), ("hoots.mp4", "Ada in #general · Night Owls")]);
    assert_eq!((list.line.starts_with("3 files"), list.next), (true, None));

    let at = &list.items[1];
    assert_eq!((at.server.as_ref(), at.thread.as_ref(), at.sent_at), (Some(&w.sid.0), None, photo.sent_at));

    // One, then a kind: nothing else goes, nor any message.
    let one = Which { ids: Some(vec![photo.attachments[0].id.clone()]), ..Default::default() };
    let q = you.delete_files_ask(&one).unwrap();
    assert!(q.danger && q.title == "Delete this file?" && q.body.contains("this device only") && q.body.contains("again until"), "{}", q.body);
    you.delete_files(&one).unwrap();
    assert!(!you.is_here(&photo.attachments[0].id) && you.is_here(&clip.attachments[0].id));
    assert_eq!(you.storage_files(&all, 0).items.len(), 2, "the open list too");
    assert!(you.delete_files_ask(&one).is_none());
    let played = you.play_file(&clip.attachments[0]).await.unwrap();
    you.delete_files(&Which { kind: Some(Kind::Videos), ..Default::default() }).unwrap();
    assert!(!played.exists(), "the player's copy too");
    assert_eq!((kind(you, "Photos"), kind(you, "Files"), kind(you, "Videos")), (0, 80_000, 0));
    assert_eq!(you.messages(&w.general, 9, None).iter().filter(|m| !m.attachments.is_empty()).count(), 3);
    assert_eq!(w.ada.attachment(&ours.attachments[0].id).await.unwrap().len(), 80_000, "everyone else keeps theirs");

    // It doesn't come back by itself, but does when it's asked for.
    waits(you.attachment_by_itself(&photo.attachments[0], Some(&w.general)).await);
    you.shutdown();
    let you = client(&w.net.link_device(&w.you_b), Some(w.d.data())).await;
    waits(you.attachment_by_itself(&photo.attachments[0], Some(&w.general)).await);
    assert_eq!(you.attachment(&photo.attachments[0].id).await.unwrap().len(), 50_000);
    you.attachment_by_itself(&photo.attachments[0], Some(&w.general)).await.unwrap();
    // One Signal has let go of doesn't come again.
    w.net.forget_attachment(&clip.attachments[0].id);
    assert!(you.attachment(&clip.attachments[0].id).await.is_err());
}

/// A file waiting to be sent, or for its time, is no cache: the page counts
/// it, and never offers it.
#[tokio::test]
async fn whats_still_to_be_sent_isnt_offered() {
    let w = world().await;
    let you = &w.you;
    let due = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 + 3_600_000;
    you.schedule(&w.general, Draft { files: vec![w.d.file("later.pdf", &[5; 30_000])], ..Default::default() }, due).await.unwrap();
    w.net.fail_uploads(u32::MAX);
    let at = you.start_attachment(&w.general, &w.d.file("now.pdf", &[6; 40_000]), "").await.unwrap();
    until("it failed", || you.messages(&w.general, 9, None).iter().any(|m| m.sent_at == at && m.sending.as_ref().is_some_and(|s| s.error.is_some()))).await;
    let u = you.storage_use(&Elsewhere::default()).unwrap();
    assert!(u.kinds.iter().any(|k| k.label == "Other" && !k.opens && k.bytes >= 70_000), "{u:?}");
    assert!(you.storage_files(&Which::default(), 0).items.is_empty() && you.delete_files_ask(&Which::default()).is_none());
    you.delete_files(&Which::default()).unwrap();
    assert_eq!(you.scheduled(Some(&w.general), None).items.len(), 1);
}

#[tokio::test]
async fn a_chat_is_cut_to_its_limit() {
    let w = world().await;
    let you = &w.you;
    let old = with_file(you, &w.general, w.ada.send_attachment(&w.general, &w.d.file("old.png", &[7; 9_000]), "").await.unwrap()).await;
    you.attachment(&old.attachments[0].id).await.unwrap();
    for i in 0..104 {
        w.ada.send_text(&w.general, &format!("hoot {i}"), None).await.unwrap();
    }
    let texts = |c: &Client| c.messages(&w.general, 200, None).into_iter().filter(|m| m.body.starts_with("hoot")).count();
    until("all are here", || texts(you) == 104).await;
    let limits = Limits { keep: Keep::Forever, length: Some(100) };
    assert!(you.chat_limits_ask(&limits).unwrap().body.contains("100 most recent"));
    you.set_chat_limits(limits);
    until("it's cut", || you.messages(&w.general, 200, None).len() <= 100).await;
    let left = you.messages(&w.general, 200, None);
    assert!(left.len() == 100 && left.last().unwrap().body == "hoot 103" && left.iter().all(|m| m.sent_at != old.sent_at));
    until("its file goes with it", || !you.is_here(&old.attachments[0].id)).await;
    assert_eq!(texts(&w.ada), 104, "nobody else's");
    you.shutdown();
    let you = client(&w.net.link_device(&w.you_b), Some(w.d.data())).await;
    assert_eq!(you.messages(&w.general, 200, None).len(), 100, "still cut after a restart");
    assert_eq!(you.data_settings().limits, limits);
}

/// How many files are under `dir`.
fn files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { files(&e.path()) } else { 1 }).sum()
}

/// How wide the photo is that Ada gets.
async fn width(w: &World, at: u64) -> u32 {
    let m = with_file(&w.ada, &w.general, at).await;
    image::load_from_memory(&w.ada.attachment(&m.attachments[0].id).await.unwrap()).unwrap().width()
}

#[tokio::test]
async fn photos_go_at_the_size_thats_chosen() {
    let w = world().await;
    let (you, g) = (&w.you, w.general);
    let mut b = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(5000, 40, |x, y| image::Rgb([(x / 20) as u8, y as u8 * 6, 90])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
    let was = b.into_inner();
    let p = w.d.file("wide.jpg", &was);

    // Standard, unless it's said otherwise above the composer.
    assert_eq!(width(&w, you.start_attachment(&g, &p, "").await.unwrap()).await, 2048);
    let two = [p.clone(), p.clone()];
    for (q, wide) in [(None, 2048), (Some(Quality::High), 4096)] {
        for at in you.start_attachments_at(&g, &two, "", None, q).await.unwrap() {
            assert_eq!(width(&w, at).await, wide);
        }
    }
    you.set_photo_quality(Quality::High);
    assert_eq!(width(&w, you.start_attachment(&g, &p, "").await.unwrap()).await, 4096);
    assert_eq!(width(&w, you.start_attachments_at(&g, &two[..1], "", None, Some(Quality::Standard)).await.unwrap()[0]).await, 2048);
    let once = you.start_view_once_at(&g, &p, Some(Quality::Standard)).await.unwrap();
    until("the view-once photo", || w.ada.messages(&g, 50, None).iter().any(|m| m.sent_at == once)).await;
    let seen = w.ada.open_view_once(&MessageRef { group: g, author: you.me(), sent_at: once }).await.unwrap();
    assert_eq!(image::load_from_memory(&seen.bytes).unwrap().width(), 2048);

    // A scheduled one goes as it was chosen when it was written.
    let n = w.ada.messages(&g, 100, None).len();
    let soon = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 + 3_600_000;
    let id = you.schedule(&g, Draft { files: vec![p.clone()], photos: Some(Quality::Standard), ..Default::default() }, soon).await.unwrap();
    you.debug_scheduled_due(id, soon - 3_600_000).unwrap();
    until("the scheduled one", || w.ada.messages(&g, 100, None).len() > n).await;
    let at = w.ada.messages(&g, 100, None).last().unwrap().sent_at;
    assert_eq!(width(&w, at).await, 2048);

    // What isn't written in a composer goes as it is (a bot's, a bridge's).
    assert_eq!(width(&w, you.send_attachment(&g, &p, "").await.unwrap()).await, 5000);

    // Ours was left as it is, and shows what went; no copy stays behind.
    assert!(std::fs::read(&p).unwrap() == was);
    let mine = with_file(you, &g, at).await;
    assert_eq!(image::load_from_memory(&you.attachment(&mine.attachments[0].id).await.unwrap()).unwrap().width(), 2048);
    until("nothing's left in the outbox", || files(&w.d.data().join("outbox")) + files(&w.d.data().join("outgoing")) == 0).await;
}
