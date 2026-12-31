//! Drafts kept on disk, so a half-made pack survives a restart: a folder
//! per draft holding `draft.json`, each sticker's working copy
//! (`<sticker>.src.png`), its cut-out mask (`<sticker>.mask.png`) and its
//! last rendered file (`<sticker>.out`, with the choices it was made from
//! in `<sticker>.out.json`, so it's made again only after a change).
//!
//! Plain files and no client, so guild-admind could make packs the same
//! way. Calls block (pictures are decoded and encoded): run them off the
//! UI thread.

use crate::at_rest::Vault;
use super::art::{self, Mask, Source};
use super::{Change, Draft, DraftSticker, DraftSummary, MakerError, Published, StickerEdit};
use crate::backend::StickerUpload;
use crate::ids::PackRef;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One change at a time to any draft (read, change, write).
static WRITING: Mutex<()> = Mutex::new(());

fn io(e: std::io::Error) -> MakerError {
    MakerError::Io(e.to_string())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn new_id(len: usize) -> String {
    uuid::Uuid::new_v4().simple().to_string()[..len].to_string()
}

/// Ids name folders and files: hex only, so none can reach outside.
fn safe(id: &str) -> Result<&str, MakerError> {
    if !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id)
    } else {
        Err(MakerError::NoDraft)
    }
}

/// The drafts in one folder.
#[derive(Clone, Debug)]
pub struct Drafts {
    dir: PathBuf,
    vault: Vault,
}

impl Drafts {
    pub fn new(dir: impl Into<PathBuf>) -> Drafts {
        Drafts::in_vault(dir, Vault::plain())
    }

    /// Drafts written as our other files are (at_rest).
    pub fn in_vault(dir: impl Into<PathBuf>, vault: Vault) -> Drafts {
        Drafts { dir: dir.into(), vault }
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), MakerError> {
        self.vault.write(path, bytes).map_err(io)
    }

    fn folder(&self, id: &str) -> Result<PathBuf, MakerError> {
        Ok(self.dir.join(safe(id)?))
    }

    fn file(&self, id: &str, sticker: &str, ext: &str) -> Result<PathBuf, MakerError> {
        Ok(self.folder(id)?.join(format!("{}.{ext}", safe(sticker).map_err(|_| MakerError::NoSticker)?)))
    }

