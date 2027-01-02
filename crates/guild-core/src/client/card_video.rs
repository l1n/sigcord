//! The video of a link's card (docs/design/card-videos.md): once a message
//! has gone with a card of a post that has one, it follows as a message of
//! its own, which our apps play in the card. The words never wait for it.
//!
//! It's in the outbox as any message with a file is (sending.rs), so it's
//! shown on its way, tried again after it failed, and there after a
//! restart; only its file comes from the post's site first.

use super::*;
use crate::card_video::{allowed, card_at, file_name, is_mp4, posts, video_at, MAX_ANSWER};
use crate::engine::Hold;
use crate::outbox::{place_in, remove_files, CardVideo, Pending, SendProgress, SendingView};
use std::path::Path;
use std::time::Instant;

/// Before the site is asked again, once.
const AGAIN: Duration = Duration::from_secs(2);
/// How often to look whether someone's own files are still on their way.
const LOOK: Duration = Duration::from_millis(250);
/// How long a message that's being deleted waits for its video to stop or
/// to be through.
const STOPPING: Duration = Duration::from_secs(5);

impl Client {
    /// Our message at `at` has gone, with these cards: its card's video is
    /// next, if the post has one. Not after one that brought its card along
    /// (a forwarded one): link previews may be off, and then no site is
    /// asked about a link.
    pub(super) fn follow_with_video(&self, group: &GroupId, at: u64, msg: &OutgoingMessage, cards: &[crate::backend::LinkPreview]) {
        if msg.edit_of.is_some() || msg.view_once || !msg.previews.is_empty() {
            return;
        }
        let Some((card, link)) = cards.first().and_then(|c| Some((c.url.clone(), posts::Link::of(&c.url)?))) else { return };
        let Some(ask) = link.ask() else { return };
        // Nobody is asked about what won't go (roaming).
        if self.video_along(false) == 0 {
            return;
        }
        let (c, group) = (self.clone(), *group);
        self.inner.rt.spawn(async move {
            let Some(post) = c.post_at(&link, &ask).await else { return };
            let Some(video) = post.playable() else { return };
            let of = CardVideo { name: file_name(&card, "x", &post.handle), link: card, files: video.files.clone(), again: false, gone: false };
            c.queue_video(group, at, of, video.gif);
        });
    }

    async fn post_at(&self, link: &posts::Link, ask: &str) -> Option<posts::Post> {
        for wait in [None, Some(AGAIN)] {
            if let Some(w) = wait {
                tokio::time::sleep(w).await;
            }
            // (Errors quote the address, so they aren't logged.)
            match self.inner.backend.http_get(ask, MAX_ANSWER).await {
                Ok(said) => return link.read(&said),
                Err(_) => tracing::info!("couldn't ask whether a shared post has a video"),
            }
        }
        None
    }

    /// Show the video on its way in its card, and start it going.
    fn queue_video(&self, group: GroupId, at: u64, video: CardVideo, gif: bool) {
        let card = MessageRef { group, author: self.me(), sent_at: at };
        // Where it belongs nowhere, or may not go (any more), it doesn't.
        let Ok(quote) = self.quote_of(&card.group, &card) else { return };
        if self.card_gone(&card, &video.link) || self.may_post_video(&group).is_err() {
            return;
        }
        let sent_at = video_at(at);
        let msg = self.with_timer(&group, OutgoingMessage { quote: Some(quote), gif, sent_at: Some(sent_at), ..Default::default() });
        let p = Pending {
            group,
            sent_at,
            msg,
            queued_at: crate::now_ms(),
            seen: 0,
            temp: vec![],
            view: SendingView { can_cancel: true, video: true, ..Default::default() },
            progress: Some(self.progress_for(group, sent_at)),
            turn: None,
            last_emit: Instant::now(),
            place: self.place_of(&group),
            copying: false,
            moving: None,
            post: None,
            scheduled: None,
            video: Some(video),
        };
        {
            let taken = self.inner.engine.lock().unwrap().lookup(&MessageRef { sent_at, ..card }).is_some();
            let mut ob = self.inner.outbox.lock().unwrap();
            if taken || ob.get(&group, sent_at).is_some() {
                return;
            }
            ob.items.push(p);
        }
        self.save_send(&group, sent_at);
        self.emit(vec![Change::Messages { group }]);
        drop(self.spawn_attempt(group, sent_at));
    }

