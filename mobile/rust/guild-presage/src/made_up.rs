//! Not a test: a linked account that never was, in plain files as the apps
//! kept them before encryption, to drive a real app over
//! (docs/design/encryption-at-rest.md, Trying it by hand). Its keys are
//! made up, so the app must have **no network**: with one it would try them
//! on Signal's servers.
//!
//!   SG_MADE_UP=<new folder> [SG_MADE_UP_PHONE=1] [SG_MADE_UP_MB=2000] \
//!     cargo test -p guild-presage --lib -- --ignored a_made_up_account
//!
//! or `a_made_up_world`: the demo's servers, chats and friend map, as such
//! an account's own.
//!
//! Not translated: made up, for tests.

use crate::offline::{self, Offline};
use crate::PresageBackend;
use guild_core::at_rest::Vault;
use guild_core::ids::{dm_group, now_ms, Aci, GroupId};
use guild_core::linking::{Fresh, Registered};
use guild_core_all::engine::StoredMessage;
use guild_core_all::store::{MessageSource, Store, StoreOp};
use guild_core_all::{Client, ClientOptions};
use presage::libsignal_service::prelude::Uuid;
use sqlx::{ConnectOptions, Connection};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn msg(author: &Aci, at: u64, body: String) -> StoredMessage {
    serde_json::from_value(serde_json::json!({ "author": author.0, "sent_at": at, "received_at": at, "body": body })).unwrap()
}

/// Links the made-up account `aci` at `db`.
async fn linked(db: &Path, aci: Uuid) -> PresageBackend {
    let scanned = Arc::new(tokio::sync::Notify::new());
    offline::put(db, Offline { server: "http://127.0.0.1:9".into(), scanned: scanned.clone(), aci, key: None, pool: None });
    scanned.notify_one();
    PresageBackend::link_in(db, &Vault::plain(), "made up", &Registered::default(), &Fresh::default(), |_| {}).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "makes a folder for trying the apps by hand"]
async fn a_made_up_world() {
    let dir = PathBuf::from(std::env::var_os("SG_MADE_UP").expect("SG_MADE_UP names a new folder"));
    assert!(!dir.exists(), "{} is there already", dir.display());
    let data = dir.join("guild");
    std::fs::create_dir_all(&data).unwrap();
    let demo = guild_core_all::demo::start(Some(data.clone()), false).await.unwrap();
    let me = demo.you.me();
    let mine = [msg(&me, now_ms(), "Still here after the move".into())];
    let friends: Vec<String> = demo.you.map_widget().friends.iter().map(|f| format!("{} {}", f.name, f.aci.0)).collect();
    // Its saves come by the clock.
    tokio::time::sleep(Duration::from_secs(4)).await;
    demo.you.shutdown();
    drop(demo);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let s = Store::open(&data.join("messages.redb")).unwrap();
    s.write(&mine.map(|m| StoreOp::Message { group: dm_group(&me).unwrap(), msg: m }), true).unwrap();
    drop(s);
    let db = dir.join("presage.db");
    drop(linked(&db, me.0.parse().unwrap()).await);
    drop(crate::claim::claim(&db, Duration::from_secs(60)).await.expect("closed"));
    println!("{}: {} with {friends:?}", dir.display(), me.0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "makes a folder for trying the apps by hand"]
async fn a_made_up_account() {
    let dir = PathBuf::from(std::env::var_os("SG_MADE_UP").expect("SG_MADE_UP names a new folder"));
    assert!(!dir.exists(), "{} is there already", dir.display());
    std::fs::create_dir_all(&dir).unwrap();
    // As mobile/app's main.dart lays it out, or the desktop's.
    let (db, data) = if std::env::var_os("SG_MADE_UP_PHONE").is_some() { (dir.join("presage.db"), dir.join("guild")) } else { (dir.join("store.db"), dir.clone()) };
    let mb: u64 = std::env::var("SG_MADE_UP_MB").ok().and_then(|m| m.parse().ok()).unwrap_or(0);
    let aci = Uuid::new_v4();
    let b = linked(&db, aci).await;
    let c = Client::start(Arc::new(b), ClientOptions { data_dir: Some(data.clone()), ..Default::default() }).await;
    c.shutdown();
    drop(c);
    drop(crate::claim::claim(&db, Duration::from_secs(60)).await.expect("closed"));

    let me = Aci(aci.to_string());
    let note = dm_group(&me).unwrap();
    let s = Store::open(&data.join("messages.redb")).unwrap();
    let t0 = now_ms() - 3600 * 1000;
    let mine = ["The owls meet at nine", "Bring the lantern", "Still here after the move"];
    s.write(&mine.iter().enumerate().map(|(i, m)| StoreOp::Message { group: note, msg: msg(&me, t0 + i as u64, m.to_string()) }).collect::<Vec<_>>(), true).unwrap();
    // Half its size in messages.redb, half in presage's.
    let mut x = 1u64;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        (x >> 56) as u8
    })
    .take(1 << 20)
    .collect();
    for i in 0..mb / 2 {
        s.put_blob(&format!("a:made-up-{i}"), &noise, u64::MAX / 4).unwrap();
        if i % 10 == 0 {
            let some: Vec<StoreOp> = (0..2000).map(|k| StoreOp::Message { group: GroupId([9; 32]), msg: msg(&me, 1 + i * 2000 + k, format!("an old line, number {k}")) }).collect();
            s.write(&some, true).unwrap();
        }
    }
    s.write(&[], true).unwrap();
    drop(s);
    if mb > 0 {
        let mut c = sqlx::sqlite::SqliteConnectOptions::new().filename(&db).connect().await.unwrap();
        sqlx::raw_sql("CREATE TABLE made_up (id INTEGER PRIMARY KEY, at INTEGER, body BLOB); CREATE INDEX made_up_at ON made_up (at)").execute(&mut c).await.unwrap();
        sqlx::query("WITH RECURSIVE i(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM i WHERE x < ?) INSERT INTO made_up (at, body) SELECT x, randomblob(950) FROM i").bind((mb / 2 * 1000) as i64).execute(&mut c).await.unwrap();
        c.close().await.unwrap();
    }
    println!("{}: {} MB", dir.display(), std::fs::metadata(&db).unwrap().len().midpoint(std::fs::metadata(data.join("messages.redb")).unwrap().len()) * 2 / 1_000_000);
}
