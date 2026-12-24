//! The card for older messages coming in (history_progress.rs), through the
//! client: there for a window that opens late, kept over a restart until
//! dismissed, and another account's data not mixed into this one's.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::history_progress::Do;
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use std::path::Path;
use std::sync::Arc;

mod support;
use support::*;

struct World {
    net: MockNetwork,
    you_b: MockBackend,
    ada_b: MockBackend,
    g: GroupId,
}

async fn world() -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You").relinking(), net.account("Ada").relinking());
    let g = you_b.create_group("Us", "", &[ada_b.me()]).await.unwrap().id;
    World { net, you_b, ada_b, g }
}

async fn open(b: &MockBackend, dir: &Path) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: Some(dir.into()), ..Default::default() }).await
}

/// A folder of its own, gone at the end.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-history-card-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn has(c: &Client, g: &GroupId, at: u64) -> bool {
    c.messages(g, 50, None).iter().any(|m| m.sent_at == at)
}

fn title(c: &Client) -> Option<String> {
    c.history_card().map(|c| c.title)
}

#[tokio::test]
async fn it_waits_for_whoever_opens_late_and_is_kept_until_dismissed() {
    let w = world().await;
    let dir = Dir::new();
    let you = open(&w.net.link_device(&w.you_b), &dir.0).await;
    let tell = |s: TransferStatus| w.net.unchecked(&w.ada_b, &w.g, BackendEvent::HistoryTransfer { status: s });
    assert_eq!(title(&you), None);
    // Nobody's subscribed: it's there to ask for all the same.
    tell(TransferStatus::Downloading { done: 1, total: Some(4) });
    until("the bar", || you.history_card().is_some_and(|c| c.fraction == Some(0.25))).await;
    tell(TransferStatus::Relink);
    until("it failed", || you.history_card().is_some_and(|c| c.failed)).await;
    let was = you.history_card();
    you.save_now();
    you.shutdown();

    let again = open(&w.net.link_device(&w.you_b), &dir.0).await;
    assert_eq!(again.history_card(), was, "opened again, it still says so");
    assert_eq!(was.unwrap().buttons[0].what, Do::LinkAgain);
    again.dismiss_history_card();
    assert_eq!(title(&again), None);
    again.save_now();
    again.shutdown();
    assert_eq!(title(&open(&w.net.link_device(&w.you_b), &dir.0).await), None, "dismissed for good");
}

#[tokio::test]
async fn another_accounts_data_is_set_aside_not_mixed_in() {
    let w = world().await;
    let dir = Dir::new();
    let you = open(&w.net.link_device(&w.you_b), &dir.0).await;
    let at = you.send_text(&w.g, "made up", None).await.unwrap();
    until("sent", || has(&you, &w.g, at)).await;
    you.save_now();
    you.shutdown();

    let other = open(&w.net.link_device(&w.ada_b), &dir.0).await;
    assert!(!has(&other, &w.g, at), "the last account's messages aren't this one's");
    let aside: Vec<_> = std::fs::read_dir(&dir.0).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("other-account-")).collect();
    assert_eq!(aside.len(), 1);
    assert!(aside[0].path().join("messages.redb").exists(), "nothing is deleted");
    other.shutdown();

    // The same account again keeps what it has.
    let dir = Dir::new();
    let you = open(&w.net.link_device(&w.you_b), &dir.0).await;
    let at = you.send_text(&w.g, "made up too", None).await.unwrap();
    until("sent", || has(&you, &w.g, at)).await;
    you.save_now();
    you.shutdown();
    assert!(has(&open(&w.net.link_device(&w.you_b), &dir.0).await, &w.g, at));
}