    /// Every draft, the one changed last first.
    pub fn list(&self) -> Vec<DraftSummary> {
        let mut out: Vec<Draft> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| self.load(e.file_name().to_str()?).ok())
            .collect();
        out.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms).then_with(|| a.id.cmp(&b.id)));
        out.iter().map(Draft::summary).collect()
    }

    pub fn load(&self, id: &str) -> Result<Draft, MakerError> {
        let bytes = self.vault.read(self.folder(id)?.join("draft.json")).map_err(|_| MakerError::NoDraft)?;
        serde_json::from_slice(&bytes).map_err(|e| MakerError::Io(e.to_string()))
    }

    fn save(&self, d: &Draft) -> Result<(), MakerError> {
        let dir = self.folder(&d.id)?;
        std::fs::create_dir_all(&dir).map_err(io)?;
        self.write(&dir.join("draft.json"), &serde_json::to_vec_pretty(d).expect("draft to json"))
    }

    /// A new, empty draft by `author` (our name, to start with).
    pub fn create(&self, author: &str) -> Result<Draft, MakerError> {
        let d = Draft::new(new_id(16), author, now_ms());
        self.save(&d)?;
        Ok(d)
    }

    pub fn delete(&self, id: &str) -> Result<(), MakerError> {
        let _w = WRITING.lock().unwrap();
        let dir = self.folder(id)?;
        if crate::files::exists(&dir) {
            std::fs::remove_dir_all(dir).map_err(io)?;
        }
        Ok(())
    }

    /// Change a draft (read, change, write, under one lock).
    pub fn update(&self, id: &str, f: impl FnOnce(&mut Draft) -> Result<(), MakerError>) -> Result<Draft, MakerError> {
        let _w = WRITING.lock().unwrap();
        let mut d = self.load(id)?;
        f(&mut d)?;
        d.updated_ms = now_ms().max(d.updated_ms);
        self.save(&d)?;
        Ok(d)
    }

    pub fn change(&self, id: &str, change: Change) -> Result<Draft, MakerError> {
        let removed = match &change {
            Change::Remove { sticker } => Some(sticker.clone()),
            _ => None,
        };
        let d = self.update(id, |d| d.apply(change))?;
        if let Some(s) = removed {
            for ext in ["src.png", "mask.png", "out", "out.json"] {
                let _ = std::fs::remove_file(self.file(id, &s, ext)?);
            }
        }
        Ok(d)
    }

    /// Add a picked picture as the last sticker: read once into its
    /// working copy, kept beside the draft.
    pub fn add_picture(&self, id: &str, bytes: &[u8]) -> Result<Draft, MakerError> {
        let d = self.load(id)?;
        if d.published.is_some() {
            return Err(MakerError::Locked);
        }
        if d.stickers.len() >= super::MAX_STICKERS {
            return Err(MakerError::Full);
        }
        let src = art::open(bytes)?;
        let sid = new_id(12);
        std::fs::create_dir_all(self.folder(id)?).map_err(io)?;
        self.write(&self.file(id, &sid, "src.png")?, &art::save_source(&src))?;
        let s = DraftSticker { id: sid.clone(), emoji: vec![], edit: StickerEdit::default(), width: src.width(), height: src.height(), animated: src.animated(), has_mask: false };
        self.update(id, |d| d.push(s)).inspect_err(|_| {
            let _ = std::fs::remove_file(self.file(id, &sid, "src.png").unwrap_or_default());
        })
    }

    pub fn source(&self, id: &str, sticker: &str) -> Result<Source, MakerError> {
        let bytes = self.vault.read(self.file(id, sticker, "src.png")?).map_err(|_| MakerError::NoSticker)?;
        art::load_source(&bytes)
    }

    pub fn mask(&self, id: &str, sticker: &str) -> Option<Mask> {
        self.vault.read(self.file(id, sticker, "mask.png").ok()?).ok().and_then(|b| Mask::from_png(&b).ok())
    }

    /// Remove background: the subject found by the model at `model`
    /// (loaded on first use, then kept), its mask kept and the background
    /// removed. Seconds of work: off the UI thread.
    #[cfg(feature = "cutout")]
    pub fn cut_out(&self, id: &str, sticker: &str, model: &std::path::Path) -> Result<Draft, MakerError> {
        let src = self.source(id, sticker)?;
        if src.animated() {
            return Err(MakerError::Animated);
        }
        let mask = super::cutout::cutter(model)?.mask(&src.frames[0].image)?;
        self.set_mask(id, sticker, mask)
    }

    /// A mask for the sticker's picture (its shape): kept, and the
    /// background removed.
    pub fn set_mask(&self, id: &str, sticker: &str, mask: Mask) -> Result<Draft, MakerError> {
        let src = self.source(id, sticker)?;
        if src.animated() {
            return Err(MakerError::Animated);
        }
        // The same shape as what it was asked about.
        let (w, h) = (src.width() as u64, src.height() as u64);
        if (mask.width as u64 * h).abs_diff(mask.height as u64 * w) > w.max(h) * 2 {
            return Err(MakerError::BadMask);
        }
        self.write(&self.file(id, sticker, "mask.png")?, &mask.to_png())?;
        self.update(id, |d| {
            let i = d.at(sticker)?;
            d.stickers[i].has_mask = true;
            d.apply(Change::Cutout { sticker: sticker.to_string(), on: true })
        })
    }

    /// The sticker's picture, cut out if it is: to choose a square of
    /// (the square is in shares of it, so its size doesn't matter).
    pub fn picture(&self, id: &str, sticker: &str) -> Result<Vec<u8>, MakerError> {
        let d = self.load(id)?;
        let s = &d.stickers[d.at(sticker)?];
        Ok(art::picture_png(&self.source(id, sticker)?, self.mask(id, sticker).as_ref(), s.edit.cutout))
    }

    /// A sticker's first frame at `side` as a PNG: as kept, or with `edit`
    /// instead (the editor's live preview while a choice is being made).
    pub fn preview(&self, id: &str, sticker: &str, side: u32, edit: Option<StickerEdit>) -> Result<Vec<u8>, MakerError> {
        let d = self.load(id)?;
        let s = &d.stickers[d.at(sticker)?];
        let edit = edit.unwrap_or(s.edit);
        let src = self.source(id, sticker)?;
        Ok(art::preview_png(&src, self.mask(id, sticker).as_ref(), &edit, side))
    }

    /// The sticker as Signal will get it (made again only after a change).
    pub fn render(&self, id: &str, sticker: &str) -> Result<Vec<u8>, MakerError> {
        let d = self.load(id)?;
        let s = d.stickers[d.at(sticker)?].clone();
        self.render_one(id, &s)
    }

    fn render_one(&self, id: &str, s: &DraftSticker) -> Result<Vec<u8>, MakerError> {
        let key = serde_json::to_vec(&(s.edit, s.has_mask)).expect("edit to json");
        let (out, made_from) = (self.file(id, &s.id, "out")?, self.file(id, &s.id, "out.json")?);
        if self.vault.read(&made_from).ok().as_deref() == Some(key.as_slice()) {
            if let Ok(b) = self.vault.read(&out) {
                return Ok(b);
            }
        }
        let src = self.source(id, &s.id)?;
        let bytes = art::render(&src, self.mask(id, &s.id).as_ref(), &s.edit)?.bytes;
        self.write(&out, &bytes)?;
        self.write(&made_from, &key)?;
        Ok(bytes)
    }

    /// What to upload: the draft checked against Signal's rules, every
    /// sticker rendered, its emoji as one text, the cover by its place.
    pub fn upload(&self, id: &str) -> Result<StickerUpload, MakerError> {
        let d = self.load(id)?;
        if d.published.is_some() {
            return Err(MakerError::Locked);
        }
        if let Some(p) = d.problems().first() {
            return Err(MakerError::NotReady(p.text()));
        }
        let mut stickers = vec![];
        for s in &d.stickers {
            let bytes = self.render_one(id, s)?;
            art::check_sticker(&bytes)?;
            stickers.push((bytes, s.emoji.concat()));
        }
        let cover = d.cover_id().and_then(|c| d.stickers.iter().position(|s| s.id == c)).map(|i| i as u32);
        Ok(StickerUpload { title: d.title.trim().to_string(), author: d.author.trim().to_string(), stickers, cover })
    }

    /// Uploaded as `pack`: the draft is kept, fixed, with its link.
    pub fn mark_published(&self, id: &str, pack: PackRef, title: &str) -> Result<Draft, MakerError> {
        self.update(id, |d| {
            d.published = Some(Published { pack, title: title.to_string(), at_ms: now_ms() });
            Ok(())
        })
    }
}