    /// [`Client::may_post`], but for slowmode: it's part of a message that
    /// has gone.
    pub(super) fn may_post_video(&self, group: &GroupId) -> CResult<()> {
        let hold = self.inner.engine.lock().unwrap().posting_hold(group);
        hold.filter(|h| !matches!(h, Hold::Slowmode { .. })).map_or(Ok(()), |h| Err(h.into()))
    }

    /// The message with the card has been deleted or has disappeared, or
    /// was edited to have another card, or none.
    fn card_gone(&self, card: &MessageRef, link: &str) -> bool {
        let m = self.inner.engine.lock().unwrap().lookup(card);
        m.is_none_or(|m| m.deleted || m.previews.first().is_none_or(|p| p.url != link))
    }

    /// [`Self::card_gone`] for the video sent (or to be sent) at `sent_at`.
    pub(super) fn video_orphaned(&self, group: &GroupId, sent_at: u64, video: &CardVideo) -> bool {
        video.gone || self.card_gone(&MessageRef { group: *group, author: self.me(), sent_at: card_at(sent_at) }, &video.link)
    }

    /// The same for what's in the outbox at `sent_at`, if it's a video.
    pub(super) fn unsent_orphan(&self, group: &GroupId, sent_at: u64) -> bool {
        let video = self.inner.outbox.lock().unwrap().get(group, sent_at).and_then(|p| p.video.clone());
        video.is_some_and(|v| self.video_orphaned(group, sent_at, &v))
    }

    /// Get a queued video's file, for its message. Cancelled where it's to
    /// go without a word: its card is gone, we may not post there any more,
    /// or every file the post has is too big to send along: for a card, or
    /// for the connection and what they let it cost ([`Client::video_along`]).
    pub(super) async fn fetch_video(&self, group: &GroupId, sent_at: u64, video: &CardVideo, progress: &SendProgress) -> BResult<()> {
        progress.unless_cancelled(async { self.after_own_files().await; Ok(()) }).await?;
        if self.video_orphaned(group, sent_at, video) || self.may_post_video(group).is_err() {
            return Err(BackendError::Cancelled);
        }
        let most = self.video_along(video.again);
        if most == 0 {
            return Err(BackendError::Cancelled);
        }
        let mut failed = BackendError::Cancelled;
        for url in video.files.iter().filter(|u| allowed(u)) {
            match progress.unless_cancelled(self.inner.backend.http_file(url, most)).await {
                Ok(Some(bytes)) if is_mp4(&bytes) => return self.keep_video(group, sent_at, &video.name, bytes).await,
                Ok(Some(_)) => tracing::info!("a shared post's video isn't the kind its address says"),
                Ok(None) => tracing::info!("a shared post's video is too big to send along: a smaller one is next"),
                Err(BackendError::Cancelled) => return Err(BackendError::Cancelled),
                Err(_) => failed = BackendError::Other(tr!("its site didn't send it", in "why a post's video wasn't added to its card").into()),
            }
        }
        Err(failed)
    }

    /// Someone's own photos and files go first, in any chat.
    async fn after_own_files(&self) {
        let own = |p: &Pending| p.video.is_none() && !p.msg.attachments.is_empty() && !p.view.failed();
        while self.inner.outbox.lock().unwrap().items.iter().any(own) {
            tokio::time::sleep(LOOK).await;
        }
    }

