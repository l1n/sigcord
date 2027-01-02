//! Copied messages' files: real Signal attachments, on messages that were
//! never sent (docs/design/bridges.md, Copied history). Fletcher fetches
//! each from Discord and hands it over (`file`) before the message it's on
//! (`history`); it's made ready as a live post's is, uploaded, and its
//! pointer kept here until then and after.
//!
//! Nothing of a file stays on this computer but that pointer and its seal:
//! 20 bytes that show the same file to be the same, when Signal has deleted
//! it and it's fetched again ([`Bridge::file_again`]).

use super::*;
use guild_core::backend::Attachment;
use guild_core::client::files_again::FileSource;
use guild_core::client::BridgeFile;
use guild_core::files_again::Seal;
use guild_signalcli::uploads::{same_file, seal, Pointer, What};
use store::Kept;

/// A file uploaded this long before its message is copied (the copy was
/// stopped, and goes on) goes up again: Signal deletes it after some 45 days,
/// and members need time to see it.
const STALE: Duration = Duration::from_secs(14 * 86_400);
/// How long Fletcher has to fetch a file from Discord once more.
const FETCH_WAIT: Duration = Duration::from_secs(110);

/// Weak: the client has it for good, and the bridge has the client.
struct FromDiscord(std::sync::Weak<Bridge>);

#[async_trait::async_trait]
impl FileSource for FromDiscord {
    async fn file(&self, message: &MessageRef, index: usize, file: &Attachment) -> Option<Vec<u8>> {
        self.0.upgrade()?.file_again(message, index, file).await
    }
}

fn fresh(k: &Kept) -> bool {
    let at = Pointer::of(&k.attachment.id).and_then(|p| p.upload_timestamp).unwrap_or(0);
    now_ms() < at + STALE.as_millis() as u64
}

impl Bridge {
    /// `ready`: who we are, the biggest file Signal takes, that roles, cards,
    /// who reacted and other guilds' emoji are taken, and, if copied messages' files can be
    /// uploaded, how fast that goes.
    pub(super) async fn hello(&self) -> Value {
        let mut v = json!({"aci": self.client.me().0, "max_file": seal::max_len(), "roles": true, "links": true, "cards": true, "reactions": true, "guests": true});
        let Some(up) = &self.uploads else { return v };
        match up.ready().await {
            Ok(()) => v["files"] = json!({"gap": up.gap().as_secs_f64(), "rate": up.pace().bytes}),
            Err(e) => tracing::warn!("copied messages' files go as links: {e}"),
        }
        v
    }

    /// The file at `path`, called `name` on Discord, as it's uploaded: now,
    /// or once more. Both go through here, and the name changes none of its
    /// bytes, so they're the same both times.
    pub(super) async fn as_uploaded(&self, path: &str, name: &str) -> Result<BridgeFile, String> {
        self.client.bridge_file(path, &outbox_name(Some(name))).await.map_err(e2s)
    }

    /// `file`: put a copied message's file on Signal's servers, before the
    /// message is copied. It waits its turn there, for minutes if need be.
    pub(super) async fn file(&self, f: UploadIn) -> Result<Value, String> {
        let up = self.uploads.as_ref().ok_or("files can't be uploaded here")?;
        let _one = self.one_file.lock().await;
        let had = || Ok::<_, String>(self.has_old(f.message)? || self.store.files(f.message)?.iter().any(|k| k.id == f.id && fresh(k)));
        if had()? {
            return Ok(json!({"again": true}));
        }
        let file = self.as_uploaded(&f.path, &f.filename).await?;
        let what = What { content_type: file.content_type, file_name: file.file_name, dimensions: file.dimensions, voice: f.voice, gif: false };
        let sent = up.upload(&what, file.bytes).await.map_err(e2s)?;
        self.store.keep_file(f.message, Kept { id: f.id, attachment: sent.attachment, seal: sent.seal })?;
        Ok(json!({}))
    }

