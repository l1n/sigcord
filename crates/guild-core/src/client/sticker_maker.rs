//! Making sticker packs (see DESIGN.md, Making sticker packs): where our
//! drafts live, publishing one through the backend's ordinary pack upload,
//! installing it in our Signal, and offering it to servers whose emoji we
//! manage. The drafts and pixels are `crate::sticker_maker`'s.

use super::*;
use crate::sticker_maker::{DraftView, Drafts, MakerError, PackServer};

impl Client {
    /// Our sticker pack drafts, beside our data.
    pub fn sticker_drafts(&self) -> Drafts {
        match &self.inner.opts.data_dir {
            Some(d) => Drafts::in_vault(d.join("sticker_drafts"), self.vault().clone()),
            None => Drafts::new(std::env::temp_dir().join("signal-guilds-sticker-drafts").join(&self.me().0)),
        }
    }

    /// A new draft, by us to start with.
    pub fn new_sticker_draft(&self) -> CResult<DraftView> {
        Ok(self.sticker_drafts().create(&self.display_name(&self.me()))?.view())
    }

    /// Upload a draft as a Signal sticker pack (Signal's packs can't change,
    /// so the draft is kept fixed, with its link), add it to our stickers,
    /// and keep its pictures here so it shows at once.
    pub async fn publish_sticker_draft(&self, id: &str) -> CResult<DraftView> {
        if !self.capabilities().sticker_upload {
            // Not translated: only bots have another.
            return Err(BackendError::Unsupported("sticker pack upload").into());
        }
        let drafts = self.sticker_drafts();
        let id2 = id.to_string();
        let d2 = drafts.clone();
        let upload = tokio::task::spawn_blocking(move || d2.upload(&id2)).await.map_err(|e| ClientError::Invalid(e.to_string().into()))??;
        let upload = crate::clean_media::clean_pack(upload).map_err(BackendError::from)?;
        let title = upload.title.clone();
        let info = StickerPackInfo {
            title: upload.title.clone(),
            author: upload.author.clone(),
            stickers: upload.stickers.iter().enumerate().map(|(i, (_, e))| PackSticker { id: i as u32, emoji: e.clone() }).collect(),
            cover: upload.cover.or(Some(0)),
        };
        let images: Vec<Vec<u8>> = upload.stickers.iter().map(|(b, _)| b.clone()).collect();
        let pack = self.inner.backend.upload_sticker_pack(upload).await?;
        // Packs never change: what we made is what everyone will fetch.
        if let Ok(b) = serde_json::to_vec(&info) {
            self.keep_blob(&format!("p:{}", pack.pack_id), &b);
        }
        for (i, b) in images.iter().enumerate() {
            self.keep_blob(&format!("s:{}:{i}", pack.pack_id), b);
        }
        let view = drafts.mark_published(id, pack.clone(), &title)?.view();
        match self.inner.backend.install_sticker_pack(&pack, true).await {
            // signal-cli installs what it uploads itself.
            Ok(()) | Err(BackendError::Unsupported(_)) => {}
            Err(e) => tracing::warn!("installing our new sticker pack: {e}"),
        }
        Ok(view)
    }

    /// Servers a published draft could be added to: those whose emoji we
    /// manage (a server's own packs sit beside its emoji). Named, in the
    /// server list's order.
    pub fn sticker_pack_servers(&self, id: &str) -> CResult<Vec<PackServer>> {
        let d = self.sticker_drafts().load(id)?;
        let pack = d.published.map(|p| p.pack);
        let me = self.me();
        Ok(self
            .servers()
            .into_iter()
            .filter(|s| s.id != crate::HOME)
            .filter_map(|s| {
                let m = self.manifest(&ServerId(s.id.clone()))?;
                let has_it = pack.as_ref().is_some_and(|p| m.sticker_packs.iter().any(|e| e.pack.pack_id == p.pack_id) || m.emoji.iter().any(|e| e.pack.pack_id == p.pack_id));
                m.permissions_of(&me).contains(Permissions::MANAGE_EMOJI).then(|| PackServer::new(s.id, s.name, has_it))
            })
            .collect())
    }

    /// Put a published draft's pack in a server's sticker picker, for
    /// everyone there.
    pub async fn add_sticker_draft_to_server(&self, id: &str, server: &ServerId) -> CResult<()> {
        let d = self.sticker_drafts().load(id)?;
        let p = d.published.ok_or(MakerError::NotPublished)?;
        self.add_sticker_pack(server, p.pack, &p.title).await
    }
}
