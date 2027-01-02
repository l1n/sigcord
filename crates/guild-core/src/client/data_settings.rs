//! Data and storage for the apps (docs/design/storage-and-downloads.md):
//! which files come by themselves, the room everything takes, deleting
//! files here, and the chat limits. The rules and words are
//! `crate::{auto_download, storage_use, keep_messages, photo_quality}`'s.

use super::*;
use crate::auto_download::{self, Connection, Kind};
use crate::data_settings::{DataSettings, Device, Page};
use crate::keep_messages::{self, Limits};
use crate::photo_quality::Quality;
use crate::storage_use::{self, Beside, FilePage, FileRow, StoredFile, Use, Which};

/// How often the chat limits are looked at while the app runs.
const TRIM_EVERY: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub(super) struct State {
    /// What the device is connected by, as its app last said.
    connection: Mutex<Connection>,
    /// What was found when the storage page was opened: its lists are of
    /// these, less what's deleted from them since.
    found: Mutex<Arc<Vec<StoredFile>>>,
    /// When the chat limits were last looked at.
    trimmed: Mutex<Option<std::time::Instant>>,
}

/// Folders of the app's that core doesn't know: the map's tiles, and the
/// Signal library's own files.
#[derive(Clone, Debug, Default)]
pub struct Elsewhere {
    pub maps: Option<PathBuf>,
    pub other: Vec<PathBuf>,
}

impl Client {
    // ------------------------------------------------ automatic downloads

    /// The phone's connection changed, or the app has just learned it. A
    /// computer never says, and is taken to be on Wi-Fi.
    pub fn set_connection(&self, on: Connection) {
        let was = std::mem::replace(&mut *self.inner.data.connection.lock().unwrap(), on);
        if was != on {
            self.emit(vec![Change::Downloads]);
        }
    }

    pub(super) fn connection(&self) -> Connection {
        *self.inner.data.connection.lock().unwrap()
    }

    pub fn set_auto_download(&self, on: Connection, kind: Kind, yes: bool) {
        if self.inner.engine.lock().unwrap().set_auto_download(on, kind, yes) {
            self.emit(vec![Change::Downloads]);
        }
    }

    /// Whether `a`, in `chat`, may be fetched with nobody asking: it's here
    /// already, or the settings and the connection let it come. Not one the
    /// person deleted here, nor anything from someone whose message request
    /// isn't accepted. A look into the store or two: ask once per file, and
    /// again at [`Change::Downloads`].
    pub fn comes_by_itself(&self, a: &Attachment, chat: Option<&GroupId>) -> bool {
        if self.is_here(&a.id) {
            return true;
        }
        let rules = {
            let e = self.inner.engine.lock().unwrap();
            if chat.is_some_and(|g| e.is_request(g)) {
                return false;
            }
            e.data_settings().auto_download.clone()
        };
        let on = *self.inner.data.connection.lock().unwrap();
        auto_download::by_itself(&rules, on, a) && !self.store().is_some_and(|s| s.let_go(&a.id))
    }

    /// The most bytes a shared post's video may have to go along now
    /// ([`auto_download::along`]).
    pub(super) fn video_along(&self, again: bool) -> usize {
        let on = *self.inner.data.connection.lock().unwrap();
        auto_download::along(&self.data_settings().auto_download, on, again)
    }

    /// Whether a file is on this device: downloaded, or ours on its way out.
    pub fn is_here(&self, id: &str) -> bool {
        // (sending.rs's and scheduled.rs's ids.)
        id.starts_with("sending:") || id.starts_with("scheduled:") || self.store().is_some_and(|s| s.has_file(id))
    }

    /// [`Client::attachment`], for an app that draws it without being
    /// asked to: [`ClientError::NotDownloaded`] if it waits for a tap.
    pub async fn attachment_by_itself(&self, a: &Attachment, chat: Option<&GroupId>) -> CResult<Vec<u8>> {
        self.may_come(a, chat).await?;
        self.attachment(&a.id).await
    }

    /// [`Client::play_file`], likewise.
    pub async fn play_file_by_itself(&self, a: &Attachment, chat: Option<&GroupId>) -> CResult<PathBuf> {
        self.may_come(a, chat).await?;
        self.play_file(a).await
    }

