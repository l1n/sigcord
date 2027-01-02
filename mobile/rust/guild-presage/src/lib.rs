//! signal-guilds backend on presage (libsignal-service-rs + libsignal).
//!
//! presage's `Manager` and store futures are not `Send`, while
//! `guild_core::Backend` needs `Send + Sync` with `Send` futures. So presage
//! lives on its own thread (a current-thread tokio runtime plus a `LocalSet`)
//! and [`PresageBackend`] talks to it over channels: commands in, events out.
//!
//! Group administration (create, add/remove, roles, title, description,
//! announcement-only, leave, our own member label) and sticker pack upload
//! are built here on top of libsignal-service-rs's `GroupsManager`/
//! `GroupOperations` and push service, since presage itself only consumes
//! groups. See [`admin`] and [`stickers`].

pub mod admin;
mod app_payload;
pub mod at_rest;
mod block_list;
pub mod call_link_sync;
mod call_links;
mod cdn;
mod challenge;
mod chats;
mod claim;
mod conflict;
mod contacts;
mod download;
mod ended;
mod group_send;
mod link_cards;
mod linking;
pub mod mapping;
mod names;
mod new_group;
mod notify_profiles;
mod own_key;
mod pack_list;
mod phone_files;
mod profile;
mod profile_misses;
mod reconnect;
mod report_spam;
mod restore;
mod retry;
pub mod same_file;
pub mod stickers;
mod send_log;
mod session_lock;
mod spam_token;
mod stored_group;
mod stories;
mod tap;
pub mod transfer;
mod timers;
mod unsaved;
#[cfg(test)]
mod unsaved_tests;
mod upload;
mod view_once;
mod viewed;
mod web;

#[cfg(test)]
mod connect_tests;
#[cfg(test)]
mod live_map;
#[cfg(test)]
mod made_up;
#[cfg(test)]
mod offline;
#[cfg(test)]
mod props;
#[cfg(test)]
mod sessions_tests;
#[cfg(test)]
mod sim;

use async_trait::async_trait;
use std::ops::ControlFlow;
use guild_core::{lang, tr};
use guild_core::at_rest::Vault;
use guild_core::backend::*;
use guild_core::files_again::Seal;
use guild_core::ids::{now_ms, Aci, GroupId, GroupRef, MessageRef, PackRef};
use presage::libsignal_service::configuration::ServiceConfiguration;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::prelude::Uuid;
use presage::libsignal_service::protocol::ServiceId;
use presage::libsignal_service::sender::AttachmentSpec;
use presage::manager::Registered;
use presage::model::messages::Received;
use presage::proto::sync_message::Content as SyncContent;
use presage::proto::{data_message, DataMessage, EditMessage, GroupContextV2};
use presage::store::ContentsStore;
use presage::Manager;
use presage_store_sqlite::{OnNewIdentity, SqliteStore};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub use mapping::group_id_of;

pub(crate) type Mgr = Manager<SqliteStore, Registered>;
type Reply<T> = oneshot::Sender<BResult<T>>;

/// The sites `http_get` follows redirects within: GIPHY (GIF search) and
/// OpenFreeMap (the friend map's tiles).
const REDIRECT_SITES: [&str; 2] = ["giphy.com", "openfreemap.org"];

/// Whether a redirect to `to` may be followed: https, on one of those
/// sites (and nowhere else).
fn redirect_ok(to: &reqwest::Url) -> bool {
    to.scheme() == "https" && to.host_str().is_some_and(|h| REDIRECT_SITES.iter().any(|s| h == *s || h.strip_suffix(s).is_some_and(|p| p.ends_with('.'))))
}

/// A plain web GET of at most `max` bytes, following redirects only to
/// GIPHY's or OpenFreeMap's own hosts over https. Asks for gzip, which
/// halves a map tile. (By hand: reqwest's own feature would turn it on for
/// every client in the app, those talking to Signal included.)
pub(crate) async fn http_get(url: &str, max: usize) -> BResult<Vec<u8>> {
    get(url, max, None).await?.ok_or_else(|| BackendError::Other(tr!("too big", in "why a picture or a page on the web wasn't loaded").into()))
}

/// [`http_get`], or None for more than `max` bytes, and `within` a time of
/// its own: a video isn't a page.
async fn get(url: &str, max: usize, within: Option<std::time::Duration>) -> BResult<Option<Vec<u8>>> {
    // reqwest's errors quote the URL, and with it a search, a place or a
    // link someone sent: not for the debug log (docs/design/debug-log.md).
    let lost = |e: reqwest::Error| {
        web::failed();
        other(e.without_url())
    };
    let mut ask = web::client()?.get(url).header(reqwest::header::ACCEPT_ENCODING, "gzip");
    if let Some(t) = within {
        ask = ask.timeout(t);
    }
    let mut resp = ask.send().await.map_err(lost)?;
    if !resp.status().is_success() {
        return Err(BackendError::Other(format!("HTTP {}", resp.status())));
    }
    if resp.content_length().is_some_and(|n| n as usize > max) {
        return Ok(None);
    }
    let gzipped = resp.headers().get(reqwest::header::CONTENT_ENCODING).is_some_and(|e| e.as_bytes().eq_ignore_ascii_case(b"gzip"));
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(lost)? {
        body.extend_from_slice(&chunk);
        if body.len() > max {
            return Ok(None);
        }
    }
    if !gzipped {
        return Ok(Some(body));
    }
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(flate2::read::GzDecoder::new(&body[..]), max as u64 + 1), &mut out).map_err(other)?;
    Ok((out.len() <= max).then_some(out))
}

pub(crate) fn other(e: impl std::fmt::Display) -> BackendError {
    let why = e.to_string();
    let dir = STORE_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if guild_core::at_rest::is_full(&why, dir.as_deref()) {
        tracing::warn!("the storage is full: {why}");
        return BackendError::Full;
    }
    BackendError::Other(why)
}

/// Where the last account opened is, to ask about its disk.
static STORE_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

enum Cmd {
    HistorySettled,
    CatchUp,
    /// Core has this one and all before it on its disk (unsaved.rs).
    Saved(u64),
    /// Someone takes events now: connect and receive.
    Listen,
    LinkAgain(Reply<()>),
    /// About importing a Signal backup.
    Backup(transfer::backup::Ask),
    Groups(Reply<Vec<GroupInfo>>),
    Contacts(Reply<Vec<Contact>>),
    Send(GroupId, OutgoingMessage, guild_core::outbox::SendProgress, Reply<Sent>),
    React(GroupId, MessageRef, String, bool, Reply<u64>),
    Delete(GroupId, u64, Reply<()>),
    Typing(GroupId, bool, Reply<()>),
    StickerImage(PackRef, u32, Reply<Vec<u8>>),
    StickerPack(PackRef, Reply<StickerPackInfo>),
    InstalledPacks(Reply<Vec<(PackRef, String)>>),
    InstallPack(PackRef, bool, Reply<()>),
    Attachment(String, Reply<(Vec<u8>, Option<Seal>)>),
    FindSeal(String, Vec<u8>, Reply<Option<Seal>>),
    PutAgain(String, Vec<u8>, Seal, Reply<String>),
    AskPhone(MessageRef, Reply<()>),
    CreateGroup(String, String, Vec<Aci>, Reply<GroupRef>),
    CreatePlainGroup(NewPlainGroup, Reply<GroupRef>),
    UpdateGroup(GroupId, GroupChange, Reply<()>),
    LeaveGroup(GroupId, Reply<()>),
    GroupRevision(GroupId, Reply<u32>),
    UploadStickers(StickerUpload, Reply<PackRef>),
    SetLabel(GroupId, Option<String>, String, Reply<()>),
    MarkRead(Vec<MessageRef>, bool, Reply<()>),
    ViewOnceOpened(MessageRef, Reply<()>),
    CallLinkUpdated(guild_core::backend::SyncedLink, Reply<()>),
    MarkViewed(Vec<MessageRef>, bool, Reply<()>),
    /// Answer a message request, or block (Block) or unblock (Accept).
    Answer(Aci, RequestAnswer, Reply<()>),
    SafetyNumber(Aci, Reply<String>),
    InvitePreview(String, Reply<InvitePreview>),
    GroupAvatar(GroupId, Reply<Option<Vec<u8>>>),
    Profile(Aci, Reply<Profile>),
    Avatar(Aci, Reply<Option<Vec<u8>>>),
    SetProfile(Box<ProfileUpdate>, Reply<()>),
    SendCallSignal(Aci, Option<u32>, guild_core::backend::CallSignal, Reply<()>),
    CallKeys(Aci, Reply<guild_core::backend::CallKeys>),
    CallRelays(Reply<Vec<guild_core::backend::CallRelay>>),
    GroupCallAuth(GroupId, Reply<guild_core::backend::GroupCallAuth>),
    CallLinkAuth(Vec<u8>, Reply<guild_core::backend::CallLinkAuth>),
    CallLinkCreateAuth(Vec<u8>, Vec<u8>, Reply<guild_core::backend::CallLinkCreateAuth>),
    LookupUsername(String, Reply<Option<Aci>>),
    LookupUsernameLink(String, Reply<Option<Aci>>),
    JoinByLink(String, Reply<InvitePreview>),
    /// Any other data message to a group (votes, pins, admin deletes).
    Data(GroupId, Box<DataMessage>, Reply<u64>),
    /// Read (never write) Signal's chat folders, pins, archive and mutes.
    ChatOrganisation(Reply<guild_core::chats::ChatOrganisation>),
    /// One of our apps' payloads, in a NullMessage, or to ourselves in a
    /// bare sync message (app_payload.rs).
    AppPayload(Aci, Vec<u8>, Carry, Reply<()>),
    /// Answer Signal's spam check: token, captcha (challenge.rs).
    AnswerChallenge(String, String, Reply<()>),
    /// View, post or delete a story (stories.rs).
    Story(stories::StoryCmd),
    /// Report spam to Signal, or who invited us (report_spam.rs).
    Spam(report_spam::SpamCmd),
}

/// A linked Signal device driven by presage.
pub struct PresageBackend {
    me: Aci,
    tx: mpsc::UnboundedSender<Cmd>,
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<BackendEvent>>,
    /// Whether anyone has asked for an event yet (`Cmd::Listen`).
    listening: std::sync::atomic::AtomicBool,
}

async fn open_store(path: &Path, vault: &Vault) -> anyhow::Result<SqliteStore> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        *STORE_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_owned());
    }
    let url = format!("sqlite://{}", path.display());
    // A plain one opens as it is, whatever the vault (at_rest moves it).
    let key = vault.signal_db_key(path)?;
    Ok(SqliteStore::open_with_passphrase(&url, key.as_deref(), OnNewIdentity::Trust).await?)
}

/// The store at `path`, if this thread has it to itself (claim.rs).
async fn open_claimed(claimed: anyhow::Result<()>, path: &Path, vault: &Vault) -> anyhow::Result<SqliteStore> {
    claimed?;
    let store = open_store(path, vault).await?;
    OPENED.set(Some(store.clone()));
    Ok(store)
}

thread_local! {
    /// The store this presage thread opened, to close when it stops.
    static OPENED: std::cell::RefCell<Option<SqliteStore>> = const { std::cell::RefCell::new(None) };
}

