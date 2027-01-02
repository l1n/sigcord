//! Several files waiting above a composer, sent together (see
//! `crate::staging` and docs/design/sending-files.md, Several files at
//! once). Each goes as a message of its own, as Signal's apps send them;
//! the text is the first one's caption, and that one carries the reply.
//! Both apps send through here: the computer looped over the files itself,
//! and its thread composer had a loop of its own.

use super::*;
use crate::photo_quality::Quality;
use crate::staging::MAX_WAITING;

impl Client {
    /// Send `paths` from a chat's composer: the text as the first file's
    /// caption, and the reply (`reply_to`) on that one. Their timestamps,
    /// in order, once all are queued. Every file is checked first (and the
    /// caption, as a text is), so a refusal queues none of them, and what
    /// was waiting can wait again whole.
    pub async fn start_attachments(&self, group: &GroupId, paths: &[String], caption: &str, reply_to: Option<&MessageRef>) -> CResult<Vec<u64>> {
        self.start_attachments_at(group, paths, caption, reply_to, None).await
    }

    /// [`Client::start_attachments`], the photos among them at `photos`
    /// (None: the setting's).
    pub async fn start_attachments_at(&self, group: &GroupId, paths: &[String], caption: &str, reply_to: Option<&MessageRef>, photos: Option<Quality>) -> CResult<Vec<u64>> {
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        self.start_files(group, paths, caption, quote, None, photos)
    }

    /// [`Client::start_attachments`] from a thread's composer: each file goes
    /// in the thread, the first as a reply to `reply_to` (if it's in the
    /// thread) and the rest to its root, as a thread places what it holds.
    pub async fn start_attachments_in_thread(&self, server: &ServerId, id: &str, paths: &[String], caption: &str, reply_to: Option<&MessageRef>) -> CResult<Vec<u64>> {
        self.start_attachments_in_thread_at(server, id, paths, caption, reply_to, None).await
    }

    /// [`Client::start_attachments_in_thread`], as
    /// [`Client::start_attachments_at`].
    pub async fn start_attachments_in_thread_at(&self, server: &ServerId, id: &str, paths: &[String], caption: &str, reply_to: Option<&MessageRef>, photos: Option<Quality>) -> CResult<Vec<u64>> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        let (_, root) = self.thread_target(server, id, None)?;
        let first = self.quote_of(&g, &target)?;
        let rest = self.quote_of(&g, &root)?;
        self.start_files(&g, paths, caption, Some(first), Some(rest), photos)
    }

    fn start_files(&self, group: &GroupId, paths: &[String], caption: &str, first: Option<Quote>, rest: Option<Quote>, photos: Option<Quality>) -> CResult<Vec<u64>> {
        Ok(self.file_messages(group, paths, caption, first, rest, photos)?.into_iter().map(|m| self.queue_send(group, m, vec![]).0).collect())
    }

    /// The messages they go as, all checked, none queued.
    pub(super) fn file_messages(&self, group: &GroupId, paths: &[String], caption: &str, first: Option<Quote>, rest: Option<Quote>, photos: Option<Quality>) -> CResult<Vec<OutgoingMessage>> {
        if paths.is_empty() {
            return Err(ClientError::Invalid(word!("There are no files to send.").into()));
        }
        if paths.len() > MAX_WAITING {
            return Err(ClientError::said(|| crate::tr_n!(n = MAX_WAITING, "Up to {n} files go at once.")));
        }
        let photos = Some(photos.unwrap_or_else(|| self.photo_quality()));
        let mut msgs = Vec::with_capacity(paths.len());
        for (i, path) in paths.iter().enumerate() {
            let (caption, quote) = if i == 0 { (caption, first.clone()) } else { ("", rest.clone()) };
            msgs.push(self.file_message(group, path, caption, OutgoingMessage { quote, photos, ..Default::default() })?);
        }
        Ok(msgs)
    }
}
