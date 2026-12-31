//! messages.redb as these tests need it: a database of our own through the
//! vault, as the message store keeps one, but nothing above `at_rest`. The
//! store itself in an encrypted folder is tests/it/at_rest.rs's.

use super::*;
use serde::{Deserialize, Serialize};

const MESSAGES: TableDefinition<(&[u8], u64), &[u8]> = TableDefinition::new("messages");
const ERASED: TableDefinition<(&[u8], u64), ()> = TableDefinition::new("erased");
const BLOBS: TableDefinition<&str, &[u8]> = TableDefinition::new("blobs");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredMessage {
    pub author: Aci,
    pub sent_at: u64,
    pub received_at: u64,
    pub body: String,
}

pub enum StoreOp {
    Message { group: GroupId, msg: StoredMessage },
    Remove { target: MessageRef },
}

pub struct Store(Database);

type Res<T> = Result<T, Box<dyn std::error::Error>>;

impl Store {
    pub fn open(path: &Path) -> Res<Store> {
        Store::open_in(path, &Vault::plain())
    }

    pub fn open_in(path: &Path, vault: &Vault) -> Res<Store> {
        let db = vault.database(path)?;
        let w = db.begin_write()?;
        w.open_table(MESSAGES)?;
        w.open_table(ERASED)?;
        w.open_table(BLOBS)?;
        w.commit()?;
        Ok(Store(db))
    }

    pub fn write(&self, ops: &[StoreOp], durable: bool) -> Res<()> {
        let mut w = self.0.begin_write()?;
        w.set_durability(if durable { Durability::Immediate } else { Durability::None })?;
        for op in ops {
            match op {
                StoreOp::Message { group, msg } => {
                    w.open_table(MESSAGES)?.insert((&group.0[..], msg.sent_at), &serde_json::to_vec(msg)?[..])?;
                }
                StoreOp::Remove { target } => {
                    w.open_table(MESSAGES)?.remove((&target.group.0[..], target.sent_at))?;
                    w.open_table(ERASED)?.insert((&target.group.0[..], target.sent_at), ())?;
                }
            }
        }
        Ok(w.commit()?)
    }

    pub fn all(&self, group: &GroupId) -> Vec<StoredMessage> {
        let t = self.0.begin_read().unwrap().open_table(MESSAGES).unwrap();
        let rows = t.range((&group.0[..], 0)..=(&group.0[..], u64::MAX)).unwrap();
        rows.map(|r| serde_json::from_slice(r.unwrap().1.value()).unwrap()).collect()
    }

    pub fn erased(&self, r: &MessageRef) -> bool {
        let t = self.0.begin_read().unwrap().open_table(ERASED).unwrap();
        let there = t.get((&r.group.0[..], r.sent_at)).unwrap().is_some();
        there
    }

    pub fn put_blob(&self, key: &str, bytes: &[u8], _most: u64) -> Res<()> {
        let w = self.0.begin_write()?;
        w.open_table(BLOBS)?.insert(key, bytes)?;
        Ok(w.commit()?)
    }

    pub fn blob(&self, key: &str) -> Option<Vec<u8>> {
        let t = self.0.begin_read().ok()?.open_table(BLOBS).ok()?;
        let bytes = t.get(key).ok()??.value().to_vec();
        Some(bytes)
    }
}
