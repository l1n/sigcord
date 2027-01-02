//! Presage's database encrypted (guild_core::at_rest decides when): its
//! rows copied into a SQLCipher file by SQLCipher's own `sqlcipher_export`,
//! then every one compared.
//!
//! Not translated: for the log; people get guild-core-files' at_rest/words.rs.

use crate::claim;
use futures::TryStreamExt;
use guild_core::at_rest::SignalDb;
use presage_store_sqlite::SqliteStore;
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Row};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// presage's SQLite store, for [`guild_core::at_rest::open`].
pub struct Sqlite;

impl SignalDb for Sqlite {
    fn seal(&self, from: &Path, to: &Path, key: &str, said: &dyn Fn(u64)) -> anyhow::Result<()> {
        // On a thread of its own: the caller may be in a runtime already.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let work = s.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                rt.block_on(seal(from, to, key, &move |n| _ = tx.send(n)))
            });
            rx.iter().for_each(said);
            work.join().unwrap_or_else(|_| Err(anyhow::anyhow!("encrypting the Signal database panicked")))
        })
    }
}

fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn name(s: impl AsRef<str>) -> String {
    format!("\"{}\"", s.as_ref().replace('"', "\"\""))
}

/// SQLite's own file beside the database at `path`.
fn beside(path: &Path, more: &str) -> PathBuf {
    let mut n = path.as_os_str().to_os_string();
    n.push(more);
    n.into()
}

async fn run(c: &mut SqliteConnection, sql: String) -> sqlx::Result<()> {
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(c).await.map(|_| ())
}

