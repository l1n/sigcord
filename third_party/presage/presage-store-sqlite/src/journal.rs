//! sigcord: what the app hasn't saved yet (presage's `store/journal.rs`),
//! and opening an envelope in one transaction.
//!
//! The table is made here and not by a migration: sqlx refuses a database
//! with a migration it doesn't know, so an older version of the app couldn't
//! open it any more. Those let this table be.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use presage::libsignal_service::prelude::{Content, ProtobufMessage as _, Uuid};
use presage::store::{Journal, TRIES, Thread};
use sqlx::{Row as _, Sqlite, SqliteConnection, SqlitePool, pool::PoolConnection, query};

use crate::{SqliteStore, SqliteStoreError, Writing, data::SqlMessage};

/// One left out stays this long, for a version that can take it.
const ASIDE_FOR_MS: i64 = 30 * 24 * 60 * 60 * 1000;

pub(crate) async fn make(db: &SqlitePool) -> Result<(), sqlx::Error> {
    // AUTOINCREMENT: an id isn't given twice, even with the table empty.
    query(
        "CREATE TABLE IF NOT EXISTS sigcord_unsaved (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            server_ts INTEGER NOT NULL,
            sender TEXT NOT NULL,
            sender_device INTEGER NOT NULL,
            destination TEXT NOT NULL,
            needs_receipt INTEGER NOT NULL,
            unidentified_sender INTEGER NOT NULL,
            was_plaintext INTEGER NOT NULL,
            pni_verified TEXT,
            server_guid TEXT,
            body BLOB NOT NULL,
            told INTEGER NOT NULL DEFAULT 0,
            tries INTEGER NOT NULL DEFAULT 0,
            aside_at INTEGER
        )",
    )
    .execute(db)
    .await?;
    query("DELETE FROM sigcord_unsaved WHERE aside_at < ?")
        .bind(Utc::now().timestamp_millis() - ASIDE_FOR_MS)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) async fn clear(db: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    query("DELETE FROM sigcord_unsaved").execute(db).await?;
    Ok(())
}

/// Where a protocol store reads and writes: a connection of its own, or
/// while an envelope is opened, its transaction.
pub(crate) enum Connection<'a> {
    Own(PoolConnection<Sqlite>),
    Begun(Writing),
    Envelope(Lent<'a>),
}

/// The envelope's transaction, put back when dropped.
pub(crate) struct Lent<'a> {
    home: &'a Mutex<Option<Writing>>,
    writing: Option<Writing>,
}

impl Connection<'_> {
    /// Within an envelope's, the envelope's end commits.
    pub(crate) async fn commit(self) -> Result<(), sqlx::Error> {
        match self {
            Self::Begun(writing) => writing.commit().await,
            Self::Own(_) | Self::Envelope(_) => Ok(()),
        }
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        *self.home.lock().expect("not poisoned") = self.writing.take();
    }
}

const LENT: &str = "there until it's dropped";

impl Deref for Connection<'_> {
    type Target = SqliteConnection;
    fn deref(&self) -> &SqliteConnection {
        match self {
            Self::Own(connection) => connection,
            Self::Begun(writing) => writing,
            Self::Envelope(lent) => lent.writing.as_ref().expect(LENT),
        }
    }
}

impl DerefMut for Connection<'_> {
    fn deref_mut(&mut self) -> &mut SqliteConnection {
        match self {
            Self::Own(connection) => connection,
            Self::Begun(writing) => writing,
            Self::Envelope(lent) => lent.writing.as_mut().expect(LENT),
        }
    }
}

impl SqliteStore {
    /// To read, or for one statement that writes.
    pub(crate) async fn connection(&self) -> Result<Connection<'_>, sqlx::Error> {
        match &self.envelope {
            Some(envelope) => borrow(envelope),
            None => Ok(Connection::Own(self.db.acquire().await?)),
        }
    }

    /// `begin_write`, or the envelope's transaction.
    pub(crate) async fn begin_connection(&self) -> Result<Connection<'_>, sqlx::Error> {
        match &self.envelope {
            Some(envelope) => borrow(envelope),
            None => Ok(Connection::Begun(self.begin_write().await?)),
        }
    }
}

/// Opening an envelope does one thing at a time, so it's always there. A
/// store kept beyond that must not write what nobody commits.
fn borrow(envelope: &Mutex<Option<Writing>>) -> Result<Connection<'_>, sqlx::Error> {
    let writing = envelope.lock().expect("not poisoned").take();
    match writing {
        Some(writing) => Ok(Connection::Envelope(Lent { home: envelope, writing: Some(writing) })),
        None => Err(sqlx::Error::Protocol("the envelope's transaction is over, or in use".into())),
    }
}

impl Journal for SqliteStore {
    async fn begin_envelope(&self) -> Result<Self, SqliteStoreError> {
        let writing = self.begin_write().await?;
        Ok(Self { envelope: Some(Arc::new(Mutex::new(Some(writing)))), ..self.clone() })
    }

