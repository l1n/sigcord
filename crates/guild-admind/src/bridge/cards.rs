//! Discord's embeds as links' cards, and the videos in them (see
//! docs/design/bridges.md, Embeds). Fletcher says which embed is a link's in
//! the words, with the post or in an edit once Discord has it, and hands the
//! video over by itself (`card_video`): it waits its turn on Signal's
//! servers, where the words never do.

use super::*;
use guild_core::backend::Attachment;
use guild_core::card_video::{card_at, is_named_for};
use guild_core::client::BridgeCard;
use serde::{Deserialize, Serialize};

/// The card a post of ours has on sigcord.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardKept {
    /// Its link.
    pub url: String,
    /// Its video is there too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
}

impl From<CardIn> for BridgeCard {
    fn from(c: CardIn) -> BridgeCard {
        BridgeCard { url: c.url, title: c.title, description: c.description, picture: c.picture }
    }
}

impl Bridge {
    /// A post has gone, or was edited, with this text and card: which it
    /// has now.
    pub(super) fn keep_card(&self, id: u64, card: Option<&BridgeCard>, text: &str) -> Result<(), String> {
        let had = self.store.card(id)?;
        let has = card.filter(|c| c.fits(text)).map(|c| CardKept { url: c.url.clone(), video: had.as_ref().is_some_and(|h| h.video && h.url == c.url) });
        if had == has { Ok(()) } else { self.store.set_card(id, has.as_ref()) }
    }

    /// Before a post is deleted, or its card is another or none (`keeps`):
    /// its video goes, so that it never stands alone.
    pub(super) async fn video_goes(&self, id: u64, p: &Placed, keeps: Option<&str>) -> Result<(), String> {
        let Some(had) = self.store.card(id)?.filter(|c| c.video && keeps != Some(c.url.as_str())) else { return Ok(()) };
        self.client.bridge_delete_video(&p.group, p.said_at()).await.map_err(e2s)?;
        self.store.set_card(id, Some(&CardKept { video: false, ..had }))
    }

    /// `card_video`: the video of a post's card, as a message of its own.
    /// It may take minutes, beside other requests, so what it's of may be
    /// gone by then.
    pub(super) async fn card_video(&self, v: CardVideoIn) -> Result<Value, String> {
        let skipped = |why: &str| Ok(json!({"skipped": why}));
        let of_it = || Ok::<_, String>((self.store.placed(v.id)?.filter(|p| p.author.is_none() && !p.deleted), self.store.card(v.id)?.filter(|c| c.url == v.url)));
        let (Some(p), card) = of_it()? else { return skipped("no such post") };
        if let Some(wait) = self.gate(&self.state(), p.channel, v.private)?.answer() {
            return Ok(wait);
        }
        match card {
            None => return skipped("no such card"),
            Some(c) if c.video => return skipped("it's there"),
            Some(_) => {}
        }
        if !self.sending_videos.lock().unwrap().insert(v.id) {
            return skipped("it's on its way");
        }
        let sent = self.client.bridge_card_video(&p.group, p.said_at(), &v.path, &v.url, v.gif).await;
        // First noted, then looked at: a delete does it the other way round,
        // so one of the two takes it back.
        let noted = match (&sent, of_it()) {
            (Ok(_), Ok((Some(_), Some(c)))) => self.store.set_card(v.id, Some(&CardKept { video: true, ..c })),
            _ => Ok(()),
        };
        self.sending_videos.lock().unwrap().remove(&v.id);
        noted?;
        let at = match sent {
            Ok(at) => at,
            Err(e) => return skipped(&e.to_string()),
        };
        if !matches!(of_it()?, (Some(_), Some(_))) {
            self.client.bridge_delete_video(&p.group, p.said_at()).await.map_err(e2s)?;
            return skipped("its post is gone, or has another card");
        }
        Ok(json!({"sent_at": at}))
    }

    /// Whether what a member sent is the video of the card in their message
    /// just before it. Discord shows that link's own embed, with the video.
    pub(super) fn is_card_video(&self, m: &MessageRef, body: &str, quote: Option<&Quote>, files: &[Attachment]) -> bool {
        let ([file], Some(q)) = (files, quote.filter(|q| q.author == m.author && q.sent_at == card_at(m.sent_at))) else { return false };
        // signal-cli doesn't tell of cards, so the link is looked for in the
        // words; in the quote's only if that's all there is, as anything
        // can be written there.
        let words = self.client.message_text(&MessageRef { sent_at: q.sent_at, ..m.clone() }).unwrap_or_else(|| q.text.clone());
        body.trim().is_empty() && file.content_type == "video/mp4" && file.file_name.as_deref().is_some_and(|n| is_named_for(n, &words))
    }
}