async fn seal(from: &Path, to: &Path, key: &str, said: &dyn Fn(u64)) -> anyhow::Result<()> {
    // Nobody in this process may have it (claim.rs), nor, below, in any.
    let _claim = claim::claim(from, claim::WAIT).await?;
    let size = std::fs::metadata(from)?.len();
    let mut c = SqliteConnectOptions::new()
        .filename(from)
        .foreign_keys(false)
        .busy_timeout(Duration::from_secs(5))
        // Refused while another connection, of any process, has it open.
        .locking_mode(sqlx::sqlite::SqliteLockingMode::Exclusive)
        .disable_statement_logging()
        .connect()
        .await?;
    let busy: i64 = sqlx::query("PRAGMA main.wal_checkpoint(TRUNCATE)").fetch_one(&mut c).await?.try_get(0)?;
    anyhow::ensure!(busy == 0, "the Signal database is open somewhere else");
    // ATTACH opens what's there, as our connection would.
    std::fs::File::create(to)?;
    let path = to.to_str().ok_or_else(|| anyhow::anyhow!("the folder's name isn't text"))?;
    run(&mut c, format!("ATTACH DATABASE {} AS enc KEY {}", quoted(path), name(key))).await?;
    {
        let export = run(&mut c, "SELECT sqlcipher_export('enc')".into());
        tokio::pin!(export);
        loop {
            tokio::select! {
                r = &mut export => break r?,
                _ = tokio::time::sleep(Duration::from_millis(200)) => said(std::fs::metadata(to).map_or(0, |m| m.len()).min(size)),
            }
        }
    }
    // It leaves these out.
    for p in ["user_version", "application_id"] {
        let v: i64 = sqlx::query(AssertSqlSafe(format!("PRAGMA main.{p}"))).fetch_one(&mut c).await?.try_get(0)?;
        run(&mut c, format!("PRAGMA enc.{p} = {v}")).await?;
    }
    said(size);

    let schema = |db: &str| format!("SELECT type, name, coalesce(sql, '') FROM {db}.sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name");
    let mut both = vec![];
    for db in ["main", "enc"] {
        let rows = sqlx::query(AssertSqlSafe(schema(db))).fetch_all(&mut c).await?;
        both.push(rows.iter().map(|r| Ok((r.try_get(0)?, r.try_get(1)?, r.try_get(2)?))).collect::<sqlx::Result<Vec<(String, String, String)>>>()?);
    }
    anyhow::ensure!(both[0] == both[1], "the encrypted Signal database has other tables");
    let seen = std::cell::Cell::new(0u64);
    for (_, table, _) in both[0].iter().filter(|t| t.0 == "table") {
        let plain = digest(&mut c, "main", table, &|n| {
            seen.set(seen.get() + n);
            said(size + seen.get().min(size));
        })
        .await?;
        anyhow::ensure!(plain == digest(&mut c, "enc", table, &|_| {}).await?, "the encrypted Signal database isn't the same ({table})");
    }
    let whole: String = sqlx::query("PRAGMA enc.integrity_check").fetch_one(&mut c).await?.try_get(0)?;
    anyhow::ensure!(whole == "ok", "the encrypted Signal database: {whole}");
    run(&mut c, "DETACH DATABASE enc".into()).await?;
    c.close().await?;
    // Alone with it (exclusive), SQLite keeps no index of its log in a file,
    // and leaves the one of an app that ended with the database open, as the
    // desktop's always does. It means nothing without the log, which closing
    // has just emptied and deleted.
    if !beside(from, "-wal").try_exists()? {
        match std::fs::remove_file(beside(from, "-shm")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    // And as the app will open it.
    SqliteStore::try_open(&format!("sqlite://{path}"), Some(key)).await?;
    said(size * 2);
    Ok(())
}

/// How many rows a table has and a hash of them all, each value with its
/// type, in order.
async fn digest(c: &mut SqliteConnection, db: &str, table: &str, said: &dyn Fn(u64)) -> anyhow::Result<(u64, Vec<u8>)> {
    let columns: Vec<String> = sqlx::query(AssertSqlSafe(format!("SELECT name FROM {db}.pragma_table_info({}) ORDER BY cid", quoted(table))))
        .fetch_all(&mut *c)
        .await?
        .iter()
        .map(|r| r.try_get(0))
        .collect::<Result<_, _>>()?;
    let values: Vec<String> = columns
        .iter()
        .map(name)
        .map(|n| format!("typeof({n}), CAST(CASE typeof({n}) WHEN 'real' THEN quote({n}) ELSE {n} END AS BLOB)"))
        .collect();
    // In the order the table keeps (rowid's, or its key's): the export
    // copies in that order, though it may number rows anew.
    let sql = format!("SELECT {} FROM {db}.{}", values.join(", "), name(table));
    let mut rows = sqlx::query(AssertSqlSafe(sql)).fetch(c);
    let (mut n, mut h) = (0, Sha256::new());
    while let Some(row) = rows.try_next().await? {
        let mut bytes = 0;
        for i in 0..columns.len() {
            let kind: &str = row.try_get(i * 2)?;
            let v: Option<&[u8]> = row.try_get(i * 2 + 1)?;
            let v = v.unwrap_or_default();
            h.update(kind.as_bytes());
            h.update((v.len() as u64).to_le_bytes());
            h.update(v);
            bytes += v.len() as u64;
        }
        n += 1;
        said(bytes);
    }
    Ok((n, h.finalize().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::store::Store;
    use presage_store_sqlite::OnNewIdentity;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};
    use std::time::Instant;

    /// Every answer that comes within 20 ms is there by the time it's asked
    /// for, so what the future spawned has no turn until then: a busy
    /// computer does that now and then.
    struct Eager<F>(Pin<Box<F>>);

    impl<F: Future> Future for Eager<F> {
        type Output = F::Output;
        fn poll(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<F::Output> {
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(20) {
                if let Poll::Ready(r) = self.0.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                    return Poll::Ready(r);
                }
                std::thread::yield_now();
            }
            self.0.as_mut().poll(cx)
        }
    }

    /// Nothing of SQLite's is left beside either file, or the account isn't
    /// moved at this start (guild-core-files' at_rest/moving.rs, `seal_one`).
    #[test]
    fn a_sealed_database_is_closed_however_its_connections_come_back() {
        let dir = std::env::temp_dir().join(format!("sg-sealed-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("store.db"), dir.join("store.sealing"));
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let s = SqliteStore::open(&format!("sqlite://{}", from.display()), OnNewIdentity::Trust).await.unwrap();
            s.close().await.unwrap();
        });
        // With three connections, one time in three or so left them.
        for n in 0..12 {
            rt.block_on(Eager(Box::pin(seal(&from, &to, "x'00'", &|_| {})))).unwrap();
            for of in [&from, &to] {
                for more in ["-wal", "-shm", "-journal"] {
                    let f = beside(of, more);
                    assert!(!f.exists(), "time {n}: {} is left", f.display());
                }
            }
            std::fs::remove_file(&to).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
