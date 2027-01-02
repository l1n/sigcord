//! A queued file's copy into the data folder (see DESIGN.md, Sending
//! files) is made off the caller's thread: the row shows at once,
//! preparing, while it's made; ✕ stops it and leaves nothing behind; and
//! an app that dies mid-copy comes back failed, with Retry if the picked
//! file is still there, else "The file is no longer available" with
//! Delete only. A named pipe stands in for a slow file: the copy can't
//! finish until the test writes the rest.
#![cfg(unix)]

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::outbox::{SendStage, FILE_GONE, INTERRUPTED};
use std::io::Write;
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
        let d = std::env::temp_dir().join(format!("sg-copy-{name}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file that arrives slowly: a named pipe whose writer sends `first` as
/// soon as the copy opens it, then waits for the test. Dropped, it ends,
/// so a copy still reading it always finishes.
struct SlowFile {
    path: PathBuf,
    more: Option<std::sync::mpsc::Sender<Vec<u8>>>,
}

impl SlowFile {
    fn new(path: PathBuf, first: &[u8]) -> SlowFile {
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (p, first) = (path.clone(), first.to_vec());
        std::thread::spawn(move || {
            // Waits for the copy to open it.
            let mut f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            let _ = f.write_all(&first);
            while let Ok(more) = rx.recv() {
                let _ = f.write_all(&more);
            }
        });
        SlowFile { path, more: Some(tx) }
    }

    fn path(&self) -> &str {
        self.path.to_str().unwrap()
    }

    /// The rest of it, and the end.
    fn finish(&mut self, rest: &[u8]) {
        if let Some(tx) = self.more.take() {
            let _ = tx.send(rest.to_vec());
        }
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

fn sent(c: &Client, g: &GroupId, sent_at: u64) -> bool {
    row(c, g, sent_at).is_some_and(|m| m.sending.is_none())
}

/// What's in the data folder's outbox: (whole copies, half-made ones).
fn kept(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir.join("outbox")) else { return (vec![], vec![]) };
    let files: Vec<PathBuf> = rd.flatten().flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten().map(|f| f.path())).collect();
    files.into_iter().partition(|f| !f.file_name().unwrap().to_string_lossy().starts_with('.'))
}

/// Folders left in the data folder's outbox.
fn folders(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("outbox")).map(|rd| rd.count()).unwrap_or(0)
}

/// Ada's copy of our message, once it's there.
async fn theirs(ada: &Client, g: &GroupId, at: u64) -> Vec<u8> {
    let m = loop {
        if let Some(m) = ada.messages(g, 50, None).into_iter().find(|m| m.sent_at == at) {
            break m;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    within("Ada's copy", ada.attachment(&m.attachments[0].id)).await.unwrap()
}

#[tokio::test]
async fn the_row_shows_while_its_file_is_copied() {
    let dir = Dir::new("row");
    let picked = Dir::new("row-picked");
    let (_net, _you_b, you, ada, g) = pair(&dir.0).await;
    let mut slow = SlowFile::new(picked.0.join("clip.mp4"), b"the first half, ");

    // Back at once, though the copy can't finish until the rest comes.
    let at = within("queued", you.start_attachment(&g, slow.path(), "the clip")).await.unwrap();
    let m = row(&you, &g, at).expect("it shows at once");
    let s = m.sending.unwrap();
    assert_eq!(s.stage, SendStage::Preparing);
    assert_eq!(s.label(), "Preparing…");
    assert!(s.can_cancel);
    assert_eq!(m.attachments[0].file_name.as_deref(), Some("clip.mp4"));
    until("the copy is under way", || kept(&dir.0).1.len() == 1).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(kept(&dir.0).0.is_empty(), "not done");
    assert_eq!(row(&you, &g, at).and_then(|m| m.sending).map(|s| s.stage), Some(SendStage::Preparing), "still preparing");

    slow.finish(b"then the second");
    until("sent", || sent(&you, &g, at)).await;
    assert_eq!(theirs(&ada, &g, at).await, b"the first half, then the second");
    assert_eq!(kept(&dir.0), (vec![], vec![]), "the copy goes once it's sent");
    you.shutdown();
}

#[tokio::test]
async fn cancel_during_the_copy_leaves_nothing() {
    let dir = Dir::new("cancel");
    let picked = Dir::new("cancel-picked");
    let (net, you_b, you, ada, g) = pair(&dir.0).await;
    let mut slow = SlowFile::new(picked.0.join("clip.mp4"), b"some of it");
    let at = you.start_attachment(&g, slow.path(), "").await.unwrap();
    until("the copy is under way", || kept(&dir.0).1.len() == 1).await;

    // ✕: gone from the chat at once, the copy still stuck reading.
    you.cancel_send(&g, at).unwrap();
    until("gone from the chat", || row(&you, &g, at).is_none()).await;
    assert!(you.sending(&g).is_empty());

    // The copy stops at its next step, and takes its half with it.
    slow.finish(b" and the rest");
    until("the half-made copy is gone too", || folders(&dir.0) == 0).await;
    assert!(slow.path.exists(), "the picked file is the user's own");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at), "nobody got it");
    let you = restart(&net, &you_b, you, &dir.0).await;
    assert!(you.sending(&g).is_empty(), "nor is it kept");
    you.shutdown();
}

#[tokio::test]
async fn the_app_closes_mid_copy_and_the_file_is_still_there() {
    let dir = Dir::new("closed");
    let picked = Dir::new("closed-picked");
    let (net, you_b, you, ada, g) = pair(&dir.0).await;
    let mut slow = SlowFile::new(picked.0.join("clip.mp4"), b"some of it");
    let at = you.start_attachment(&g, slow.path(), "the clip").await.unwrap();
    until("the copy is under way", || kept(&dir.0).1.len() == 1).await;
    let you = restart(&net, &you_b, you, &dir.0).await;

    // Back, failed, with Retry: the picked file is still there.
    let m = row(&you, &g, at).expect("kept");
    let s = m.sending.unwrap();
    assert!(s.failed() && !s.file_gone, "{s:?}");
    assert_eq!(s.error.as_deref(), Some(INTERRUPTED.text()));
    assert_eq!(m.body, "the clip");
    assert_eq!(kept(&dir.0), (vec![], vec![]), "the half-made copy went");

    // The closed app's copy, cut off, never finishes or sends.
    slow.finish(b" and the rest");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at));
    assert_eq!(kept(&dir.0).0, Vec::<PathBuf>::new());

    // Retry copies it again (a pipe reads once: the same file, whole, as
    // the picker left it) and sends it under its first timestamp.
    std::fs::remove_file(&slow.path).unwrap();
    std::fs::write(&slow.path, b"some of it and the rest").unwrap();
    you.retry_send(&g, at).unwrap();
    until("sent", || sent(&you, &g, at)).await;
    assert_eq!(theirs(&ada, &g, at).await, b"some of it and the rest");
    assert_eq!(kept(&dir.0), (vec![], vec![]));
    you.shutdown();
}

