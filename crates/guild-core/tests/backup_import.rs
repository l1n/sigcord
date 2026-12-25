//! Importing Signal's own backup, through the client: a late history like
//! any other, that undoes nothing, tells no one, and can be stopped, cut
//! short and done again.

use guild_core::backend::*;
use guild_core::backup_import::{BackupFile, DiskFolder, Refusal};
use guild_core::client::{Client, ClientOptions};
use guild_core::history::HistoryItem;
use guild_core::history_progress::Do;
use guild_core::ids::*;
use guild_core::mock::{MadeUpBackup, MockBackend, MockNetwork};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    ada_b: MockBackend,
    dm: GroupId,
    dir: std::path::PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn key() -> String {
    "k3".repeat(32)
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You").relinking(), net.account("Ada").relinking());
    let dir = std::env::temp_dir().join(format!("sg-import-{}", uuid::Uuid::new_v4().simple()));
    let snap = dir.join("SignalBackups/signal-backup-2026-12-20-08-00-00");
    std::fs::create_dir_all(&snap).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    for f in ["main", "metadata"] {
        std::fs::write(snap.join(f), "made up").unwrap();
    }
    World { dm: dm_group(&ada_b.me()).unwrap(), net, you_b, ada_b, dir }
}

impl World {
    async fn open(&self) -> Client {
        let b = self.net.link_device(&self.you_b);
        Client::start(Arc::new(b), ClientOptions { data_dir: Some(self.dir.join("data")), ..Default::default() }).await
    }

    fn holds(&self, events: Vec<BackendEvent>, files: Vec<(BackupFile, Option<Vec<u8>>)>, pace: u64) {
        self.net.set_signal_backup(&self.you_b, MadeUpBackup { key: key(), key_known: false, events, files, pace: Duration::from_millis(pace) });
    }

    async fn import(&self, c: &Client) -> Result<(), Refusal> {
        self.import_with(c, Some(&key()), |_| None).await
    }

    async fn import_with(&self, c: &Client, key: Option<&str>, free: fn(&Path) -> Option<u64>) -> Result<(), Refusal> {
        c.import_backup(Arc::new(DiskFolder::new(&self.dir)), key, free).await
    }

    fn item(&self, at: u64, body: &str) -> HistoryItem {
        HistoryItem { author: self.ada_b.me(), sent_at: at, body: body.into(), ..Default::default() }
    }

    fn photo(&self, at: u64, id: &str) -> HistoryItem {
        let a = Attachment { id: id.into(), content_type: "image/png".into(), size: 5, ..Default::default() };
        HistoryItem { attachments: vec![a], ..self.item(at, "") }
    }

    fn file(&self, at: u64, id: &str) -> BackupFile {
        BackupFile { n: 0, target: MessageRef { group: self.dm, author: self.ada_b.me(), sent_at: at }, place: 0, id: id.into(), size: 5 }
    }

    fn history(&self, items: Vec<HistoryItem>) -> BackendEvent {
        BackendEvent::History { group: self.dm, items }
    }
}

fn bodies(c: &Client, g: &GroupId) -> Vec<String> {
    c.messages(g, 100, None).into_iter().map(|m| m.body).collect()
}

fn detail(c: &Client) -> String {
    c.history_card().map(|c| format!("{}. {}", c.title, c.detail)).unwrap_or_default()
}

async fn over(c: &Client) {
    until("the import ends", || c.history_card().is_some_and(|c| c.buttons.iter().any(|b| b.what == Do::Dismiss))).await;
}

#[tokio::test]
async fn asks_for_the_key_then_adds_messages_and_files() {
    let w = world().await;
    let c = w.open().await;
    w.holds(vec![w.history(vec![w.item(100, "old"), w.photo(200, "p1"), HistoryItem { unread: true, ..w.photo(300, "p2") }])], vec![(w.file(200, "p1"), Some(b"photo".to_vec())), (w.file(300, "p2"), None)], 0);
    assert_eq!(w.import_with(&c, None, |_| None).await, Err(Refusal::NeedsKey { wrong: false }));
    assert_eq!(w.import_with(&c, Some("short"), |_| None).await, Err(Refusal::BadKey { len: Some(5) }));
    assert_eq!(w.import_with(&c, Some(&"x".repeat(64)), |_| None).await, Err(Refusal::NeedsKey { wrong: true }));
    assert!(c.history_card().is_none() && bodies(&c, &w.dm).is_empty(), "nothing yet");
    let mut told = c.notifications();
    w.import(&c).await.unwrap();
    over(&c).await;
    assert_eq!(detail(&c), "Your Signal backup is imported. 3 messages and 1 photo or file were added. 1 file wasn’t in the backup folder, or couldn’t be read.");
    assert_eq!(bodies(&c, &w.dm), ["old", "", ""]);
    assert_eq!(c.attachment("p1").await.unwrap(), b"photo", "from the backup, not Signal's servers");
    assert!(c.attachment("p2").await.is_err());
    while let Ok(ch) = told.try_recv() {
        assert!(ch.read.is_some(), "old messages notify no one, unread or not");
    }
    // Again: nothing twice, and the files that are here aren't read.
    c.dismiss_history_card();
    w.import(&c).await.unwrap();
    over(&c).await;
    assert_eq!(bodies(&c, &w.dm).len(), 3);
    assert!(detail(&c).starts_with("Your Signal backup is imported. Everything in the backup was here already."), "{}", detail(&c));
    // Still here after a restart, and gone with its message.
    c.save_now();
    c.shutdown();
    let c = w.open().await;
    assert_eq!(c.attachment("p1").await.unwrap(), b"photo");
    w.net.unchecked(&w.ada_b, &dm_group(&w.you_b.me()).unwrap(), BackendEvent::Delete { group: w.dm, author: w.ada_b.me(), target_sent_at: 200 });
    until("deleted", || c.messages(&w.dm, 100, None).iter().any(|m| m.deleted)).await;
    c.save_now();
    assert!(c.attachment("p1").await.is_err(), "deleted for everyone: its file too");
    c.shutdown();
}