    async fn end_envelope(self, content: Option<&Content>) -> Result<Option<i64>, SqliteStoreError> {
        let writing = self.envelope.as_ref().and_then(|e| e.lock().expect("not poisoned").take());
        let Some(mut writing) = writing else { return Err(SqliteStoreError::InvalidFormat) };
        let mut id = None;
        if let Some(Content { metadata: m, body }) = content {
            // By the clock: core remembers the last one it saved, and a
            // database made anew (linking again) must not start below it.
            id = query(
                "INSERT INTO sigcord_unsaved (id, ts, server_ts, sender, sender_device, destination, needs_receipt,
                    unidentified_sender, was_plaintext, pni_verified, server_guid, body)
                VALUES (max(?1, 1 + coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'sigcord_unsaved'), 0)),
                    ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                RETURNING id",
            )
            .bind(Utc::now().timestamp_micros())
            .bind(m.client_timestamp.timestamp_millis())
            .bind(m.server_timestamp.timestamp_millis())
            .bind(m.sender.service_id_string())
            .bind(i64::from(u32::from(m.sender_device)))
            .bind(m.destination.service_id_string())
            .bind(m.needs_receipt)
            .bind(m.unidentified_sender)
            .bind(m.was_plaintext)
            .bind(m.pni_verified.map(|p| p.service_id_string()))
            .bind(m.server_guid.map(|g| g.to_string()))
            .bind(body.clone().into_proto().encode_to_vec())
            .fetch_one(&mut *writing)
            .await?
            .try_get(0)?;
        }
        writing.commit().await?;
        Ok(id)
    }

    async fn unsaved(&self) -> Result<Vec<(i64, u32)>, SqliteStoreError> {
        let rows = query("SELECT id, tries FROM sigcord_unsaved WHERE id > ? AND aside_at IS NULL ORDER BY id")
            .bind(self.handed_on.load(Relaxed))
            .fetch_all(&self.db)
            .await?;
        rows.iter().map(|r| Ok((r.try_get(0)?, r.try_get(1)?))).collect()
    }

    async fn journaled(&self, id: i64) -> Result<Option<(Content, bool)>, SqliteStoreError> {
        let Some(row) = query("SELECT * FROM sigcord_unsaved WHERE id = ?").bind(id).fetch_optional(&self.db).await? else {
            return Ok(None);
        };
        let millis = |name| row.try_get::<i64, _>(name).map(|t| t.max(0) as u64);
        let mut content: Content = SqlMessage {
            ts: millis("ts")?,
            server_ts: Some(millis("server_ts")?),
            sender_service_id: row.try_get("sender")?,
            sender_device_id: row.try_get("sender_device")?,
            destination_service_id: row.try_get("destination")?,
            needs_receipt: row.try_get("needs_receipt")?,
            unidentified_sender: row.try_get("unidentified_sender")?,
            content_body: row.try_get("body")?,
            was_plaintext: row.try_get("was_plaintext")?,
            pni_verified: row.try_get("pni_verified")?,
        }
        .try_into()?;
        let guid: Option<String> = row.try_get("server_guid")?;
        content.metadata.server_guid = guid.and_then(|g| Uuid::parse_str(&g).ok());
        Ok(Some((content, row.try_get("told")?)))
    }

    async fn trying(&self, from: i64, to: i64) -> Result<(), SqliteStoreError> {
        query("UPDATE sigcord_unsaved SET tries = tries + 1 WHERE id BETWEEN ? AND ? AND aside_at IS NULL")
            .bind(from)
            .bind(to)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    async fn set_aside(&self, id: i64) -> Result<(), SqliteStoreError> {
        query("UPDATE sigcord_unsaved SET aside_at = ? WHERE id = ? AND tries >= ?")
            .bind(Utc::now().timestamp_millis())
            .bind(id)
            .bind(TRIES)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    fn handing_on(&self, id: i64) {
        self.handed_on.fetch_max(id, Relaxed);
    }

    async fn told(&self, id: i64, copy: Option<(&Thread, u64)>) -> Result<(), SqliteStoreError> {
        let mut writing = self.begin_write().await?;
        query("UPDATE sigcord_unsaved SET told = 1 WHERE id = ?").bind(id).execute(&mut *writing).await?;
        if let Some((thread, ts)) = copy {
            crate::content::delete_message(&mut writing, thread, ts).await?;
        }
        writing.commit().await?;
        Ok(())
    }

    async fn saved(&self, up_to: i64) -> Result<(), SqliteStoreError> {
        query("DELETE FROM sigcord_unsaved WHERE id <= ? AND aside_at IS NULL").bind(up_to).execute(&self.db).await?;
        Ok(())
    }

    async fn forget(&self, id: i64) -> Result<(), SqliteStoreError> {
        query("DELETE FROM sigcord_unsaved WHERE id = ?").bind(id).execute(&self.db).await?;
        Ok(())
    }
}