    /// The file, kept as a picked one's copy is.
    async fn keep_video(&self, group: &GroupId, sent_at: u64, name: &str, bytes: Vec<u8>) -> BResult<()> {
        let dir = self.outbox_dir().unwrap_or_else(|| std::env::temp_dir().join("outgoing").join(uuid::Uuid::new_v4().simple().to_string()));
        let path = place_in(&dir, sent_at, 0, Path::new(name));
        let total = bytes.len() as u64;
        let (vault, to) = (self.vault().clone(), path.clone());
        let written = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(to.parent().unwrap_or(&dir))?;
            vault.write(&to, &bytes)
        });
        written.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())).map_err(BackendError::Other)?;
        let kept = self.inner.outbox.lock().unwrap().get_mut(group, sent_at).map(|p| {
            p.msg.attachments = vec![path.to_string_lossy().into_owned()];
            p.temp = vec![path.clone()];
            p.view.total = total;
        });
        if kept.is_none() {
            remove_files(&[path]);
            return Err(BackendError::Cancelled);
        }
        self.save_send(group, sent_at);
        Ok(())
    }

    /// Before the message at `card` is deleted, or loses its card: the
    /// video in it goes, sent or not, so that it's never left standing
    /// alone. Ours to delete, as the message is. One that hangs, too late to
    /// stop, holds nothing up for long: its attempt takes it back once it's
    /// through (`attempt`, sending.rs).
    pub(super) async fn video_goes_first(&self, card: &MessageRef) -> CResult<()> {
        let at = video_at(card.sent_at);
        if card.author == self.me() {
            // Its attempt takes it out as it stops; too late to stop, it's
            // through in a moment.
            let going = || self.inner.outbox.lock().unwrap().get(&card.group, at).is_some_and(|p| p.video.is_some());
            let begun = Instant::now();
            while going() {
                let _ = self.discard_send(&card.group, at);
                if begun.elapsed() > STOPPING {
                    // If it's through by now, it's found below.
                    if let Some(v) = self.inner.outbox.lock().unwrap().get_mut(&card.group, at).and_then(|p| p.video.as_mut()) {
                        v.gone = true;
                    }
                    break;
                }
                if going() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
        let video = self.inner.engine.lock().unwrap().goes_with(card);
        match video {
            Some(v) => self.delete_one(&v).await,
            None => Ok(()),
        }
    }

    /// Put a card's video on its way into the card, if the page has it.
    pub(super) fn show_video_sending(&self, e: &crate::engine::Engine, p: &Pending, page: &mut [MessageView]) {
        let Some(card) = page.iter_mut().find(|m| m.is_me && !m.deleted && m.sent_at == card_at(p.sent_at)) else { return };
        // Recorded as sent a moment ago: that copy wins.
        if card.card_video.is_none() {
            card.card_video = Some(Box::new(MessageView { sending: Some(p.view.clone()), ..e.unsent_view(&p.group, &super::sending::unsent_message(e, p)) }));
        }
    }
}

/// Whether an edit to `body` keeps a card of `link`: it's the first link
/// still, as cards go (guild-presage's link_cards.rs).
pub(super) fn keeps_card(body: &str, link: &str) -> bool {
    let first = body.find("https://").map(|i| &body[i..]);
    first.and_then(|f| f.strip_prefix(link)).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || "/_-%".contains(c)))
}

#[cfg(test)]
mod tests {
    use super::keeps_card;

    #[test]
    fn an_edit_keeps_the_card_with_the_link() {
        let link = "https://fixupx.com/owls/status/21";
        for kept in ["https://fixupx.com/owls/status/21", "look: https://fixupx.com/owls/status/21!", "https://fixupx.com/owls/status/21\nand https://example.com"] {
            assert!(keeps_card(kept, link), "{kept}");
        }
        for not in ["", "never mind", "https://fixupx.com/owls/status/210", "https://example.com https://fixupx.com/owls/status/21", "fixupx.com/owls/status/21"] {
            assert!(!keeps_card(not, link), "{not}");
        }
    }
}