    /// A file that's shown by its name alone: fetched meanwhile if it may
    /// be, so that it's here when it's opened, and after Signal's servers
    /// have dropped it.
    pub async fn fetch_ahead(&self, a: &Attachment, chat: Option<&GroupId>) -> CResult<()> {
        self.may_come(a, chat).await?;
        if !self.is_here(&a.id) {
            self.attachment(&a.id).await?;
        }
        Ok(())
    }

    /// A file for somewhere else, an update's or a bridge's: fetched, and
    /// not kept in the store as well.
    pub async fn attachment_unkept(&self, id: &str) -> CResult<Vec<u8>> {
        Ok(self.inner.cdn.fetch("attachment", self.inner.backend.attachment(id)).await?)
    }

    /// Take the files a chat's messages have out of the store (the update
    /// group's, from before they weren't kept). False: try again later.
    /// Not for the UI's thread.
    pub fn drop_files_of(&self, group: &GroupId) -> bool {
        // Its last messages may not be there yet.
        self.flush(false);
        match self.store().map(|s| s.drop_files_of(group)) {
            Some(Ok(done)) => done,
            Some(Err(e)) => {
                tracing::warn!("couldn't drop a chat's files: {e}");
                true
            }
            None => true,
        }
    }

    async fn may_come(&self, a: &Attachment, chat: Option<&GroupId>) -> CResult<()> {
        let (c, a, chat) = (self.clone(), a.clone(), chat.copied());
        let may = tokio::task::spawn_blocking(move || c.comes_by_itself(&a, chat.as_ref())).await;
        match may.map_err(|e| ClientError::Io(e.to_string()))? {
            true => Ok(()),
            false => Err(ClientError::NotDownloaded),
        }
    }

    // ----------------------------------------------------------- settings

    pub fn data_settings(&self) -> DataSettings {
        self.inner.engine.lock().unwrap().data_settings().clone()
    }

    /// One of the page's switches.
    pub fn set_data_switch(&self, which: crate::data_settings::Switch, on: bool) {
        match which {
            crate::data_settings::Switch::FetchNew => self.set_fetch_new(on),
            crate::data_settings::Switch::ShareFiles => self.set_share_files(on),
        }
    }

    pub fn data_page(&self, device: Device) -> Page {
        crate::data_settings::page(&self.data_settings(), device)
    }

    /// What photos go at unless a composer says otherwise.
    pub fn photo_quality(&self) -> Quality {
        self.inner.engine.lock().unwrap().data_settings().photos
    }

    pub fn set_photo_quality(&self, q: Quality) {
        self.inner.engine.lock().unwrap().set_photo_quality(q);
    }

    /// The question before the chat limits become `next`; None: it deletes
    /// nothing more than now.
    pub fn chat_limits_ask(&self, next: &Limits) -> Option<crate::admin_view::Confirm> {
        keep_messages::confirm(&self.data_settings().limits, next)
    }

    pub fn set_chat_limits(&self, next: Limits) {
        self.inner.engine.lock().unwrap().set_chat_limits(next);
        *self.inner.data.trimmed.lock().unwrap() = None;
        // The save loop looks at its next tick.
    }

    /// The save loop's look at the chat limits: at the start, after they
    /// change, and every so often. Not for the UI's thread.
    pub(super) fn trim_chats(&self) {
        {
            let mut last = self.inner.data.trimmed.lock().unwrap();
            if last.is_some_and(|t| t.elapsed() < TRIM_EVERY) {
                return;
            }
            *last = Some(std::time::Instant::now());
        }
        // The store says what's past them: with all that's here now.
        self.flush(false);
        // Looked for with the engine free: it's every message's key.
        let Some(p) = self.inner.engine.lock().unwrap().past_limits() else { return };
        let gone = p.find();
        if gone.is_empty() {
            return;
        }
        let ch = self.inner.engine.lock().unwrap().erase_past(p.limits, gone);
        if ch.is_empty() {
            return;
        }
        tracing::info!(chats = ch.len(), "deleted messages past the chat limits");
        if let Some(Err(e)) = self.store().map(|s| s.tidy_next_open()) {
            tracing::warn!("{e}");
        }
        self.emit(ch);
    }

    // ------------------------------------------------------------ storage

