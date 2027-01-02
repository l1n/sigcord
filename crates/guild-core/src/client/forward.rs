//! Forwarding a message to other chats (docs/design/forwarding.md). Each
//! chat gets an ordinary message of ours by the normal way out, so its
//! permissions, slowmode, AutoMod and timer hold, and one that fails stays
//! there to retry. All the chats are asked before anything is fetched, and
//! again before anything goes: a refusal sends nothing anywhere.

use super::*;
use crate::clean_media;
use crate::engine::forward::Parts;
use crate::forward::{self, Picture};
use crate::outbox::remove_files;
use crate::share::ShareTarget;

/// Files got for a forward, removed again if it stops short.
struct Got(Vec<PathBuf>);

impl Drop for Got {
    fn drop(&mut self) {
        remove_files(&self.0);
    }
}

impl Client {
    /// Forward `r` to up to [`forward::MAX_CHATS`] chats, with `note` (as
    /// typed) after it if it says anything. Returns once it's queued in
    /// each, in words. Its files are fetched first where they aren't here,
    /// told as [`Change::Forwarding`]; [`Client::cancel_forward`] with the
    /// same `key` (the picker's own) stops that.
    pub async fn forward(&self, r: &MessageRef, to: &[GroupId], note: &str, key: &str) -> CResult<String> {
        let done = self.forward_unless_stopped(r, to, note, key).await;
        self.inner.forwards_stopped.lock().unwrap().remove(key);
        done
    }

    async fn forward_unless_stopped(&self, r: &MessageRef, to: &[GroupId], note: &str, key: &str) -> CResult<String> {
        let chats = self.forward_chats(to)?;
        self.not_yet_sent(r)?;
        let parts = self.inner.engine.lock().unwrap().forward_parts(r).ok_or_else(|| ClientError::Invalid(forward::CANT.into()))?;
        self.forward_made(&chats, &parts, note)?;

        let got = tokio::select! {
            biased;
            _ = self.forward_stopped(key) => Err(BackendError::Cancelled.into()),
            r = self.forward_files(&parts, chats.len()) => r,
        };
        let (mut files, card, contacts, pictures) = got?;

        // A while may have passed: one deleted meanwhile doesn't go, nor
        // to a chat that has closed to us.
        if self.inner.engine.lock().unwrap().forward_parts(r).is_none() {
            return Err(ClientError::Invalid(forward::CANT.into()));
        }
        let made = self.forward_made(&chats, &parts, note)?;
        if self.is_forward_stopped(key) {
            return Err(BackendError::Cancelled.into());
        }
        for ((g, msg, note), got) in made.into_iter().zip(files.iter_mut()) {
            let temp = std::mem::take(&mut got.0);
            let msg = OutgoingMessage {
                attachments: temp.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
                previews: card.iter().cloned().collect(),
                contacts: contacts.clone(),
                pictures: pictures.clone(),
                ..msg
            };
            match note {
                Some(note) => {
                    self.queue_send_before(&g, msg, temp);
                    self.note_text(&g, &note.body);
                    drop(self.queue_send(&g, note, vec![]).1);
                }
                None => drop(self.queue_send(&g, msg, temp).1),
            }
        }
        Ok(forward::sent(&chats))
    }

    /// The picker closed with its forward (`key`) still getting files:
    /// nothing goes, even if the call for it hasn't begun yet.
    pub fn cancel_forward(&self, key: &str) {
        self.inner.forwards_stopped.lock().unwrap().insert(key.into());
        self.inner.forward_stop.notify_waiters();
    }

    fn is_forward_stopped(&self, key: &str) -> bool {
        self.inner.forwards_stopped.lock().unwrap().contains(key)
    }

    async fn forward_stopped(&self, key: &str) {
        loop {
            // Listening before looking, so one between the two is heard.
            let heard = self.inner.forward_stop.notified();
            if self.is_forward_stopped(key) {
                return;
            }
            heard.await;
        }
    }

    /// The chats picked, each once, if they're ones the picker lists.
    fn forward_chats(&self, to: &[GroupId]) -> CResult<Vec<ShareTarget>> {
        let all = self.share_targets();
        let mut chats: Vec<ShareTarget> = vec![];
        for g in to {
            let id = g.to_base64();
            if chats.iter().any(|c| c.group == id) {
                continue;
            }
            match all.iter().find(|t| t.group == id) {
                Some(t) => chats.push(t.clone()),
                None => {
                    self.may_post_files(g, false)?;
                    return Err(ClientError::Invalid(forward::NO_CHAT.into()));
                }
            }
        }
        if chats.is_empty() || chats.len() > forward::MAX_CHATS {
            return Err(ClientError::said(|| forward::picked_line(0)));
        }
        Ok(chats)
    }

    /// The message for each chat (its files to come) and the note after it,
    /// past the checks a send makes there. A refusal says which chat's.
    #[allow(clippy::type_complexity)]
    fn forward_made(&self, chats: &[ShareTarget], parts: &Parts, note: &str) -> CResult<Vec<(GroupId, OutgoingMessage, Option<OutgoingMessage>)>> {
        let mut out = vec![];
        for c in chats {
            let g = group_id(&c.group)?;
            let made = self.forward_one(&g, parts, note).map_err(|e| match chats.len() {
                1 => e,
                _ => ClientError::said(|| crate::lang::because(&crate::place::chat_name(&c.kind, &c.name), &e.user_text(crate::now_ms()))),
            });
            let (msg, note) = made?;
            out.push((g, msg, note));
        }
        Ok(out)
    }