/// Closes what this thread opened. Only dropped, a pool's connections close
/// on threads of their own, perhaps after the claim is let go, and whoever
/// has the database next (at_rest.rs, which moves it) finds it still open.
/// One that sqlx was still opening isn't waited for: it has written nothing.
async fn close_opened() {
    let Some(store) = OPENED.take() else { return };
    match tokio::time::timeout(Duration::from_secs(5), presage::store::Store::close(&store)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!("closing the Signal database: {e}"),
        Err(_) => tracing::warn!("the Signal database is taking long to close; letting it go"),
    }
}

/// Run `f` on a LocalSet, then drop all it left running, so that's gone
/// before the database is let go. Dropped inside the runtime: a query cut off
/// midway gives its connection back by spawning a task, which panics outside
/// one, and then the database isn't closed.
fn run_to_end(rt: &tokio::runtime::Runtime, f: impl std::future::Future<Output = ()>) {
    let local = tokio::task::LocalSet::new();
    local.block_on(rt, f);
    let _in_runtime = rt.enter();
    drop(local);
}

/// Run `f` on a dedicated thread with a current-thread runtime and LocalSet,
/// once the thread has the database at `db` to itself (claim.rs); `f` is
/// told if it hasn't. The claim, and with it the database's session lock,
/// lasts until the thread has stopped.
fn spawn_presage_thread<F, Fut>(db: PathBuf, f: F)
where
    F: FnOnce(anyhow::Result<()>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + 'static,
{
    std::thread::Builder::new()
        .name("presage".into())
        // libsignal's futures are deep, and unoptimized builds keep every
        // level's locals on the stack: creating a group overflowed Rust's
        // default 2 MB. This is address space, not memory: only the pages
        // actually touched are committed.
        .stack_size(64 << 20)
        .spawn(move || {
            // Reporting tokens, read off the websocket frames this thread
            // reads (spam_token.rs).
            let _frames = spam_token::watch();
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            let (claim, claimed) = match rt.block_on(claim::claim(&db, claim::WAIT)) {
                Ok(c) => {
                    session_lock::use_lock(c.lock());
                    (Some(c), Ok(()))
                }
                Err(e) => (None, Err(e)),
            };
            run_to_end(&rt, f(claimed));
            rt.block_on(close_opened());
            drop(rt);
            drop(claim);
        })
        .expect("spawn presage thread");
}

fn me_of(m: &Mgr) -> Aci {
    mapping::aci_of(m.registration_data().service_ids.aci)
}

impl PresageBackend {
    /// Open an already-linked store. `Ok(None)` if the store has no registration.
    pub async fn open(db_path: &Path) -> anyhow::Result<Option<PresageBackend>> {
        Self::open_in(db_path, &Vault::plain()).await
    }

    /// [`PresageBackend::open`], its database and files written as `vault`
    /// says (guild_core::at_rest).
    pub async fn open_in(db_path: &Path, vault: &Vault) -> anyhow::Result<Option<PresageBackend>> {
        let vault = vault.clone();
        let path: PathBuf = db_path.to_owned();
        let (ready_tx, ready_rx) = oneshot::channel::<anyhow::Result<Option<Aci>>>();
        let (tx, rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        spawn_presage_thread(path.clone(), move |claimed| async move {
            let store = match open_claimed(claimed, &path, &vault).await {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            if transfer::run::Files::new(&path, &vault).linking_again() {
                let _ = ready_tx.send(Ok(None));
                return;
            }
            match Manager::load_registered(store).await {
                Ok(m) => {
                    let _ = ready_tx.send(Ok(Some(me_of(&m))));
                    run_actor(m, rx, ev_tx, &path, &vault).await;
                }
                Err(presage::Error::NotYetRegisteredError) => {
                    let _ = ready_tx.send(Ok(None));
                }
                Err(e) => {
                    // Not translated: what to tell us, as the store says it.
                    let _ = ready_tx.send(Err(anyhow::anyhow!("loading presage store: {e}")));
                }
            }
        });
        Ok(ready_rx.await??.map(|me| PresageBackend { me, tx, events: tokio::sync::Mutex::new(ev_rx), listening: Default::default() }))
    }

    /// Link as a secondary device. Calls `on_url` with each sgnl://linkdevice
    /// URL to show as a QR code, then resolves once the phone has scanned one.
    pub async fn link(
        db_path: &Path,
        device_name: &str,
        on_url: impl FnMut(String) + Send + 'static,
    ) -> anyhow::Result<PresageBackend> {
        let on_url = std::sync::Mutex::new(on_url);
        Self::link_in(db_path, &Vault::plain(), device_name, &Default::default(), &Default::default(), move |w| {
            if let guild_core::linking::Waiting::Code(c) = w {
                (on_url.lock().unwrap())(c.url);
            }
        })
        .await
    }

    /// [`PresageBackend::link`], written as `vault` says. `say` hears what to
    /// show while nobody has scanned a code; `fresh` asks for a new one.
    /// What goes wrong is a [`guild_core::linking::Trouble`]. Dropping it
    /// gives up on the codes, until `registered` is set: from then on the link is
    /// kept, whoever still waits for it, and the next `open` uses it.
    pub async fn link_in(
        db_path: &Path,
        vault: &Vault,
        device_name: &str,
        registered: &guild_core::linking::Registered,
        fresh: &guild_core::linking::Fresh,
        say: impl Fn(guild_core::linking::Waiting) + Send + 'static,
    ) -> anyhow::Result<PresageBackend> {
        let vault = vault.clone();
        let (registered, fresh) = (registered.clone(), fresh.clone());
        let path: PathBuf = db_path.to_owned();
        let name = device_name.to_string();
        let (ready_tx, ready_rx) = oneshot::channel::<anyhow::Result<Aci>>();
        let (tx, rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        // Dropping this future (the caller gave up on the code) drops
        // `_alive`, which stops the linking on presage's thread and closes
        // its socket: nobody can link with a code no one is waiting on.
        let (_alive, gave_up) = oneshot::channel::<()>();
        spawn_presage_thread(path.clone(), move |claimed| async move {
            let store = match open_claimed(claimed, &path, &vault).await {
                Ok(s) => s,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            // Linked before, perhaps as someone else.
            let before = {
                use presage::store::StateStore as _;
                store.load_registration_data().await.ok().flatten().map(|r| r.service_ids.aci)
            };
            let linking = linking::link(&path, store, name, &fresh, say, |reg| {
                if reg.ephemeral_backup_key().is_some() {
                    registered.with_history();
                }
                registered.set();
                transfer::run::registered(&transfer::run::Files::new(&path, &vault), reg);
            });
            let linked = match futures::future::select(Box::pin(linking), gave_up).await {
                futures::future::Either::Left((done, _)) => done,
                futures::future::Either::Right((_, linking)) if registered.get() => {
                    // Signal has this device already: finish saving it.
                    linking.await
                }
                futures::future::Either::Right(_) => {
                    tracing::info!("linking cancelled");
                    return;
                }
            };
            match linked {
                Ok(m) => {
                    if before.is_some_and(|b| b != m.registration_data().service_ids.aci) {
                        tracing::info!("another account than before: dropping its contacts and groups");
                        let mut s = m.store().clone();
                        if let Err(e) = s.clear_contents().await {
                            tracing::warn!("could not drop the last account's contacts and groups: {e}");
                        }
                    }
                    if ready_tx.send(Ok(me_of(&m))).is_err() {
                        tracing::info!("linked, though nobody waited for it any more; it's used when the account is next opened");
                        return;
                    }
                    run_actor(m, rx, ev_tx, &path, &vault).await;
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e.into()));
                }
            }
        });
        let me = ready_rx.await??;
        Ok(PresageBackend { me, tx, events: tokio::sync::Mutex::new(ev_rx), listening: Default::default() })
    }

    async fn data(&self, group: &GroupId, dm: DataMessage) -> BResult<()> {
        let g = *group;
        let dm = Box::new(dm);
        self.call(move |r| Cmd::Data(g, dm, r)).await.map(|_| ())
    }

    // Not translated: ours, or Signal's, and nothing a person can mend.
    async fn call<T>(&self, make: impl FnOnce(Reply<T>) -> Cmd) -> BResult<T> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(make(reply)).map_err(|_| other("presage thread has stopped"))?;
        rx.await.map_err(|_| other("presage thread dropped the request"))?
    }
}

#[async_trait]
impl Backend for PresageBackend {
    fn me(&self) -> Aci {
        self.me.clone()
    }

    fn capabilities(&self) -> Capabilities {
        // All three are implemented here (`admin`, `stickers`) on top of
        // libsignal-service-rs, not by presage itself.
        Capabilities { group_admin: true, sticker_upload: true, member_labels: true }
    }

    async fn next_event(&self) -> Option<BackendEvent> {
        if !self.listening.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let _ = self.tx.send(Cmd::Listen);
        }
        self.events.lock().await.recv().await
    }

    fn may_change_account(&self) -> bool {
        true
    }

    async fn link_again(&self) -> BResult<()> {
        self.call(Cmd::LinkAgain).await
    }

    async fn open_backup(&self, folder: std::sync::Arc<dyn guild_core::backup_import::Folder>, key: Option<guild_core::backup_import::RecoveryKey>, stop: guild_core::backup_import::Stop) -> Result<std::sync::Arc<dyn guild_core::backup_import::OpenBackup>, guild_core::backup_import::Refusal> {
        transfer::backup::open_folder(&self.tx, folder, key, stop).await
    }

    async fn history_settled(&self) {
        let _ = self.tx.send(Cmd::HistorySettled);
    }

    fn saved(&self, up_to: u64) {
        let _ = self.tx.send(Cmd::Saved(up_to));
    }

    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        self.call(Cmd::Groups).await
    }

    async fn contacts(&self) -> BResult<Vec<Contact>> {
        self.call(Cmd::Contacts).await
    }

    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        Ok(self.send_full(group, msg).await?.sent_at)
    }

    async fn send_full(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        let g = *group;
        self.call(move |r| Cmd::Send(g, msg, guild_core::outbox::SendProgress::none(), r)).await
    }

    async fn send_tracked(&self, group: &GroupId, msg: OutgoingMessage, progress: guild_core::outbox::SendProgress) -> BResult<Sent> {
        let g = *group;
        self.call(move |r| Cmd::Send(g, msg, progress, r)).await
    }

    /// `send` stamps the data message and its envelope with `msg.sent_at`.
    fn keeps_sent_at(&self) -> bool {
        true
    }

    fn tells_connected(&self) -> bool {
        true
    }

    fn catch_up(&self) {
        let _ = self.tx.send(Cmd::CatchUp);
    }

    async fn react(&self, group: &GroupId, target: &MessageRef, emoji: &str, remove: bool) -> BResult<u64> {
        let (g, t, e) = (*group, target.clone(), emoji.to_string());
        self.call(move |r| Cmd::React(g, t, e, remove, r)).await
    }

    async fn delete(&self, group: &GroupId, target_sent_at: u64) -> BResult<()> {
        let g = *group;
        self.call(move |r| Cmd::Delete(g, target_sent_at, r)).await
    }

    async fn vote(&self, group: &GroupId, poll: &MessageRef, options: &[u32], count: u32) -> BResult<()> {
        let dm = DataMessage {
            poll_vote: Some(data_message::PollVote {
                target_author_aci_binary: Some(uuid_bytes(&poll.author)?),
                target_sent_timestamp: Some(poll.sent_at),
                option_indexes: options.to_vec(),
                vote_count: Some(count),
            }),
            required_protocol_version: Some(data_message::ProtocolVersion::Polls as u32),
            ..Default::default()
        };
        self.data(group, dm).await
    }

    async fn end_poll(&self, group: &GroupId, sent_at: u64) -> BResult<()> {
        let dm = DataMessage {
            poll_terminate: Some(data_message::PollTerminate { target_sent_timestamp: Some(sent_at) }),
            required_protocol_version: Some(data_message::ProtocolVersion::Polls as u32),
            ..Default::default()
        };
        self.data(group, dm).await
    }

    async fn pin(&self, group: &GroupId, target: &MessageRef, pinned: bool, duration: Option<u32>) -> BResult<()> {
        use data_message::pin_message::PinDuration;
        let (author, ts) = (Some(uuid_bytes(&target.author)?), Some(target.sent_at));
        let dm = if pinned {
            let pin_duration = Some(duration.map(PinDuration::PinDurationSeconds).unwrap_or(PinDuration::PinDurationForever(true)));
            DataMessage {
                pin_message: Some(data_message::PinMessage { target_author_aci_binary: author, target_sent_timestamp: ts, pin_duration }),
                ..Default::default()
            }
        } else {
            DataMessage {
                unpin_message: Some(data_message::UnpinMessage { target_author_aci_binary: author, target_sent_timestamp: ts }),
                ..Default::default()
            }
        };
        self.data(group, dm).await
    }

    async fn set_dm_timer(&self, group: &GroupId, timer: Option<u32>) -> BResult<()> {
        let dm = DataMessage {
            flags: Some(data_message::Flags::ExpirationTimerUpdate as u32),
            // 0 turns it off; presage adds the version.
            expire_timer: Some(timer.unwrap_or(0)),
            ..Default::default()
        };
        self.data(group, dm).await
    }

    async fn admin_delete(&self, group: &GroupId, target: &MessageRef) -> BResult<()> {
        let dm = DataMessage {
            admin_delete: Some(data_message::AdminDelete {
                target_author_aci_binary: Some(uuid_bytes(&target.author)?),
                target_sent_timestamp: Some(target.sent_at),
            }),
            ..Default::default()
        };
        self.data(group, dm).await
    }

    async fn mark_read(&self, _group: &GroupId, read: &[MessageRef], receipts: bool) -> BResult<()> {
        let read = read.to_vec();
        self.call(move |r| Cmd::MarkRead(read, receipts, r)).await
    }

    async fn view_once_opened(&self, target: &MessageRef) -> BResult<()> {
        let t = target.clone();
        self.call(move |r| Cmd::ViewOnceOpened(t, r)).await
    }

    async fn call_link_updated(&self, root_key: &[u8], passkey: &[u8]) -> BResult<()> {
        let link = guild_core::backend::SyncedLink { root_key: root_key.to_vec(), passkey: passkey.to_vec(), deleted_at: 0 };
        self.call(move |r| Cmd::CallLinkUpdated(link, r)).await
    }

    async fn mark_viewed(&self, viewed: &[MessageRef], receipts: bool) -> BResult<()> {
        let viewed = viewed.to_vec();
        self.call(move |r| Cmd::MarkViewed(viewed, receipts, r)).await
    }

    async fn story_viewed(&self, author: &Aci, sent_at: u64, receipts: bool) -> BResult<()> {
        let a = author.clone();
        self.call(move |r| Cmd::Story(stories::StoryCmd::Viewed(a, sent_at, receipts, r))).await
    }

    async fn send_story(&self, story: &guild_core::stories::OutgoingStory) -> BResult<Option<guild_core::backend::Attachment>> {
        let s = Box::new(story.clone());
        self.call(move |r| Cmd::Story(stories::StoryCmd::Post(s, r))).await
    }

    async fn delete_story(&self, sent_at: u64, group: Option<&GroupId>, to: &[Aci]) -> BResult<()> {
        let (g, to) = (group.copied(), to.to_vec());
        self.call(move |r| Cmd::Story(stories::StoryCmd::Delete(sent_at, g, to, r))).await
    }

    async fn safety_number(&self, peer: &Aci) -> BResult<String> {
        let peer = peer.clone();
        self.call(move |r| Cmd::SafetyNumber(peer, r)).await
    }

    async fn profile(&self, who: &Aci) -> BResult<Profile> {
        let who = who.clone();
        self.call(move |r| Cmd::Profile(who, r)).await
    }

    async fn avatar(&self, who: &Aci) -> BResult<Option<Vec<u8>>> {
        let who = who.clone();
        self.call(move |r| Cmd::Avatar(who, r)).await
    }

    async fn set_profile(&self, update: &ProfileUpdate) -> BResult<()> {
        let u = Box::new(update.clone());
        self.call(move |r| Cmd::SetProfile(u, r)).await
    }

    async fn lookup_username(&self, username: &str) -> BResult<Option<Aci>> {
        let u = username.to_string();
        self.call(move |r| Cmd::LookupUsername(u, r)).await
    }

    async fn lookup_username_link(&self, link: &str) -> BResult<Option<Aci>> {
        let l = link.to_string();
        self.call(move |r| Cmd::LookupUsernameLink(l, r)).await
    }

    async fn call_keys(&self, peer: &Aci) -> BResult<guild_core::backend::CallKeys> {
        let p = peer.clone();
        self.call(move |r| Cmd::CallKeys(p, r)).await
    }

    async fn group_call_auth(&self, group: &GroupId) -> BResult<guild_core::backend::GroupCallAuth> {
        let g = group.clone();
        self.call(move |r| Cmd::GroupCallAuth(g, r)).await
    }

    async fn call_relays(&self) -> BResult<Vec<guild_core::backend::CallRelay>> {
        self.call(Cmd::CallRelays).await
    }

    async fn call_link_auth(&self, root_key: &[u8]) -> BResult<guild_core::backend::CallLinkAuth> {
        let k = root_key.to_vec();
        self.call(move |r| Cmd::CallLinkAuth(k, r)).await
    }

    async fn call_link_create_auth(&self, root_key: &[u8], room_id: &[u8]) -> BResult<guild_core::backend::CallLinkCreateAuth> {
        let (k, room) = (root_key.to_vec(), room_id.to_vec());
        self.call(move |r| Cmd::CallLinkCreateAuth(k, room, r)).await
    }

    /// For a calling engine: an ordinary Signal message to `peer`.
    async fn send_call_signal(&self, peer: &Aci, to_device: Option<u32>, signal: guild_core::backend::CallSignal) -> BResult<()> {
        let p = peer.clone();
        self.call(move |r| Cmd::SendCallSignal(p, to_device, signal, r)).await
    }

    /// Straight to the web (core asks only for GIPHY, OpenFreeMap's map
    /// tiles and Open-Meteo's weather), not through Signal: no account
    /// credentials go with it.
    async fn http_get(&self, url: &str, max: usize) -> BResult<Vec<u8>> {
        http_get(url, max).await
    }

    /// As [`Backend::http_get`], with the time a file of that size needs.
    async fn http_file(&self, url: &str, max: usize) -> BResult<Option<Vec<u8>>> {
        get(url, max, Some(cdn::limit(Some(max as u64)))).await
    }

    /// In a 1:1 NullMessage, which Signal's apps drop unseen (to our own
    /// other devices, in an otherwise empty sync message).
    async fn send_app_payload(&self, to: &Aci, bytes: Vec<u8>) -> BResult<()> {
        self.send_app_payload_as(to, bytes, Carry::Urgent).await
    }

    async fn send_app_payload_as(&self, to: &Aci, bytes: Vec<u8>, carry: Carry) -> BResult<()> {
        let to = to.clone();
        self.call(move |r| Cmd::AppPayload(to, bytes, carry, r)).await
    }


    async fn group_avatar(&self, group: &GroupId) -> BResult<Option<Vec<u8>>> {
        let g = *group;
        self.call(move |r| Cmd::GroupAvatar(g, r)).await
    }

    async fn invite_preview(&self, url: &str) -> BResult<InvitePreview> {
        let url = url.to_string();
        self.call(move |r| Cmd::InvitePreview(url, r)).await
    }

    async fn join_by_link(&self, url: &str) -> BResult<InvitePreview> {
        let url = url.to_string();
        self.call(move |r| Cmd::JoinByLink(url, r)).await
    }

    async fn set_blocked(&self, who: &Aci, blocked: bool) -> BResult<()> {
        let (who, answer) = (who.clone(), if blocked { RequestAnswer::Block } else { RequestAnswer::Accept });
        self.call(move |r| Cmd::Answer(who, answer, r)).await
    }

    async fn answer_request(&self, peer: &Aci, answer: RequestAnswer) -> BResult<()> {
        let peer = peer.clone();
        self.call(move |r| Cmd::Answer(peer, answer, r)).await
    }

    async fn typing(&self, group: &GroupId, started: bool) -> BResult<()> {
        let g = *group;
        self.call(move |r| Cmd::Typing(g, started, r)).await
    }

    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef> {
        let (t, d, m) = (title.to_string(), description.to_string(), members.to_vec());
        self.call(move |r| Cmd::CreateGroup(t, d, m, r)).await
    }

    async fn create_plain_group(&self, new: NewPlainGroup) -> BResult<GroupRef> {
        self.call(move |r| Cmd::CreatePlainGroup(new, r)).await
    }

    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        let g = *group;
        self.call(move |r| Cmd::UpdateGroup(g, change, r)).await
    }

    async fn leave_group(&self, group: &GroupId) -> BResult<()> {
        let g = *group;
        self.call(move |r| Cmd::LeaveGroup(g, r)).await
    }

    async fn group_revision(&self, group: &GroupId) -> Option<u32> {
        let g = *group;
        self.call(move |r| Cmd::GroupRevision(g, r)).await.ok()
    }

    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef> {
        self.call(move |r| Cmd::UploadStickers(upload, r)).await
    }

    async fn sticker_pack(&self, pack: &PackRef) -> BResult<StickerPackInfo> {
        let p = pack.clone();
        self.call(move |r| Cmd::StickerPack(p, r)).await
    }

    async fn sticker_image(&self, pack: &PackRef, sticker_id: u32) -> BResult<Vec<u8>> {
        let p = pack.clone();
        self.call(move |r| Cmd::StickerImage(p, sticker_id, r)).await
    }

    async fn installed_sticker_packs(&self) -> BResult<Vec<(PackRef, String)>> {
        self.call(Cmd::InstalledPacks).await
    }

    async fn chat_organisation(&self) -> BResult<Option<guild_core::chats::ChatOrganisation>> {
        self.call(Cmd::ChatOrganisation).await.map(Some)
    }

    async fn answer_challenge(&self, token: &str, captcha: &str) -> BResult<()> {
        let (t, c) = (token.to_string(), captcha.to_string());
        self.call(move |r| Cmd::AnswerChallenge(t, c, r)).await
    }

    async fn report_spam(&self, sender: &Aci, server_guids: &[String]) -> BResult<()> {
        let (a, g) = (sender.clone(), server_guids.to_vec());
        self.call(move |r| Cmd::Spam(report_spam::SpamCmd::Report(a, g, r))).await
    }

    async fn group_inviter(&self, group: &GroupId) -> BResult<Option<Aci>> {
        let g = *group;
        self.call(move |r| Cmd::Spam(report_spam::SpamCmd::Inviter(g, r))).await
    }

    async fn spam_reported(&self, chat: &GroupId, block: bool) -> BResult<()> {
        let c = *chat;
        self.call(move |r| Cmd::Spam(report_spam::SpamCmd::Sync(c, block, r))).await
    }

    async fn install_sticker_pack(&self, pack: &PackRef, install: bool) -> BResult<()> {
        let p = pack.clone();
        self.call(move |r| Cmd::InstallPack(p, install, r)).await
    }

    async fn attachment(&self, id: &str) -> BResult<Vec<u8>> {
        Ok(self.attachment_sealed(id).await?.0)
    }

    async fn attachment_sealed(&self, id: &str) -> BResult<(Vec<u8>, Option<Seal>)> {
        let id = id.to_string();
        self.call(move |r| Cmd::Attachment(id, r)).await
    }

    fn file_mark(&self, id: &str) -> Option<[u8; 32]> {
        same_file::mark(id)
    }

    fn file_uploaded_at(&self, id: &str) -> Option<u64> {
        same_file::uploaded_at(id)
    }

    fn file_place(&self, id: &str) -> Option<String> {
        same_file::place(id)
    }

    fn file_at(&self, id: &str, place: &str) -> Option<String> {
        same_file::at(id, place)
    }

    async fn find_seal(&self, id: &str, bytes: Vec<u8>) -> BResult<Option<Seal>> {
        let id = id.to_string();
        self.call(move |r| Cmd::FindSeal(id, bytes, r)).await
    }

    async fn put_again(&self, id: &str, bytes: Vec<u8>, seal: Seal) -> BResult<String> {
        let id = id.to_string();
        self.call(move |r| Cmd::PutAgain(id, bytes, seal, r)).await
    }

    async fn ask_phone(&self, message: &MessageRef) -> BResult<()> {
        let m = message.clone();
        self.call(move |r| Cmd::AskPhone(m, r)).await
    }

    async fn set_member_label(&self, group: &GroupId, emoji: Option<&str>, text: &str) -> BResult<()> {
        let (g, e, t) = (*group, emoji.map(str::to_owned), text.to_string());
        self.call(move |r| Cmd::SetLabel(g, e, t, r)).await
    }
}

