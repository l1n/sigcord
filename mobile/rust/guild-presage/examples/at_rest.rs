//! What encrypting presage's database costs, on a made-up one:
//!   cargo run --release -p guild-presage --example at_rest -- [MB]
//! (docs/design/encryption-at-rest.md, What it costs).
use guild_core::at_rest::{SignalDb, Vault};
use guild_presage::at_rest::Sqlite;
use presage::store::Store;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{ConnectOptions, Connection, Row};
use std::path::Path;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

async fn measure(what: &str, db: &Path, key: Option<&str>, n: i64) {
    let url = format!("sqlite://{}", db.display());
    let t = Instant::now();
    let s = SqliteStore::open_with_passphrase(&url, key, OnNewIdentity::Trust).await.unwrap();
    let open = ms(t);
    s.close().await.unwrap();
    let mut o = SqliteConnectOptions::new().filename(db).journal_mode(SqliteJournalMode::Wal);
    if let Some(k) = key {
        o = o.pragma("key", format!("\"{k}\""));
    }
    let mut c = o.connect().await.unwrap();
    let t = Instant::now();
    for i in 0..200 {
        sqlx::query("INSERT INTO made_up (at, body) VALUES (?, ?)").bind(n + i).bind(vec![7u8; 900]).execute(&mut c).await.unwrap();
    }
    let write = ms(t) / 200.;
    let t = Instant::now();
    for i in 0..500 {
        let r = sqlx::query("SELECT body FROM made_up WHERE id = ?").bind((i * 7919) % n + 1).fetch_one(&mut c).await.unwrap();
        assert!(!r.get::<Vec<u8>, _>(0).is_empty());
    }
    println!("{what:9}: open {open:.0} ms, a commit {write:.2} ms, a row {:.3} ms", ms(t) / 500.);
    c.close().await.unwrap();
}

fn main() {
    let mb: i64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1000);
    let dir = std::env::temp_dir().join(format!("sg-seal-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (db, to) = (dir.join("store.db"), dir.join("sealed.db"));
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let n = mb * 1000;
    rt.block_on(async {
        SqliteStore::open(&format!("sqlite://{}", db.display()), OnNewIdentity::Trust).await.unwrap().close().await.unwrap();
        let mut c = SqliteConnectOptions::new().filename(&db).connect().await.unwrap();
        sqlx::raw_sql("CREATE TABLE made_up (id INTEGER PRIMARY KEY, at INTEGER, body BLOB); CREATE INDEX made_up_at ON made_up (at)").execute(&mut c).await.unwrap();
        sqlx::query("WITH RECURSIVE i(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM i WHERE x < ?) INSERT INTO made_up (at, body) SELECT x, randomblob(950) FROM i").bind(n).execute(&mut c).await.unwrap();
        c.close().await.unwrap();
        println!("{:.0} MB on disk", std::fs::metadata(&db).unwrap().len() as f64 / 1e6);
        measure("plain", &db, None, n).await;
        measure("plain", &db, None, n).await;
    });
    // The key as the app makes it.
    let key = Vault::made_up().signal_db_key(&dir.join("none")).unwrap().unwrap();
    let t = Instant::now();
    let first = std::cell::Cell::new(0.);
    let size = std::fs::metadata(&db).unwrap().len();
    Sqlite.seal(&db, &to, &key, &|d| if d >= size && first.get() == 0. { first.set(ms(t)) }).unwrap();
    println!("encrypting it: {:.1} s, then checking it: {:.1} s", first.get() / 1e3, (ms(t) - first.get()) / 1e3);
    rt.block_on(async {
        measure("encrypted", &to, Some(&key), n).await;
        measure("encrypted", &to, Some(&key), n).await;
    });
    println!("{:.0} MB on disk", std::fs::metadata(&to).unwrap().len() as f64 / 1e6);
    std::fs::remove_dir_all(&dir).unwrap();
}