#[tokio::test]
async fn the_app_closes_mid_copy_and_the_file_is_gone() {
    let dir = Dir::new("gone");
    let picked = Dir::new("gone-picked");
    let (net, you_b, you, ada, g) = pair(&dir.0).await;
    let mut slow = SlowFile::new(picked.0.join("clip.mp4"), b"some of it");
    let at = you.start_attachment(&g, slow.path(), "the clip").await.unwrap();
    until("the copy is under way", || kept(&dir.0).1.len() == 1).await;

    // The app closes, and the picker's temporary file is cleared.
    you.shutdown();
    std::fs::remove_file(&slow.path).unwrap();
    let you = Client::start(Arc::new(net.link_device(&you_b)), opts(Some(&dir.0))).await;

    let s = row(&you, &g, at).and_then(|m| m.sending).expect("kept");
    assert!(s.failed() && s.file_gone, "{s:?}");
    assert_eq!(s.error.as_deref(), Some(FILE_GONE.text()));
    let e = you.retry_send(&g, at).unwrap_err();
    assert!(e.to_string().contains(FILE_GONE.text()), "{e}");
    assert!(row(&you, &g, at).and_then(|m| m.sending).is_some_and(|s| s.failed()), "still there, to delete");

    you.discard_send(&g, at).unwrap();
    assert!(row(&you, &g, at).is_none());
    assert_eq!(folders(&dir.0), 0, "nothing left behind");
    slow.finish(b"");
    let you = restart(&net, &you_b, you, &dir.0).await;
    assert!(you.sending(&g).is_empty());
    assert!(!ada.messages(&g, 50, None).iter().any(|m| m.sent_at == at));
    you.shutdown();
}

/// A picked file that's gone by the time its copy starts fails at once,
/// with Delete only.
#[tokio::test]
async fn a_file_gone_before_its_copy_fails_to_delete() {
    let dir = Dir::new("early");
    let (_net, _you_b, you, _ada, g) = pair(&dir.0).await;
    let missing = dir.0.join("never-there.txt");
    let at = you.start_attachment(&g, missing.to_str().unwrap(), "").await.unwrap();
    until("it fails", || row(&you, &g, at).and_then(|m| m.sending).is_some_and(|s| s.failed())).await;
    let s = row(&you, &g, at).and_then(|m| m.sending).unwrap();
    assert!(s.file_gone);
    assert_eq!(s.error.as_deref(), Some(FILE_GONE.text()));
    assert!(you.retry_send(&g, at).is_err());
    you.discard_send(&g, at).unwrap();
    assert!(you.sending(&g).is_empty());
    assert_eq!(folders(&dir.0), 0);
    you.shutdown();
}
