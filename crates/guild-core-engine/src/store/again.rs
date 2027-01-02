//! Files that Signal has deleted (docs/design/files-again.md): what each
//! file here takes to go up again, and where one that was gone is now.
//! Kept as long as a message has the file.

use super::files::short;
use super::*;
use crate::files_again::Seal;
use serde::{Deserialize, Serialize};

/// The start of a file id's hash → its digest and its [`Seal`]; empty: it
/// can't be had, so it isn't looked for again.
const SEALS: TableDefinition<&str, &[u8]> = TableDefinition::new("file_seals");
/// Likewise → [`Again`].
const AGAIN: TableDefinition<&str, &[u8]> = TableDefinition::new("files_again");

/// A file that Signal no longer has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Again {
    /// When we found it gone (ms).
    pub gone: u64,
    /// Its id where it is now, if someone uploaded it again,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// and when.
    #[serde(default)]
    pub up: u64,
    /// When the server's members were last asked and nobody had it.
    #[serde(default)]
    pub nobody: u64,
    /// When our phone was last asked and didn't send it.
    #[serde(default)]
    pub no_phone: u64,
}

pub(super) struct Rows<'t> {
    seals: redb::Table<'t, &'static str, &'static [u8]>,
    again: redb::Table<'t, &'static str, &'static [u8]>,
}

impl<'t> Rows<'t> {
    pub fn open(w: &'t redb::WriteTransaction) -> Result<Self, StoreError> {
        Ok(Rows { seals: w.open_table(SEALS).map_err(err)?, again: w.open_table(AGAIN).map_err(err)? })
    }

    /// No message has it any more.
    pub fn forget(&mut self, short: &str) -> Result<(), StoreError> {
        self.seals.remove(short).map_err(err)?;
        self.again.remove(short).map_err(err)?;
        Ok(())
    }
}

/// For a backup's copy.
pub(super) fn copy(r: &redb::ReadTransaction, w: &redb::WriteTransaction) -> Result<(), StoreError> {
    for t in [SEALS, AGAIN] {
        let (src, mut dst) = (r.open_table(t).map_err(err)?, w.open_table(t).map_err(err)?);
        for e in src.iter().map_err(err)? {
            let (k, v) = e.map_err(err)?;
            dst.insert(k.value(), v.value()).map_err(err)?;
        }
    }
    Ok(())
}

fn read_again(v: &[u8]) -> Option<Again> {
    serde_json::from_slice(v).ok()
}

impl Store {
    /// What's known of a file that was gone.
    pub fn again(&self, id: &str) -> Option<Again> {
        let t = self.db.begin_read().ok()?.open_table(AGAIN).ok()?;
        let v = t.get(short(id).as_str()).ok()??;
        read_again(v.value())
    }

    pub fn set_again(&self, id: &str, change: impl FnOnce(&mut Again)) -> Result<(), StoreError> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(AGAIN).map_err(err)?;
            let k = short(id);
            let mut a = t.get(k.as_str()).map_err(err)?.and_then(|v| read_again(v.value())).unwrap_or_default();
            change(&mut a);
            t.insert(k.as_str(), &serde_json::to_vec(&a).map_err(err)?[..]).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Keep what a message's file takes to go up again; None: it can't be
    /// had. False: no message has the file, and nothing's kept.
    pub fn keep_seal(&self, id: &str, seal: Option<(&[u8; 32], Seal)>) -> Result<bool, StoreError> {
        if !self.has_message(id)? {
            return Ok(false);
        }
        let w = self.db.begin_write().map_err(err)?;
        {
            let row = seal.map(|(mark, s)| [&mark[..], &s.to_bytes()[..]].concat()).unwrap_or_default();
            w.open_table(SEALS).map_err(err)?.insert(short(id).as_str(), &row[..]).map_err(err)?;
        }
        w.commit().map_err(err)?;
        Ok(true)
    }