// ------------------------------------------------------------------ actor

/// State shared by the tasks on the presage thread.
#[derive(Default)]
pub(crate) struct State {
    /// Retry receipts' rate limits (retry.rs).
    retry: retry::Limits,
    /// Asked the phone (this run) to resend our installed sticker packs.
    asked_packs: std::cell::Cell<bool>,
    /// Group id -> master key, for every group in the store.
    keys: RefCell<HashMap<GroupId, [u8; 32]>>,
    /// Last group revision, announcement-only flag and whether it has ended
    /// that we told the client about (None = left).
    emitted: RefCell<HashMap<[u8; 32], Option<(u32, Option<bool>, Option<bool>)>>>,
    /// Whose names we've looked up (names.rs).
    names: names::Names,
    /// Lazily built group administration context.
    pub(crate) admin: tokio::sync::Mutex<Option<admin::Admin>>,
    /// Identity keys we've reported, so each is told once (and again only
    /// if it changes).
    identities: RefCell<HashMap<Uuid, Vec<u8>>>,
    /// Today's group credentials' answer (call links read it).
    call_link_creds: RefCell<Option<(u64, Vec<u8>)>>,
    /// Signal's chat organisation as last read from its storage service.
    chats: chats::Cache,
    /// Our installed sticker packs' list (pack_list.rs).
    packs: pack_list::Packs,
    /// Profiles recently found missing (profile_misses.rs).
    misses: profile_misses::Misses,
    /// Groups stored without announcement-only, fetched once (stored_group.rs).
    filled: stored_group::Tried,
    /// Start the connection over (`Backend::catch_up`).
    catch_up: tokio::sync::Notify,
}

