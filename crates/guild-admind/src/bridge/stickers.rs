//! A Discord post's stickers as Signal's, once their guild's are the
//! server's (`emoji_sync`; see docs/design/bridges.md, Custom emoji on a
//! bridge). Each is a message of its own, for no Signal app shows both a
//! sticker and a message's words; any other sticker stays a line of words.
//! Another guild's (guests.rs) goes as its picture the first time.

use super::*;
use guild_core::backend::Sticker;
use guild_core::bridge::sticker_words;
use guild_core::client::{BridgeCard, BridgeFiles, ClientError};

/// What becomes of a post's stickers.
pub(super) struct Told {
    /// Its text without those we have.
    pub(super) content: String,
    pub(super) ours: Vec<Ours>,
    /// Other guilds' that we don't have yet: each one's picture, a file to go
    /// with the post.
    pub(super) pictures: Vec<(FileIn, String)>,
}

/// A post's sticker that we have.
pub(super) struct Ours {
    pub(super) id: u64,
    name: String,
    sticker: Sticker,
}

/// `content` without the last line that's `words`.
pub(super) fn without(content: &str, words: &str) -> String {
    let mut lines: Vec<&str> = content.split('\n').collect();
    if let Some(i) = lines.iter().rposition(|l| l.split_whitespace().eq(words.split_whitespace())) {
        lines.remove(i);
    }
    lines.join("\n")
}

impl Bridge {
    pub(super) fn stickers_in(&self, guild: u64, list: &[StickerRef], content: &str) -> Told {
        let book = self.emoji.lock().unwrap();
        let here = |id: u64| {
            let ge = book.get(&guild)?;
            let own = ge.stickers.get(&id).and_then(|s| Some((s, ge.place(id)?)));
            own.or_else(|| Some((ge.guests.stickers.get(&id)?, ge.guests.place(id)?)))
        };
        let mut told = Told { content: content.to_string(), ours: vec![], pictures: vec![] };
        for s in list {
            let words = sticker_words(&s.name);
            if let Some((state, (pack, sticker_id))) = here(s.id) {
                told.content = without(&told.content, &words);
                told.ours.push(Ours { id: s.id, name: s.name.clone(), sticker: Sticker { pack: pack.clone(), sticker_id, emoji: state.emoji.clone() } });
            } else if let Some(path) = &s.path {
                told.pictures.push((FileIn { path: path.clone(), id: Some(s.id), ..Default::default() }, words));
            }
        }
        told
    }

    /// An edited post's text without the stickers that went as more than words.
    pub(super) fn without_sent(&self, id: u64, list: &[StickerRef], content: &str) -> Result<String, String> {
        let sent = self.store.stickers(id)?;
        let there = |s: &&StickerRef| sent.iter().any(|(x, _)| *x == s.id);
        Ok(list.iter().filter(there).fold(content.to_string(), |c, s| without(&c, &sticker_words(&s.name))))
    }

    /// Send one. One that Signal won't have goes as words: whether it's a
    /// sticker there.
    pub(super) async fn post_sticker(&self, group: &GroupId, author: &str, s: &Ours, quote: Option<&MessageRef>) -> Result<(u64, bool), ClientError> {
        let sent = self.client.bridge_post_sticker(group, author, &s.name, s.sticker.clone(), quote).await;
        match sent {
            // It may be there, or come yet.
            Err(e) if !e.to_string().contains("timed out") => {
                tracing::warn!("bridge: a sticker goes as words: {e}");
                self.client.bridge_post(group, author, &sticker_words(&s.name), vec![], quote).await.map(|at| (at, false))
            }
            sent => sent.map(|at| (at, true)),
        }
    }

    /// After a post's words, its stickers; in a thread, by its first message.
    pub(super) async fn stickers_after(&self, post: u64, author: &str, list: &[Ours], group: &GroupId, thread: Option<&MessageRef>) -> Result<(), String> {
        for s in list {
            let (at, _) = self.post_sticker(group, author, s, thread).await.map_err(e2s)?;
            self.store.add_sticker(post, group, s.id, at)?;
            self.keep().await;
        }
        Ok(())
    }

    /// Whether a post is one of its stickers, and nothing else.
    pub(super) fn is_sticker(&self, id: u64, p: &Placed) -> Result<bool, String> {
        Ok(self.store.stickers(id)?.iter().any(|(_, at)| *at == p.sent_at))
    }

    /// What a post says is this now; when the message with it was sent. An
    /// edit, but not of a sticker: Signal's iPhone app takes none, and its
    /// Android app has the words in the sticker's place. So they're an answer
    /// to it.
    pub(super) async fn say(&self, id: u64, p: &Placed, author: &str, text: &str, card: Option<&BridgeCard>) -> Result<u64, ClientError> {
        if p.words.is_some() || !self.is_sticker(id, p).map_err(|e| ClientError::Invalid(e.into()))? {
            return self.client.bridge_edit_card(&p.group, p.said_at(), author, text, card).await.map(|()| p.said_at());
        }
        // Where it has a thread of its own, an answer would be in that.
        let heads = p.thread.is_none() && self.state().thread_by_root(&p.group, p.sent_at).is_some();
        let this = (!heads).then(|| p.target(&self.client.me()));
        self.client.bridge_post_card(&p.group, author, text, &BridgeFiles::default(), this.as_ref(), card).await
    }

    /// A post that's a sticker has no words, or none any more.
    pub(super) async fn unsay(&self, id: u64, mut p: Placed) -> Result<(), String> {
        let Some(at) = p.words else { return Ok(()) };
        self.video_goes(id, &p, None).await?;
        self.client.delete_message(&p.group, at).await.map_err(e2s)?;
        p.words = None;
        self.store.put(&[(id, p)])?;
        self.keep().await;
        self.keep_card(id, None, "")
    }

    /// Before a post is deleted: what else there is of it.
    pub(super) async fn stickers_go(&self, id: u64, p: &Placed) {
        let all = self.store.stickers(id).unwrap_or_default().into_iter().map(|(_, at)| at).filter(|at| *at != 0 && *at != p.sent_at);
        for at in all.chain(p.words) {
            if let Err(e) = self.client.delete_message(&p.group, at).await {
                tracing::warn!("bridge: a deleted post's sticker or words stay: {e}");
            }
        }
    }
}