    /// The seals of many files, those of no message left out: how many
    /// were kept.
    pub fn keep_seals(&self, all: &[(String, [u8; 32], Seal)]) -> Result<usize, StoreError> {
        let mut rows = vec![];
        for (id, mark, seal) in all {
            if self.has_message(id)? {
                rows.push((short(id), [&mark[..], &seal.to_bytes()[..]].concat()));
            }
        }
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(SEALS).map_err(err)?;
            for (of, row) in &rows {
                t.insert(of.as_str(), &row[..]).map_err(err)?;
            }
        }
        w.commit().map_err(err)?;
        Ok(rows.len())
    }

    /// Every file here that can go up again: (the start of its id's hash,
    /// its digest, its seal).
    pub fn sealed(&self, f: &mut dyn FnMut(&str, &[u8; 32], Seal)) -> Result<(), StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        for e in r.open_table(SEALS).map_err(err)?.iter().map_err(err)? {
            let (k, v) = e.map_err(err)?;
            let Some((mark, seal)) = v.value().split_at_checked(32) else { continue };
            if let (Ok(mark), Some(seal)) = (mark.try_into(), Seal::from_bytes(seal)) {
                f(k.value(), mark, seal);
            }
        }
        Ok(())
    }

    /// The downloads here of which nobody has looked for the seal.
    pub fn unsealed(&self) -> Result<Vec<String>, StoreError> {
        let r = self.db.begin_read().map_err(err)?;
        let (seals, of) = (r.open_table(SEALS).map_err(err)?, r.open_table(files::OF).map_err(err)?);
        let mut out = vec![];
        for e in r.open_table(BLOB_META).map_err(err)?.range(files::FILE..).map_err(err)? {
            let k = e.map_err(err)?.0;
            let Some(id) = k.value().strip_prefix(files::FILE) else { break };
            if seals.get(short(id).as_str()).map_err(err)?.is_none() && files::has(&of, id)? {
                out.push(id.to_string());
            }
        }
        Ok(out)
    }

    /// The messages that have the file whose id's hash starts so.
    pub fn messages_with(&self, short: &str) -> Vec<MessageRef> {
        let look = || {
            let r = self.db.begin_read().ok()?;
            let t = r.open_table(files::OF).ok()?;
            let first: (&str, &[u8], u64, &str) = (short, &[], 0, "");
            let mut out = vec![];
            // Forwarded everywhere: enough to find one that counts.
            for e in t.range(first..).ok()?.take(200) {
                let k = e.ok()?.0;
                let (h, group, sent_at, author) = k.value();
                if h != short {
                    break;
                }
                out.push(MessageRef { group: GroupId(group.try_into().ok()?), author: Aci(author.to_string()), sent_at });
            }
            Some(out)
        };
        look().unwrap_or_default()
    }

    /// The messages with files sent since `since`, the newest first, but for
    /// those an import brought: at most `most`.
    pub fn with_files_since(&self, since: u64, most: usize) -> Vec<MessageRef> {
        let look = || {
            let tx = self.db.begin_read().ok()?;
            let (keys, msgs) = (tx.open_table(super::BY_KEY).ok()?, tx.open_table(super::MESSAGES).ok()?);
            let mut out = vec![];
            for e in keys.range((since, "")..).ok()?.rev() {
                let (k, g) = e.ok()?;
                let ((sent_at, author), group) = (k.value(), GroupId(g.value().try_into().ok()?));
                let Some(m) = msgs.get((&group.0[..], sent_at, author)).ok()? else { continue };
                // Most have none: that's seen without reading the whole.
                if serde_json::from_slice::<StoredMessage>(m.value()).is_ok_and(|m| !m.attachments.is_empty() && m.imported.is_none()) {
                    out.push(MessageRef { group, author: Aci(author.to_string()), sent_at });
                    if out.len() >= most {
                        break;
                    }
                }
            }
            Some(out)
        };
        look().unwrap_or_default()
    }

    fn has_message(&self, id: &str) -> Result<bool, StoreError> {
        files::has(&self.db.begin_read().map_err(err)?.open_table(files::OF).map_err(err)?, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Attachment;

    fn says(sent_at: u64, files: &[&str]) -> StoreOp {
        let mut msg: StoredMessage = serde_json::from_value(serde_json::json!({"author": "ada", "sent_at": sent_at, "received_at": sent_at, "body": ""})).unwrap();
        msg.attachments = files.iter().map(|id| Attachment { id: id.to_string(), ..Default::default() }).collect();
        StoreOp::Message { group: GroupId([7; 32]), msg }
    }

    fn all(s: &Store) -> Vec<(String, [u8; 32], Seal)> {
        let mut out = vec![];
        s.sealed(&mut |k, m, seal| out.push((k.to_string(), *m, seal))).unwrap();
        out
    }

    /// Kept while a message has the file, and then not.
    #[test]
    fn goes_with_its_last_message() {
        let s = Store::in_memory().unwrap();
        let seal = Seal { iv: [3; 16], padded: 541 };
        assert!(!s.keep_seal("owl", Some((&[9; 32], seal))).unwrap(), "nobody's file");
        assert!(all(&s).is_empty());
        s.write(&[says(1, &["owl"]), says(2, &["owl", "bat"])], true).unwrap();
        s.put_blob("a:owl", b"hoo", 100).unwrap();
        s.put_blob("a:bat", b"eek", 100).unwrap();
        assert_eq!(s.unsealed().unwrap().len(), 2);
        assert!(s.keep_seal("owl", Some((&[9; 32], seal))).unwrap() && s.keep_seal("bat", None).unwrap());
        assert!(s.unsealed().unwrap().is_empty(), "one has it, one never will");
        s.set_again("owl", |a| a.id = Some("owl, again".into())).unwrap();
        s.set_again("owl", |a| a.nobody = 5).unwrap();
        assert_eq!(s.again("owl").unwrap(), Again { id: Some("owl, again".into()), nobody: 5, ..Default::default() });
        assert_eq!(all(&s), vec![(short("owl"), [9; 32], seal)]);
        assert_eq!(s.messages_with(&short("owl")).len(), 2);
        let gone = |sent_at| StoreOp::Remove { target: MessageRef { group: GroupId([7; 32]), author: Aci("ada".into()), sent_at } };
        s.write(&[gone(1)], true).unwrap();
        assert_eq!(all(&s).len(), 1, "the other message has it");
        s.write(&[gone(2)], true).unwrap();
        assert!(all(&s).is_empty() && s.again("owl").is_none());
    }

    #[test]
    fn a_backup_has_them_too() {
        let s = Store::in_memory().unwrap();
        s.write(&[says(1, &["owl"])], true).unwrap();
        s.keep_seal("owl", Some((&[9; 32], Seal { iv: [3; 16], padded: 541 }))).unwrap();
        s.set_again("owl", |a| a.gone = 7).unwrap();
        let p = std::env::temp_dir().join(format!("sg-again-{}", uuid::Uuid::new_v4().simple()));
        s.copy_to(&p, &Vault::plain()).unwrap();
        let t = Store::open(&p).unwrap();
        assert_eq!((all(&t).len(), t.again("owl").unwrap().gone), (1, 7));
        drop(t);
        let _ = std::fs::remove_file(&p);
    }
}