/// Take this device off the account, before linking again. If it can't be
/// done (offline, or unlinked already), the phone's list keeps an entry the
/// person can remove there.
async fn unlink(m: &Mgr) {
    match tokio::time::timeout(Duration::from_secs(10), m.unlink_self()).await {
        Ok(Ok(())) => tracing::info!("unlinked from Signal, to link again"),
        Ok(Err(e)) => tracing::warn!("couldn't unlink from Signal: {}", group_send::plain(&e.to_string())),
        Err(_) => tracing::warn!("couldn't unlink from Signal in time"),
    }
}

async fn run_actor(m: Mgr, mut rx: mpsc::UnboundedReceiver<Cmd>, ev: mpsc::UnboundedSender<BackendEvent>, db: &Path, vault: &Vault) {
    let files = transfer::run::Files::new(db, vault);
    transfer::run::carry_on(&m, &files, &ev);
    let st = Rc::new(State::default());
    st.packs.keep_beside(db, vault);
    send_log::keep_beside(db, vault);
    spam_token::keep_beside(db, vault);
    let me = me_of(&m);
    timers::forget_unknown(&m).await;
    emit_store(&m, &ev, &st).await;
    let online = {
        #[cfg(test)]
        let on = offline::at(db).is_none();
        #[cfg(not(test))]
        let on = true;
        on
    };
    if online && files.setting_up() {
        // Contacts, groups, pins and folders from storage (restore.rs).
        tokio::task::spawn_local(restore::after_link(m.clone(), ev.clone(), st.clone(), files.clone()));
    }
    // The receive loop may start the connection over with new state
    // (reconnect.rs); commands from then on use it.
    let cur = Rc::new(RefCell::new(m));
    // Not before someone takes what comes: Signal forgets a message once we
    // have it, and core may only start once a question is answered (a backup
    // to restore, just after linking). Closing the app then lost them all.
    let mut receiving = Some(receive_loop(cur.clone(), ev.clone(), st.clone(), me));
    while let Some(cmd) = rx.recv().await {
        if let Cmd::Listen = cmd {
            if let (true, Some(r)) = (online, receiving.take()) {
                tokio::task::spawn_local(r);
            }
            continue;
        }
        if let Cmd::Saved(up_to) = cmd {
            tokio::task::spawn_local(unsaved::let_go(cur.borrow().clone(), up_to));
            continue;
        }
        if let Cmd::HistorySettled = cmd {
            transfer::run::settled(&files);
            continue;
        }
        if let Cmd::CatchUp = cmd {
            st.catch_up.notify_one();
            continue;
        }
        if let Cmd::LinkAgain(r) = cmd {
            let m = cur.borrow().clone();
            if online {
                unlink(&m).await;
            }
            let _ = r.send(files.link_again().map_err(other));
            continue;
        }
        let (m, ev, st) = (cur.borrow().clone(), ev.clone(), st.clone());
        tokio::task::spawn_local(async move { handle(m, cmd, ev, st).await });
    }
    tracing::info!("presage backend dropped; stopping");
}

/// How loudly to report being cut off from Signal. A drop that heals
/// itself in seconds is routine (Wi-Fi changes, sleep, the server
/// recycling sockets), so it is INFO; only an outage someone should look
/// at is an ERROR.
fn outage_level(down_for: Duration, refused: bool) -> tracing::Level {
    if refused || down_for >= Duration::from_secs(600) {
        tracing::Level::ERROR
    } else if down_for >= Duration::from_secs(120) {
        tracing::Level::WARN
    } else {
        tracing::Level::INFO
    }
}

fn report_outage(down_for: Duration, refused: bool, what: &str) {
    let secs = down_for.as_secs();
    match outage_level(down_for, refused) {
        tracing::Level::ERROR => tracing::error!(down_for_s = secs, "cannot reach Signal: {what}"),
        tracing::Level::WARN => tracing::warn!(down_for_s = secs, "still reconnecting to Signal: {what}"),
        _ => tracing::info!(down_for_s = secs, "connection to Signal dropped ({what}); reconnecting"),
    }
}

