//! What the expression panel shows (`picker.rs`; DESIGN.md, The expression
//! panel), from the packs this device has read, never the network: the
//! panel opens at once, and a pack not read yet is asked for by itself.

use super::*;
use crate::picker::{in_order, server_emoji_title, suggest_query, PanelPrefs, SectionKind, StickerSection};

/// Most stickers offered for what's being typed.
const SUGGESTED: usize = 12;

impl Client {
    /// The stickers' one scroll, in order.
    pub async fn sticker_sections(&self, server: Option<&ServerId>) -> Vec<StickerSection> {
        let name = server.and_then(|s| self.manifest(s)).map(|m| m.name).unwrap_or_default();
        let packs = self
            .sticker_shelf(server)
            .await
            .into_iter()
            .map(|p| {
                let stickers = self.cached_pack(&p.pack).map(|i| i.stickers.into_iter().map(|s| Sticker { pack: p.pack.clone(), sticker_id: s.id, emoji: s.emoji }).collect());
                StickerSection {
                    key: p.pack.pack_id.clone(),
                    kind: if p.emoji { SectionKind::Emoji } else { SectionKind::Pack },
                    title: if p.emoji { server_emoji_title(&name) } else { p.title },
                    pack: Some(p.pack),
                    cover: Some(p.cover),
                    stickers,
                }
            })
            .collect();
        in_order(self.recent_stickers(), packs)
    }

    /// Stickers for what's in the message box, if it asks for any
    /// ([`suggest_query`]): the ones sent lately first.
    pub async fn suggest_stickers(&self, server: Option<&ServerId>, text: &str) -> Vec<Sticker> {
        let Some(q) = suggest_query(text) else { return vec![] };
        let mut out: Vec<Sticker> = vec![];
        for s in self.sticker_sections(server).await.into_iter().filter(|s| s.kind != SectionKind::Emoji).flat_map(|s| s.stickers.unwrap_or_default()) {
            let there = out.iter().any(|o| o.pack.pack_id == s.pack.pack_id && o.sticker_id == s.sticker_id);
            if !there && stickers::sticker_matches(&s.emoji, q) {
                out.push(s);
                if out.len() == SUGGESTED {
                    break;
                }
            }
        }
        out
    }

    fn panel_prefs_path(&self) -> std::path::PathBuf {
        self.sticker_prefs_path().with_file_name(match &self.inner.opts.data_dir {
            Some(_) => "picker.json".to_string(),
            None => format!("{}-picker.json", self.me().0),
        })
    }

    pub fn panel_prefs(&self) -> PanelPrefs {
        self.vault().read(&self.panel_prefs_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn set_panel_prefs(&self, prefs: PanelPrefs) -> CResult<()> {
        let path = self.panel_prefs_path();
        let io = |e: std::io::Error| ClientError::Io(e.to_string());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        self.vault().write(&path, &serde_json::to_vec(&prefs).expect("panel prefs to json")).map_err(io)
    }
}