    fn forward_one(&self, g: &GroupId, parts: &Parts, note: &str) -> CResult<(OutgoingMessage, Option<OutgoingMessage>)> {
        self.may_post_files(g, false)?;
        // The two go as one, as files sent together do.
        self.slowmode_queued(g)?;
        let (body, ranges) = self.prepare_forwarded(g, parts)?;
        let of = |f: fn(&Attachment) -> bool| !parts.attachments.is_empty() && parts.attachments.iter().all(f);
        let msg = OutgoingMessage { body, ranges, sticker: parts.sticker.clone(), voice: of(|a| a.voice), gif: of(|a| a.gif), ..Default::default() };
        let (body, ranges) = self.prepare_text(g, note, true)?;
        let note = (!body.trim().is_empty()).then(|| self.with_timer(g, OutgoingMessage { body, ranges, ..Default::default() }));
        Ok((self.with_timer(g, msg), note))
    }

    /// Its files, a copy for each chat (each message removes its own once
    /// it has gone), and the pictures its card and contacts carry.
    #[allow(clippy::type_complexity)]
    async fn forward_files(&self, parts: &Parts, chats: usize) -> CResult<(Vec<Got>, Option<LinkPreview>, Vec<crate::special::ContactCard>, Vec<Picture>)> {
        let mut out: Vec<Got> = (0..chats).map(|_| Got(vec![])).collect();
        let dir = self.forward_dir().join(format!("forward-{}", uuid::Uuid::new_v4().simple()));
        for (i, a) in parts.attachments.iter().enumerate() {
            self.emit(vec![Change::Forwarding { done: i, total: parts.attachments.len(), text: forward::getting(&parts.attachments, i) }]);
            let bytes = self.attachment(&a.id).await.map_err(|e| match e {
                ClientError::Gone | ClientError::Backend(BackendError::NotFound(_) | BackendError::Forbidden(_) | BackendError::Unsupported(_)) => ClientError::said(|| forward::gone(a)),
                e => e,
            })?;
            // Someone's app may have left its place in it; ours doesn't
            // pass that on (see crate::clean_media).
            let bytes = tokio::task::spawn_blocking(move || clean_media::clean(bytes)).await.map_err(|e| ClientError::Io(e.to_string()))?.map_err(|e| ClientError::said(|| e.to_string()))?;
            // A folder of its own for each file: two may have one name.
            let paths: Vec<PathBuf> = (0..chats).map(|c| dir.with_file_name(format!("{}-{c}-{i}", dir.file_name().unwrap().to_string_lossy())).join(forward::file_name(a))).collect();
            out.iter_mut().zip(&paths).for_each(|(o, p)| o.0.push(p.clone()));
            let vault = self.vault().clone();
            tokio::task::spawn_blocking(move || write_each(&paths, &bytes, &vault)).await.map_err(|e| ClientError::Io(e.to_string()))?.map_err(|e| ClientError::Io(e.to_string()))?;
        }
        let mut pictures = vec![];
        let mut card = parts.card.clone();
        if let Some(c) = &mut card {
            c.image = self.forward_picture(c.image.take(), &mut pictures).await;
        }
        let mut contacts = parts.contacts.clone();
        for c in &mut contacts {
            c.avatar = self.forward_picture(c.avatar.take(), &mut pictures).await;
        }
        Ok((out, card, contacts, pictures))
    }

    /// `a` as a new picture among `pictures`, if we can get it: what it's
    /// on goes without it otherwise.
    async fn forward_picture(&self, a: Option<Attachment>, pictures: &mut Vec<Picture>) -> Option<Attachment> {
        let a = a.filter(|a| a.size <= forward::MAX_PICTURE)?;
        let bytes = self.attachment(&a.id).await.ok().filter(|b| !b.is_empty() && b.len() as u64 <= forward::MAX_PICTURE)?;
        let bytes = clean_media::clean(bytes).ok()?;
        let id = format!("picture:{}", uuid::Uuid::new_v4().simple());
        let size = bytes.len() as u64;
        pictures.push(Picture { id: id.clone(), content_type: a.content_type.clone(), bytes, width: a.width, height: a.height });
        Some(Attachment { id, content_type: a.content_type, size, width: a.width, height: a.height, ..Default::default() })
    }

    /// Where they wait: the outbox's own folder, so they're not copied into
    /// it again, or with no store, one like it.
    fn forward_dir(&self) -> PathBuf {
        self.outbox_dir().unwrap_or_else(|| std::env::temp_dir().join("signal-guilds-forward").join("outbox"))
    }
}

/// `bytes` at the first of `paths`, and the same file (or a copy, where the
/// disk has no links) at the rest.
fn write_each(paths: &[PathBuf], bytes: &[u8], vault: &Vault) -> std::io::Result<()> {
    for (i, p) in paths.iter().enumerate() {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        match i {
            0 => vault.write(p, bytes)?,
            _ => std::fs::hard_link(&paths[0], p).or_else(|_| std::fs::copy(&paths[0], p).map(|_| ()))?,
        }
    }
    Ok(())
}