async fn receive_loop(cur: Rc<RefCell<Mgr>>, ev: mpsc::UnboundedSender<BackendEvent>, st: Rc<State>, me: Aci) {
    let mut m = cur.borrow().clone();
    let (saved, contacts) = mpsc::unbounded_channel();
    tokio::task::spawn_local(names::listen(cur.clone(), ev.clone(), st.clone(), contacts));
    // Waits, and when to start over from scratch (reconnect.rs).
    let mut retry = reconnect::Retry::default();
    let mut watch = reconnect::Watch::new();
    // When the current outage began, if we are in one.
    let mut down_since: Option<Instant> = None;
    // Times in a row Signal said this device isn't one of the account's.
    let mut refusals = 0;
    loop {
        let (mut through, mut asked) = (false, false);
        // Each time: `m` may be new, started over from scratch.
        m.contact_saved().tell(saved.clone());
        match m.receive_messages().await {
            Ok(stream) => {
                refusals = 0;
                // Taking turns with sends (session_lock.rs).
                let mut stream = session_lock::serialized(stream, m.hold_messages().clone());
                loop {
                    let got = match session_lock::next_until(&mut stream, &st.catch_up).await {
                        session_lock::Next::Got(got) => got,
                        session_lock::Next::Ended => break,
                        session_lock::Next::Asked => {
                            asked = true;
                            break;
                        }
                    };
                    let handling = async {
                        let (item, seen) = match got {
                            session_lock::Got::Item(item, seen) => (item, seen),
                            session_lock::Got::Failed(seen) => {
                                // We couldn't decrypt theirs: ask them to send it again.
                                tokio::task::spawn_local(retry::on_failure(m.clone(), st.retry.clone(), seen));
                                return ControlFlow::Continue(());
                            }
                        };
                        match item {
                            Received::QueueEmpty => {
                                retry.through();
                                through = true;
                                purge_presage_messages(&m).await;
                                if let Some(t) = down_since.take() {
                                    tracing::info!(down_for_s = t.elapsed().as_secs(), "reconnected to Signal");
                                }
                                if ev.send(BackendEvent::Connection { connected: true }).is_err() {
                                    return ControlFlow::Break(());
                                }
                                st.names.connected();
                                emit_store(&m, &ev, &st).await;
                            }
                            Received::DecryptionError(sender) => {
                                // They couldn't decrypt ours and asked again (a
                                // sealed one of theirs we couldn't open came as
                                // Got::Failed too).
                                if seen.retry.is_some() {
                                    tokio::task::spawn_local(retry::on_request(m.clone(), st.retry.clone(), sender, seen));
                                }
                            }
                            Received::Content(c, place) => {
                                let sender = mapping::aci_of(c.metadata.sender.raw_uuid());
                                let ts = c.metadata.client_timestamp.timestamp_millis().max(0) as u64;
                                // What it comes to, for the app.
                                let mut events = vec![];
                                let sender_uuid = c.metadata.sender.raw_uuid();
                                if sender != me {
                                    report_identity(&m, &ev, &st, sender_uuid).await;
                                    spam_token::opened(sender_uuid, c.metadata.server_guid);
                                }
                                // Our apps' own payloads (the friend map), in
                                // NullMessages or (from our other devices) bare
                                // sync messages; Signal's own are ignored.
                                // (An envelope without the server's time says 0.)
                                let took = Some(c.metadata.server_timestamp.timestamp_millis()).filter(|t| *t > 0).map_or(ts, |t| t as u64);
                                events.extend(app_payload::event_of(&me, &sender, u32::from(c.metadata.sender_device), took, &c.body));
                                // Call signaling, for a calling engine, with the
                                // device it came from.
                                if let ContentBody::CallMessage(cm) = &c.body {
                                    events.extend(mapping::call_signals(&sender, u32::from(c.metadata.sender_device), ts, cm));
                                }
                                // presage has already stored any group change:
                                // pass it on first, so the message is taken by
                                // the group as it now is (an announcement-only
                                // group's rule; see DESIGN.md, Announcement-only
                                // groups).
                                let group = mapping::data_message_of(&c.body).and_then(|d| Some((mapping::master_key_of(d)?, d.group_v2.as_ref()?)));
                                if let Some((mk, ctx)) = group {
                                    let end = ctx.group_change.as_ref().and_then(|_| ended::ends(&ServiceConfiguration::from(m.registration_data().signal_servers).zkgroup_server_public_params, ctx));
                                    if let Some(revision) = end {
                                        ended::keep(m.store(), mk, revision).await;
                                    }
                                    emit_group(&m, &ev, &st, mk).await;
                                    if end.is_some() {
                                        events.push(BackendEvent::GroupEnded { group: group_id_of(&mk), at: took });
                                    }
                                    names::spoke(&m, &ev, &st, mk, sender_uuid).await;
                                }
                                events.extend(block_list::event_of(&mut m.store().clone(), &c.body).await);
                                for mut e in mapping::map_content(&me, sender, ts, &c.body) {
                                    report_spam::stamp(&mut e, &me, c.metadata.server_guid);
                                    match &e {
                                        BackendEvent::RequestAnswered { peer, answer } => apply_answer(&m, peer, *answer).await,
                                        // With read receipts off, Signal's apps ignore viewed ones too.
                                        BackendEvent::Viewed { .. } if !m.settings().read_receipts => continue,
                                        _ => {}
                                    }
                                    events.push(e);
                                }
                                if let ContentBody::SynchronizeMessage(s) = &c.body {
                                    if !matches!(s.content, Some(SyncContent::Sent(_))) {
                                        // contacts, storage manifest changes, ...
                                        emit_store(&m, &ev, &st).await;
                                    }
                                }
                                // The client reads chat folders and pins again.
                                if chats::storage_changed(&c.body) {
                                    events.push(BackendEvent::StorageChanged);
                                }
                                // Another of our devices changed our profile.
                                if mapping::aci_of(sender_uuid) == me && profile::local_profile_changed(&c.body) {
                                    profile::forget_own(&m).await;
                                    events.push(BackendEvent::ProfileChanged { who: me.clone() });
                                }
                                // presage has saved its own copy; ours is the one the
                                // app uses (and expires). Don't keep a second.
                                let copy = presage::store::Thread::try_from(&*c).ok();
                                if !unsaved::hand_on(&m, &ev, place, copy.map(|t| (t, ts)), events).await {
                                    return ControlFlow::Break(());
                                }
                            }
                        }
                        ControlFlow::Continue(())
                    };
                    // presage may be in the middle of a write, which what
                    // we do here would wait for.
                    let (flow, ()) = futures::join!(handling, stream.settle());
                    if flow.is_break() {
                        return;
                    }
                }
                let since = *down_since.get_or_insert_with(Instant::now);
                if !asked {
                    // Not translated: for the log.
                    report_outage(since.elapsed(), false, "message stream ended");
                    if !through {
                        retry.failed();
                    }
                }
            }
            Err(e) => {
                let since = *down_since.get_or_insert_with(Instant::now);
                // 401/403: Signal no longer accepts this device (unlinked
                // from the phone, or deregistered). Retrying won't fix that.
                let text = e.to_string();
                // Not translated: read, not said.
                let refused = ["401", "403", "Unauthorized", "Forbidden"].iter().any(|k| text.contains(k));
                report_outage(since.elapsed(), refused, &reconnect::chain(&e));
                refusals = if refused { refusals + 1 } else { 0 };
                // Twice, before telling the person it's over.
                if refusals == 2 && ev.send(BackendEvent::Unlinked).is_err() {
                    return;
                }
                retry.failed();
            }
        }
        st.names.disconnected();
        if ev.send(BackendEvent::Connection { connected: false }).is_err() {
            return;
        }
        let change = if asked { Some(reconnect::Change::Asked) } else { retry.pause(&mut watch, &st.catch_up).await };
        if let Some(c) = change {
            tracing::info!("{c}: reconnecting to Signal now");
        }
        if change.is_some() || retry.from_scratch() {
            if let Some(fresh) = reconnect::from_scratch(&m).await {
                tracing::debug!("starting the connection to Signal over, as a new process would");
                m = fresh;
                *cur.borrow_mut() = m.clone();
                download::forget_client();
                // Group admin keeps a socket and a client of its own; one in
                // use is let be (it starts over by itself on a socket error).
                if let Ok(mut admin) = st.admin.try_lock() {
                    *admin = None;
                }
            }
        }
    }
}

/// presage keeps every message it receives in its own database, forever:
/// disappearing timers aren't applied there. The app keeps (and expires)
/// its own copy, so empty presage's. Threads stay: presage keeps each
/// chat's timer on them.
async fn purge_presage_messages(m: &Mgr) {
    use presage::store::Thread;
    let mut s = m.store().clone();
    let mut threads: Vec<Thread> = vec![];
    if let Ok(groups) = m.store().groups().await {
        threads.extend(groups.flatten().map(|(mk, _)| Thread::Group(mk)));
    }
    if let Ok(contacts) = m.store().contacts().await {
        threads.extend(contacts.flatten().map(|c| Thread::Contact(ServiceId::Aci(c.uuid.into()))));
    }
    for t in &threads {
        if let Err(e) = s.clear_thread(t).await {
            tracing::debug!("could not clear presage's messages for a thread: {e}");
        }
    }
}

/// Emit contacts and any group whose revision changed since last time.
async fn emit_store(m: &Mgr, ev: &mpsc::UnboundedSender<BackendEvent>, st: &Rc<State>) {
    let mut people = vec![];
    match m.store().contacts().await {
        Ok(it) => {
            for c in it.flatten() {
                let _ = ev.send(BackendEvent::Contact { contact: mapping::contact_of(&c) });
                people.extend(names::nameless(&c));
            }
        }
        Err(e) => tracing::warn!("reading contacts: {e}"),
    }
    match m.store().groups().await {
        Ok(it) => {
            for (mk, g) in it.flatten() {
                emit_group(m, ev, st, mk).await;
                people.extend(names::people_of(&g));
            }
        }
        Err(e) => tracing::warn!("reading groups: {e}"),
    }
    names::resolve(m, ev, st, people);
    // Including any change from the phone's storage (where blocks live).
    match block_list::people(m.store()).await {
        Ok(acis) => drop(ev.send(BackendEvent::BlockedList { acis: acis.into_iter().collect() })),
        Err(e) => tracing::warn!("reading the blocked list: {e}"),
    }
}

pub(crate) async fn emit_group(m: &Mgr, ev: &mpsc::UnboundedSender<BackendEvent>, st: &Rc<State>, mk: [u8; 32]) {
    let gid = group_id_of(&mk);
    st.keys.borrow_mut().insert(gid, mk);
    let left = m.store().is_group_left(mk).await.unwrap_or(false);
    let group = match m.store().group(mk).await {
        Ok(Some(g)) => g,
        _ => return,
    };
    let me = m.registration_data().service_ids.aci();
    let present = !left && (group.is_member(&me) || group.pending_members.iter().any(|p| p.uuid == Uuid::from(me)));
    let now = present.then_some((group.revision, group.announcements_only, group.terminated));
    let before = st.emitted.borrow_mut().insert(mk, now);
    if before == Some(now) {
        return;
    }
    if now.is_none() {
        if matches!(before, Some(Some(_))) {
            let _ = ev.send(BackendEvent::GroupLeft { group: gid });
        }
        return;
    }
    let _ = ev.send(BackendEvent::GroupUpdated { info: mapping::group_info(&mk, &group) });
    names::resolve(m, ev, st, names::people_of(&group));
    // Stored before our presage kept all of it: learn the rest once.
    if stored_group::lacks_flag(&group, &me) {
        stored_group::fill(m, ev, st, mk);
    }
}

// Not translated: ours, or Signal's, and nothing a person can mend.
async fn profile_target(m: &Mgr, who: &Aci) -> BResult<(presage::libsignal_service::protocol::Aci, presage::libsignal_service::prelude::ProfileKey)> {
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let uuid = mapping::uuid_of(who).ok_or_else(|| other("bad ACI"))?;
    let aci = presage::libsignal_service::protocol::Aci::from(uuid);
    let key = admin::profile_key_of(m, aci)
        .await
        .ok_or_else(|| BackendError::NotFound("their profile key (no shared group or contact yet)".into()))?;
    Ok((aci, key))
}

/// Someone's profile: presage keeps a copy for a while.
async fn profile(m: &mut Mgr, ev: &mpsc::UnboundedSender<BackendEvent>, who: &Aci) -> BResult<Profile> {
    let (aci, key) = profile_target(m, who).await?;
    let before = names::stored(m.store(), (aci, key)).await;
    let p = m.retrieve_profile_by_uuid(aci, key).await.map_err(other)?;
    if aci != m.registration_data().service_ids.aci() {
        names::renamed(m.store(), ev, aci, before, p.name.as_ref().map(|n| n.to_string())).await;
    }
    let clean = |s: Option<String>| s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let (given_name, family_name) = match &p.name {
        Some(n) => (clean(Some(n.given_name.clone())), clean(n.family_name.clone())),
        None => (None, None),
    };
    Ok(Profile {
        name: clean(p.name.map(|n| n.to_string())),
        about: clean(p.about),
        about_emoji: clean(p.about_emoji),
        has_avatar: p.avatar.is_some_and(|a| !a.is_empty()),
        given_name,
        family_name,
    })
}

/// Their photo, decrypted with their profile key (presage caches it).
async fn avatar(m: &mut Mgr, who: &Aci) -> BResult<Option<Vec<u8>>> {
    let (aci, key) = profile_target(m, who).await?;
    m.retrieve_profile_avatar_by_uuid(aci.into(), key).await.map_err(other)
}

pub(crate) async fn master_key(m: &Mgr, st: &State, g: &GroupId) -> BResult<[u8; 32]> {
    if let Some(k) = st.keys.borrow().get(g) {
        return Ok(*k);
    }
    let groups = m.store().groups().await.map_err(other)?;
    for (mk, _) in groups.flatten() {
        st.keys.borrow_mut().insert(group_id_of(&mk), mk);
    }
    st.keys.borrow().get(g).copied().ok_or_else(|| BackendError::NotFound("group".into()))
}

async fn revision(m: &Mgr, mk: [u8; 32]) -> u32 {
    m.store().group(mk).await.ok().flatten().map(|g| g.revision).unwrap_or(0)
}