    /// `files`: of these messages, which are copied already, and which files
    /// of the others' are uploaded: a copy that was stopped goes on without
    /// fetching either again.
    pub(super) fn files(&self, q: FilesOf) -> Result<Value, String> {
        let (mut done, mut have) = (vec![], vec![]);
        for m in &q.messages {
            if self.has_old(m.0)? {
                done.push(id_str(m.0));
                continue;
            }
            have.extend(self.store.files(m.0)?.iter().filter(|k| fresh(k)).map(|k| id_str(k.id)));
        }
        Ok(json!({"done": done, "have": have}))
    }

    /// A copied message's files as they go on it: those uploaded, in its
    /// order, and links to the message for the rest.
    pub(super) fn files_on(&self, message: u64, files: &[FileRef]) -> Result<(Vec<Kept>, Vec<LinkIn>), String> {
        if files.is_empty() {
            return Ok((vec![], vec![]));
        }
        let mut up = self.store.files(message)?;
        let (mut on, mut links) = (vec![], vec![]);
        for f in files {
            match up.iter().position(|k| k.id == f.id) {
                Some(i) => on.push(up.swap_remove(i)),
                None => links.push(f.link.clone()),
            }
        }
        Ok((on, links))
    }

    /// Members who ask for a copied file that Signal has deleted get it
    /// again (docs/design/files-again.md, The bridge): core answers them,
    /// with the file from here. The seals of what was copied before core
    /// took them go to it now, once.
    pub fn give_files(self: &std::sync::Arc<Self>) {
        self.client.files_from(std::sync::Arc::new(FromDiscord(std::sync::Arc::downgrade(self))));
        let given = self.store.seals_to_give().and_then(|all| match all {
            Some(all) if self.keep_seals(&all) => self.store.seals_given(),
            _ => Ok(()),
        });
        if let Err(e) = given {
            tracing::warn!("copied files' seals: {e}");
        }
    }

    /// Their messages are in core's store.
    pub(super) fn keep_seals<'a>(&self, files: impl IntoIterator<Item = &'a Kept>) -> bool {
        self.client.keep_seals(files.into_iter().filter_map(|k| Some((k.attachment.id.clone(), Seal::from_bytes(&k.seal)?))))
    }

    /// File `index` of one of Discord's messages here, which has it as
    /// `attachment`: the very bytes that were uploaded, from Discord once
    /// more. None if Discord no longer has it, or if what it has now (or what
    /// we make of it now) is anything else, which the message's digest
    /// wouldn't match.
    pub async fn file_again(&self, message: &MessageRef, index: usize, attachment: &Attachment) -> Option<Vec<u8>> {
        let again = async {
            if message.author != self.client.me() {
                return Ok(None);
            }
            let Some(id) = self.store.discord_of(&message.group, message.sent_at, None)? else { return Ok(None) };
            let Some(placed) = self.store.placed(id)?.filter(|p| !p.deleted) else { return Ok(None) };
            let Some(kept) = self.store.files(id)?.into_iter().nth(index) else { return Ok(None) };
            let mut ask = json!({"channel": id_str(placed.channel), "id": id_str(id), "file": id_str(kept.id)});
            if let Some(t) = placed.thread {
                ask["thread"] = json!(id_str(t));
            }
            let got = self.ask("fetch", ask, FETCH_WAIT).await?;
            let Some(path) = got["path"].as_str() else { return Ok(None) };
            let file = self.as_uploaded(path, "").await;
            let _ = std::fs::remove_file(path);
            let (bytes, attachment) = (file?.bytes, attachment.id.clone());
            let same = tokio::task::spawn_blocking(move || same_file(&attachment, &kept.seal, bytes.clone()).then_some(bytes));
            same.await.map_err(e2s)
        };
        again.await.unwrap_or_else(|e: String| {
            tracing::info!("a copied file couldn't be had again: {e}");
            None
        })
    }
}
