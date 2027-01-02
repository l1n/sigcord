//! New files fetched as they arrive, on a computer's app
//! (docs/design/files-again.md, Computers fetch new files as they arrive):
//! which, in what order, and when it waits.

use guild_core::auto_download::{Connection, Kind};
use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::files_again::Limits;
use guild_core::ids::*;
use guild_core::mock::{FilesMode, MockBackend, MockNetwork};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-fetch-new-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn room(_: &Path) -> Option<u64> {
    Some(u64::MAX)
}

fn limits() -> Limits {
    Limits { ahead: 1, ahead_rest: 100, ..Default::default() }
}

fn computer(d: &Dir) -> ClientOptions {
    ClientOptions { data_dir: Some(d.0.clone()), save_interval: Duration::from_millis(50), files_again: limits(), fetch_new: Some(room), ..Default::default() }
}

/// Ben at a computer, and Ada, whose message request he has accepted.
struct World {
    d: Dir,
    net: MockNetwork,
    ada: MockBackend,
    ben: MockBackend,
    chat: GroupId,
}

async fn world(o: impl FnOnce(&Dir) -> ClientOptions) -> (World, Client) {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (ada, ben) = (net.account("Ada"), net.account("Ben"));
    let c = Client::start(Arc::new(ben.clone()), o(&d)).await;
    let chat = ada.create_group("Owls", "", &[ben.me()]).await.unwrap().id;
    until("the chat", || c.group_info(&chat).is_some()).await;
    (World { d, net, ada, ben, chat }, c)
}

impl World {
    /// A file of Ada's, sent at `at`.
    fn sends(&self, chat: GroupId, at: u64, size: usize, kind: &str, change: impl FnOnce(&mut Attachment, &mut MessageMeta)) -> Attachment {
        let (mut a, mut meta) = (self.net.put_attachment(vec![at as u8; size], kind), MessageMeta::default());
        change(&mut a, &mut meta);
        let ev = BackendEvent::Message { group: chat, author: self.ada.me(), sent_at: at, body: String::new(), quote: None, sticker: None, attachments: vec![a.clone()], edit_of: None, meta };
        self.net.unchecked(&self.ada, &chat, ev);
        a
    }

    fn photo(&self, at: u64) -> Attachment {
        self.sends(self.chat, at, 900, "image/png", |_, _| {})
    }

    async fn has(&self, c: &Client, n: usize) {
        until("the messages", || c.messages(&self.chat, 200, None).iter().filter(|m| !m.attachments.is_empty() || m.view_once).count() == n).await;
    }

    fn begun(&self) -> Vec<String> {
        self.net.fetches_begun().into_iter().map(|(_, id)| id).collect()
    }

    fn fetched(&self) -> Vec<String> {
        self.net.fetch_log().into_iter().filter(|(who, _)| *who == self.ben.me()).map(|(_, id)| id).collect()
    }
}

/// Nobody looks at them, and they're here before Signal deletes them.
#[tokio::test(flavor = "multi_thread")]
async fn new_files_come_by_themselves() {
    let (w, c) = world(computer).await;
    let now = now_ms();
    let all = [w.photo(now), w.sends(w.chat, now + 1, 5_000, "application/zip", |_, _| {}), w.sends(w.chat, now + 2, 5_000, "video/mp4", |_, _| {})];
    until("all three", || all.iter().all(|a| c.is_here(&a.id))).await;
    w.net.forget_attachment(&all[1].id);
    assert_eq!(c.attachment(&all[1].id).await.unwrap(), vec![(now + 1) as u8; 5_000]);
}

/// What doesn't come by itself when it's drawn doesn't here either.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_for_a_tap_waits_here_too() {
    let (w, c) = world(computer).await;
    let cat = w.net.account("Cat");
    let now = now_ms();
    c.set_auto_download(Connection::Wifi, Kind::Audio, false);
    c.set_blocked(&cat.me(), true).await.unwrap();
    // Each is taken in before the last, a photo that comes.
    w.sends(w.chat, now, 100, "image/png", |a, _| a.size = 26 << 20);
    w.sends(w.chat, now + 1, 200_000, "audio/mpeg", |_, _| {});
    w.sends(w.chat, now + 2, 100, "image/png", |_, m| m.view_once = true);
    w.sends(dm_group(&w.ada.me()).unwrap(), now + 3, 100, "image/png", |_, _| {});
    let theirs = w.net.put_attachment(vec![1; 100], "image/png");
    let ev = BackendEvent::Message { group: w.chat, author: cat.me(), sent_at: now + 4, body: String::new(), quote: None, sticker: None, attachments: vec![theirs], edit_of: None, meta: Default::default() };
    w.net.unchecked(&cat, &w.chat, ev);
    let last = w.photo(now - 1_000);
    until("the one that may", || c.is_here(&last.id)).await;
    assert_eq!(w.fetched(), [last.id], "the oldest, so after all the others were looked at");
}