async fn handle(m: Mgr, cmd: Cmd, ev: mpsc::UnboundedSender<BackendEvent>, st: Rc<State>) {
    match cmd {
        // `run_actor`'s.
        Cmd::HistorySettled | Cmd::CatchUp | Cmd::Saved(_) | Cmd::Listen | Cmd::LinkAgain(_) => {}
        Cmd::Backup(ask) => transfer::backup::answer(&m, ask).await,
        Cmd::Groups(r) => {
            let _ = r.send(list_groups(&m, &st).await);
        }
        Cmd::Contacts(r) => {
            let res = m.store().contacts().await.map_err(other).map(|it| it.flatten().map(|c| mapping::contact_of(&c)).collect());
            let _ = r.send(res);
        }
        Cmd::Send(g, msg, progress, r) => {
            let _ = r.send(send(m, &st, g, msg, &progress).await);
        }
        Cmd::React(g, target, emoji, remove, r) => {
            let res = async {
                // Not translated: ours, or Signal's, and nothing a person can mend.
                let author = mapping::uuid_of(&target.author).ok_or_else(|| other("bad target author"))?;
                let dm = DataMessage {
                    reaction: Some(data_message::Reaction {
                        emoji: Some(emoji),
                        remove: Some(remove),
                        target_author_aci: Some(author.to_string()),
                        target_author_aci_binary: Some(author.as_bytes().to_vec()),
                        target_sent_timestamp: Some(target.sent_at),
                    }),
                    ..Default::default()
                };
                send_data(m, &st, g, dm).await
            }
            .await;
            let _ = r.send(res);
        }
        Cmd::Delete(g, target, r) => {
            let dm = DataMessage {
                delete: Some(data_message::Delete { target_sent_timestamp: Some(target) }),
                ..Default::default()
            };
            let _ = r.send(send_data(m, &st, g, dm).await.map(|_| ()));
        }
        Cmd::Typing(g, started, r) => {
            // Answered at once: to a group it goes to each member in turn,
            // and nothing should wait on that (group_send.rs).
            let _ = r.send(Ok(()));
            group_send::typing(m, &st, g, started).await;
        }
        Cmd::StickerPack(pack, r) => {
            let res = async {
                let pid = hex::decode(&pack.pack_id).map_err(other)?;
                let key = hex::decode(&pack.pack_key).map_err(other)?;
                let man = cdn::within(cdn::limit(None), async { m.sticker_pack_manifest(&pid, &key).await.map_err(other) }).await?;
                Ok(StickerPackInfo {
                    title: man.title,
                    author: man.author,
                    stickers: man.stickers.into_iter().map(|s| PackSticker { id: s.id, emoji: s.emoji.unwrap_or_default() }).collect(),
                    cover: man.cover.map(|c| c.id),
                })
            }
            .await;
            let _ = r.send(res);
        }
        Cmd::ChatOrganisation(r) => {
            let _ = r.send(chats::read(&m, &st.chats, &ev).await);
        }
        Cmd::InstalledPacks(r) => {
            let res = async {
                // Not `sticker_packs()`: that parses every sticker's image.
                let packs = pack_list::installed(&m, &st.packs).await?;
                // presage hears of packs only as the phone installs them, so
                // a device linked earlier has none: ask the phone to resend
                // them all (it does on a configuration request), once a run.
                if packs.is_empty() && !st.asked_packs.replace(true) {
                    let m2 = m.clone();
                    tokio::task::spawn_local(async move { request_configuration(m2).await });
                }
                Ok(packs)
            }
            .await;
            let _ = r.send(res);
        }
        Cmd::InstallPack(pack, install, r) => {
            let res = async {
                let mut m = m;
                let pid = hex::decode(&pack.pack_id).map_err(other)?;
                let key = hex::decode(&pack.pack_key).map_err(other)?;
                if install {
                    m.install_sticker_pack(&pid, &key).await.map_err(other)
                } else {
                    m.remove_sticker_pack(&pid, &key).await.map_err(other)
                }
            }
            .await;
            let _ = r.send(res);
        }
        Cmd::StickerImage(pack, id, r) => {
            let res = async {
                let pid = hex::decode(&pack.pack_id).map_err(other)?;
                let key = hex::decode(&pack.pack_key).map_err(other)?;
                // An installed pack has its images in the store.
                if let Some(b) = pack_list::local_sticker(&m, &st.packs, &pid, id).await {
                    return Ok(b);
                }
                // Signal caps a sticker at 300 KB.
                cdn::within(cdn::limit(Some(guild_core::backend::STICKER_FILE_MAX as u64)), async { m.download_sticker(&pid, &key, id).await.map_err(other) }).await
            }
            .await;
            let _ = r.send(res);
        }
        Cmd::Attachment(id, r) => {
            // A stalled download fails, for guild-core to count (cdn.rs).
            let size = mapping::pointer_from_id(&id).ok().and_then(|p| p.size).map(u64::from);
            let res = cdn::within(cdn::limit(size), async {
                if let Some(file) = transfer::attachment_file(&m, &id).await {
                    return file.map(|f| (f, None)).map_err(|e| other(words(&e)));
                }
                let p = mapping::pointer_from_id(&id).map_err(other)?;
                // Not presage's get_attachment: it holds the thread (download.rs).
                download::attachment(&m, &p).await
            })
            .await;
            let _ = r.send(res);
        }
        Cmd::FindSeal(id, bytes, r) => {
            let _ = r.send(match mapping::pointer_from_id(&id) {
                Ok(p) => cdn::within(cdn::limit(Some(16)), download::find_seal(&m, p, bytes)).await,
                Err(e) => Err(other(e)),
            });
        }
        Cmd::PutAgain(id, bytes, seal, r) => {
            let _ = r.send(same_file::put(&m, &id, bytes, seal).await);
        }
        Cmd::AskPhone(message, r) => {
            let _ = r.send(phone_files::ask(m, message).await);
        }
        Cmd::CreateGroup(title, desc, members, r) => {
            let res = admin::create_group(m, &st, &ev, &title, &desc, &members).await;
            let _ = r.send(res);
        }
        Cmd::CreatePlainGroup(new, r) => {
            let res = new_group::create(m, &st, &ev, new).await;
            let _ = r.send(res);
        }
        Cmd::UpdateGroup(g, change, r) => {
            let res = admin::update_group(m, &st, &ev, g, change).await;
            let _ = r.send(res);
        }
        Cmd::GroupRevision(g, r) => {
            let _ = r.send(match master_key(&m, &st, &g).await {
                Ok(mk) => Ok(revision(&m, mk).await),
                Err(e) => Err(e),
            });
        }
        Cmd::LeaveGroup(g, r) => {
            let res = admin::leave_group(m, &st, &ev, g).await;
            let _ = r.send(res);
        }
        Cmd::SetLabel(g, emoji, text, r) => {
            let res = admin::set_member_label(m, &st, &ev, g, emoji, text).await;
            let _ = r.send(res);
        }
        Cmd::UploadStickers(upload, r) => {
            let res = match guild_core::clean_media::clean_pack(upload) {
                Ok(pack) => stickers::upload(&m, pack).await,
                Err(e) => Err(e.into()),
            };
            let _ = r.send(res);
        }
        Cmd::MarkRead(read, receipts, r) => {
            let _ = r.send(mark_read(m, read, receipts).await);
        }
        Cmd::ViewOnceOpened(target, r) => {
            let _ = r.send(view_once::send_opened(m, target).await);
        }
        Cmd::CallLinkUpdated(link, r) => {
            let _ = r.send(call_link_sync::send(m, link).await);
        }
        Cmd::MarkViewed(viewed, receipts, r) => {
            let _ = r.send(viewed::send(m, viewed, receipts).await);
        }
        Cmd::Story(c) => stories::handle(m, &st, c).await,
        Cmd::Spam(c) => report_spam::handle(m, &st, c).await,
        Cmd::Answer(peer, answer, r) => {
            let _ = r.send(answer_request(m, peer, answer).await);
        }
        Cmd::SafetyNumber(peer, r) => {
            let _ = r.send(safety_number(&m, peer).await);
        }
        Cmd::Profile(who, r) => {
            if let Some(res) = st.misses.recent(&who) {
                let _ = r.send(res);
                return;
            }
            let mut m = m;
            let res = profile(&mut m, &ev, &who).await;
            st.misses.note(&who, &res);
            let _ = r.send(res);
        }
        Cmd::LookupUsername(u, r) => {
            // An unauthenticated lookup: it doesn't touch our receiving
            // connection.
            let mut m = m;
            let found = m.lookup_username(&u).await.map_err(|e| BackendError::Other(lang::because(tr!("username lookup", in "what didn't work, and why follows"), &e.to_string())));
            let _ = r.send(found.map(|a| a.map(|a| mapping::aci_of(a.into()))));
        }
        Cmd::LookupUsernameLink(link, r) => {
            // Like a username lookup: on its own unauthenticated socket, so
            // our receiving connection is untouched. The link's key decrypts
            // the username, which then gives the account.
            let _ = r.send(lookup_username_link(&m, &link).await);
        }
        Cmd::Avatar(who, r) => {
            if let Some(res) = st.misses.recent(&who) {
                let _ = r.send(res);
                return;
            }
            let mut m = m;
            // On Signal's file servers.
            let res = cdn::within(cdn::limit(None), avatar(&mut m, &who)).await;
            st.misses.note(&who, &res);
            let _ = r.send(res);
        }
        Cmd::SetProfile(u, r) => {
            // An old key's holders, blocked since, could read what we write
            // with it: make sure first that ours is the phone's.
            let res = match chats::read(&m, &st.chats, &ev).await {
                Ok(_) => profile::set(m, &ev, *u).await,
                Err(e) => Err(other(lang::because(tr!("could not reach Signal", in "why something wasn't saved or sent, and what the system says follows"), &e.to_string()))),
            };
            let _ = r.send(res);
        }
        Cmd::GroupCallAuth(g, r) => {
            let auth = async {
                let mk = master_key(&m, &st, &g).await?;
                let (proof, members) = admin::with_admin(&m, &st, async |a| a.group_call_auth(&m, &mk).await).await?;
                Ok(guild_core::backend::GroupCallAuth { proof, members, device: u32::from(m.device_id()) })
            }
            .await;
            let _ = r.send(auth);
        }
        Cmd::CallLinkAuth(k, r) => {
            let _ = r.send(call_links::call_link_auth(&m, &st.call_link_creds, &k).await);
        }
        Cmd::CallLinkCreateAuth(k, room, r) => {
            let _ = r.send(call_links::call_link_create_auth(&m, &k, &room).await);
        }
        Cmd::CallKeys(peer, r) => {
            let _ = r.send(call_keys(&m, &peer).await);
        }
        Cmd::CallRelays(r) => {
            // Not translated: for the log: a call goes on without them.
            let relays = m.calling_relays().await.map_err(|e| other(format!("call relays: {e}")));
            let _ = r.send(relays.map(|list| {
                list.into_iter()
                    .map(|t| guild_core::backend::CallRelay {
                        username: t.username,
                        password: t.password,
                        urls: t.urls,
                        urls_with_ips: t.urls_with_ips,
                        hostname: t.hostname,
                    })
                    .collect()
            }));
        }
        Cmd::SendCallSignal(peer, to_device, signal, r) => {
            let mut m = m;
            let sent = async {
                let u = uuid::Uuid::parse_str(&peer.0).map_err(other)?;
                let body = ContentBody::CallMessage(mapping::call_message_of(&signal, to_device));
                session_lock::send(&mut m, ServiceId::Aci(u.into()), body, now_ms()).await.map_err(other)?;
                Ok(())
            }
            .await;
            let _ = r.send(sent);
        }
        Cmd::InvitePreview(url, r) => {
            let _ = r.send(admin::invite_preview(&m, &st, &url).await);
        }
        Cmd::GroupAvatar(g, r) => {
            let _ = r.send(admin::group_avatar(&m, &st, g).await);
        }
        Cmd::JoinByLink(url, r) => {
            let _ = r.send(admin::join_by_link(m, &st, &ev, &url).await);
        }
        Cmd::Data(g, dm, r) => {
            let _ = r.send(send_data(m, &st, g, *dm).await);
        }
        Cmd::AppPayload(to, bytes, carry, r) => {
            let mut m = m;
            let _ = r.send(app_payload::send(&mut m, &to, bytes, carry).await);
        }
        Cmd::AnswerChallenge(token, captcha, r) => {
            let _ = r.send(challenge::answer(&m, &token, &captcha).await);
        }
    }
}