    /// What sigcord takes on this device. Reads the store through: not for
    /// the UI's thread.
    pub fn storage_use(&self, elsewhere: &Elsewhere) -> CResult<Use> {
        // What's only in memory yet would be missed.
        self.flush(false);
        let found = match self.store() {
            Some(s) => s.usage().map_err(|e| ClientError::Io(e.to_string()))?,
            None => Default::default(),
        };
        let mut beside = Beside { maps: elsewhere.maps.as_deref().map_or(0, size_of), other: elsewhere.other.iter().map(|p| size_of(p)).sum(), ..Default::default() };
        if let Some(dir) = &self.inner.opts.data_dir {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = size_of(&e.path());
                match e.file_name().to_str() {
                    Some("messages.redb") => beside.store += n,
                    Some("gifs" | "sticker_drafts") => beside.stickers += n,
                    _ => beside.other += n,
                }
            }
        }
        let u = {
            let e = self.inner.engine.lock().unwrap();
            storage_use::tally(&found, &beside, |g| e.place_title(g))
        };
        *self.inner.data.found.lock().unwrap() = Arc::new(found.files);
        Ok(u)
    }

    /// Some of the files [`Client::storage_use`] found, biggest first, from
    /// the `from`th on.
    pub fn storage_files(&self, which: &Which, from: usize) -> FilePage {
        let found = self.inner.data.found.lock().unwrap().clone();
        let all: Vec<&StoredFile> = found.iter().filter(|f| which.has(f)).collect();
        let e = self.inner.engine.lock().unwrap();
        let items: Vec<FileRow> = all
            .iter()
            .skip(from)
            .take(storage_use::PAGE)
            .map(|f| {
                let g = &f.of.group;
                let who = if f.of.author == *e.me() { tr!("You", in "yourself, in a list of people").to_string() } else { e.display_name(&f.of.author, e.locate(g).map(|(s, _)| &s.manifest)) };
                FileRow {
                    group: g.to_base64(),
                    author: f.of.author.0.clone(),
                    sent_at: f.of.sent_at,
                    server: e.locate(g).map(|(s, _)| s.manifest.server_id.0.clone()),
                    thread: e.thread_with(&f.of),
                    name: storage_use::file_name(&f.file),
                    size: f.bytes,
                    from: match crate::ids::dm_peer(g) {
                        Some(p) if p == f.of.author => who,
                        _ => tr!("{who} in {chat}", in "a file kept on this device: who sent it, and where", chat = e.place_title(g)),
                    },
                    attachment: Some(f.file.clone()),
                }
            })
            .collect();
        let next = from + items.len();
        FilePage { line: storage_use::files_line(all.len(), all.iter().map(|f| f.bytes).sum()), items, next: (next < all.len()).then_some(next) }
    }

    /// The question before those go; None if there are none.
    pub fn delete_files_ask(&self, which: &Which) -> Option<crate::admin_view::Confirm> {
        let found = self.inner.data.found.lock().unwrap().clone();
        let gone: Vec<&StoredFile> = found.iter().filter(|f| which.has(f)).collect();
        (!gone.is_empty()).then(|| storage_use::delete_confirm(&gone, now_ms()))
    }

    /// Delete those files from this device, and nothing else: their
    /// messages stay, and nobody's told. Never one that's on its way out or
    /// waits for its time: those aren't among what's found. Returns their
    /// ids, for the app to forget what it has drawn of them.
    pub fn delete_files(&self, which: &Which) -> CResult<Vec<String>> {
        let Some(store) = self.store() else { return Ok(vec![]) };
        let found = self.inner.data.found.lock().unwrap().clone();
        let (gone, stay): (Vec<StoredFile>, Vec<StoredFile>) = found.iter().cloned().partition(|f| which.has(f));
        if gone.is_empty() {
            return Ok(vec![]);
        }
        store.drop_files(&gone).map_err(|e| ClientError::Io(e.to_string()))?;
        self.drop_played(&gone);
        *self.inner.data.found.lock().unwrap() = Arc::new(stay);
        self.emit(vec![Change::Downloads]);
        Ok(gone.into_iter().map(|f| f.file.id).collect())
    }

    pub(super) fn store(&self) -> Option<Arc<crate::store::Store>> {
        self.inner.store.lock().unwrap().clone()
    }
}

/// What a file or folder takes, all of it.
fn size_of(path: &std::path::Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(path) else { return 0 };
    if !m.is_dir() {
        return if m.is_file() { m.len() } else { 0 };
    }
    std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| size_of(&e.path())).sum()
}