/// Deleted, edited, blocked, read and cleared since the backup, in a run
/// that has ended by the time it's imported.
#[tokio::test]
async fn undoes_nothing_done_since_even_long_before() {
    let w = world().await;
    let c = w.open().await;
    let from_ada = dm_group(&w.you_b.me()).unwrap();
    let live = |at: u64, body: &str, edit_of: Option<u64>| BackendEvent::Message {
        group: w.dm, author: w.ada_b.me(), sent_at: at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of, meta: Default::default(),
    };
    w.net.unchecked(&w.ada_b, &from_ada, live(5000, "live", None));
    w.net.unchecked(&w.ada_b, &from_ada, BackendEvent::Delete { group: w.dm, author: w.ada_b.me(), target_sent_at: 100 });
    w.net.unchecked(&w.ada_b, &from_ada, live(5001, "edited", Some(200)));
    until("live", || bodies(&c, &w.dm) == ["live"]).await;
    c.save_now();
    c.shutdown();

    let c = w.open().await;
    w.holds(vec![w.history(vec![w.item(100, "deleted since"), w.item(200, "as it was"), w.item(300, "third")]), BackendEvent::TimerBefore { peer: w.ada_b.me(), timer: Some(60) }], vec![], 0);
    w.import(&c).await.unwrap();
    over(&c).await;
    assert_eq!(bodies(&c, &w.dm), ["", "edited", "third", "live"]);
    let chat = |c: &Client| c.channels(guild_core::HOME).categories.into_iter().flat_map(|k| k.channels).find(|x| x.group == w.dm.to_base64());
    assert_eq!(chat(&c).unwrap().unread, 1, "the live one is still unread, the old ones aren't");
    // The chat deleted here: neither its messages nor its timer bring it back.
    c.delete_chat(&w.dm);
    w.import(&c).await.unwrap();
    over(&c).await;
    assert!(chat(&c).is_none() && bodies(&c, &w.dm).is_empty());
    c.shutdown();
}

#[tokio::test]
async fn can_be_stopped_or_cut_short_and_done_again() {
    let w = world().await;
    let c = w.open().await;
    let many = |n: u64| (1..=n).map(|i| w.history(vec![w.item(i * 100, "old")])).collect::<Vec<_>>();
    w.holds(many(500), vec![], 20);
    w.import(&c).await.unwrap();
    assert_eq!(w.import(&c).await, Err(Refusal::Busy), "one at a time");
    until("some of it", || !bodies(&c, &w.dm).is_empty()).await;
    c.stop_import();
    over(&c).await;
    assert!(detail(&c).starts_with("The import was stopped."), "{}", detail(&c));
    assert!(c.history_card().unwrap().buttons.iter().any(|b| b.what == Do::ImportBackup));
    // The app closes during the next.
    w.import(&c).await.unwrap();
    until("under way", || c.history_card().is_some_and(|c| !c.failed)).await;
    c.shutdown();
    let c = w.open().await;
    assert!(detail(&c).starts_with("The import was cut short."), "{}", detail(&c));
    w.holds(many(20), vec![], 0);
    w.import(&c).await.unwrap();
    over(&c).await;
    assert!(!c.history_card().unwrap().failed);
    let times: Vec<u64> = c.messages(&w.dm, 1000, None).iter().map(|m| m.sent_at).collect();
    assert!(times.len() >= 20 && times.is_sorted_by(|a, b| a < b), "each once: {times:?}");
    c.shutdown();
}

#[tokio::test]
async fn stops_before_the_disk_is_full_and_keeps_the_messages() {
    let w = world().await;
    let c = w.open().await;
    w.holds(vec![w.history(vec![w.photo(200, "p1")])], vec![(w.file(200, "p1"), Some(b"photo".to_vec()))], 0);
    w.import_with(&c, Some(&key()), |_| Some(1000)).await.unwrap();
    over(&c).await;
    assert!(detail(&c).starts_with("There isn’t enough free space."), "{}", detail(&c));
    assert_eq!(bodies(&c, &w.dm).len(), 1);
    c.shutdown();
}

/// From a transfer whose files never came: two such can share an id, so
/// each takes the backup's own.
#[tokio::test]
async fn fills_in_what_a_transfer_couldnt_send() {
    let w = world().await;
    let c = w.open().await;
    let gone = "transfer-gone:0:same";
    w.net.unchecked(&w.ada_b, &dm_group(&w.you_b.me()).unwrap(), w.history(vec![w.photo(100, gone), w.photo(200, gone)]));
    until("the transfer", || bodies(&c, &w.dm).len() == 2).await;
    let files = [(100, "backup-file:a"), (200, "backup-file:b")];
    w.holds(
        vec![w.history(files.iter().map(|(at, id)| w.photo(*at, id)).collect())],
        files.iter().map(|(at, id)| (w.file(*at, id), Some(id.as_bytes().to_vec()))).collect(),
        0,
    );
    w.import(&c).await.unwrap();
    over(&c).await;
    for (m, (_, id)) in c.messages(&w.dm, 10, None).iter().zip(files) {
        assert_eq!(m.attachments[0].id, id);
        assert_eq!(c.attachment(id).await.unwrap(), id.as_bytes());
    }
    c.shutdown();
}