// Not translated: ours, or Signal's, and nothing a person can mend.
fn uuid_bytes(a: &Aci) -> BResult<Vec<u8>> {
    // Not translated: ours, or Signal's, and nothing a person can mend.
    Ok(mapping::uuid_of(a).ok_or_else(|| other("bad ACI"))?.as_bytes().to_vec())
}

/// Ask our phone to resend its settings, which brings every installed
/// sticker pack too (Signal Desktop asks the same after linking).
async fn request_configuration(mut m: Mgr) {
    use presage::proto::{sync_message, SyncMessage};
    let me = m.registration_data().service_ids.aci;
    let sync = SyncMessage {
        content: Some(SyncContent::Request(sync_message::Request { r#type: Some(sync_message::request::Type::Configuration as i32) })),
        ..SyncMessage::with_padding(&mut rand::rng())
    };
    if let Err(e) = session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, now_ms()).await {
        tracing::warn!("could not ask the phone for its sticker packs: {e}");
    }
}

/// We read these here. Tell our other devices (as Signal Desktop does), and
/// the senders too if this account sends read receipts (the phone's
/// setting, as linked).
async fn mark_read(mut m: Mgr, read: Vec<MessageRef>, receipts: bool) -> BResult<()> {
    use presage::proto::{receipt_message, sync_message, ReceiptMessage, SyncMessage};
    let entries: Vec<(Uuid, u64)> = read.iter().filter_map(|x| Some((mapping::uuid_of(&x.author)?, x.sent_at))).collect();
    if entries.is_empty() {
        return Ok(());
    }
    let me = m.registration_data().service_ids.aci;
    let sync = SyncMessage {
        read: entries
            .iter()
            .map(|(u, ts)| sync_message::Read {
                sender_aci: Some(u.to_string()),
                sender_aci_binary: Some(u.as_bytes().to_vec()),
                timestamp: Some(*ts),
            })
            .collect(),
        ..SyncMessage::with_padding(&mut rand::rng())
    };
    session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, now_ms()).await.map_err(other)?;
    if receipts && m.settings().read_receipts {
        let mut by_sender: HashMap<Uuid, Vec<u64>> = HashMap::new();
        for (u, ts) in entries {
            if u != Uuid::from(me) {
                by_sender.entry(u).or_default().push(ts);
            }
        }
        for (u, timestamps) in by_sender {
            let receipt = ReceiptMessage { r#type: Some(receipt_message::Type::Read as i32), timestamp: timestamps };
            if let Err(e) = session_lock::send(&mut m, ServiceId::Aci(u.into()), receipt, now_ms()).await {
                tracing::debug!("could not send a read receipt: {e}");
            }
        }
    }
    Ok(())
}

/// Answer a message request, or block or unblock someone. Our other devices
/// hear it as Signal's apps say it: one answer for one person (Block, or
/// Accept to unblock). A whole blocked list replaces the phone's, so we
/// never send one: ours could be stale.
async fn answer_request(mut m: Mgr, peer: Aci, answer: RequestAnswer) -> BResult<()> {
    use presage::proto::sync_message::{message_request_response::Type, MessageRequestResponse};
    use presage::proto::SyncMessage;
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let u = mapping::uuid_of(&peer).ok_or_else(|| other("bad ACI"))?;
    let t = match answer {
        RequestAnswer::Accept => Type::Accept,
        RequestAnswer::Delete => Type::Delete,
        RequestAnswer::Block => Type::Block,
        RequestAnswer::BlockAndDelete => Type::BlockAndDelete,
    };
    apply_answer(&m, &peer, answer).await;
    let me = m.registration_data().service_ids.aci;
    let sync = SyncMessage {
        content: Some(SyncContent::MessageRequestResponse(MessageRequestResponse {
            thread_aci: Some(u.to_string()),
            thread_aci_binary: Some(u.as_bytes().to_vec()),
            r#type: Some(t as i32),
            ..Default::default()
        })),
        ..SyncMessage::with_padding(&mut rand::rng())
    };
    session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, now_ms()).await.map_err(other)?;
    Ok(())
}

/// Someone's identity key as presage has it (it saves keys as sessions
/// are made).
async fn identity_of(m: &Mgr, u: Uuid) -> Option<presage::libsignal_service::protocol::IdentityKey> {
    use presage::libsignal_service::protocol::{IdentityKeyStore, ProtocolAddress};
    use presage::libsignal_service::push_service::DEFAULT_DEVICE_ID;
    let addr = ProtocolAddress::new(ServiceId::Aci(u.into()).service_id_string(), *DEFAULT_DEVICE_ID);
    presage::store::Store::aci_protocol_store(m.store()).get_identity(&addr).await.ok().flatten()
}

/// Both identity keys for a call (the key bytes after the type byte, as
/// Signal's apps give RingRTC), and our device.
async fn call_keys(m: &Mgr, peer: &Aci) -> BResult<guild_core::backend::CallKeys> {
    use presage::libsignal_service::protocol::IdentityKeyStore;
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let u = mapping::uuid_of(peer).ok_or_else(|| other("bad ACI"))?;
    let theirs = identity_of(m, u).await.ok_or_else(|| other(tr!("no session with them yet: send them a message first", in "why somebody can't be called")))?;
    let mine = presage::store::Store::aci_protocol_store(m.store()).get_identity_key_pair().await.map_err(other)?;
    Ok(guild_core::backend::CallKeys {
        ours: mine.identity_key().serialize()[1..].to_vec(),
        theirs: theirs.serialize()[1..].to_vec(),
        device: u32::from(m.device_id()),
    })
}

/// Tell the client someone's identity key, if it's new to us this session.
async fn report_identity(m: &Mgr, ev: &mpsc::UnboundedSender<BackendEvent>, st: &State, u: Uuid) {
    let Some(key) = identity_of(m, u).await else { return };
    let bytes = key.serialize().to_vec();
    if st.identities.borrow().get(&u) == Some(&bytes) {
        return;
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    st.identities.borrow_mut().insert(u, bytes);
    let _ = ev.send(BackendEvent::Identity { peer: mapping::aci_of(u), key: hex });
}

/// Signal's safety number: version 2 fingerprints over both ACIs (as the
/// apps have computed them since 2023), 5200 iterations, 60 digits.
async fn safety_number(m: &Mgr, peer: Aci) -> BResult<String> {
    use presage::libsignal_service::protocol::{Fingerprint, IdentityKeyStore};
    // Not translated: ours, or Signal's, and nothing a person can mend.
    let them = mapping::uuid_of(&peer).ok_or_else(|| other("bad ACI"))?;
    let me = Uuid::from(m.registration_data().service_ids.aci);
    let mine = presage::store::Store::aci_protocol_store(m.store()).get_identity_key_pair().await.map_err(other)?;
    let theirs = identity_of(m, them).await.ok_or_else(|| other(tr!("no safety number yet: no messages exchanged with them")))?;
    Fingerprint::new(2, 5200, me.as_bytes(), mine.identity_key(), them.as_bytes(), &theirs)
        .and_then(|f| f.display_string())
        .map_err(other)
}

/// Keep presage's blocked list (which it filters incoming messages by) in
/// step with an answer.
async fn apply_answer(m: &Mgr, peer: &Aci, answer: RequestAnswer) {
    let blocked = match answer {
        RequestAnswer::Block | RequestAnswer::BlockAndDelete => true,
        RequestAnswer::Accept => false,
        RequestAnswer::Delete => return,
    };
    if let Some(u) = mapping::uuid_of(peer) {
        let mut s = m.store().clone();
        if let Err(e) = s.set_blocked(&presage::store::Thread::Contact(ServiceId::Aci(u.into())), blocked).await {
            tracing::warn!("could not update the blocked list: {e}");
        }
    }
}

async fn list_groups(m: &Mgr, st: &State) -> BResult<Vec<GroupInfo>> {
    let me = m.registration_data().service_ids.aci();
    let groups = m.store().groups().await.map_err(other)?;
    let mut out = vec![];
    for (mk, g) in groups.flatten() {
        st.keys.borrow_mut().insert(group_id_of(&mk), mk);
        if m.store().is_group_left(mk).await.unwrap_or(false) {
            continue;
        }
        if g.is_member(&me) || g.pending_members.iter().any(|p| p.uuid == Uuid::from(me)) {
            out.push(mapping::group_info(&mk, &g));
        }
    }
    Ok(out)
}

/// Send a data message to a group; presage fills in the group context.
/// Where a chat's messages go: a group, or one person.
enum Dest {
    Group([u8; 32]),
    Peer(Uuid),
}

async fn dest(m: &Mgr, st: &State, g: &GroupId) -> BResult<Dest> {
    match guild_core::ids::dm_peer(g) {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        Some(peer) => Ok(Dest::Peer(mapping::uuid_of(&peer).ok_or_else(|| other("bad ACI"))?)),
        None => Ok(Dest::Group(master_key(m, st, g).await?)),
    }
}

async fn deliver(m: &mut Mgr, to: &Dest, body: impl Into<ContentBody>, ts: u64) -> BResult<()> {
    // Logged step by step, with clear errors (group_send.rs).
    group_send::deliver(m, to, body.into(), ts).await
}

pub(crate) async fn send_data(mut m: Mgr, st: &State, g: GroupId, mut dm: DataMessage) -> BResult<u64> {
    let to = dest(&m, st, &g).await?;
    let ts = now_ms();
    dm.timestamp = Some(ts);
    deliver(&mut m, &to, dm, ts).await?;
    Ok(ts)
}

async fn send(mut m: Mgr, st: &State, g: GroupId, msg: OutgoingMessage, progress: &guild_core::outbox::SendProgress) -> BResult<Sent> {
    let to = dest(&m, st, &g).await?;
    // A group's timer goes explicitly: presage would otherwise take it from
    // its own message threads, which we keep empty. A 1:1 chat's is left to
    // presage, which keeps it (and its version) per contact.
    let timer = match to {
        Dest::Group(_) => msg.expire_timer,
        Dest::Peer(_) => None,
    };
    // Made here for our own copy to have it too. A text doesn't wait long
    // for it: its picture uploads to Signal's file servers, which a
    // messaging-only network blocks (cdn.rs).
    let card = link_cards::card(&m, &msg).await;
    if let Some(orig) = msg.edit_of {
        // presage only sets the group context on plain data messages, so an
        // edit carries its own.
        let ts = now_ms();
        let group_v2 = match to {
            Dest::Group(mk) => Some(GroupContextV2 { master_key: Some(mk.to_vec()), revision: Some(revision(&m, mk).await), group_change: None }),
            Dest::Peer(_) => None,
        };
        let dm = DataMessage {
            body: Some(msg.body),
            body_ranges: mapping::body_ranges(&msg.ranges),
            timestamp: Some(ts),
            expire_timer: timer,
            group_v2,
            // An edit is the whole message again: without it, the card goes.
            preview: card.into_iter().collect(),
            ..Default::default()
        };
        let previews = dm.preview.iter().filter_map(mapping::preview_of).collect();
        let edit = EditMessage { target_sent_timestamp: Some(orig), data_message: Some(dm) };
        deliver(&mut m, &to, ContentBody::EditMessage(edit), ts).await?;
        return Ok(Sent { sent_at: orig, previews, ..Default::default() });
    }
    let mut dm = DataMessage {
        body: (!msg.body.is_empty()).then(|| msg.body.clone()),
        body_ranges: mapping::body_ranges(&msg.ranges),
        ..Default::default()
    };
    dm.expire_timer = timer;
    dm.is_view_once = msg.view_once.then_some(true);
    dm.preview.extend(card);
    if let Some(p) = &msg.poll {
        dm.poll_create = Some(data_message::PollCreate {
            question: Some(p.question.clone()),
            allow_multiple: Some(p.allow_multiple),
            options: p.options.clone(),
        });
        dm.required_protocol_version = Some(data_message::ProtocolVersion::Polls as u32);
    }
    if let Some(q) = &msg.quote {
        // Not translated: ours, or Signal's, and nothing a person can mend.
        let author = mapping::uuid_of(&q.author).ok_or_else(|| other("bad quote author"))?;
        dm.quote = Some(data_message::Quote {
            id: Some(q.sent_at),
            author_aci: Some(author.to_string()),
            author_aci_binary: Some(author.as_bytes().to_vec()),
            text: Some(q.text.clone()),
            body_ranges: mapping::body_ranges(&q.ranges),
            r#type: Some(data_message::quote::Type::Normal as i32),
            group_id: q.group.map(|g| g.0.to_vec()),
            ..Default::default()
        });
    }
    // A reply or reaction to a story (stories.rs).
    if let Some(s) = &msg.story {
        stories::reply_context(&mut dm, s)?;
    }
    if let Some(s) = &msg.sticker {
        let pid = hex::decode(&s.pack.pack_id).map_err(other)?;
        let key = hex::decode(&s.pack.pack_key).map_err(other)?;
        // Signal clients expect the sticker image as an attachment too.
        let bytes = m.download_sticker(&pid, &key, s.sticker_id).await.map_err(other)?;
        let spec = AttachmentSpec {
            content_type: mapping::sniff_image(&bytes).into(),
            length: bytes.len(),
            file_name: None,
            preview: None,
            voice_note: None,
            borderless: Some(true),
            width: None,
            height: None,
            caption: None,
            blur_hash: None,
        };
        let pointer = upload::put(&m, spec, bytes).await?;
        dm.sticker = Some(data_message::Sticker {
            pack_id: Some(pid),
            pack_key: Some(key),
            sticker_id: Some(s.sticker_id),
            data: Some(pointer),
            emoji: Some(s.emoji.clone()),
        });
    }
    dm.contact = contacts::out(&m, &msg).await;
    dm.attachments = upload::files(&m, &msg, progress).await?;
    // Stamped when we pressed send, if it was (see DESIGN.md, Sending files).
    let ts = msg.sent_at.unwrap_or_else(now_ms);
    dm.timestamp = Some(ts);
    let sent = Sent {
        sent_at: ts,
        attachments: dm.attachments.iter().map(mapping::attachment_of).collect(),
        previews: dm.preview.iter().filter_map(mapping::preview_of).collect(),
        contacts: dm.contact.iter().map(mapping::contact_card).collect(),
    };
    // From here people may get it: too late to cancel.
    progress.commit()?;
    deliver(&mut m, &to, dm, ts).await?;
    Ok(sent)
}

#[cfg(test)]
mod end_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Work cut off as the thread ends still has the runtime when it's
    /// dropped: sqlx gives a connection back by spawning.
    #[test]
    fn what_was_left_running_is_dropped_inside_the_runtime() {
        struct Cut(Arc<AtomicBool>);
        impl Drop for Cut {
            fn drop(&mut self) {
                self.0.store(tokio::runtime::Handle::try_current().is_ok(), Ordering::SeqCst);
            }
        }
        let inside = Arc::new(AtomicBool::new(false));
        let cut = Cut(inside.clone());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        run_to_end(&rt, async move {
            tokio::task::spawn_local(async move {
                let _cut = cut;
                std::future::pending::<()>().await;
            });
            tokio::task::yield_now().await;
        });
        assert_eq!(Arc::strong_count(&inside), 1, "dropped by the time it returns");
        assert!(inside.load(Ordering::SeqCst), "dropped outside the runtime");
    }
}

#[cfg(test)]
mod outage_tests {
    use super::*;

    #[test]
    fn short_drops_are_not_errors() {
        assert_eq!(outage_level(Duration::from_secs(0), false), tracing::Level::INFO);
        assert_eq!(outage_level(Duration::from_secs(119), false), tracing::Level::INFO);
        assert_eq!(outage_level(Duration::from_secs(120), false), tracing::Level::WARN);
        assert_eq!(outage_level(Duration::from_secs(600), false), tracing::Level::ERROR);
        assert_eq!(outage_level(Duration::from_secs(1), true), tracing::Level::ERROR);
    }
}

/// What people read of an error: our words for them, or all its causes, as
/// they come.
pub(crate) fn words(e: &anyhow::Error) -> String {
    match e.downcast_ref::<lang::Reason>() {
        Some(why) => why.0.to_string(),
        None => format!("{e:#}"),
    }
}

async fn lookup_username_link(m: &Mgr, link: &str) -> BResult<Option<Aci>> {
    use presage::libsignal_service::push_service::PushService;
    use presage::libsignal_service::websocket::{SignalWebSocket, Unidentified};
    let err = |e: &dyn std::fmt::Display| BackendError::Other(lang::because(tr!("username link", in "what didn't work, and why follows"), &e.to_string()));
    let url = url::Url::parse(link).map_err(|e| err(&e))?;
    let mut push = PushService::new(m.registration_data().signal_servers, None, "presage-rs-0.8.0-dev");
    let mut ws: SignalWebSocket<Unidentified> = push.ws("/v1/websocket/", "/v1/keepalive", &[], None).await.map_err(|e| err(&e))?;
    let Some(name) = ws.look_up_username_link(&url).await.map_err(|e| err(&e))? else { return Ok(None) };
    Ok(ws.look_up_username(&name).await.map_err(|e| err(&e))?.map(|a| mapping::aci_of(a.into())))
}

#[cfg(test)]
mod http_tests {
    use std::io::{Read, Write};

    /// A one-file web server on a thread: /ok, /big, /gz, /away (a redirect off
    /// GIPHY), else 404.
    fn serve() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let me = base.clone();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let Ok(mut s) = s else { continue };
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let reply = |status: &str, extra: &str, body: &[u8]| {
                    let mut r = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n", body.len()).into_bytes();
                    r.extend_from_slice(body);
                    r
                };
                let out = if req.starts_with("GET /ok ") {
                    reply("200 OK", "", b"hello")
                } else if req.starts_with("GET /big ") {
                    reply("200 OK", "", &[7u8; 100])
                } else if req.starts_with("GET /gz ") {
                    let mut z = flate2::write::GzEncoder::new(Vec::new(), Default::default());
                    z.write_all(&[7u8; 5000]).unwrap();
                    reply("200 OK", "Content-Encoding: gzip\r\n", &z.finish().unwrap())
                } else if req.starts_with("GET /away ") {
                    reply("302 Found", &format!("Location: {me}/ok\r\n"), b"")
                } else {
                    reply("404 Not Found", "", b"")
                };
                let _ = s.write_all(&out);
            }
        });
        base
    }

    #[tokio::test]
    async fn sizes_statuses_and_redirects() {
        let base = serve();
        assert_eq!(super::http_get(&format!("{base}/ok"), 100).await.unwrap(), b"hello");
        assert!(super::http_get(&format!("{base}/big"), 10).await.unwrap_err().to_string().contains("too big"));
        assert_eq!(super::http_get(&format!("{base}/gz"), 5000).await.unwrap(), [7u8; 5000], "unzipped");
        assert!(super::http_get(&format!("{base}/gz"), 4999).await.unwrap_err().to_string().contains("too big"), "however small it came");
        assert!(super::http_get(&format!("{base}/nothing"), 100).await.unwrap_err().to_string().contains("404"));
        // A file that's too big isn't an error: there may be a smaller one.
        let file = async |path: &str, max| super::get(&format!("{base}/{path}"), max, Some(std::time::Duration::from_secs(20))).await;
        assert_eq!(file("big", 100).await.unwrap(), Some(vec![7u8; 100]));
        assert_eq!((file("big", 99).await.unwrap(), file("gz", 4999).await.unwrap()), (None, None));
        assert!(file("nothing", 100).await.is_err() && file("away", 100).await.is_err());
        // Redirects go only to GIPHY or OpenFreeMap over https.
        assert!(super::http_get(&format!("{base}/away"), 100).await.unwrap_err().to_string().contains("302"));
    }

    #[test]
    fn redirects_only_within_giphy_and_openfreemap() {
        let ok = |u: &str| super::redirect_ok(&reqwest::Url::parse(u).unwrap());
        assert!(ok("https://media2.giphy.com/media/x.gif"));
        assert!(ok("https://giphy.com/x"));
        assert!(ok("https://tiles.openfreemap.org/planet/1/0/0.pbf"));
        assert!(ok("https://openfreemap.org/"));
        assert!(!ok("http://tiles.openfreemap.org/x"), "not over plain http");
        assert!(!ok("https://evilopenfreemap.org/x"));
        assert!(!ok("https://openfreemap.org.evil.com/x"));
        assert!(!ok("https://example.com/x"));
    }
}

/// A check of HTTPS from Rust on this device: link previews' client
/// fetching a page with a good certificate, then two with bad ones (badssl.com's
/// test pages). Each line "ok" or "refused", and why. For the Android
/// build's certificate verifier (see guild-ffi's `sg_tls_selftest`).
// Not translated: ours.
pub fn tls_selftest() -> String {
    use presage::model::previews;
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => return format!("no runtime: {e}"),
    };
    rt.block_on(async {
        let client = match previews::client_builder().build() {
            Ok(c) => c,
            Err(e) => return format!("no client: {e}"),
        };
        let mut out = vec![];
        for url in ["https://www.rust-lang.org/", "https://expired.badssl.com/", "https://wrong.host.badssl.com/"] {
            out.push(match previews::generate_preview_from_url(url, &client).await {
                Ok(p) => format!("{url} ok ({})", p.title.unwrap_or_default()),
                Err(e) => format!("{url} refused ({e:?})"),
            });
        }
        out.join("; ")
    })
}
