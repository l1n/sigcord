//! Our installed sticker packs (Signal's sticker picker's), kept cheap to
//! list (see DESIGN.md, Slow networks).
//!
//! presage keeps each installed pack as one row whose manifest holds every
//! sticker's image, as JSON numbers. Listing the packs read and parsed them
//! all: with a few dozen packs, seconds of work on presage's one thread,
//! holding up every send and receive behind it, each time a picker opened.
//! Now the list comes from the pack ids alone, and each pack's title is
//! read once and kept, in memory and in a small file beside the store. A
//! sticker from an installed pack is read from the store too, not from
//! Signal's file servers, which a messaging-only network blocks.

use crate::{other, Mgr};
use guild_core::at_rest::Vault;
use guild_core::backend::BResult;
use guild_core::ids::PackRef;
use presage::store::{ContentsStore, StickerPack};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct Packs {
    file: RefCell<Option<PathBuf>>,
    vault: RefCell<Vault>,
    /// (id, key, title), ids and keys in hex, in the order first seen.
    known: RefCell<Option<Vec<(String, String, String)>>>,
    /// The last pack read whole, for its stickers' images.
    last: RefCell<Option<Rc<StickerPack>>>,
}

impl Packs {
    /// Keep the list in a file beside the store at `db`.
    pub(crate) fn keep_beside(&self, db: &Path, vault: &Vault) {
        *self.vault.borrow_mut() = vault.clone();
        *self.file.borrow_mut() = Some(db.with_file_name("sticker-packs.json"));
    }

    fn load(&self) -> Vec<(String, String, String)> {
        if let Some(k) = self.known.borrow().as_ref() {
            return k.clone();
        }
        let Some(file) = self.file.borrow().clone() else { return vec![] };
        let Ok(v) = self.vault.borrow().read(&file).map_err(|_| ()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| ())) else { return vec![] };
        v.as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|r| {
                        let s = |i: usize| r.get(i).and_then(Value::as_str).map(String::from);
                        Some((s(0)?, s(1)?, s(2)?))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn save(&self, known: &[(String, String, String)]) {
        if let Some(file) = self.file.borrow().as_ref() {
            let rows: Vec<Value> = known.iter().map(|(i, k, t)| json!([i, k, t])).collect();
            if let Err(e) = self.vault.borrow().write(file, Value::Array(rows).to_string().as_bytes()) {
                tracing::warn!("sticker pack list: {e}");
            }
        }
    }
}

/// The installed packs, with their titles.
pub(crate) async fn installed(m: &Mgr, packs: &Packs) -> BResult<Vec<(PackRef, String)>> {
    let ids: Vec<String> = m.store().sticker_pack_ids().await.map_err(other)?.iter().map(hex::encode).collect();
    let mut known = packs.load();
    let before = known.len();
    known.retain(|(id, ..)| ids.contains(id));
    let mut changed = known.len() != before;
    for id in &ids {
        if known.iter().any(|(k, ..)| k == id) {
            continue;
        }
        // Once per pack: this parses every image in it.
        let Ok(raw) = hex::decode(id) else { continue };
        if let Some(p) = m.store().sticker_pack(&raw).await.map_err(other)? {
            known.push((id.clone(), hex::encode(&p.key), p.manifest.title.clone()));
            changed = true;
        }
    }
    if changed {
        packs.save(&known);
    }
    *packs.known.borrow_mut() = Some(known.clone());
    Ok(known.into_iter().map(|(pack_id, pack_key, title)| (PackRef { pack_id, pack_key }, title)).collect())
}

/// A sticker's image from an installed pack (None: not installed here, or
/// without it; ask Signal).
pub(crate) async fn local_sticker(m: &Mgr, packs: &Packs, pack_id: &[u8], sticker: u32) -> Option<Vec<u8>> {
    let cached = packs.last.borrow().clone().filter(|p| p.id == pack_id);
    let pack = match cached {
        Some(p) => p,
        None => {
            if !m.store().has_sticker_pack(pack_id).await.ok()? {
                return None;
            }
            let p = Rc::new(m.store().sticker_pack(pack_id).await.ok()??);
            *packs.last.borrow_mut() = Some(p.clone());
            p
        }
    };
    pack.manifest.stickers.iter().find(|s| s.id == sticker)?.bytes.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("sg-packs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("presage.db");
        let a = Packs::default();
        a.keep_beside(&db, &Vault::plain());
        assert!(a.load().is_empty());
        let rows = vec![("aa".to_string(), "bb".to_string(), "Night Birds".to_string())];
        a.save(&rows);
        let b = Packs::default();
        b.keep_beside(&db, &Vault::plain());
        assert_eq!(b.load(), rows);
        std::fs::write(dir.join("sticker-packs.json"), "not json").unwrap();
        assert!(b.load().is_empty(), "a bad file reads as nothing known");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
