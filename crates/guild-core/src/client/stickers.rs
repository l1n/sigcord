//! Stickers (see DESIGN.md, Stickers): the packs a picker shows and in
//! what order, the ones we sent last, search by emoji, managing packs, and
//! a bounded cache of sticker bytes in memory over the store's copy on
//! disk.

use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Stickers kept for the Recents row, newest first.
pub const RECENT_STICKERS: usize = 20;

/// Sticker bytes kept in memory (the store keeps them all on disk).
const MEMORY_BUDGET: usize = 24 << 20;

/// Most results a search gives.
const SEARCH_LIMIT: usize = 60;

/// Where a pack on the picker's shelf comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfSource {
    /// The server's: its custom emoji, or a pack an admin added for
    /// everyone there.
    Server,
    /// Installed in our own Signal: every chat has them.
    Mine,
}

/// A pack on the sticker picker's shelf, in the order it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfPack {
    pub pack: PackRef,
    pub title: String,
    pub source: ShelfSource,
    /// In our Signal's own stickers, whichever shelf it's on.
    pub installed: bool,
    /// Holds this server's custom emoji (removed with them, not alone).
    pub emoji: bool,
    /// The sticker its tab shows: the pack's cover once its manifest has
    /// been read, else its first.
    pub cover: u32,
}

/// What we keep of stickers between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Prefs {
    /// Sent last, newest first.
    #[serde(default)]
    recents: Vec<Sticker>,
    /// Our installed packs' order, as we arranged them (pack ids). Packs
    /// installed since come first, newest first.
    #[serde(default)]
    order: Vec<String>,
}

/// Sticker bytes by (pack, sticker), least recently used out first once
/// over budget.
pub(crate) struct ByteLru {
    budget: usize,
    used: usize,
    tick: u64,
    map: HashMap<(String, u32), (Vec<u8>, u64)>,
}

impl ByteLru {
    pub(crate) fn new() -> Self {
        Self::with_budget(MEMORY_BUDGET)
    }

    fn with_budget(budget: usize) -> Self {
        ByteLru { budget, used: 0, tick: 0, map: HashMap::new() }
    }

    fn get(&mut self, key: &(String, u32)) -> Option<Vec<u8>> {
        self.tick += 1;
        let tick = self.tick;
        self.map.get_mut(key).map(|(b, t)| {
            *t = tick;
            b.clone()
        })
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.used = 0;
    }

    fn put(&mut self, key: (String, u32), bytes: Vec<u8>) {
        self.tick += 1;
        self.used += bytes.len();
        if let Some((old, _)) = self.map.insert(key, (bytes, self.tick)) {
            self.used -= old.len();
        }
        while self.used > self.budget && self.map.len() > 1 {
            let Some(oldest) = self.map.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone()) else { break };
            if let Some((b, _)) = self.map.remove(&oldest) {
                self.used -= b.len();
            }
        }
    }
}

/// Does a sticker standing for `emoji` answer `query`: the emoji itself,
/// or a word its name or shortcodes start with ("owl", "heart"). A sticker
/// can stand for a few emoji, kept as one text (sticker_maker's packs).
pub fn sticker_matches(emoji: &str, query: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation as _;
    let q = query.trim().trim_matches(':').to_lowercase();
    if q.is_empty() || emoji.is_empty() {
        return false;
    }
    if crate::emoji::is_emoji_grapheme(query.trim()) {
        let base = |s: &str| emojis::get(s).map(|e| e.skin_tone().and_then(|_| e.with_skin_tone(emojis::SkinTone::Default)).unwrap_or(e).as_str());
        return emoji.contains(query.trim()) || emoji.graphemes(true).any(|g| base(g).is_some_and(|b| Some(b) == base(query.trim())));
    }
    if q.chars().count() < 2 {
        return false;
    }
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q));
    emoji.graphemes(true).filter_map(emojis::get).any(|e| words(e.name()) || e.shortcodes().any(words))
}

