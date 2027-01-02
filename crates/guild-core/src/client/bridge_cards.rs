//! Links' cards in a bridge's posts, as Discord shows them, and the videos
//! in those (docs/design/bridges.md, Embeds). A card goes with its post, or
//! with an edit of it when Discord has it later. The video goes as any
//! card's does (docs/design/card-videos.md), from the bridge's account.
//!
//! Not translated: for whoever runs the bridge.

use super::*;
use crate::card_video::{file_name, is_mp4, posts, video_at, GIF, MAX_BYTES};
use crate::forward::Picture;
use crate::outbox::SendProgress;
use crate::photo_quality::Quality;
use std::path::{Path, PathBuf};

/// The most characters of a card that go: an embed's words may be longer
/// than any app shows.
const TITLE: usize = 300;
const WORDS: usize = 1000;

/// The card of a link in a bridged post.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeCard {
    /// As it's written in the post.
    pub url: String,
    pub title: String,
    pub description: String,
    /// A file.
    pub picture: Option<String>,
}

impl BridgeCard {
    /// Whether apps show it on a post of this text: Signal's leave out one
    /// of a link that isn't there, or without a title.
    pub fn fits(&self, text: &str) -> bool {
        self.url.starts_with("https://") && text.contains(&self.url) && !self.title.trim().is_empty()
    }
}

/// A folder that goes with what's in it.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Client {
    /// `card` on a message of this text, for the backend; nothing if it
    /// wouldn't show. A picture that can't be read is left out.
    pub(super) async fn with_card(&self, card: Option<&BridgeCard>, msg: OutgoingMessage) -> OutgoingMessage {
        let Some(c) = card.filter(|c| c.fits(&msg.body)) else { return msg };
        let picture = match &c.picture {
            Some(path) => self.card_picture(path).await.inspect_err(|e| tracing::info!("a card goes without its picture: {e}")).ok(),
            None => None,
        };
        let image = picture.as_ref().map(|p| Attachment { id: p.id.clone(), content_type: p.content_type.clone(), size: p.bytes.len() as u64, width: p.width, height: p.height, ..Default::default() });
        let cut = |s: &str, most: usize| s.trim().chars().take(most).collect::<String>();
        let preview = LinkPreview { url: c.url.clone(), title: cut(&c.title, TITLE), description: cut(&c.description, WORDS), image };
        OutgoingMessage { previews: vec![preview], pictures: picture.into_iter().collect(), ..msg }
    }

    async fn card_picture(&self, path: &str) -> Result<Picture, String> {
        let io = |e: std::io::Error| e.to_string();
        let kind = |b: &[u8]| crate::file_types::type_of_bytes(b).filter(|t| t.starts_with("image/")).ok_or("it isn't a picture");
        // Files are cleaned and measured by what their names say they are,
        // and Discord's addresses, so Fletcher's files, don't.
        let ending = crate::file_types::ext_of_type(kind(&crate::at_rest::read(path).map_err(io)?)?).ok_or("no app shows that kind")?;
        let folder = Folder(Path::new(path).with_file_name(uuid::Uuid::new_v4().simple().to_string()));
        let file = folder.0.join(format!("picture.{ending}"));
        std::fs::create_dir_all(&folder.0).and_then(|()| std::fs::copy(path, &file)).map_err(io)?;
        let ready = self.ready_files(&[file.to_string_lossy().into_owned()], Some(Quality::Standard), &SendProgress::none()).await.map_err(|e| e.to_string())?;
        let bytes = self.vault().read(&ready.paths[0]).map_err(io)?;
        let (width, height) = crate::outbox::image_size(&ready.paths[0]).ok_or("it has no size")?;
        Ok(Picture { id: format!("picture:{}", uuid::Uuid::new_v4().simple()), content_type: kind(&bytes)?.into(), bytes, width, height })
    }

    /// The cards of a message that has gone, as we keep them. signal-cli
    /// doesn't say where a picture is that it uploaded.
    pub(super) fn cards_sent(sent: Sent, msg: &OutgoingMessage) -> Sent {
        if !sent.previews.is_empty() {
            return sent;
        }
        let previews = msg.previews.iter().map(|p| LinkPreview { image: None, ..p.clone() }).collect();
        Sent { previews, ..sent }
    }

    /// Edit a bridged post (live or copied): `name` heads it again, and it
    /// has this card, or none.
    pub async fn bridge_edit_card(&self, group: &GroupId, sent_at: u64, name: &str, text: &str, card: Option<&BridgeCard>) -> CResult<()> {
        self.bridged_here(group)?;
        let msg = OutgoingMessage { body: crate::bridge::body(name, text), edit_of: Some(sent_at), ..Default::default() };
        let msg = self.with_card(card, self.with_timer(group, msg)).await;
        let sent = self.inner.backend.send_full(group, msg.clone()).await?;
        // signal-cli answers with the edit's own time.
        let sent = Self::cards_sent(Sent { sent_at, ..sent }, &msg);
        let ch = self.inner.engine.lock().unwrap().record_sent_with(*group, &msg, sent);
        self.emit(ch);
        Ok(())
    }

    /// Send the video (the file at `path`) of the card that our post from
    /// `sent_at` has, of `link`. When there's room for it: the post has gone.
    ///
    /// It isn't kept here: signal-cli doesn't say where it uploaded it, so
    /// nobody could have it from us. Whoever joins later has the card.
    pub async fn bridge_card_video(&self, group: &GroupId, sent_at: u64, path: &str, link: &str, gif: bool) -> CResult<u64> {
        self.bridged_here(group)?;
        let bad = |why: &str| ClientError::Invalid(why.to_string().into());
        let bytes = crate::at_rest::read(path).map_err(|e| ClientError::Io(e.to_string()))?;
        if bytes.len() > MAX_BYTES || !is_mp4(&bytes) {
            return Err(bad("that isn't a video that goes in a card"));
        }
        drop(bytes);
        // Under its own name, by which our apps know it.
        let folder = Folder(Path::new(path).with_file_name(uuid::Uuid::new_v4().simple().to_string()));
        let post = posts::Link::of(link);
        let (site, whose) = (if gif { GIF } else if post.is_some() { "x" } else { "link" }, post.map_or_else(|| crate::backend::host_of(link), |p| p.user));
        let file = folder.0.join(file_name(link, site, &whose));
        std::fs::create_dir_all(&folder.0).and_then(|()| std::fs::copy(path, &file)).map_err(|e| ClientError::Io(e.to_string()))?;
        let ready = self.ready_files(&[file.to_string_lossy().into_owned()], None, &SendProgress::none()).await.map_err(BackendError::from)?;

        let quote = self.quote_of(group, &MessageRef { group: *group, author: self.me(), sent_at })?;
        let msg = OutgoingMessage { quote: Some(quote), attachments: ready.paths.clone(), gif, sent_at: Some(video_at(sent_at)), turn: FilesTurn::Video, ..Default::default() };
        Ok(self.inner.backend.send_full(group, self.with_timer(group, msg)).await?.sent_at)
    }

    /// Delete the video in the card of our post from `sent_at`.
    pub async fn bridge_delete_video(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        Ok(self.inner.backend.delete(group, video_at(sent_at)).await?)
    }
}
