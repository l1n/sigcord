//! Live posts' files, for those who join later (docs/design/bridges.md, Live
//! posts' files). signal-cli uploads what it sends and fetches what it gets,
//! and never says where on Signal's servers that is, so the history we share
//! had no files a member could open. So each goes up once more ([`Uploader`]),
//! after the post is out and behind whatever else is going up, and the
//! message we keep gets its pointer. Nothing is sent to anyone for it.
//!
//! The files wait on disk, listed in the store, so a restart loses none:
//! Discord's in a folder of ours, members' where signal-cli put them. Once
//! they're up both are deleted.

use super::*;
use guild_core::backend::Attachment;
use guild_signalcli::uploads::{Trouble, What};
use store::{Kept, Later, Waiting};

/// A file that won't go is given up on once its message is this old.
const GIVE_UP: Duration = Duration::from_secs(14 * 86_400);

impl Bridge {
    /// Where Discord's files wait: Fletcher removes its own once the post is
    /// out.
    fn aside(&self) -> PathBuf {
        self.outbox.with_file_name("later")
    }

    /// A Discord post is out, with these files: they go up again.
    pub(super) fn ours_later(&self, at: &MessageRef, discord: u64, files: &[FileIn]) -> Result<(), String> {
        if files.is_empty() || self.uploads.is_none() || self.client.bridged_files(at).is_none() {
            return Ok(());
        }
        let dir = self.aside();
        std::fs::create_dir_all(&dir).map_err(e2s)?;
        let mut list = vec![];
        for (i, f) in files.iter().enumerate() {
            let name = refused::name(f).to_string();
            // It's told from its name what kind of file it is.
            let ending = std::path::Path::new(&f.path).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let here = format!("{}{ending}", uuid::Uuid::new_v4().simple());
            let to = dir.join(&here);
            if let Err(e) = std::fs::hard_link(&f.path, &to).or_else(|_| std::fs::copy(&f.path, &to).map(drop)) {
                tracing::warn!("bridge: a post's file won't be there for who joins later: {e}");
                continue;
            }
            list.push(Later { at: at.clone(), discord: Some(discord), id: f.id.unwrap_or(i as u64), file: Waiting::Ours { here, name, voice: f.voice } });
        }
        self.later(list)
    }

    /// A member's message has been passed on, with these files, each from its
    /// place in the message. `ids`: theirs on Discord, if Fletcher says.
    pub(super) fn theirs_later(&self, at: MessageRef, discord: Option<u64>, files: Vec<(usize, &Attachment)>, ids: &[u64]) -> Result<(), String> {
        if files.is_empty() || self.uploads.is_none() {
            return Ok(());
        }
        let known = ids.len() == files.len();
        let list = files.into_iter().enumerate().map(|(n, (index, a))| {
            let id = if known { ids[n] } else { index as u64 };
            Later { at: at.clone(), discord, id, file: Waiting::Theirs { index, id: a.id.clone() } }
        });
        self.later(list.collect())
    }

    fn later(&self, list: Vec<Later>) -> Result<(), String> {
        self.store.add_later(&list)?;
        self.more_later.notify_one();
        Ok(())
    }

    /// Files once more, one after the other, as posts bring them.
    pub async fn upload_later(&self) {
        let Some(up) = &self.uploads else { return };
        self.tidy_aside();
        // After the uploader's own tries, which take some 20 minutes.
        let rest = up.pace().waits.last().copied().unwrap_or(Duration::from_secs(1));
        loop {
            let (key, next) = match self.store.next_later() {
                Ok(Some(n)) => n,
                Ok(None) => {
                    self.more_later.notified().await;
                    continue;
                }
                Err(e) => return tracing::error!("bridge: no more files go up for who joins later: {e}"),
            };
            let old = now_ms() > next.at.sent_at.saturating_add(GIVE_UP.as_millis() as u64);
            let again = match self.once_more(up, &next).await {
                Err(Trouble::Later(_) | Trouble::Wait(_)) if !old => true,
                Err(e) => {
                    tracing::warn!("bridge: a post's file won't be there for who joins later: {e}");
                    false
                }
                Ok(()) => false,
            };
            if !again {
                match &next.file {
                    Waiting::Ours { here, .. } => drop(std::fs::remove_file(self.aside().join(here))),
                    Waiting::Theirs { id, .. } => up.remove_received(id),
                }
            }
            // The others come first if it's to go again.
            if let Err(e) = self.store.done_later(key, again.then_some(&next)) {
                return tracing::error!("bridge: no more files go up for who joins later: {e}");
            }
            if again {
                tokio::time::sleep(rest).await;
            }
        }
    }

    /// One file, and its pointer on its message. Nothing to do if that has
    /// been deleted, or never was history.
    async fn once_more(&self, up: &Uploader, l: &Later) -> Result<(), Trouble> {
        // The bridge hears of a member's message before the client does.
        let mut tries = 0;
        let files = loop {
            match self.client.bridged_files(&l.at) {
                Some(files) => break files,
                None if tries == 20 => return Ok(()),
                None => tries += 1,
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        let (what, bytes) = match &l.file {
            Waiting::Ours { here, name, voice } => {
                let file = self.as_uploaded(&self.aside().join(here).to_string_lossy(), name).await.map_err(Trouble::Refused)?;
                (What { content_type: file.content_type, file_name: file.file_name, dimensions: file.dimensions, voice: *voice, gif: false }, file.bytes)
            }
            Waiting::Theirs { index, id } => {
                let Some(a) = files.get(*index).filter(|a| a.id == *id) else { return Ok(()) };
                let bytes = self.client.attachment_unkept(id).await.map_err(|e| Trouble::Refused(e.to_string()))?;
                let dimensions = (a.width > 0 && a.height > 0).then_some((a.width, a.height));
                (What { content_type: a.content_type.clone(), file_name: a.file_name.clone(), dimensions, voice: a.voice, gif: a.gif }, bytes)
            }
        };
        let sent = up.upload(&what, bytes).await?;
        // It took a while: as it is now.
        let Some(mut files) = self.client.bridged_files(&l.at) else { return Ok(()) };
        let kept = Kept { id: l.id, attachment: sent.attachment.clone(), seal: sent.seal };
        if let Some(d) = l.discord {
            self.store.keep_file(d, kept.clone()).map_err(Trouble::Refused)?;
        }
        match &l.file {
            // Those that are up, in their order on Discord.
            Waiting::Ours { .. } => files = self.store.files(l.discord.unwrap_or(0)).map_err(Trouble::Refused)?.into_iter().map(|k| k.attachment).collect(),
            Waiting::Theirs { index, .. } => {
                if let Some(a) = files.get_mut(*index) {
                    *a = sent.attachment;
                }
            }
        }
        self.client.set_bridged_files(&l.at, files);
        // Once Signal has deleted it, members can have Discord's again. Not a
        // member's own: `file_again` knows only our messages.
        if matches!(l.file, Waiting::Ours { .. }) {
            self.keep_seals([&kept]);
        }
        Ok(())
    }

    /// Files set aside that nothing lists (a crash came in between).
    fn tidy_aside(&self) {
        let (Ok(dir), Ok(listed)) = (std::fs::read_dir(self.aside()), self.store.all_later()) else { return };
        for f in dir.flatten() {
            let name = f.file_name();
            if !listed.iter().any(|l| matches!(&l.file, Waiting::Ours { here, .. } if name == here.as_str())) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}