impl Client {
    /// The sticker picker's packs, in order: in a server, its own (its
    /// emoji's pack first, then those its admins added), then the packs
    /// installed in our Signal, which every chat has, in our order.
    pub async fn sticker_shelf(&self, server: Option<&ServerId>) -> Vec<ShelfPack> {
        let mine = self.installed_sticker_packs().await;
        let installed = |id: &str| mine.iter().any(|p| p.pack.pack_id == id);
        let mut shelf: Vec<ShelfPack> = vec![];
        let push = |shelf: &mut Vec<ShelfPack>, pack: &PackRef, title: &str, source: ShelfSource, emoji: bool| {
            if shelf.iter().any(|p| p.pack.pack_id == pack.pack_id) {
                return;
            }
            shelf.push(ShelfPack { pack: pack.clone(), title: title.to_string(), source, installed: installed(&pack.pack_id), emoji, cover: 0 });
        };
        if let Some(m) = server.filter(|s| s.0 != crate::HOME).and_then(|s| self.manifest(s)) {
            let holds_emoji = |p: &PackRef| m.emoji.iter().any(|e| e.pack == *p);
            // An emoji pack the list doesn't name (made before it did) first.
            for e in m.own_emoji() {
                if !m.sticker_packs.iter().any(|p| p.pack == e.pack) {
                    push(&mut shelf, &e.pack, &m.name, ShelfSource::Server, true);
                }
            }
            for p in m.sticker_packs.iter().filter(|p| !m.is_guest(&p.pack.pack_id)) {
                let title = if p.title.trim().is_empty() { m.name.as_str() } else { p.title.as_str() };
                push(&mut shelf, &p.pack, title, ShelfSource::Server, holds_emoji(&p.pack));
            }
        }
        for p in self.ordered_mine(mine.clone()) {
            push(&mut shelf, &p.pack, &p.title, ShelfSource::Mine, false);
        }
        for p in &mut shelf {
            if let Some(info) = self.cached_pack(&p.pack) {
                p.cover = info.cover.or(info.stickers.first().map(|s| s.id)).unwrap_or(0);
                if p.source == ShelfSource::Mine && !info.title.trim().is_empty() {
                    p.title = info.title;
                }
            }
        }
        shelf
    }

    /// Our installed packs (newest last, as the backend lists them) in
    /// our order: ones installed since we last arranged them first, newest
    /// first, then the rest as we left them.
    fn ordered_mine(&self, mine: Vec<StickerPackEntry>) -> Vec<StickerPackEntry> {
        let order = self.with_sticker_prefs(|p| p.order.clone());
        let place = |id: &str| order.iter().position(|o| o == id);
        let (mut known, new): (Vec<_>, Vec<_>) = mine.into_iter().partition(|p| place(&p.pack.pack_id).is_some());
        known.sort_by_key(|p| place(&p.pack.pack_id));
        new.into_iter().rev().chain(known).collect()
    }

    /// A pack's manifest if we've read it before (no network).
    pub(super) fn cached_pack(&self, pack: &PackRef) -> Option<StickerPackInfo> {
        self.cached_blob(&format!("p:{}", pack.pack_id)).and_then(|b| serde_json::from_slice(&b).ok())
    }

    /// Arrange our installed packs: their ids in the order we want them.
    pub fn set_sticker_order(&self, pack_ids: Vec<String>) -> CResult<()> {
        self.with_sticker_prefs(|p| p.order = pack_ids);
        self.save_sticker_prefs()
    }

    /// The stickers we sent last, newest first (Recents).
    pub fn recent_stickers(&self) -> Vec<Sticker> {
        self.with_sticker_prefs(|p| p.recents.clone())
    }

    /// A sticker we sent goes to the front of Recents.
    pub(super) fn note_sticker_sent(&self, s: &Sticker) {
        self.with_sticker_prefs(|p| {
            p.recents.retain(|r| !(r.pack.pack_id == s.pack.pack_id && r.sticker_id == s.sticker_id));
            p.recents.insert(0, s.clone());
            p.recents.truncate(RECENT_STICKERS);
        });
        if let Err(e) = self.save_sticker_prefs() {
            tracing::warn!("recent stickers: {e}");
        }
    }