/// A phone's app, and a computer's with the switch off; turned on, it's
/// for what comes from then on.
#[tokio::test(flavor = "multi_thread")]
async fn off_is_off() {
    let (w, c) = world(computer).await;
    c.set_fetch_new(false);
    let was = w.photo(now_ms());
    w.has(&c, 1).await;
    c.set_fetch_new(true);
    let new = w.photo(now_ms() + 1);
    until("the new one", || c.is_here(&new.id)).await;
    assert_eq!(w.fetched(), [new.id]);
    assert!(!c.is_here(&was.id));

    let (w, c) = world(|d| ClientOptions { fetch_new: None, ..computer(d) }).await;
    w.photo(now_ms());
    w.has(&c, 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(w.fetched().is_empty());
}

/// Closed with some to go: the next start goes on, the newest first.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_goes_on_where_it_was() {
    let (w, c) = world(computer).await;
    w.net.block_files(&w.ben.me(), FilesMode::Hang);
    let now = now_ms();
    let all: Vec<Attachment> = (0..4).map(|i| w.photo(now + i)).collect();
    w.has(&c, 4).await;
    c.shutdown();
    drop(c);
    w.net.block_files(&w.ben.me(), FilesMode::Open);
    // And one that came while it was closed.
    let late = w.photo(now + 9);
    let before = w.fetched().len();
    let c = Client::start(Arc::new(w.net.link_device(&w.ben)), computer(&w.d)).await;
    until("all of them", || all.iter().all(|a| c.is_here(&a.id))).await;
    let got = w.fetched().split_off(before);
    let old: Vec<&String> = got.iter().filter(|id| **id != late.id).collect();
    assert_eq!(old, all.iter().rev().map(|a| &a.id).collect::<Vec<_>>(), "the newest first, each once");
}

/// A full disk: nothing comes, and it goes on once there's room.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_gets_nothing() {
    static LEFT: AtomicU64 = AtomicU64::new(0);
    fn left(_: &Path) -> Option<u64> {
        Some(LEFT.load(Ordering::SeqCst))
    }
    let floor = limits().floor;
    LEFT.store(floor + 899, Ordering::SeqCst);
    let (w, c) = world(|d| ClientOptions { fetch_new: Some(left), ..computer(d) }).await;
    let a = w.photo(now_ms());
    w.has(&c, 1).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(w.fetched().is_empty(), "a byte short");
    LEFT.store(floor + 900, Ordering::SeqCst);
    until("it", || c.is_here(&a.id)).await;
}

/// Someone's looking at one: nothing else starts until it's there. And the
/// one that's under way isn't fetched twice.
#[tokio::test(flavor = "multi_thread")]
async fn whats_on_screen_goes_first() {
    let (w, c) = world(computer).await;
    let big = w.net.put_attachment(vec![1; 500], "image/png");
    w.net.block_files(&w.ben.me(), FilesMode::Hang);
    let looking = tokio::spawn({
        let (c, id) = (c.clone(), big.id.clone());
        async move { c.attachment(&id).await }
    });
    until("it's under way", || w.begun().len() == 1).await;
    let a = w.photo(now_ms());
    w.has(&c, 1).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(w.begun().len(), 1, "it waits");
    // Scrolled away: given up.
    looking.abort();
    until("the next one's turn", || w.begun().len() == 2).await;
    let same = tokio::spawn({
        let (c, id) = (c.clone(), a.id.clone());
        async move { c.attachment(&id).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(w.begun(), [big.id, a.id], "and not once more");
    same.abort();
}

/// Gone before it came: nobody's asked for it until someone looks.
#[tokio::test(flavor = "multi_thread")]
async fn one_thats_gone_is_left_alone() {
    let (w, c) = world(computer).await;
    let gone = w.sends(w.chat, now_ms(), 100, "image/png", |a, _| a.id = "nowhere".into());
    let next = w.photo(now_ms() - 1_000);
    until("the one after it", || c.is_here(&next.id)).await;
    assert!(w.net.phone_asked().is_empty() && !c.is_here(&gone.id));
}