    /// Stickers on the shelf that answer `query` ([`sticker_matches`]),
    /// then every sticker of a pack whose title has it. Reads each pack's
    /// manifest (once; it's kept), never its images.
    pub async fn search_stickers(&self, server: Option<&ServerId>, query: &str) -> Vec<Sticker> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        let mut direct = vec![];
        let mut by_title = vec![];
        for p in self.sticker_shelf(server).await {
            let Ok(info) = self.sticker_pack(&p.pack).await else { continue };
            let title_hit = q.chars().count() >= 2 && p.title.to_lowercase().contains(&q);
            for s in &info.stickers {
                let st = Sticker { pack: p.pack.clone(), sticker_id: s.id, emoji: s.emoji.clone() };
                if sticker_matches(&s.emoji, query) {
                    direct.push(st);
                } else if title_hit {
                    by_title.push(st);
                }
            }
        }
        direct.extend(by_title);
        direct.truncate(SEARCH_LIMIT);
        direct
    }

    /// Take an added pack out of a server's picker. A pack holding the
    /// server's emoji goes when they do (`remove_emoji`), not here.
    pub async fn remove_sticker_pack(&self, server: &ServerId, pack_id: &str) -> CResult<()> {
        let id = pack_id.to_string();
        self.edit(server, move |m| {
            if m.emoji.iter().any(|e| e.pack.pack_id == id) {
                return Err(ClientError::Invalid(word!("that pack holds this server's emoji: remove them instead").into()));
            }
            let before = m.sticker_packs.len();
            m.sticker_packs.retain(|p| p.pack.pack_id != id);
            if m.sticker_packs.len() == before {
                return Err(ClientError::Invalid(word!("that pack isn't in this server's stickers").into()));
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Move one of a server's packs to place `to` in its picker.
    pub async fn move_sticker_pack(&self, server: &ServerId, pack_id: &str, to: usize) -> CResult<()> {
        let id = pack_id.to_string();
        self.edit(server, move |m| {
            let from = m.sticker_packs.iter().position(|p| p.pack.pack_id == id).ok_or_else(|| ClientError::Invalid(word!("that pack isn't in this server's stickers").into()))?;
            let p = m.sticker_packs.remove(from);
            let to = to.min(m.sticker_packs.len());
            m.sticker_packs.insert(to, p);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// A sticker pack as its view shows it (see DESIGN.md, Stickers, The
    /// pack view): opened from the sticker `marked` (a tap on one in a
    /// message) or from a link, in `server` (None or Home: no server to
    /// add it to). A pack that can't be read still gives a view, saying
    /// why. The pack's list is kept, so it opens offline once seen.
    pub async fn sticker_pack_view(&self, pack: &PackRef, server: Option<&ServerId>, marked: Option<u32>) -> crate::views::sticker_pack::StickerPackView {
        use crate::views::sticker_pack::{build, Here};
        let info = self.sticker_pack(pack).await;
        let mine = self.installed_sticker_packs().await;
        let m = server.filter(|s| s.0 != crate::HOME).and_then(|s| self.manifest(s));
        let me = self.me();
        build(pack, info.as_ref(), marked, &mine, m.as_ref().map(|manifest| Here { manifest, me: &me }))
    }

    /// Do one of the pack view's actions, and say what was done, in the
    /// words both apps show. Add to server adds it under the view's title
    /// (everyone there sees it: [`title_to_share`]).
    ///
    /// [`title_to_share`]: crate::views::sticker_pack::StickerPackView::title_to_share
    pub async fn act_on_sticker_pack(&self, pack: &PackRef, action: crate::views::sticker_pack::PackAction, server: Option<&ServerId>) -> CResult<String> {
        use crate::views::sticker_pack::{done, PackAction};
        let view = self.sticker_pack_view(pack, server, None).await;
        let mut server_name = String::new();
        match action {
            PackAction::Install => self.install_sticker_pack(pack, true).await?,
            PackAction::Remove => self.install_sticker_pack(pack, false).await?,
            PackAction::AddToServer => {
                let sid = server.filter(|s| s.0 != crate::HOME).ok_or(ClientError::NoServer)?;
                if let Some(e) = &view.error {
                    return Err(ClientError::Invalid(e.clone().into()));
                }
                self.add_sticker_pack(sid, pack.clone(), view.title_to_share()).await?;
                server_name = self.manifest(sid).map(|m| m.name).unwrap_or_default();
            }
        }
        Ok(done(action, &view.title, &server_name))
    }

    /// One sticker's image: memory, then disk, then Signal; what comes
    /// from Signal is kept on disk so it still shows offline.
    pub async fn sticker_image(&self, pack: &PackRef, id: u32) -> CResult<Vec<u8>> {
        let key = (pack.pack_id.clone(), id);
        if let Some(b) = self.inner.sticker_cache.lock().unwrap().get(&key) {
            return Ok(b);
        }
        let blob_key = format!("s:{}:{id}", pack.pack_id);
        let bytes = match self.cached_blob(&blob_key) {
            Some(b) => b,
            None => {
                let b = self.inner.cdn.fetch("sticker", self.inner.backend.sticker_image(pack, id)).await?;
                self.keep_blob(&blob_key, &b);
                b
            }
        };
        self.inner.sticker_cache.lock().unwrap().put(key, bytes.clone());
        Ok(bytes)
    }

    pub(super) fn sticker_prefs_path(&self) -> std::path::PathBuf {
        match &self.inner.opts.data_dir {
            Some(d) => d.join("stickers.json"),
            None => std::env::temp_dir().join("signal-guilds-stickers").join(format!("{}.json", self.me().0)),
        }
    }

    fn with_sticker_prefs<T>(&self, f: impl FnOnce(&mut Prefs) -> T) -> T {
        let mut p = self.inner.sticker_prefs.lock().unwrap();
        let prefs = p.get_or_insert_with(|| read_prefs(&self.sticker_prefs_path(), self.vault()));
        f(prefs)
    }

    fn save_sticker_prefs(&self) -> CResult<()> {
        let path = self.sticker_prefs_path();
        let body = self.with_sticker_prefs(|p| serde_json::to_vec(p).expect("sticker prefs to json"));
        let io = |e: std::io::Error| ClientError::Io(e.to_string());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        self.vault().write(&path, &body).map_err(io)
    }
}

fn read_prefs(path: &Path, vault: &Vault) -> Prefs {
    vault.read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_keeps_to_its_budget_dropping_the_least_recent() {
        let mut c = ByteLru::with_budget(100);
        c.put(("a".into(), 0), vec![0; 40]);
        c.put(("a".into(), 1), vec![0; 40]);
        // Reading 0 makes 1 the oldest.
        assert!(c.get(&("a".into(), 0)).is_some());
        c.put(("a".into(), 2), vec![0; 40]);
        assert!(c.get(&("a".into(), 1)).is_none(), "the least recent went");
        assert!(c.get(&("a".into(), 0)).is_some() && c.get(&("a".into(), 2)).is_some());
        assert_eq!(c.used, 80);
        // Putting the same key again replaces it, counted once.
        c.put(("a".into(), 2), vec![0; 10]);
        assert_eq!(c.used, 50);
        // One bigger than the budget is still kept (alone): it's on screen.
        c.put(("b".into(), 0), vec![0; 500]);
        assert_eq!(c.map.len(), 1);
    }

    #[test]
    fn stickers_match_their_emoji_and_its_names() {
        assert!(sticker_matches("🦉", "🦉"));
        assert!(sticker_matches("🦉", "owl"));
        assert!(sticker_matches("🦉", "OW"));
        assert!(sticker_matches("💜", "heart"));
        assert!(sticker_matches("😊", ":blush:"));
        assert!(sticker_matches("👍🏽", "👍"), "skin tones aside");
        assert!(!sticker_matches("🦉", "o"), "one letter is too little");
        assert!(!sticker_matches("🦉", "cat"));
        assert!(!sticker_matches("", "owl"));
        assert!(!sticker_matches("🦉", "⭐"));
        // A few emoji as one text: each of them answers.
        assert!(sticker_matches("🦉💜", "heart") && sticker_matches("🦉💜", "owl"));
        assert!(sticker_matches("🦉👍🏽", "👍") && sticker_matches("🦉💜", "💜"));
        assert!(!sticker_matches("🦉💜", "cat"));
    }
}
