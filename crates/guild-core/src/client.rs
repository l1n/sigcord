//! The async client: owns a backend and an engine, runs the event loop,
//! executes commands, reconciles group membership and persists state.
//! Both UIs (GPUI desktop and Flutter mobile through FFI) sit on this.

use crate::at_rest::Vault;
use crate::backend::*;
use crate::control::{self, ControlEvent, ReactionEmoji};
use crate::above::Above;
use crate::engine::{Change, Command, CrosspostWait, Engine, EngineSnapshot};
use crate::ids::*;
use crate::manifest::*;
use crate::planner::{self, Plan};
use crate::unfinished::LeftGroup;
use crate::views::*;
use crate::{lang, tr, tr_n, word};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

mod acted;
mod admin_view;
mod app_groups;
mod bridge;
mod bridge_cards;
mod bridge_roles;
mod card_video;
mod call_links;
mod challenge;
mod chat_media;
pub mod chat_style;
mod clean_files;
mod copy_ids;
pub mod data_settings;
mod enter_key;
mod debug_log;
mod delete_server;
mod edits;
mod emoji_use;
mod backup_import;
mod fetch_later;
mod fetch_new;
pub mod files_again;
mod forward;
mod group_failed;
mod in_common;
mod invited;
mod link_passkeys;
mod mark_unread;
pub use mark_unread::OpenRead;
mod mention;
mod mod_reason;
mod new_group;
mod new_message;
mod own_username;
mod picked;
mod plain_group;
mod play;
mod prepare_text;
mod read_notes;
mod reconciling;
mod read_press;
mod report_spam;
mod reports;
mod saving;
mod scheduled;
mod send_rules;
mod sending;
mod notify_profiles;
mod server_folders;
mod server_read;
mod share;
mod share_contact;
mod slash_builtin;
mod staging;
mod picker;
mod stickers;
mod sticker_maker;
mod switcher;
mod typed_shortcut;
mod unfinished;
mod view_once;
mod viewed;
mod waiting_replies;
mod stories;
pub use view_once::OpenedOnce;
pub use slash_builtin::{SlashOpen, SlashOutcome};
pub use typed_shortcut::{Seen, TypedIn};
pub use call_links::{LinkAsk, LinkJob};
pub use bridge::{BridgeFile, BridgeFiles, LayoutCategory, LayoutChannel, LayoutThread};
pub use bridge_cards::BridgeCard;
pub use bridge_roles::{BridgeRole, BridgeRoles, BridgeRolesDone};
pub use stickers::{sticker_matches, ShelfPack, ShelfSource, RECENT_STICKERS};
pub use crate::app_invite::{app_answer_text, app_invite_text, find_invite_url, parse_app_invite};
pub use crate::client_error::{Attempt, CResult, ClientError};
pub use crate::own_username::username_link;

#[derive(Clone, Debug)]
pub struct ClientOptions {
    pub data_dir: Option<PathBuf>,
    /// How what's kept there is written: plain, or encrypted
    /// ([`crate::at_rest::open`] says).
    pub vault: Vault,
    /// Non-owner admins wait this long before reconciling, so the owner's
    /// client usually does the work and the others find nothing left to do.
    pub admin_reconcile_delay: Duration,
    /// How much message history stays in memory (the rest is on disk).
    /// Lower it on low-memory devices.
    pub limits: crate::engine::Limits,
    /// Disk space for what's downloaded and can be again any time (sticker
    /// images, GIPHY's), so it shows offline. Least recently used ones go
    /// first. Messages' files aren't among them: they stay.
    pub blob_budget: u64,
    /// How often batched writes reach the disk. Longer saves power (one
    /// fsync per tick, however many messages arrived); background apps can
    /// raise it.
    pub save_interval: Duration,
    /// A GIPHY key to search with without saving one (demo mode).
    pub gif_key: Option<String>,
    /// How long a follower's other devices wait before passing on a
    /// followed post that the follow's own device should have (see
    /// `ChannelFollow::device`). The follow's own device passes a post on
    /// at once while it's under half this old, when no other device can
    /// have yet; an older one (it's catching up) after a quarter of this,
    /// if no copy has turned up.
    pub crosspost_wait: Duration,
    /// How many commands (uses, presses, picks, forms) our bot answers per
    /// person a minute.
    pub commands_per_minute: usize,
    /// How often to look again at Signal's chat folders, pins, archive and
    /// mutes when nothing said they changed (see `Client::chats_loop`).
    pub chats_every: Duration,
    /// How long downloads fail at once after several in a row failed (see
    /// [`crate::cdn`]).
    pub files_pause: Duration,
    /// The first wait before trying a server's snapshot or history file
    /// again; it doubles each time, to ten minutes.
    pub files_retry: Duration,
    /// The first wait before trying a server's failed Signal group changes
    /// again; it doubles each time (see `client/reconciling.rs`).
    pub group_retry: Duration,
    /// The first wait before asking again for a channel's history that
    /// hasn't come; it doubles each time (see `engine/history_again.rs`).
    pub history_retry: Duration,
    /// Told that there's history, as everyone is at once, we ask for it at
    /// some time within this.
    pub history_spread: Duration,
    /// Whether this device sends our location on the friend map until told
    /// otherwise: a phone does, a computer waits to be chosen.
    pub map_source: bool,
    /// The clock where this device is (`local_clock.rs`).
    pub zone: crate::local_clock::Zone,
    /// Waits and amounts for files that Signal has deleted, and for
    /// fetching new ones ahead (docs/design/files-again.md).
    pub files_again: crate::files_again::Limits,
    /// Bytes this device uploads for others a day, at most.
    pub share_a_day: u64,
    /// A computer's app fetches new files as they arrive, unless the person
    /// turned it off (client/fetch_new.rs), while this says there's room on
    /// the disk. None: it doesn't (a phone, the bridge).
    pub fetch_new: Option<crate::backup_import::FreeSpace>,
}

impl Default for ClientOptions {
    fn default() -> Self {
        ClientOptions {
            data_dir: None,
            vault: Vault::plain(),
            admin_reconcile_delay: Duration::from_secs(5),
            limits: Default::default(),
            blob_budget: 512 * 1024 * 1024,
            save_interval: Duration::from_millis(1500),
            gif_key: None,
            crosspost_wait: Duration::from_secs(20),
            commands_per_minute: 5,
            // The phone tells linked devices when it changes them, so this
            // is only a fallback; each look is two small requests to Signal
            // (more only if something changed).
            chats_every: Duration::from_secs(30 * 60),
            files_pause: Duration::from_secs(60),
            files_retry: Duration::from_secs(10),
            group_retry: Duration::from_secs(10),
            history_retry: Duration::from_secs(600),
            history_spread: Duration::from_secs(60),
            map_source: true,
            zone: Default::default(),
            files_again: Default::default(),
            share_a_day: crate::files_again::SHARE_A_DAY,
            fetch_new: None,
        }
    }
}

pub struct NewEmoji {
    pub name: String,
    pub image: Vec<u8>,
    pub fallback: String,
}

#[derive(Clone, Debug, Default)]
pub struct ChannelEdit {
    pub name: Option<String>,
    pub topic: Option<String>,
    pub category: Option<Option<CategoryId>>,
    pub kind: Option<ChannelKind>,
    pub visibility: Option<Visibility>,
    pub position: Option<i32>,
    /// Make the channel opt-in (only followers are in its group) or open.
    pub opt_in: Option<bool>,
    /// Slowmode seconds; 0 turns it off.
    pub slowmode: Option<u32>,
    /// Make it a forum, or not.
    pub forum: Option<bool>,
    /// Replace its permission overrides.
    pub overrides: Option<Vec<Override>>,
    /// A forum's tags.
    pub tags: Option<Vec<String>>,
    /// Make it a media channel (also makes it a forum), or not.
    pub media: Option<bool>,
    /// Age-restrict it, or not.
    pub age_restricted: Option<bool>,
}

/// What an event is: for [`Client::create_event`] and [`Client::edit_event`].
#[derive(Clone, Debug, Default)]
pub struct EventSpec {
    pub name: String,
    pub description: String,
    pub start: u64,
    pub end: Option<u64>,
    /// In a channel, or (if none) at `location`.
    pub channel: Option<ChannelId>,
    pub location: Option<String>,
}

impl EventSpec {
    fn into_event(self, id: String, created_by: Aci) -> CResult<Event> {
        // The form's rule, both apps' (event_rules): a name, an end after
        // the start, a channel or a place, Discord's caps.
        if let Some(why) = crate::event_rules::problem(&self.name, &self.description, self.start, self.end, self.channel.as_ref().map(|c| c.0.as_str()), self.location.as_deref().unwrap_or("")) {
            return Err(ClientError::Invalid(why.into()));
        }
        let name = self.name.trim().to_string();
        Ok(Event {
            id,
            name,
            description: self.description.trim().to_string(),
            start: self.start,
            end: self.end,
            location: if self.channel.is_some() { None } else { self.location.filter(|l| !l.trim().is_empty()) },
            channel: self.channel,
            created_by,
            cancelled: false,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct RoleEdit {
    pub name: Option<String>,
    pub color: Option<u32>,
    pub emoji: Option<Option<String>>,
    pub permissions: Option<Permissions>,
    pub hoist: Option<bool>,
    pub position: Option<i32>,
    /// Anyone may @mention it.
    pub mentionable: Option<bool>,
}

struct Inner {
    backend: Arc<dyn Backend>,
    engine: Mutex<Engine>,
    changes: broadcast::Sender<Change>,
    opts: ClientOptions,
    /// Taken out at shutdown so the database file is closed.
    store: Mutex<Option<Arc<crate::store::Store>>>,
    /// One save at a time, so shutdown's waits for one the save loop has
    /// under way: otherwise that one can still be writing the state file
    /// (and holding the database open) when a restart reads it.
    flushing: Mutex<()>,
    stopped: std::sync::atomic::AtomicBool,
    reconciling: Mutex<HashMap<ServerId, bool>>,
    /// Stops the backup import under way, if one is.
    importing: Mutex<Option<crate::backup_import::Stop>>,
    /// Asked to reconcile while that runs: one waiting for the owner's
    /// client looks whether it still should.
    reconcile_asked: tokio::sync::Notify,
    /// What didn't go through (client/reconciling.rs).
    repairs: Mutex<reconciling::Repairs>,
    /// Edits not sent and groups to leave (client/unfinished.rs).
    unfinished: Mutex<unfinished::Unfinished>,
    /// Servers we're deleting (client/delete_server.rs).
    deleting: Mutex<delete_server::Deleting>,
    /// For work started from non-async callers (the UI thread).
    rt: tokio::runtime::Handle,
    notes: broadcast::Sender<Notification>,
    /// Slash commands our bot answers (see [`Client::interactions`]).
    interactions: broadcast::Sender<crate::views::Interaction>,
    app_invites: broadcast::Sender<crate::views::AppInviteView>,
    /// Bots' forms for us (see [`Client::modal_requests`]).
    modal_requests: broadcast::Sender<crate::views::ModalView>,
    /// Call signaling for a calling engine (see [`Client::call_signals`]).
    call_signals: crate::feed::Feed<CallSignalEvent>,
    sticker_cache: Mutex<stickers::ByteLru>,
    /// Recent stickers and our packs' order (stickers.json), loaded when first asked for.
    sticker_prefs: Mutex<Option<stickers::Prefs>>,
    /// The emoji we use and our quick reactions (emoji.json), loaded when first asked for.
    emoji_use: Mutex<Option<crate::emoji_use::EmojiUse>>,
    /// Reports for us as a moderator (reports.json), loaded when first asked for.
    reports: Mutex<Option<crate::report::Inbox>>,
    /// Saved GIFs, loaded when first asked for.
    gifs: Mutex<Option<Vec<crate::views::GifView>>>,
    /// Apps we installed for ourselves (loaded from apps.json on first use).
    apps: Mutex<Option<Vec<crate::views::InstalledAppView>>>,
    /// Our GIPHY key (None: not loaded yet; Some(None): none set).
    gif_key: Mutex<Option<Option<String>>>,
    /// GIF downloads at once (a page of previews asks for 24).
    gif_fetches: tokio::sync::Semaphore,
    /// Profiles and photos, fetched at most every ten minutes.
    profiles: Mutex<HashMap<Aci, (Profile, Option<Arc<Vec<u8>>>, std::time::Instant)>>,
    /// How often in a row someone's profile or photo couldn't be had.
    profile_misses: Mutex<HashMap<Aci, u32>>,
    /// Counts the changes `profile_event` hears of: one asked for before
    /// one of them isn't kept.
    profile_changes: std::sync::atomic::AtomicU64,
    /// Recent posts per webhook we host (for its rate limit).
    webhook_posts: Mutex<HashMap<String, std::collections::VecDeque<std::time::Instant>>>,
    /// See `history_lost` (client/bridge.rs).
    history_lost: Mutex<BTreeSet<GroupId>>,
    last_plan: Mutex<HashMap<ServerId, Plan>>,
    shutdown: tokio::sync::Notify,
    /// Forwards whose picker closed (client/forward.rs), and the word of it.
    forwards_stopped: Mutex<HashSet<String>>,
    forward_stop: tokio::sync::Notify,
    /// The backend says Signal's storage changed: read chat folders again.
    chats_changed: tokio::sync::Notify,
    /// Save now, not at the next tick (client/saving.rs).
    save_soon: tokio::sync::Notify,
    /// The friend map (friend_map/client.rs).
    map: friend_map_glue::MapCell,
    /// Messages with files on their way out (client/sending.rs).
    outbox: Mutex<crate::outbox::Outbox>,
    /// Messages waiting for their time (client/scheduled.rs).
    schedule: Mutex<scheduled::Schedule>,
    folders: Mutex<server_folders::Telling>,
    /// And our notification profiles (client/notify_profiles.rs).
    profiles_telling: Mutex<server_folders::Telling>,
    /// Where the app copies picked files (client/picked.rs).
    picked: Mutex<Option<PathBuf>>,
    /// Whether Signal's file servers answer (see DESIGN.md, Slow networks).
    cdn: crate::cdn::Breaker,
    /// Groups being made, by their form (client/new_group.rs).
    new_groups: new_group::Attempts,
    /// Places opened lately, for the quick switcher (client/switcher.rs).
    places: Mutex<crate::switcher::Recent>,
    /// Call links' passkeys when nothing is kept on disk (client/link_passkeys.rs).
    link_passkeys: Mutex<HashMap<GroupId, Vec<u8>>>,
    /// And the links themselves (client/call_links.rs).
    call_links: Mutex<HashMap<GroupId, crate::calls::links::KeptLink>>,
    /// The last read of our groups failed: the save loop tries again.
    groups_unread: std::sync::atomic::AtomicBool,
    /// client/data_settings.rs
    data: data_settings::State,
    /// client/files_again.rs
    again: files_again::State,
    ahead: fetch_new::Ahead,
}

#[path = "friend_map/client.rs"]
mod friend_map_glue;

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

/// A call signaling message that arrived (see [`Client::call_signals`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallSignalEvent {
    pub peer: Aci,
    /// Their device that sent it.
    pub device: u32,
    pub at: u64,
    /// Which of our devices it's for, if only one.
    pub to_device: Option<u32>,
    pub signal: crate::backend::CallSignal,
}

/// Most saved GIFs, and the biggest (Signal's GIFs are small MP4s).
const MAX_GIFS: usize = 500;
const MAX_GIF_BYTES: u64 = crate::media::MAX_GIF_BYTES;

/// Most events handled per lock and per UI notification.
const MAX_BATCH: usize = 1024;

/// A control message that its file goes with. One that doesn't fit is a bug
/// of ours, which says so rather than sending a part that nobody can read.
fn one_message(ev: &ControlEvent) -> CResult<String> {
    control::encode_one(ev).map_err(|e| {
        tracing::error!("{e}: not sent");
        ClientError::Io(e)
    })
}

fn snapshot_path(dir: &PathBuf) -> PathBuf {
    dir.join("guild-state.json")
}

/// The state file is deflated JSON (a big server's manifest compresses
/// about 20×); older plain-JSON saves still load.
/// This install's random id, kept in its data folder (a new one each run
/// without one). Only says which of an account's devices does a job.
fn device_id(dir: Option<&std::path::Path>) -> String {
    let fresh = || uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
    let Some(dir) = dir else { return fresh() };
    let path = dir.join("device-id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let s = s.trim();
        if s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            return s.to_string();
        }
    }
    let id = fresh();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&path, &id);
    id
}

fn load_snapshot(dir: &PathBuf, vault: &Vault) -> Option<EngineSnapshot> {
    use std::io::Read;
    let parse = |bytes: &[u8]| serde_json::from_slice::<EngineSnapshot>(bytes);
    if let Ok(packed) = vault.read(dir.join("guild-state.json.z")) {
        let mut json = Vec::new();
        if flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut json).is_ok() {
            match parse(&json) {
                Ok(s) => return Some(s),
                Err(e) => tracing::warn!("could not restore state: {e}"),
            }
        }
    }
    let bytes = vault.read(snapshot_path(dir)).ok()?;
    parse(&bytes).map_err(|e| tracing::warn!("could not restore state: {e}")).ok()
}

/// The state file's bytes: deflated JSON.
fn pack_snapshot(snap: &EngineSnapshot) -> std::io::Result<Vec<u8>> {
    let mut enc = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    serde_json::to_writer(&mut enc, snap).map_err(std::io::Error::other)?;
    enc.finish()
}

fn save_snapshot(dir: &PathBuf, snap: &EngineSnapshot, vault: &Vault) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    vault.write_synced(dir.join("guild-state.json.z"), &pack_snapshot(snap)?)?;
    let _ = std::fs::remove_file(snapshot_path(dir));
    Ok(())
}

/// How long a profile is taken to be as it was.
const PROFILE_FRESH: std::time::Duration = std::time::Duration::from_secs(600);
/// Bytes of people's photos kept once that has passed.
const PHOTOS_KEPT: usize = 8 << 20;

/// When to say a profile was asked for: one that couldn't be had `misses`
/// times running is asked for again in 20 seconds, then after twice as long
/// each time, up to five minutes; not taken for empty as long as a real one.
fn asked_at(now: std::time::Instant, misses: u32) -> std::time::Instant {
    let again = match misses {
        0 => return now,
        n => std::time::Duration::from_secs((20 << (n - 1).min(4)).min(300)),
    };
    now.checked_sub(PROFILE_FRESH - again).unwrap_or(now)
}

impl Client {
    /// Start the client: restore saved state, load groups and contacts, and
    /// spawn the event loop on the current tokio runtime.
    pub async fn start(backend: Arc<dyn Backend>, opts: ClientOptions) -> Client {
        let mut engine = Engine::new(backend.me());
        engine.set_device(device_id(opts.data_dir.as_deref()));
        engine.set_zone(opts.zone.clone());
        engine.set_history_waits(opts.history_retry, opts.history_spread);
        engine.set_made_up(backend.made_up());
        engine.set_file_limits(opts.files_again.clone());
        let mut store = None;
        if let Some(dir) = &opts.data_dir {
            match load_snapshot(dir, &opts.vault) {
                Some(s) if backend.may_change_account() && s.me.as_ref().is_some_and(|me| *me != backend.me()) => crate::linking::set_aside(dir),
                Some(s) => engine.restore(s),
                None => {}
            }
            let _ = std::fs::create_dir_all(dir);
            // A view-once video left open when the app last died.
            view_once::sweep(&dir.join("view-once"));
            view_once::sweep(&clean_files::copies_dir(dir));
            clean_files::sweep_control_files(dir);
            // Last session's copies for the video player.
            play::sweep(dir);
            match crate::store::Store::open_in(&dir.join("messages.redb"), &opts.vault) {
                Ok(s) => {
                    let s = Arc::new(s);
                    engine.attach_store(s.clone(), opts.limits);
                    store = Some(s);
                }
                Err(e) => tracing::warn!("{e}; keeping messages in the state file"),
            }
        }
        let (tx, _) = broadcast::channel(4096);
        let opts_dir = opts.data_dir.clone();
        let (files_pause, map_source) = (opts.files_pause, opts.map_source);
        let vault = opts.vault.clone();
        let client = Client {
            inner: Arc::new(Inner {
                backend,
                engine: Mutex::new(engine),
                changes: tx,
                opts,
                store: Mutex::new(store),
                flushing: Mutex::new(()),
                stopped: Default::default(),
                reconciling: Mutex::new(HashMap::new()),
                importing: Default::default(),
                reconcile_asked: tokio::sync::Notify::new(),
                repairs: Mutex::default(),
                unfinished: Mutex::default(),
                deleting: Mutex::default(),
                rt: tokio::runtime::Handle::current(),
                notes: broadcast::channel(256).0,
                interactions: broadcast::channel(256).0,
                app_invites: broadcast::channel(64).0,
                modal_requests: broadcast::channel(64).0,
                call_signals: Default::default(),
                sticker_cache: Mutex::new(stickers::ByteLru::new()),
                sticker_prefs: Mutex::new(None),
                emoji_use: Mutex::new(None),
                reports: Mutex::new(None),
                gifs: Mutex::new(None),
                apps: Mutex::new(None),
                gif_key: Mutex::new(None),
                gif_fetches: tokio::sync::Semaphore::new(6),
                profiles: Mutex::new(HashMap::new()),
                profile_misses: Mutex::new(HashMap::new()),
                profile_changes: Default::default(),
                webhook_posts: Mutex::new(HashMap::new()),
                history_lost: Default::default(),
                last_plan: Mutex::new(HashMap::new()),
                shutdown: tokio::sync::Notify::new(),
                forwards_stopped: Default::default(),
                forward_stop: tokio::sync::Notify::new(),
                chats_changed: tokio::sync::Notify::new(),
                save_soon: tokio::sync::Notify::new(),
                map: friend_map_glue::MapCell::new(opts_dir.as_deref(), &vault, map_source),
                outbox: Default::default(),
                schedule: Default::default(),
                folders: Default::default(),
                profiles_telling: Default::default(),
                picked: Mutex::default(),
                cdn: crate::cdn::Breaker::new(files_pause),
                places: Mutex::default(),
                link_passkeys: Mutex::default(),
                new_groups: Default::default(),
                call_links: Mutex::default(),
                groups_unread: Default::default(),
                data: Default::default(),
                again: Default::default(),
                ahead: Default::default(),
            }),
        };
        // What was on its way out when the app last closed (client/sending.rs).
        client.restore_sends();
        client.restore_scheduled();
        if client.inner.opts.fetch_new.is_some() {
            client.inner.engine.lock().unwrap().fetches_ahead();
        }
        client.refresh().await;
        if let Ok(acis) = client.inner.backend.blocked().await {
            client.apply(BackendEvent::BlockedList { acis }).await;
        }
        client.backfill_timers();
        client.index_chat_media();
        client.catch_up_on_start();
        let c = client.clone();
        tokio::spawn(async move { c.event_loop().await });
        // Saves (with a data dir) and erases disappearing messages whose
        // time is up (always).
        let c = client.clone();
        tokio::spawn(async move { c.save_loop().await });
        let c = client.clone();
        tokio::spawn(async move { c.chats_loop().await });
        let c = client.clone();
        tokio::spawn(async move { c.files_loop().await });
        let c = client.clone();
        tokio::spawn(async move { c.seals_loop().await });
        let c = client.clone();
        tokio::spawn(async move { c.fetch_new_loop().await });
        friend_map_glue::spawn(&client);
        // A server we were deleting when the app closed.
        client.resume_deleting(true);
        client
    }

    /// Re-read groups and contacts from the backend.
    pub async fn refresh(&self) {
        let b = self.inner.backend.clone();
        match b.contacts().await {
            Ok(contacts) => {
                for contact in contacts {
                    self.apply(BackendEvent::Contact { contact }).await;
                }
            }
            Err(e) => tracing::warn!("reading our contacts failed: {e}"),
        }
        match b.groups().await {
            Ok(groups) => {
                self.inner.groups_unread.store(false, std::sync::atomic::Ordering::Relaxed);
                for info in groups {
                    self.apply(BackendEvent::GroupUpdated { info }).await;
                }
            }
            // Without them we'd neither see a server we were added to
            // while away nor greet one: the save loop tries again.
            Err(e) => {
                self.inner.groups_unread.store(true, std::sync::atomic::Ordering::Relaxed);
                tracing::warn!("reading our groups failed: {e}; trying again shortly");
            }
        }
    }

    /// What the start's read of our groups calls for at once, rather than
    /// at the save loop's first look: asking for servers whose control
    /// group we're in but that we don't know, and saying hello where we
    /// never did (`Engine::greet_servers`). Sent off the start, which
    /// doesn't wait on the network for them.
    fn catch_up_on_start(&self) {
        let cmds = {
            let mut e = self.inner.engine.lock().unwrap();
            e.log_standing();
            let mut cmds = e.ask_unknown_servers();
            cmds.extend(e.greet_servers());
            // People we hadn't got out of a group when the app closed.
            cmds.extend(e.servers_removing().into_iter().map(|server| Command::Reconcile { server }));
            cmds
        };
        if !cmds.is_empty() {
            let c = self.clone();
            tokio::spawn(async move { c.run(cmds).await });
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.inner.changes.subscribe()
    }

    /// New messages to tell the user about, per the notification settings,
    /// and chats read meanwhile (`Notification::read`), in order.
    pub fn notifications(&self) -> broadcast::Receiver<Notification> {
        self.inner.notes.subscribe()
    }

    /// A server's (by id) or channel's or group's (by group id in base64)
    /// notification setting.
    pub fn notify_setting(&self, target: &str) -> NotifySetting {
        self.inner.engine.lock().unwrap().notify_setting(target)
    }

    pub fn set_notify(&self, target: &str, setting: NotifySetting) {
        let ch = self.inner.engine.lock().unwrap().set_notify(target, setting);
        self.emit(ch);
    }

    pub fn me(&self) -> Aci {
        self.inner.backend.me()
    }

    /// How what we keep on disk is written.
    pub(crate) fn vault(&self) -> &Vault {
        &self.inner.opts.vault
    }

    pub fn capabilities(&self) -> Capabilities {
        self.inner.backend.capabilities()
    }

    pub fn backend(&self) -> Arc<dyn Backend> {
        self.inner.backend.clone()
    }

    pub fn shutdown(&self) {
        self.inner.stopped.store(true, std::sync::atomic::Ordering::SeqCst);
        self.stop_import();
        self.inner.shutdown.notify_waiters();
        self.save_now();
        self.drop_unkept();
        friend_map_glue::save(self);
        // Close the database so another client (a restart in the same
        // process) can open it.
        self.inner.engine.lock().unwrap().detach_store();
        self.inner.store.lock().unwrap().take();
    }

    fn stopped(&self) -> bool {
        self.inner.stopped.load(std::sync::atomic::Ordering::SeqCst)
    }

    async fn event_loop(&self) {
        loop {
            // Stopped while handling the last batch: don't take another
            // event (a restart in this process would never see it).
            if self.stopped() {
                break;
            }
            let ev = tokio::select! {
                biased;
                _ = self.inner.shutdown.notified() => None,
                ev = self.inner.backend.next_event() => ev,
            };
            // An event already taken is handled even if we're stopping:
            // dropping it would lose it.
            let Some(ev) = ev else { break };
            // Take whatever else is already waiting (up to a cap), handle it
            // all under one lock, and tell the UI once: a burst of a
            // thousand reactions becomes one redraw, not a thousand.
            let mut batch = vec![ev];
            let mut closed = false;
            while batch.len() < MAX_BATCH {
                match tokio::time::timeout(Duration::ZERO, self.inner.backend.next_event()).await {
                    Ok(Some(ev)) => batch.push(ev),
                    Ok(None) => {
                        closed = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
            self.apply_batch(batch).await;
            if closed {
                break;
            }
        }
        tracing::info!("event loop finished");
    }

    async fn apply_batch(&self, batch: Vec<BackendEvent>) {
        let settle;
        let mut again = false;
        let (changes, cmds) = {
            let mut e = self.inner.engine.lock().unwrap();
            let mut changes = vec![];
            let mut cmds = vec![];
            settle = batch.iter().any(|e| matches!(e, BackendEvent::HistoryTransfer { status } if status.ended()));
            for ev in batch {
                again |= self.take_in(&mut e, ev, &mut changes, &mut cmds);
            }
            self.saved_in_memory(&mut e);
            self.tell_notes(&mut e);
            (changes, cmds)
        };
        self.look_for_new_files();
        self.emit(changes);
        if settle {
            self.settle_history().await;
        } else if again {
            // One of these may be what ended the last run: the backend gives
            // the next once this one is saved.
            let c = self.clone();
            let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
        }
        self.run(cmds).await;
    }

    async fn save_loop(&self) {
        let mut ticks: u32 = 0;
        loop {
            let soon = tokio::select! {
                _ = tokio::time::sleep(self.inner.opts.save_interval) => false,
                _ = self.inner.save_soon.notified() => true,
                _ = self.inner.shutdown.notified() => return,
            };
            if self.stopped() {
                return;
            }
            if soon {
                let c = self.clone();
                let _ = tokio::task::spawn_blocking(move || c.flush(false)).await;
                continue;
            }
            // Our groups once the backend gives them, if the last read
            // failed (every 20 ticks: 30 s by default).
            ticks = ticks.wrapping_add(1);
            if ticks % 20 == 0 && self.inner.groups_unread.load(std::sync::atomic::Ordering::Relaxed) {
                self.refresh().await;
            }
            self.expire_now();
            let news;
            let cmds = {
                let mut e = self.inner.engine.lock().unwrap();
                e.remind_events();
                self.tell_notes(&mut e);
                // What was held back, and the minutes waited; a notification
                // profile that started or ended.
                news = e.progress_news().into_iter().chain(e.profile_news()).chain(e.above_news()).collect();
                e.settle_owed(now_ms());
                let mut cmds = e.update_presence(|_| {}, false);
                cmds.extend(e.invite_expiries());
                cmds.extend(e.ask_unknown_servers());
                cmds.extend(e.greet_servers());
                cmds.extend(e.take_deferred());
                cmds.extend(e.ask_history_due());
                cmds.extend(e.ask_above_due());
                cmds.extend(e.early_asks_due());
                e.pieces_lost();
                cmds
            };
            self.emit(news);
            self.run(cmds).await;
            self.go_due();
            self.tell_folders();
            self.tell_profiles();
            self.resume_deleting(false);
            self.resume_unfinished();
            self.resume_repairs();
            if self.inner.opts.data_dir.is_none() {
                continue;
            }
            let c = self.clone();
            // Off the async threads: a flush is disk I/O.
            let _ = tokio::task::spawn_blocking(move || {
                c.flush(false);
                c.note_early_seals();
                c.trim_chats();
            })
            .await;
        }
    }

    /// Signal's chat organisation (folders, pins, archive, mutes): read at
    /// start, again whenever the backend says the phone changed it, and
    /// otherwise every `chats_every`. A failed read is tried again sooner.
    /// Reads for changes come at most every few seconds, however chatty the
    /// phone.
    async fn chats_loop(&self) {
        let every = self.inner.opts.chats_every;
        let gap = (every / 10).min(Duration::from_secs(5));
        let mut retry = Duration::from_secs(60);
        let mut last_change: Option<tokio::time::Instant> = None;
        while !self.stopped() {
            let wait = match self.refresh_chat_organisation().await {
                Ok(()) => {
                    retry = Duration::from_secs(60);
                    every
                }
                Err(e) => {
                    tracing::info!("could not read Signal's chat folders: {e}");
                    let w = retry.min(every);
                    retry = (retry * 2).min(every);
                    w
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.inner.chats_changed.notified() => {
                    if let Some(at) = last_change {
                        tokio::time::sleep_until(at + gap).await;
                    }
                    last_change = Some(tokio::time::Instant::now());
                }
                _ = self.inner.shutdown.notified() => return,
            }
        }
    }

    /// Read Signal's chat organisation from the backend now (a backend
    /// that can't tell changes nothing).
    pub async fn refresh_chat_organisation(&self) -> CResult<()> {
        if let Some(mut org) = self.inner.backend.chat_organisation().await? {
            for link in std::mem::take(&mut org.call_links) {
                self.link_synced(&link);
            }
            let ch = self.inner.engine.lock().unwrap().set_chat_organisation(org);
            self.emit(ch);
        }
        Ok(())
    }

    /// Signal's chat organisation as last read.
    pub fn chat_organisation(&self) -> crate::chats::ChatOrganisation {
        self.inner.engine.lock().unwrap().chat_organisation().clone()
    }

    /// Home's plain chats in a folder ("" for all; see
    /// [`crate::chats::home_view`]). `reveal` shows them while "Hide and
    /// mute plain Signal chats" is on; `open` is the chat on screen.
    pub fn home(&self, folder: &str, reveal: bool, open: Option<&GroupId>) -> crate::views::HomeView {
        let mut home = self.inner.engine.lock().unwrap().home_view(folder, reveal, open);
        home.unfinished = self.unfinished_view();
        home.scheduled = self.missed_line();
        home
    }

    pub fn hide_plain_chats(&self) -> bool {
        self.inner.engine.lock().unwrap().hide_plain()
    }

    /// Hide plain Signal chats from Home and mute them: no notifications,
    /// no unread badges. On this device only; Signal never hears of it.
    pub fn set_hide_plain_chats(&self, on: bool) {
        let ch = self.inner.engine.lock().unwrap().set_hide_plain(on);
        self.emit(ch);
    }

    /// Write pending messages (one transaction), shrink memory, and save
    /// the state file if it changed. Whether it's all on disk.
    fn flush(&self, durable: bool) -> bool {
        let Some(dir) = &self.inner.opts.data_dir else { return true };
        let _one = self.inner.flushing.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped() && !durable {
            return false;
        }
        let mut kept = true;
        let (ops, mut snap, up_to) = {
            let mut e = self.inner.engine.lock().unwrap();
            // What isn't in memory stays readable until it's on disk.
            let mut ops = e.outbox();
            let up_to = e.to_save();
            let snap = e.take_state_dirty().then(|| e.snapshot());
            // How far the backend's are saved goes last (engine/saving.rs),
            // and is no reason to write by itself.
            if let (Some(up_to), None, false) = (up_to, &snap, ops.is_empty()) {
                ops.push(crate::store::StoreOp::Saved { up_to });
            }
            (ops, snap, up_to)
        };
        let store = self.inner.store.lock().unwrap().clone();
        if let Some(store) = &store {
            if !ops.is_empty() || durable {
                if let Err(e) = store.write(&ops, true) {
                    kept = false;
                    tracing::error!("{e}");
                    self.notice(lang::because(tr!("Couldn't save messages"), &e.to_string()));
                }
            }
            tracing::trace!(kept, ops = ops.len(), "wrote messages");
            let mut e = self.inner.engine.lock().unwrap();
            e.written(&ops);
            e.trim();
        }
        if let Some(snap) = snap.as_mut().filter(|_| !kept) {
            // It can't speak for messages that aren't on disk.
            snap.saved = self.inner.engine.lock().unwrap().saved_up_to();
        }
        if let Some(snap) = snap {
            save_snapshot(dir, &snap, self.vault()).unwrap_or_else(|e| {
                kept = false;
                tracing::error!("could not save state: {e}");
                self.notice(lang::because(tr!("Couldn't save local state", in "what's kept on this device beside the messages"), &e.to_string()));
            });
        }
        tracing::trace!(kept, up_to, "saved");
        // The friend map's payloads come the same way.
        if up_to.is_some() {
            kept &= friend_map_glue::save(self);
        }
        self.inner.engine.lock().unwrap().save_ended(up_to, kept);
        if let (Some(up_to), true) = (up_to, kept) {
            self.inner.backend.saved(up_to);
        }
        kept
    }

    /// The card about older messages coming in (or that we're no longer
    /// linked), to draw as it is until it's `None`: ask at start, and at
    /// each [`Change::HistoryCard`].
    pub fn history_card(&self) -> Option<crate::history_progress::Card> {
        self.inner.engine.lock().unwrap().progress.card(now_ms())
    }

    /// The card as it would be then: for the demos and pictures of it.
    #[doc(hidden)]
    pub fn debug_history_card(&self, p: crate::history_progress::Progress) {
        self.inner.engine.lock().unwrap().progress = p;
        self.emit(vec![Change::HistoryCard]);
    }

    /// Its Dismiss button.
    pub fn dismiss_history_card(&self) {
        {
            let mut e = self.inner.engine.lock().unwrap();
            e.progress.dismiss();
            e.touch_state();
        }
        self.emit(vec![Change::HistoryCard]);
    }

    /// Its Link Again button, once confirmed: the app then stops this
    /// client and starts over, which shows a code.
    pub async fn link_again(&self) -> CResult<()> {
        self.inner.backend.link_again().await?;
        {
            let mut e = self.inner.engine.lock().unwrap();
            e.ask_folders();
            e.ask_profiles();
        }
        Ok(())
    }

    /// A phone's history came, or it's known why not: once that's on our
    /// disk, the backend needn't keep what it would do it over with.
    async fn settle_history(&self) {
        let c = self.clone();
        // Off the async threads: a flush is disk I/O.
        if tokio::task::spawn_blocking(move || c.flush(false)).await.unwrap_or(false) {
            self.inner.backend.history_settled().await;
        }
    }

    /// Versions before disappearing messages were honoured stored messages
    /// without their timers. Once per store: give every stored message in
    /// a group that has a disappearing timer that timer, counted from when
    /// it arrived, so the sweep erases what is overdue.
    fn backfill_timers(&self) {
        const NAME: &str = "disappearing-timers-v1";
        let Some(store) = self.inner.store.lock().unwrap().clone() else { return };
        if store.done(NAME) {
            return;
        }
        let timed: Vec<(GroupId, u32)> = {
            let e = self.inner.engine.lock().unwrap();
            e.groups().iter().filter_map(|(g, i)| Some((*g, i.disappearing_timer?))).collect()
        };
        let mut ops = vec![];
        for (g, t) in timed {
            for mut m in store.all(&g) {
                if m.expires_in.is_none() {
                    m.expires_in = Some(t);
                    m.expire_start = Some(m.received_at.max(m.sent_at));
                    ops.push(crate::store::StoreOp::Message { group: g, msg: m });
                }
            }
        }
        let n = ops.len();
        match store.write(&ops, true).and_then(|_| store.mark_done(NAME)) {
            Ok(()) if n > 0 => tracing::info!("applied disappearing timers to {n} messages stored before they were honoured"),
            Ok(()) => {}
            Err(e) => tracing::warn!("could not apply disappearing timers to stored messages: {e}"),
        }
        self.expire_now();
    }

    /// Erase disappearing messages whose time is up (from disk at the
    /// next flush).
    pub fn expire_now(&self) {
        let ch = {
            let mut e = self.inner.engine.lock().unwrap();
            let mut ch = e.expire(now_ms());
            // Stories last 24 hours (see DESIGN.md, Stories).
            ch.extend(e.expire_stories(now_ms()));
            ch
        };
        if !ch.is_empty() {
            self.emit(ch);
        }
    }

    /// The group's disappearing timer, so recipients expire what we send.
    /// Edit (`edit`: the post's new text) or delete our copy of a followed
    /// post, unless that's done already: by another of our devices, whose
    /// edit or delete reached us as a sync.
    async fn change_crosspost(&self, target: GroupId, copy_sent_at: u64, header: String, edit: Option<String>) {
        let copy = MessageRef { group: target, author: self.me(), sent_at: copy_sent_at };
        let Some(now) = self.inner.engine.lock().unwrap().lookup(&copy) else { return };
        if now.deleted {
            return;
        }
        match edit {
            Some(text) => {
                let body = if text.is_empty() { header } else { format!("{header}\n{text}") };
                if now.body == body {
                    return;
                }
                match self.send_edit(&target, copy_sent_at, OutgoingMessage { body, ..Default::default() }).await {
                    Ok(ch) => self.emit(ch),
                    Err(e) => tracing::warn!("passing on an edit of a followed post failed: {e}"),
                }
            }
            None => {
                if let Err(e) = self.delete_message(&target, copy_sent_at).await {
                    tracing::warn!("passing on a delete of a followed post failed: {e}");
                }
            }
        }
    }

    /// How long to wait before passing on a followed post, or a change to
    /// one, made at `at`. The follow's own device goes at once while it's
    /// fresh, and a little later when catching up (so that it sees what its
    /// other devices did meanwhile); the rest wait longer.
    fn crosspost_pause(&self, wait: CrosspostWait, at: u64) -> Option<Duration> {
        let w = self.inner.opts.crosspost_wait;
        let age = Duration::from_millis(now_ms().saturating_sub(at));
        match wait {
            CrosspostWait::Own if age < w / 2 => None,
            CrosspostWait::Own => Some(w / 4),
            CrosspostWait::Backup => Some(w),
            CrosspostWait::Jitter => Some(w.mul_f64((uuid::Uuid::new_v4().as_u128() % 1000) as f64 / 5000.0)),
        }
    }

    fn with_timer(&self, group: &GroupId, mut msg: OutgoingMessage) -> OutgoingMessage {
        msg.expire_timer = self.inner.engine.lock().unwrap().group(group).and_then(|g| g.disappearing_timer);
        msg
    }

    pub fn save_now(&self) {
        self.flush(true);
    }

    /// Feed an event through the engine (public so tests and backends can
    /// inject events).
    pub async fn apply(&self, ev: BackendEvent) {
        let (mut changes, mut cmds) = (vec![], vec![]);
        {
            let mut e = self.inner.engine.lock().unwrap();
            self.take_in(&mut e, ev, &mut changes, &mut cmds);
            // Now, not with whatever comes next: a call missed while we were
            // in another comes this way (`calls::log_busy`).
            self.tell_notes(&mut e);
        }
        self.look_for_new_files();
        self.emit(changes);
        self.run(cmds).await;
    }

    /// Hand call signaling to the calling engine: none from people we've
    /// blocked, no calls from a message request we haven't accepted (the
    /// phone tells them it needs permission), and none that the notification
    /// profile that's on holds back: like Signal's, it never rings, and its
    /// line in the chat says so. Anything else goes on to the engine.
    fn call_signal(&self, e: &Engine, ev: BackendEvent) -> Option<BackendEvent> {
        match ev {
            BackendEvent::CallSignal { peer, device, at, to_device, signal } => {
                let offer = matches!(signal, crate::backend::CallSignal::Offer { .. });
                let kept = offer && crate::ids::dm_group(&peer).is_some_and(|g| e.is_request(&g) || !e.profile_lets(&g, crate::notify_profiles::Kind::Call));
                if !e.is_blocked(&peer) && !kept {
                    self.inner.call_signals.send(CallSignalEvent { peer, device, at, to_device, signal });
                }
                None
            }
            BackendEvent::AppPayload { from, device, at, bytes } => {
                if crate::report::is_report(&bytes) {
                    self.on_report_payload(e, from, &bytes);
                } else {
                    friend_map_glue::on_payload(self, e, from, device, at, &bytes);
                }
                None
            }
            BackendEvent::CallLinkSynced { link } => {
                self.link_synced(&link);
                None
            }
            BackendEvent::Connection { connected: true } => {
                self.tell_links();
                self.heard_connected();
                Some(ev)
            }
            ev => Some(ev),
        }
    }

    /// Call signaling as it arrives, for a calling engine (RingRTC). Nothing
    /// in this crate places or takes calls. None is lost, however far
    /// behind the engine is (`feed`).
    pub fn call_signals(&self) -> tokio::sync::mpsc::UnboundedReceiver<CallSignalEvent> {
        self.inner.call_signals.subscribe()
    }

    /// Identity keys for a call with `peer`, and our device.
    pub async fn call_keys(&self, peer: &Aci) -> CResult<crate::backend::CallKeys> {
        Ok(self.inner.backend.call_keys(peer).await?)
    }

    /// A group call's token and members.
    pub async fn group_call_auth(&self, group: &GroupId) -> CResult<crate::backend::GroupCallAuth> {
        Ok(self.inner.backend.group_call_auth(group).await?)
    }

    /// For joining or reading a call link (see the backend's docs).
    pub async fn call_link_auth(&self, root_key: &[u8]) -> CResult<crate::backend::CallLinkAuth> {
        Ok(self.inner.backend.call_link_auth(root_key).await?)
    }

    /// For creating a call link (see the backend's docs).
    pub async fn call_link_create_auth(&self, root_key: &[u8], room_id: &[u8]) -> CResult<crate::backend::CallLinkCreateAuth> {
        Ok(self.inner.backend.call_link_create_auth(root_key, room_id).await?)
    }

    /// Relay servers for a call (short-lived credentials from Signal).
    pub async fn call_relays(&self) -> CResult<Vec<crate::backend::CallRelay>> {
        Ok(self.inner.backend.call_relays().await?)
    }

    /// Send call signaling from a calling engine to `peer`. A busy that
    /// goes out turns their call away, so its line says missed now
    /// (`calls::log_busy`), whichever engine sent it: RingRTC for a second
    /// 1:1 call, guild-calls or the phones' native code during a group call.
    pub async fn send_call_signal(&self, peer: &Aci, to_device: Option<u32>, signal: crate::backend::CallSignal) -> CResult<()> {
        let busy = match signal {
            crate::backend::CallSignal::Busy { id } => Some(id),
            _ => None,
        };
        self.inner.backend.send_call_signal(peer, to_device, signal).await?;
        if let Some(id) = busy {
            crate::calls::log_busy(self, peer, id, crate::ids::now_ms()).await;
        }
        Ok(())
    }

    fn emit(&self, changes: Vec<Change>) {
        let mut seen = HashSet::new();
        for c in changes {
            let key = serde_json::to_string(&c).unwrap_or_default();
            if seen.insert(key) {
                let _ = self.inner.changes.send(c);
            }
        }
    }

    fn notice(&self, text: impl Into<String>) {
        let _ = self.inner.changes.send(Change::Notice { text: text.into() });
    }

    /// Boxed so commands can spawn tasks that run further commands (the
    /// recursion would otherwise make the future's type infinite).
    fn run(&self, cmds: Vec<Command>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            for cmd in cmds {
                let chore = group_failed::is_chore(&cmd);
                if let Err(e) = self.run_one(cmd).await {
                    tracing::warn!("command failed: {e}");
                    if !chore {
                        self.notice(group_failed::send_words(&e));
                    }
                }
            }
        })
    }

    async fn run_one(&self, cmd: Command) -> CResult<()> {
        let b = &self.inner.backend;
        match cmd {
            Command::SendControl { group, event } => {
                for body in control::encode(&event) {
                    b.send(&group, OutgoingMessage { body, ..Default::default() }).await?;
                }
            }
            Command::SendChanges { server } => {
                self.send_changes(&server).await;
            }
            Command::SendSnapshot { group, manifest } => {
                let event = ControlEvent::Manifest { manifest };
                let bodies = control::encode(&event);
                if bodies.len() <= control::INLINE_MAX_CHUNKS {
                    for body in bodies {
                        b.send(&group, OutgoingMessage { body, ..Default::default() }).await?;
                    }
                } else {
                    // Too big for text: one attachment, announced by a small
                    // control message in the same Signal message.
                    let ControlEvent::Manifest { manifest } = &event else { unreachable!() };
                    let (sid, version, id) = (manifest.server_id.clone(), manifest.version, manifest.id.clone());
                    let packed = control::deflate_event(&event);
                    let sha256 = control::sha256_hex(&packed);
                    let json_size = serde_json::to_vec(&event).map(|v| v.len() as u64).unwrap_or(0);
                    let body = one_message(&ControlEvent::SnapshotRef { server_id: sid, version, id: id.clone(), size: json_size, sha256 })?;
                    let dir = self.inner.opts.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("outgoing");
                    std::fs::create_dir_all(&dir).map_err(|e| ClientError::Io(e.to_string()))?;
                    // Not translated: a file's name.
                    let path = dir.join(format!("snapshot-{id}.sgz"));
                    self.vault().write(&path, &packed).map_err(|e| ClientError::Io(e.to_string()))?;
                    let r = b.send(&group, OutgoingMessage { body, attachments: vec![path.to_string_lossy().into_owned()], ..Default::default() }).await;
                    let _ = std::fs::remove_file(&path);
                    r?;
                }
            }
            Command::FetchSnapshot { group, sender, attachment, sha256, server, version, id } => {
                // Off the event loop, and tried again while it fails.
                self.fetch_snapshot(group, sender, attachment, sha256, server, version, id);
            }
            Command::AnswerHistory { control, groups, id, key, before, now } => {
                let c = self.clone();
                tokio::spawn(async move {
                    if !now && !c.inner.opts.admin_reconcile_delay.is_zero() {
                        tokio::time::sleep(c.inner.opts.admin_reconcile_delay).await;
                    }
                    let (chans, all) = c.inner.engine.lock().unwrap().history_answer(&id, groups, before);
                    if chans.is_empty() {
                        if !all.is_empty() {
                            // That there's nothing, or they'd go on asking.
                            let none = ControlEvent::HistoryRef { groups: vec![], id, key: String::new(), count: 0, sha256: String::new(), all };
                            for body in control::encode(&none) {
                                if let Err(e) = c.inner.backend.send(&control, OutgoingMessage { body, ..Default::default() }).await {
                                    return tracing::warn!("saying that there's no more history failed: {e}");
                                }
                            }
                        }
                        return;
                    }
                    let count = chans.iter().map(|h| h.items.len() as u32).sum();
                    let groups: Vec<GroupId> = chans.iter().map(|h| h.group).collect();
                    let items = chans;
                    let (key2, id2) = (key.clone(), id.clone());
                    let sealed = tokio::task::spawn_blocking(move || crate::history::seal(&key2, &id2, &items)).await;
                    let (mine, data) = match sealed {
                        Ok(Ok(x)) => x,
                        Ok(Err(e)) => return tracing::warn!("sealing history failed: {e}"),
                        Err(e) => return tracing::warn!("history task failed: {e}"),
                    };
                    let sha256 = control::sha256_hex(&data);
                    let dir = c.inner.opts.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("outgoing");
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        return tracing::warn!("history: {e}");
                    }
                    // Not translated: a file's name.
                    let path = dir.join(format!("history-{id}.bin"));
                    if let Err(e) = c.vault().write(&path, &data) {
                        return tracing::warn!("history: {e}");
                    }
                    let lost = groups.clone();
                    tracing::info!("sending the history of {} channels, {count} messages", groups.len());
                    let head = ControlEvent::HistoryRef { groups, id, key: mine, count, sha256, all };
                    // From 27 channels on it takes several messages. The
                    // file goes with the last, which makes it whole.
                    let mut bodies = control::encode(&head);
                    let last = bodies.pop().unwrap_or_default();
                    let mut r = Ok(0);
                    for body in bodies {
                        if r.is_ok() {
                            r = c.inner.backend.send(&control, OutgoingMessage { body, ..Default::default() }).await;
                        }
                    }
                    if r.is_ok() {
                        let file = OutgoingMessage { body: last, attachments: vec![path.to_string_lossy().into_owned()], turn: FilesTurn::History, ..Default::default() };
                        r = c.inner.backend.send(&control, file).await;
                    }
                    let _ = std::fs::remove_file(&path);
                    if let Err(e) = r {
                        tracing::warn!("sending history failed: {e}");
                        c.inner.history_lost.lock().unwrap().extend(lost);
                    }
                });
            }
            Command::AnswerFiles { server, control, who, id, key, files, first, members } => self.answer_files(server, control, who, id, key, files, first, members),
            Command::TakeFiles { server, from, id, key, secret, data, files } => self.take_files(server, from, id, key, secret, data, files),
            Command::TakePhoneFiles { files } => self.take_phone_files(files),
            Command::Interaction(i) => {
                // Per person, at most `commands_per_minute` (5) a minute.
                let ok = {
                    let mut posts = self.inner.webhook_posts.lock().unwrap();
                    let q = posts.entry(format!("cmd:{}", i.author)).or_default();
                    let now = std::time::Instant::now();
                    while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
                        q.pop_front();
                    }
                    q.len() < self.inner.opts.commands_per_minute && {
                        q.push_back(now);
                        true
                    }
                };
                if ok {
                    let _ = self.inner.interactions.send(i);
                }
            }
            Command::ShowModal(v) => {
                let _ = self.inner.modal_requests.send(v);
            }
            Command::AppInvite(v) => {
                let _ = self.inner.app_invites.send(v);
            }
            Command::PostAppAnswer { target, text } => {
                let c = self.clone();
                tokio::spawn(async move {
                    if let Err(e) = c.send_rich(&target, &text, None).await {
                        tracing::warn!("posting an app's answer failed: {e}");
                    }
                });
            }
            Command::AutoModAct { server, author, channel, why, excerpt } => {
                let c = self.clone();
                tokio::spawn(async move {
                    let (alert, timeout, name) = {
                        let e = c.inner.engine.lock().unwrap();
                        let Some(m) = e.manifest(&server) else { return };
                        let alert = m.automod.alert_channel.as_ref().and_then(|a| m.channel(a)).map(|ch| ch.group.id);
                        (alert, m.automod.timeout_secs, e.display_name(&author, Some(m)))
                    };
                    if let Some(secs) = timeout {
                        if let Err(e) = c.timeout_member(&server, &author, Some(now_ms() + u64::from(secs) * 1000)).await {
                            tracing::warn!("AutoMod couldn't time someone out: {e}");
                        }
                    }
                    if let Some(g) = alert {
                        // Not translated: it goes to the moderators' channel.
                        let text = format!("🛡️ AutoMod flagged a message from {name} in #{channel} ({why}): “{excerpt}”");
                        let msg = OutgoingMessage { body: text, ..Default::default() };
                        match c.inner.backend.send_full(&g, msg.clone()).await {
                            Ok(sent) => {
                                let ch = c.inner.engine.lock().unwrap().record_sent_with(g, &msg, sent);
                                c.emit(ch);
                            }
                            Err(e) => tracing::warn!("AutoMod alert failed: {e}"),
                        }
                    }
                });
            }
            Command::Crosspost { target, header, mut body, attachments, wait, source } => {
                let c = self.clone();
                tokio::spawn(async move {
                    // Each of the follower's devices hears the post. One
                    // passes it on at once; the rest wait, and skip it once
                    // its copy reaches them (as a sync of our own message).
                    let paused = c.crosspost_pause(wait, source.sent_at);
                    if let Some(p) = paused {
                        tokio::time::sleep(p).await;
                    }
                    // The post as it is now: edited or deleted meanwhile.
                    let now = || {
                        let e = c.inner.engine.lock().unwrap();
                        e.lookup(&source).map(|m| (e.passed_on_text(&source.group, &m.author, &m.body), m.deleted))
                    };
                    match now() {
                        Some((_, true)) => return,
                        Some((text, _)) => body = text,
                        None => {}
                    }
                    if paused.is_some() {
                        let sizes: Vec<u64> = attachments.iter().map(|a| a.size).collect();
                        if c.inner.engine.lock().unwrap().passed_on(&target, &header, &body, &sizes, source.sent_at) {
                            tracing::debug!("a followed post was already passed on by another of our devices");
                            return;
                        }
                    }
                    let dir = c.inner.opts.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("outgoing");
                    let mut paths = vec![];
                    for (i, a) in attachments.iter().enumerate() {
                        let Ok(bytes) = c.inner.cdn.fetch("attachment", c.inner.backend.attachment(&a.id)).await else { continue };
                        // Its place and camera stay here (crate::clean_media).
                        let Ok(Ok(bytes)) = tokio::task::spawn_blocking(move || crate::clean_media::clean(bytes)).await else {
                            tracing::warn!("a followed post goes without a damaged file");
                            continue;
                        };
                        // Its ending says what it is: a photo comes
                        // without a name.
                        let p = dir.join(format!("cross-{}-{i}-{}", uuid::Uuid::new_v4().simple(), crate::forward::file_name(a)));
                        if std::fs::create_dir_all(&dir).is_ok() && c.vault().write(&p, &bytes).is_ok() {
                            paths.push(p.to_string_lossy().into_owned());
                        }
                    }
                    let text = if body.is_empty() { header.clone() } else { format!("{header}\n{body}") };
                    let msg = c.with_timer(&target, OutgoingMessage { body: text, attachments: paths.clone(), ..Default::default() });
                    let sent = c.inner.backend.send_full(&target, msg.clone()).await;
                    for p in paths {
                        let _ = std::fs::remove_file(p);
                    }
                    let copy_sent_at = match sent {
                        Ok(sent) => {
                            let at = sent.sent_at;
                            let ch = c.inner.engine.lock().unwrap().record_sent_with(target, &msg, sent);
                            c.emit(ch);
                            at
                        }
                        Err(e) => return tracing::warn!("passing on a followed post failed: {e}"),
                    };
                    // Edited or deleted while we sent it: the change found
                    // no copy then, so make it now.
                    match now() {
                        Some((_, true)) => c.change_crosspost(target, copy_sent_at, header, None).await,
                        Some((text, _)) if text != body && attachments.is_empty() => c.change_crosspost(target, copy_sent_at, header, Some(text)).await,
                        _ => {}
                    }
                });
            }
            Command::CrosspostChange { target, copy_sent_at, header, edit, wait, at } => {
                let c = self.clone();
                tokio::spawn(async move {
                    if let Some(p) = c.crosspost_pause(wait, at) {
                        tokio::time::sleep(p).await;
                    }
                    c.change_crosspost(target, copy_sent_at, header, edit).await;
                });
            }
            Command::FetchHistory { groups, sender, attachment, sha256, id, key, secret, page, all } => {
                self.fetch_history(groups, sender, attachment, sha256, id, key, secret, page, all);
            }
            Command::Send { group, msg } => {
                let at = b.send(&group, msg.clone()).await?;
                let ch = self.inner.engine.lock().unwrap().record_sent(group, at, &msg);
                self.emit(ch);
            }
            Command::React { group, target, emoji, remove } => {
                b.react(&group, &target, &emoji, remove).await?;
            }
            Command::RefreshListings { server } => {
                let c = self.clone();
                tokio::spawn(async move {
                    if let Err(e) = c.refresh_listings(&server).await {
                        tracing::warn!("re-posting listings failed: {e}");
                    }
                });
            }
            Command::AdmitByCode { server, who, code } => {
                if let Err(e) = self.admit_by_code(&server, &who, &code).await {
                    tracing::warn!("letting someone in with an invite failed: {e}");
                }
            }
            Command::Reconcile { server } => {
                self.spawn_reconcile(server);
            }
            Command::FinishDeleting { server } => self.spawn_finish_deleting(server),
        }
        Ok(())
    }

    // ----------------------------------------------------------- reconcile

    /// What reconciliation still wants to do (for the admin screen).
    pub fn pending_plan(&self, server: &ServerId) -> Option<Plan> {
        let e = self.inner.engine.lock().unwrap();
        let m = e.manifest(server)?;
        Some(planner::plan(m, e.groups(), &self.me()))
    }

    // -------------------------------------------------------------- queries

    pub fn servers(&self) -> Vec<ServerView> {
        self.inner.engine.lock().unwrap().servers_view()
    }
    /// The number on the app's icon (engine/app_badge.rs).
    pub fn app_badge(&self) -> u32 {
        self.inner.engine.lock().unwrap().app_badge()
    }
    /// One chat's share of [`Client::app_badge`], for its notification.
    pub fn chat_badge(&self, g: &GroupId) -> u32 {
        self.inner.engine.lock().unwrap().chat_badge(g)
    }
    pub fn channels(&self, server: &str) -> ChannelTree {
        let mut tree = self.inner.engine.lock().unwrap().channels_view(server);
        self.slowmode_with_queued(&mut tree);
        tree
    }
    pub fn members(&self, server: &str) -> MemberList {
        let mut list = self.inner.engine.lock().unwrap().members_view(server);
        list.removing = self.removing(server);
        list
    }
    pub fn messages(&self, group: &GroupId, limit: usize, before: Option<u64>) -> Vec<MessageView> {
        let mut e = self.inner.engine.lock().unwrap();
        if e.age_gated(group) {
            return vec![];
        }
        // Threads take some messages out of the channel, and cards their
        // videos: load more.
        let load = if e.has_threads(group) { limit.saturating_mul(3) } else { limit };
        let mut videos = 0;
        loop {
            e.prepare_view(group, load.saturating_add(videos), before);
            match e.card_videos(group) {
                n if n > videos => videos = n,
                _ => break,
            }
        }
        let mut out = e.messages_view(group, limit, before);
        self.add_sending(&e, group, limit, before, &mut out);
        crate::views::message::mark_grouped(&mut out);
        let news = e.bridge_news();
        drop(e);
        self.emit(news);
        out
    }

    // ---------------------------------------------------------------- threads

    /// Start a thread on a message; returns its id.
    pub async fn create_thread(&self, root: &MessageRef, name: &str) -> CResult<String> {
        self.may_start_thread(root)?;
        self.create_thread_tagged(root, name, BTreeSet::new()).await
    }

    async fn create_thread_tagged(&self, root: &MessageRef, name: &str, tags: BTreeSet<String>) -> CResult<String> {
        self.create_thread_as(root, ChannelId::random().0, name, tags).await
    }

    /// A thread under an id chosen beforehand (a new post's, see
    /// [`Client::start_post`]).
    pub(crate) async fn create_thread_as(&self, root: &MessageRef, id: String, name: &str, tags: BTreeSet<String>) -> CResult<String> {
        let name = crate::thread_words::name_of(name).map_err(|e| ClientError::Invalid(e.into()))?;
        let (server, channel) = {
            let e = self.inner.engine.lock().unwrap();
            let (s, ch) = e.locate(&root.group).ok_or(ClientError::NoServer)?;
            // Not translated: a caller's mistake.
            let ch = ch.ok_or_else(|| ClientError::Invalid("threads are for server channels".into()))?;
            (s.manifest.server_id.clone(), ch.id.clone())
        };
        let t = Thread {
            id: id.clone(),
            channel,
            root_author: root.author.clone(),
            root_sent_at: root.sent_at,
            name,
            created_by: self.me(),
            created_at: crate::ids::now_ms(),
            archived: false,
            tags,
        };
        self.edit(&server, move |m| {
            if m.threads.values().any(|x| x.channel == t.channel && x.root_author == t.root_author && x.root_sent_at == t.root_sent_at) {
                return Err(ClientError::Invalid(word!("that message already has a thread").into()));
            }
            m.threads.insert(t.id.clone(), t);
            Ok(())
        })
        .await?;
        Ok(id)
    }

    /// Post in a forum: a message headed by its title, with a thread for
    /// the replies. Returns the thread's id.
    /// The apps' New Post uses [`Client::start_post`].
    pub async fn create_post(&self, group: &GroupId, title: &str, body: &str, tags: &[String]) -> CResult<String> {
        let (title, text) = self.post_text(group, title, body)?;
        let title = title.as_str();
        let at = self.send_rich(group, &text, None).await?;
        let root = MessageRef { group: *group, author: self.me(), sent_at: at };
        self.create_thread_tagged(&root, title, tags.iter().cloned().collect()).await
    }

    /// A post's title and its message, headed by it.
    fn post_text(&self, group: &GroupId, title: &str, body: &str) -> CResult<(String, String)> {
        let title = title.trim();
        if title.is_empty() {
            return Err(ClientError::Invalid(word!("a post needs a title").into()));
        }
        if self.inner.engine.lock().unwrap().is_media(group) {
            return Err(ClientError::Invalid(word!("a media channel's posts need an image or video").into()));
        }
        let text = prepare_text::post_source(title, body);
        Ok((title.to_string(), text))
    }

    /// Post an image or video, with a title, in a forum or media channel.
    /// Returns the thread's id.
    /// The apps' New Post uses [`Client::start_media_post`].
    pub async fn create_media_post(&self, group: &GroupId, title: &str, body: &str, tags: &[String], path: &str) -> CResult<String> {
        let (title, text) = self.media_post_text(group, title, body, path)?;
        let at = self.send_file(group, path, &text, false).await?;
        let root = MessageRef { group: *group, author: self.me(), sent_at: at };
        self.create_thread_tagged(&root, &title, tags.iter().cloned().collect()).await
    }

    /// A media post's title and caption, headed by it.
    fn media_post_text(&self, group: &GroupId, title: &str, body: &str, path: &str) -> CResult<(String, String)> {
        let title = title.trim();
        if title.is_empty() {
            return Err(ClientError::Invalid(word!("a post needs a title").into()));
        }
        if !self.inner.engine.lock().unwrap().is_forum(group) {
            return Err(ClientError::Invalid(word!("not a forum or media channel").into()));
        }
        if !crate::file_types::media_post_ok(path) {
            return Err(ClientError::Invalid(word!("a media post is an image or video").into()));
        }
        let text = prepare_text::post_source(title, body);
        Ok((title.to_string(), text))
    }

    // ---------------------------------------------------------- slash commands

    /// Set the slash commands `bot` answers in a server (replacing its
    /// others). Needs manage_webhooks; a bot account with it can register
    /// its own.
    pub async fn register_commands(&self, server: &ServerId, bot: &Aci, commands: Vec<(String, String, String)>) -> CResult<()> {
        let commands = commands
            .into_iter()
            .map(|(name, description, usage)| SlashCommand { name, description, usage, bot: bot.clone(), kind: CommandKind::Chat, ..Default::default() })
            .collect();
        self.register_command_list(server, bot, commands).await
    }

    /// [`Client::register_commands`] with their kinds: typed, or used on a
    /// message or a member from an Apps menu.
    // Not translated: for whoever runs a bot.
    pub async fn register_command_list(&self, server: &ServerId, bot: &Aci, commands: Vec<SlashCommand>) -> CResult<()> {
        let mine: Vec<SlashCommand> = commands
            .into_iter()
            .map(|c| SlashCommand {
                name: c.name.trim().trim_start_matches('/').to_lowercase(),
                description: c.description.trim().to_string(),
                usage: c.usage.trim().to_string(),
                bot: bot.clone(),
                kind: c.kind,
                options: c.options,
                ..Default::default()
            })
            .collect();
        if let Some(c) = mine.iter().find(|c| !valid_command_name(&c.name)) {
            return Err(ClientError::Invalid(format!("/{} isn't a command name (a-z, 0-9, - and _)", c.name).into()));
        }
        self.edit(server, |m| {
            if let Some(c) = mine.iter().find(|c| m.commands.iter().any(|o| o.name == c.name && &o.bot != bot)) {
                return Err(ClientError::Invalid(format!("another bot answers /{}", c.name).into()));
            }
            // Registering again keeps who may use each command, and where.
            let mut mine = mine;
            for c in mine.iter_mut() {
                if let Some(o) = m.commands.iter().find(|o| o.name == c.name && &o.bot == bot) {
                    c.roles = o.roles.clone();
                    c.channels = o.channels.clone();
                }
            }
            m.commands.retain(|c| &c.bot != bot);
            m.commands.extend(mine);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// A server's slash commands, or (with a prefix, as typed after the
    /// `/`) those that start with it, for the autocomplete.
    pub fn commands(&self, server: &ServerId, prefix: &str) -> Vec<crate::views::CommandView> {
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return vec![] };
        let p = prefix.trim_start_matches('/').to_lowercase();
        let mut out: Vec<crate::views::CommandView> = m
            .commands
            .iter()
            .filter(|c| c.name.starts_with(&p))
            .map(|c| command_view(&e, m, c))
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// The commands we may use in a channel (its roles and channels
    /// limits), or (with a prefix) those that start with it.
    pub fn commands_in(&self, group: &GroupId, prefix: &str) -> Vec<crate::views::CommandView> {
        self.commands_at(group, false, prefix)
    }

    /// [`Client::commands_in`], for a thread's composer if `in_thread`.
    /// Installed apps' aren't offered there: a use in a reply isn't sent
    /// to the app (`text_route`), and all of a thread is replies.
    pub fn commands_at(&self, group: &GroupId, in_thread: bool, prefix: &str) -> Vec<crate::views::CommandView> {
        let p = prefix.trim_start_matches('/').to_lowercase();
        let apps = if in_thread { vec![] } else { self.installed_apps() };
        let e = self.inner.engine.lock().unwrap();
        let mut out: Vec<crate::views::CommandView> = match e.locate(group) {
            Some((s, Some(ch))) => {
                let m = &s.manifest;
                m.commands.iter().filter(|c| c.name.starts_with(&p) && m.may_use(c, e.me(), &ch.id)).map(|c| command_view(&e, m, c)).collect()
            }
            Some((_, None)) => return vec![],
            None => vec![],
        };
        // Installed apps' commands, where the app isn't: the server's
        // commands of the same name win.
        for a in &apps {
            if !app_reaches(&e, group, &Aci(a.bot.clone())) {
                continue;
            }
            for name in a.commands.iter().filter(|c| c.starts_with(&p)) {
                if !out.iter().any(|o| &o.name == name) {
                    out.push(app_command_view(&e, a, name));
                }
            }
        }
        drop(e);
        // Built-in ones, where no bot or app has the name (slash_builtin.rs).
        let taken: Vec<String> = out.iter().map(|c| c.name.clone()).collect();
        out.extend(self.builtin_views(group, in_thread, &p, &taken));
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// The installed app whose command `text` uses in `group`, if the use
    /// should go to it 1:1 (it isn't in the chat, and the server has no
    /// command of that name). In our 1:1 with the app the use is sent as
    /// is.
    pub fn app_use_target(&self, group: &GroupId, text: &str) -> Option<Aci> {
        let rest = text.trim_start().strip_prefix('/')?;
        let name = rest.split(char::is_whitespace).next().unwrap_or("").to_lowercase();
        let c = self.commands_in(group, &name).into_iter().find(|c| c.name == name)?;
        if c.app.is_empty() || crate::ids::dm_group(&Aci(c.bot.clone())).as_ref() == Some(group) {
            return None;
        }
        Some(Aci(c.bot))
    }

    /// Use an installed app's command where the app isn't: send the use
    /// to it 1:1, and post its answer here under our name when it comes
    /// (or show it here to us alone, if it answers privately).
    async fn use_app(&self, group: &GroupId, app: &Aci, text: &str) -> CResult<u64> {
        self.may_post(group)?;
        {
            let mut posts = self.inner.webhook_posts.lock().unwrap();
            let q = posts.entry("mine:commands".into()).or_default();
            let now = std::time::Instant::now();
            while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
                q.pop_front();
            }
            if q.len() >= 5 {
                return Err(ClientError::Invalid(word!("apps answer 5 commands a minute: wait a moment").into()));
            }
            q.push_back(now);
        }
        // Not translated: a caller's mistake.
        let dm = crate::ids::dm_group(app).ok_or_else(|| ClientError::Invalid("not an account".into()))?;
        let text = text.trim();
        let used: String = text.lines().next().unwrap_or("").chars().take(200).collect();
        let at = self.send_rich(&dm, text, None).await?;
        let (ch, cmds) = self.inner.engine.lock().unwrap().note_app_use(app.clone(), at, *group, used);
        self.emit(ch);
        self.run(cmds).await;
        Ok(at)
    }

    /// What the command being typed in `draft` takes, for the hint above
    /// the box: once its name is followed by a space, for a command with
    /// options that we may use in this channel.
    pub fn command_hint(&self, group: &GroupId, draft: &str) -> Option<crate::views::CommandHint> {
        self.command_hint_at(group, false, draft)
    }

    /// [`Client::command_hint`], for a thread's composer if `in_thread`.
    pub fn command_hint_at(&self, group: &GroupId, in_thread: bool, draft: &str) -> Option<crate::views::CommandHint> {
        if let Some(h) = self.builtin_hint(group, in_thread, draft) {
            return Some(h);
        }
        let rest = draft.strip_prefix('/')?;
        let (name, args) = rest.split_once(char::is_whitespace)?;
        let name = name.to_lowercase();
        if let Some(a) = self.app_use_target(group, draft).filter(|_| !in_thread) {
            let v = self.commands_in(group, &name).into_iter().find(|c| c.name == name && c.bot == a.0)?;
            let hint = crate::options::hint(&v.options, args, &crate::options::Lookup::none());
            return Some(crate::views::CommandHint { name: v.name, description: v.description, app: v.app, builtin: false, hint });
        }
        let e = self.inner.engine.lock().unwrap();
        let (s, Some(ch)) = e.locate(group)? else { return None };
        let m = &s.manifest;
        let c = m.commands.iter().find(|c| c.name == name && !c.options.is_empty() && m.may_use(c, e.me(), &ch.id))?;
        Some(crate::views::CommandHint { name: c.name.clone(), description: c.description.clone(), app: String::new(), builtin: false, hint: e.options_hint(m, &c.options, args) })
    }

    /// Limit who may use a command, and where: members with one of `roles`
    /// (empty: everyone; whoever can manage commands always may), in
    /// `channels` (empty: all). Needs manage_webhooks.
    pub async fn set_command_access(&self, server: &ServerId, name: &str, roles: BTreeSet<RoleId>, channels: BTreeSet<ChannelId>) -> CResult<()> {
        self.edit(server, |m| {
            if roles.iter().any(|r| m.role(r).is_none()) || channels.iter().any(|c| m.channel(c).is_none()) {
                return Err(ClientError::Invalid(word!("no such role or channel").into()));
            }
            let c = m.commands.iter_mut().find(|c| c.name == name).ok_or_else(|| ClientError::said(|| tr!("no /{name} here", in "why a command's limits couldn't be set: the server has no such command")))?;
            c.roles = roles;
            c.channels = channels;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Slash commands people use that our bot answers (at most 5 a minute
    /// per person). Answer with [`Client::reply_to`].
    pub fn interactions(&self) -> broadcast::Receiver<crate::views::Interaction> {
        self.inner.interactions.subscribe()
    }

    /// Answer an interaction, quoting it (for a button press, the bot's
    /// message the button was under).
    // Not translated: for whoever runs a bot.
    pub async fn reply_to(&self, i: &crate::views::Interaction, text: &str) -> CResult<u64> {
        let group = GroupId::from_base64(&i.group).map_err(|_| ClientError::Invalid("bad group".into()))?;
        let quoted = if i.message_author.is_empty() { &i.author } else { &i.message_author };
        // A form's answers have no message to quote.
        let r = (i.sent_at != 0).then(|| MessageRef { group, author: Aci(quoted.clone()), sent_at: i.sent_at });
        let text: String = text.trim().chars().take(4000).collect();
        self.send_rich(&group, &text, r.as_ref()).await
    }

    /// Answer an interaction with buttons under the answer: (id, label,
    /// style) each. Presses come back as interactions with `button` set.
    /// Official Signal apps show only the text, so say there how else to
    /// answer (a command, say).
    pub async fn reply_with_buttons(&self, i: &crate::views::Interaction, text: &str, buttons: Vec<(String, String, String)>) -> CResult<u64> {
        let buttons = buttons.into_iter().map(|(id, label, style)| crate::control::Button { id, label, style, ..Default::default() }).collect();
        self.reply_with_components(i, text, buttons).await
    }

    /// Answer with buttons and select menus under the answer. A pick from
    /// a menu comes back as an interaction with `button` (the menu's id)
    /// and `selected` set.
    // Not translated: for whoever runs a bot.
    pub async fn reply_with_components(&self, i: &crate::views::Interaction, text: &str, buttons: Vec<crate::control::Button>) -> CResult<u64> {
        // Buttons travel in a server's control group: used 1:1, the text.
        if i.private {
            return self.reply_to(i, text).await;
        }
        let buttons: Vec<crate::control::Button> = buttons
            .into_iter()
            .map(|b| crate::control::Button {
                label: b.label.trim().to_string(),
                options: b.options.into_iter().map(|o| crate::control::SelectOption { label: o.label.trim().to_string(), description: o.description.trim().to_string(), ..o }).collect(),
                ..b
            })
            .collect();
        if !crate::control::valid_buttons(&buttons) {
            return Err(ClientError::Invalid("at most ten buttons, each with its own id and a short label".into()));
        }
        let group = GroupId::from_base64(&i.group).map_err(|_| ClientError::Invalid("bad group".into()))?;
        {
            let e = self.inner.engine.lock().unwrap();
            if !e.locate(&group).is_some_and(|(s, _)| s.manifest.commands.iter().any(|c| &c.bot == e.me())) {
                return Err(ClientError::Invalid("only a bot puts buttons under its messages".into()));
            }
        }
        let at = self.reply_to(i, text).await?;
        let r = self.inner.engine.lock().unwrap().set_buttons(MessageRef { group, author: self.me(), sent_at: at }, buttons);
        let (changes, cmds) = r.map_err(|e| ClientError::Invalid(e.into()))?;
        self.emit(changes);
        self.run(cmds).await;
        Ok(at)
    }

    /// Answer an interaction so that only whoever it came from sees it
    /// (Discord's ephemeral reply). It goes to them 1:1, headed with the
    /// channel, and their app shows it there; Signal's own apps show it as
    /// a 1:1 message.
    // Not translated: for whoever runs a bot.
    pub async fn reply_privately(&self, i: &crate::views::Interaction, text: &str) -> CResult<u64> {
        let to = Aci(i.author.clone());
        let g = crate::ids::dm_group(&to).ok_or_else(|| ClientError::Invalid("no one to answer".into()))?;
        let text = text.trim();
        if text.is_empty() {
            return Err(ClientError::Invalid("nothing to say".into()));
        }
        // Used where we aren't: quote the use, so their app shows the
        // answer in the chat they typed it in.
        if i.private {
            let r = MessageRef { group: g, author: to, sent_at: i.sent_at };
            let text: String = text.chars().take(4000).collect();
            return self.send_text(&g, &format!("{}{text}", crate::EPHEMERAL_HEAD), Some(&r)).await;
        }
        self.send_text(&g, &format!("{}{} #{}\n{text}", crate::EPHEMERAL_HEAD, i.server_name, i.channel), None).await
    }

    /// Put away a bot's answer that only we could see.
    pub fn dismiss_ephemeral(&self, group: &GroupId, bot: &Aci, sent_at: u64) {
        let ch = self.inner.engine.lock().unwrap().dismiss_ephemeral(group, bot, sent_at);
        self.emit(ch);
    }

    /// Answer an interaction with a form for whoever it came from: a title
    /// and one to five boxes. Their answers come back as an interaction with
    /// `modal` set to the returned id (within 15 minutes, or never).
    // Not translated: for whoever runs a bot.
    pub async fn open_modal(&self, i: &crate::views::Interaction, title: &str, fields: Vec<crate::modal::ModalField>) -> CResult<String> {
        if i.private {
            return Err(ClientError::Invalid("forms need a server: answer with text".into()));
        }
        let group = GroupId::from_base64(&i.group).map_err(|_| ClientError::Invalid("bad group".into()))?;
        let r = self.inner.engine.lock().unwrap().open_modal(&Aci(i.author.clone()), group, title, fields);
        let (id, cmd) = r.map_err(|e| ClientError::Invalid(e.into()))?;
        self.run(vec![cmd]).await;
        Ok(id)
    }

    /// Bots' forms for us, as they arrive.
    pub fn modal_requests(&self) -> broadcast::Receiver<crate::views::ModalView> {
        self.inner.modal_requests.subscribe()
    }

    /// Bots' forms waiting for us.
    pub fn modals(&self) -> Vec<crate::views::ModalView> {
        self.inner.engine.lock().unwrap().modals()
    }

    /// Send a form's answers (box id → text), sealed so only the bot reads
    /// them; or, with `None`, put the form away.
    pub async fn submit_modal(&self, id: &str, values: Option<BTreeMap<String, String>>) -> CResult<()> {
        let r = self.inner.engine.lock().unwrap().submit_modal(id, values);
        if let Some(cmd) = r.map_err(|e| ClientError::Invalid(e.into()))? {
            self.run(vec![cmd]).await;
        }
        Ok(())
    }

    /// Press a button under a bot's message.
    pub async fn press_button(&self, group: &GroupId, bot: &Aci, sent_at: u64, id: &str) -> CResult<()> {
        self.pick(group, bot, sent_at, id, vec![]).await
    }

    /// Pick from a select menu under a bot's message (the choices' values).
    pub async fn pick(&self, group: &GroupId, bot: &Aci, sent_at: u64, id: &str, values: Vec<String>) -> CResult<()> {
        let target = MessageRef { group: *group, author: bot.clone(), sent_at };
        let cmd = self.inner.engine.lock().unwrap().press_button(&target, id, values).map_err(|e| ClientError::Invalid(e.into()))?;
        self.run(vec![cmd]).await;
        Ok(())
    }

    /// Use a message command (from a message's Apps menu): `/name`,
    /// replying to the message.
    pub async fn use_on_message(&self, target: &MessageRef, command: &str) -> CResult<u64> {
        self.send_text(&target.group, &format!("/{command}"), Some(target)).await
    }

    // --------------------------------------------------------------- webhooks

    /// Host webhooks (guild-admind does): posts reach us at `base_url`
    /// `/api/webhooks/{id}/{token}`. Says so in every server we're in.
    pub async fn host_webhooks(&self, base_url: &str) -> CResult<()> {
        let url = base_url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 300 || url.chars().any(char::is_whitespace) {
            return Err(ClientError::Invalid(word!("the base URL must be http(s)://…").into()));
        }
        let cmds = self.inner.engine.lock().unwrap().host_webhooks(url);
        self.run(cmds).await;
        Ok(())
    }

    /// Members who host webhooks for a server, and where.
    pub fn webhook_hosts(&self, server: &ServerId) -> Vec<crate::views::WebhookHostView> {
        let e = self.inner.engine.lock().unwrap();
        let m = e.manifest(server);
        e.webhook_hosts(server)
            .into_iter()
            .map(|(a, base_url)| crate::views::WebhookHostView { name: e.display_name(&a, m), aci: a.0, base_url })
            .collect()
    }

    /// Make an incoming webhook into `channel`, hosted by `host`'s app.
    /// Returns its id and secret token: the URL is the host's base URL,
    /// then `/api/webhooks/{id}/{token}`. The token isn't kept, only its
    /// hash, so it's shown once.
    pub async fn create_webhook(&self, server: &ServerId, channel: &ChannelId, name: &str, host: &Aci) -> CResult<(String, String)> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
        if name.is_empty() || name.chars().count() > crate::webhook::MAX_NAME {
            return Err(ClientError::Invalid(word!("a webhook needs a name (up to 80 characters)").into()));
        }
        // A webhook's message isn't a post (channel_editor::webhook_channels).
        if self.manifest(server).and_then(|m| m.channel(channel).map(|c| c.forum || c.media)).unwrap_or(false) {
            return Err(ClientError::Invalid(word!("a webhook posts into a channel with a chat, not a forum").into()));
        }
        let (_, token) = crate::history::new_key().map_err(|e| ClientError::Invalid(e.into()))?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let me = self.me();
        let w = Webhook {
            id: id.clone(),
            name,
            channel: channel.clone(),
            host: host.clone(),
            token_sha256: control::sha256_hex(token.as_bytes()),
            created_by: me,
        };
        self.edit(server, |m| {
            if m.channel(channel).is_none() {
                return Err(ClientError::Invalid(word!("no such channel").into()));
            }
            m.webhooks.push(w);
            Ok(())
        })
        .await?;
        Ok((id, token))
    }

    pub async fn delete_webhook(&self, server: &ServerId, id: &str) -> CResult<()> {
        self.edit(server, |m| {
            let n = m.webhooks.len();
            m.webhooks.retain(|w| w.id != id);
            if m.webhooks.len() == n {
                return Err(ClientError::Invalid(word!("no such webhook").into()));
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub fn webhooks(&self, server: &ServerId) -> Vec<crate::views::WebhookView> {
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return vec![] };
        let hosts = e.webhook_hosts(server);
        m.webhooks
            .iter()
            .map(|w| {
                let ch = m.channel(&w.channel);
                let (host_name, base_url, created_by_name) = (e.display_name(&w.host, Some(m)), hosts.get(&w.host).cloned(), e.display_name(&w.created_by, Some(m)));
                let place = ch.map(|c| crate::place::chat_name(&crate::channel_editor::key_of(c), &c.name)).unwrap_or_default();
                crate::views::WebhookView {
                    id: w.id.clone(),
                    name: w.name.clone(),
                    channel: w.channel.0.clone(),
                    channel_name: ch.map(|c| c.name.clone()).unwrap_or_default(),
                    host: w.host.0.clone(),
                    line: lang::facts([
                        tr!("Posts in {channel}", in "a webhook, in the server's settings", channel = place),
                        if base_url.is_none() {
                            tr!("Hosted by {name} (offline)", in "a webhook: whose sigcord passes its messages on", name = host_name)
                        } else {
                            tr!("Hosted by {name}", in "a webhook: whose sigcord passes its messages on", name = host_name)
                        },
                    ]),
                    made_by: tr!("Made by {name}", in "a webhook, and who made it", name = created_by_name),
                    host_name,
                    base_url,
                    created_by_name,
                }
            })
            .collect()
    }

    /// A post to a webhook we host (guild-admind's HTTP side calls this
    /// with the URL's id and token and the body). Returns when it was sent.
    pub async fn webhook_post(&self, id: &str, token: &str, payload: &crate::webhook::WebhookPayload) -> CResult<u64> {
        let (_, group, name) = self.webhook_target(id, token, payload.username.as_deref())?;
        self.webhook_slot(id, true)?;
        self.may_post(&group)?;
        let body = format!("{}\n{}", crate::webhook::header(&name), payload.text());
        let msg = self.with_timer(&group, OutgoingMessage { body, ..Default::default() });
        let sent = self.inner.backend.send_full(&group, msg.clone()).await.map_err(|e| self.send_refusal(&group, e))?;
        let at = sent.sent_at;
        let ch = self.inner.engine.lock().unwrap().record_sent_with(group, &msg, sent);
        self.emit(ch);
        Ok(at)
    }

    /// A webhook post's server, channel and name, if `token` is right, we
    /// host the webhook and it's under its rate limit: checked before
    /// anything is done for a post (its picture is fetched only for one
    /// that will go, so pictures are held to the posts' limit too).
    // Not translated: the answer to the program that posts.
    pub fn webhook_target(&self, id: &str, token: &str, username: Option<&str>) -> CResult<(ServerId, GroupId, String)> {
        let me = self.me();
        let target = {
            let e = self.inner.engine.lock().unwrap();
            let found = e.servers_list().find_map(|m| m.webhooks.iter().find(|w| w.id == id).map(|w| (m, w)));
            let Some((m, w)) = found else { return Err(ClientError::Invalid("unknown webhook".into())) };
            if !crate::webhook::same_digest(&control::sha256_hex(token.as_bytes()), &w.token_sha256) {
                return Err(ClientError::Invalid("unknown webhook".into()));
            }
            if w.host != me {
                return Err(ClientError::Invalid("another member hosts this webhook".into()));
            }
            let Some(ch) = m.channel(&w.channel) else { return Err(ClientError::Invalid("its channel is gone".into())) };
            (m.server_id.clone(), ch.group.id, crate::webhook::display_name(&w.name, username))
        };
        self.webhook_slot(id, false)?;
        Ok(target)
    }

    /// A webhook's rate limit (PER_MINUTE posts a minute): Slowmode if it's
    /// used up; `take` counts this post.
    fn webhook_slot(&self, id: &str, take: bool) -> CResult<()> {
        let mut posts = self.inner.webhook_posts.lock().unwrap();
        let q = posts.entry(id.to_string()).or_default();
        let now = std::time::Instant::now();
        while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
            q.pop_front();
        }
        if q.len() >= crate::webhook::PER_MINUTE {
            return Err(ClientError::Slowmode { wait: 60 - q.front().map(|t| now.duration_since(*t).as_secs() as u32).unwrap_or(0).min(60) });
        }
        if take {
            q.push_back(now);
        }
        Ok(())
    }

    /// Where an announcement channel could be followed into: channels of
    /// our other servers that we manage and can post in, as (server,
    /// channel, "Server #channel").
    pub fn follow_targets(&self, source: &GroupId) -> Vec<(ServerId, ChannelId, String)> {
        self.inner.engine.lock().unwrap().follow_targets(source)
    }

    /// Follow an announcement channel into one of our channels (Discord's
    /// "Follow"): our app passes its new posts on while we're in both.
    pub async fn follow_into(&self, source: &GroupId, server: &ServerId, target: &ChannelId) -> CResult<String> {
        let label = {
            let e = self.inner.engine.lock().unwrap();
            if !e.follow_targets(source).iter().any(|(s, c, _)| s == server && c == target) {
                return Err(ClientError::Invalid(word!("can't follow that channel into that one").into()));
            }
            // Not translated: a caller's mistake.
            let Some((s, Some(ch))) = e.locate(source) else { return Err(ClientError::Invalid("not a channel".into())) };
            format!("{} #{}", s.manifest.name, ch.name)
        };
        let me = self.me();
        let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
        let device = self.inner.engine.lock().unwrap().device().map(str::to_string);
        let f = ChannelFollow { id: id.clone(), source_group: *source, source: label, target: target.clone(), by: me, since: now_ms(), device };
        self.edit(server, |m| {
            if m.channel_follows.iter().any(|x| x.source_group == f.source_group && x.target == f.target) {
                return Err(ClientError::Invalid(word!("already followed there").into()));
            }
            m.channel_follows.push(f);
            Ok(())
        })
        .await?;
        Ok(id)
    }

    /// Stop a follow (ours, or anyone's with manage_channels).
    pub async fn unfollow(&self, server: &ServerId, id: &str) -> CResult<()> {
        self.edit(server, |m| {
            let before = m.channel_follows.len();
            m.channel_follows.retain(|f| f.id != id);
            if m.channel_follows.len() == before {
                return Err(ClientError::Invalid(word!("no such follow").into()));
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// A server's follows: (id, source, our channel's name, who passes
    /// them on).
    pub fn channel_follows(&self, server: &ServerId) -> Vec<crate::views::FollowView> {
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return vec![] };
        m.channel_follows
            .iter()
            .map(|f| crate::views::FollowView {
                id: f.id.clone(),
                source: f.source.clone(),
                target: m.channel(&f.target).map(|c| c.name.clone()).unwrap_or_default(),
                by: e.display_name(&f.by, Some(m)),
                mine: f.by == self.me(),
            })
            .collect()
    }

    /// Find someone by their Signal username (`name.42`, with or without
    /// the `@`), to message them without their number.
    /// What's above the oldest message we have of a channel: its beginning,
    /// more to ask for, or what we've asked for (engine/above.rs). Changes
    /// come as `Change::Messages`.
    pub fn above(&self, group: &GroupId) -> Above {
        self.inner.engine.lock().unwrap().above(group)
    }

    /// The reader has come to the oldest message we have: ask for the page
    /// before it, if there may be one and it's time. It arrives like other
    /// shared history (`imported`). What's above now.
    pub fn reached_top(&self, group: &GroupId) -> Above {
        let (ask, above) = {
            let mut e = self.inner.engine.lock().unwrap();
            (e.ask_above(group), e.above(group))
        };
        if let Some(ask) = ask {
            let c = self.clone();
            self.inner.rt.spawn(async move { c.run(vec![ask]).await });
        }
        above
    }

    /// Who has this username (`name.42`), or this username link
    /// (`https://signal.me/#eu/…`, as Signal's apps share them).
    pub async fn find_by_username(&self, username: &str) -> CResult<Option<Aci>> {
        if let Some(link) = username_link(username) {
            return Ok(self.inner.backend.lookup_username_link(&link).await?);
        }
        let u = username.trim().trim_start_matches('@').to_lowercase();
        let ok = u.split_once('.').is_some_and(|(nick, digits)| {
            (3..=32).contains(&nick.chars().count())
                && nick.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !nick.starts_with(|c: char| c.is_ascii_digit())
                && digits.len() >= 2
                && digits.len() <= 9
                && digits.chars().all(|c| c.is_ascii_digit())
        });
        if !ok {
            return Err(ClientError::Invalid(word!("a Signal username looks like name.42").into()));
        }
        Ok(self.inner.backend.lookup_username(&u).await?)
    }

    // ---------------------------------------------------------------- backups

    /// Write an encrypted backup of this app's data (servers, settings,
    /// message history; never Signal's keys) to `dest`. Returns the
    /// recovery key: show it once, it isn't kept anywhere.
    pub async fn export_backup(&self, dest: &std::path::Path) -> CResult<String> {
        self.export(dest, false).await
    }

    /// One for another install of ours on this device, that takes over from
    /// this one: with what a backup leaves out (linking/along.rs).
    pub async fn export_move(&self, dest: &std::path::Path) -> CResult<String> {
        self.export(dest, true).await
    }

    async fn export(&self, dest: &std::path::Path, moving: bool) -> CResult<String> {
        let c = self.clone();
        let dest = dest.to_path_buf();
        tokio::task::spawn_blocking(move || c.write_backup(&dest, moving)).await.map_err(|e| ClientError::Io(e.to_string()))?
    }

    /// The state and the messages of one moment, for a backup, while more
    /// may be coming in: what the store hasn't got yet is written first, and
    /// no other save comes between.
    fn moment(&self) -> CResult<(EngineSnapshot, Option<crate::store::Moment>)> {
        let failed = |e: crate::store::StoreError| ClientError::Io(e.to_string());
        let _one = self.inner.flushing.lock().unwrap_or_else(|e| e.into_inner());
        let store = self.inner.store.lock().unwrap().clone();
        let (ops, mut snap) = {
            let mut e = self.inner.engine.lock().unwrap();
            (e.outbox(), e.snapshot())
        };
        // How far this install's backend has got: no other counts as it does.
        snap.saved = 0;
        let Some(store) = store else { return Ok((snap, None)) };
        if !ops.is_empty() {
            store.write(&ops, true).map_err(failed)?;
            self.inner.engine.lock().unwrap().written(&ops);
        }
        Ok((snap, Some(store.moment().map_err(failed)?)))
    }

    fn write_backup(&self, dest: &std::path::Path, moving: bool) -> CResult<String> {
        let io = |e: std::io::Error| ClientError::Io(e.to_string());
        let Some(dir) = self.inner.opts.data_dir.clone() else {
            return Err(ClientError::Invalid(word!("this app keeps nothing on disk to back up").into()));
        };
        self.flush(true);
        let tmp = dir.join(format!("backup-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).map_err(io)?;
        let vault = self.vault();
        let result = (|| {
            let (snap, messages) = self.moment()?;
            if let Some(m) = messages {
                m.copy_to(&tmp.join("messages.redb"), vault).map_err(|e| ClientError::Io(e.to_string()))?;
            }
            let state = pack_snapshot(&snap).map_err(io)?;
            let about = serde_json::json!({ "me": self.me().0, "made_at": now_ms(), "client": crate::engine::CLIENT_NAME });
            let (shown, key) = crate::backup::new_key().map_err(io)?;
            let (part, file) = crate::backup::part_file(dest, &tmp).map_err(io)?;
            let mut w = crate::backup::Writer::new(std::io::BufWriter::new(file), &key).map_err(io)?;
            for (name, bytes) in [("about.json", about.to_string().as_bytes()), ("guild-state.json.z", &state)] {
                w.file(name, bytes.len() as u64, bytes).map_err(io)?;
            }
            // The copy is encrypted as our own store is; what goes in the
            // backup is redb's plain bytes, so any install can restore it.
            if crate::files::exists(tmp.join("messages.redb")) {
                let (size, bytes) = vault.database_bytes(&tmp.join("messages.redb")).map_err(io)?;
                w.file("messages.redb", size, bytes).map_err(io)?;
            }
            if moving {
                // The rest is saved as it changes.
                if !friend_map_glue::save(self) {
                    return Err(ClientError::Io(tr!("the friend map couldn't be saved").into()));
                }
                use crate::linking::along;
                for name in along::names(&dir).map_err(io)? {
                    match vault.read(dir.join(&name)) {
                        Ok(b) => w.file(&format!("{}/{name}", along::IN), b.len() as u64, &b[..]).map_err(io)?,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(io(e)),
                    }
                }
            }
            let f = w.finish().map_err(io)?.into_inner().map_err(|e| ClientError::Io(e.to_string()))?;
            f.sync_all().map_err(io)?;
            crate::backup::put(&part, dest).map_err(io)?;
            Ok(shown)
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        result
    }

    /// Restore a backup into `data_dir`, for `me` (the account this
    /// install is linked to), before starting the client there. Refuses a
    /// data directory that already has this app's data. All or nothing: the
    /// app may end at any point of it (linking/restore.rs).
    pub fn restore_backup(src: &std::path::Path, recovery_key: &str, data_dir: &std::path::Path, me: &Aci, vault: &Vault) -> CResult<()> {
        let io = |e: std::io::Error| ClientError::Io(e.to_string());
        let key = crate::backup::parse_key(recovery_key).ok_or_else(|| ClientError::Invalid(word!("that isn't a recovery key (13 groups of 4 letters and digits)").into()))?;
        crate::linking::restore::finish(data_dir).map_err(io)?;
        if crate::linking::restore::has_data(data_dir) {
            return Err(ClientError::Invalid(word!("this install already has data: restore into a fresh one").into()));
        }
        let tmp = crate::linking::restore::begin(data_dir).map_err(io)?;
        let result = (|| {
            let f = std::fs::File::open(src).map_err(io)?;
            crate::backup::read(std::io::BufReader::new(f), &key, |name, size, r| match name {
                "messages.redb" => vault.put_database(&tmp.join(name), size, r),
                "about.json" | "guild-state.json.z" => vault.write_from(&tmp.join(name), r, true),
                _ => match crate::linking::along::path(&tmp, name) {
                    Some(p) => {
                        std::fs::create_dir_all(p.parent().expect("in a folder"))?;
                        vault.write_from(&p, r, true)
                    }
                    None => Ok(()),
                },
            })
            .map_err(|e| ClientError::Invalid(crate::backup::why(&e).into()))?;
            let about: serde_json::Value =
                serde_json::from_slice(&vault.read(tmp.join("about.json")).map_err(io)?).map_err(|e| ClientError::Invalid(e.to_string().into()))?;
            if about.get("me").and_then(|v| v.as_str()) != Some(me.0.as_str()) {
                return Err(ClientError::Invalid(word!("this backup is of another Signal account").into()));
            }
            // Backups made before `moment` said so: another install's count.
            if let Some(mut snap) = load_snapshot(&tmp, vault).filter(|s| s.saved > 0) {
                snap.saved = 0;
                save_snapshot(&tmp, &snap, vault).map_err(io)?;
            }
            crate::linking::restore::ready(&tmp).map_err(io)
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&tmp);
            return result;
        }
        crate::linking::restore::finish(data_dir).map_err(io)
    }

    /// Say we're 18 or over, for age-restricted channels (this app only).
    pub fn confirm_age(&self) {
        let ch = self.inner.engine.lock().unwrap().confirm_age();
        self.emit(ch);
    }

    /// A post's tags (a forum's own).
    pub async fn set_thread_tags(&self, server: &ServerId, id: &str, tags: &[String]) -> CResult<()> {
        self.edit(server, |m| {
            let mut t = m.threads.get(id).cloned().ok_or_else(|| ClientError::Invalid(word!("no such thread").into()))?;
            t.tags = tags.iter().cloned().collect();
            m.threads.insert(id.to_string(), t);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// A chat's threads, most recently active first; new posts of ours
    /// still on their way among them.
    pub fn threads(&self, group: &GroupId) -> Vec<ThreadView> {
        let mut out = self.inner.engine.lock().unwrap().threads_view(group);
        self.add_sending_posts(group, &mut out);
        out
    }

    /// A thread's root, then its messages, oldest first.
    pub fn thread_messages(&self, server: &ServerId, id: &str) -> Vec<MessageView> {
        let mut e = self.inner.engine.lock().unwrap();
        let since = e.manifest(server).and_then(|m| m.threads.get(id)).map(|t| t.since());
        if let (Some((g, _)), Some(since)) = (e.thread_place(server, id), since) {
            e.prepare_since(&g, since);
        }
        let mut out = e.thread_messages_view(server, id);
        self.add_sending_in_thread(&e, server, id, &mut out);
        if out.is_empty() {
            self.add_sending_post(&e, server, id, &mut out);
        }
        match e.thread_place(server, id) {
            Some((_, root)) => crate::views::message::finish_thread(&mut out, &root.author.0, root.sent_at),
            None => crate::views::message::mark_grouped(&mut out),
        }
        if e.manifest(server).and_then(|m| m.threads.get(id)).is_some_and(|t| t.archived) {
            crate::views::message::read_only(&mut out);
        }
        out
    }

    /// Post in a thread, replying to one of its messages or (by default)
    /// its root.
    /// The apps' thread composers use [`Client::start_in_thread`].
    pub async fn send_in_thread(&self, server: &ServerId, id: &str, text: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        self.send_text(&g, text, Some(&target)).await
    }

    /// Rename or (un)archive a thread. A blank name is refused
    /// ([`crate::thread_words::name_of`]).
    pub async fn edit_thread(&self, server: &ServerId, id: &str, name: Option<String>, archived: Option<bool>) -> CResult<()> {
        let name = name.map(|n| crate::thread_words::name_of(&n)).transpose().map_err(|e| ClientError::Invalid(e.into()))?;
        self.edit(server, |m| {
            let mut t = m.threads.get(id).cloned().ok_or_else(|| ClientError::Invalid(word!("no such thread").into()))?;
            if let Some(n) = &name {
                t.name = n.clone();
            }
            if let Some(a) = archived {
                t.archived = a;
            }
            m.threads.insert(id.to_string(), t);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Delete a thread. Its messages stay in the chat, as plain replies.
    pub async fn delete_thread(&self, server: &ServerId, id: &str) -> CResult<()> {
        self.edit(server, |m| {
            m.threads.remove(id).ok_or_else(|| ClientError::Invalid(word!("no such thread").into()))?;
            Ok(())
        })
        .await
        .map(|_| ())
    }
    /// Search message history, newest first. `scope`: a server id, a group
    /// (base64), or `None` for everything. See [`crate::search`] for the
    /// query syntax.
    pub async fn search(&self, query: &str, scope: Option<&str>, limit: usize) -> Vec<SearchHit> {
        let q = crate::search::SearchQuery::parse(query);
        if q.is_empty() || limit == 0 {
            return vec![];
        }
        let plan = self.inner.engine.lock().unwrap().search_plan(q, scope);
        let hits = tokio::task::spawn_blocking(move || plan.run(limit)).await.unwrap_or_default();
        self.inner.engine.lock().unwrap().search_views(hits)
    }

    /// Start (or go to) a 1:1 chat. It's listed under Signal; its id is
    /// what to send to.
    // Not translated: a caller's mistake.
    pub fn open_dm(&self, peer: &Aci) -> CResult<GroupId> {
        let g = crate::ids::dm_group(peer).ok_or_else(|| ClientError::Invalid(word!("not a Signal account id").into()))?;
        if self.inner.engine.lock().unwrap().ensure_dm(&g) {
            self.emit(vec![Change::Servers, Change::Channels { server: crate::HOME.into() }]);
        }
        Ok(g)
    }

    /// Answer a message request: accept it, or delete the chat, block its
    /// sender, or both. Our other devices are told.
    pub async fn answer_request(&self, group: &GroupId, answer: RequestAnswer) -> CResult<()> {
        // Not translated: a caller's mistake.
        let peer = crate::ids::dm_peer(group).ok_or_else(|| ClientError::Invalid("not a 1:1 chat".into()))?;
        self.inner.backend.answer_request(&peer, answer).await?;
        let ch = self.inner.engine.lock().unwrap().answer_request(&peer, answer);
        self.emit(ch);
        Ok(())
    }

    /// Our safety number with someone, to compare in person or on a call:
    /// 60 digits (show them in 12 groups of 5).
    pub async fn safety_number(&self, peer: &Aci) -> CResult<String> {
        Ok(self.inner.backend.safety_number(peer).await?)
    }

    /// Dismiss a "safety number changed" warning.
    pub fn ack_safety(&self, peer: &Aci) {
        let ch = self.inner.engine.lock().unwrap().ack_safety(peer);
        self.emit(ch);
    }

    /// Block or unblock someone: nothing from them shows, in any chat.
    pub async fn set_blocked(&self, who: &Aci, blocked: bool) -> CResult<()> {
        self.inner.backend.set_blocked(who, blocked).await?;
        let ch = self.inner.engine.lock().unwrap().set_blocked(who, blocked);
        self.emit(ch);
        Ok(())
    }

    pub fn blocked(&self) -> Vec<Aci> {
        self.inner.engine.lock().unwrap().blocked_list()
    }

    /// Delete a 1:1 chat and its history here.
    pub fn delete_chat(&self, group: &GroupId) {
        let ch = self.inner.engine.lock().unwrap().delete_chat(group);
        self.emit(ch);
        self.drop_scheduled(group);
    }

    /// Turn a 1:1 chat's disappearing messages on (seconds) or off.
    pub async fn set_dm_timer(&self, group: &GroupId, timer: Option<u32>) -> CResult<()> {
        if crate::ids::dm_peer(group).is_none() {
            // Not translated: a caller's mistake.
            return Err(ClientError::Invalid("not a 1:1 chat".into()));
        }
        let timer = timer.filter(|t| *t > 0);
        self.inner.backend.set_dm_timer(group, timer).await?;
        self.apply(BackendEvent::DmTimer { group: *group, author: self.me(), timer }).await;
        Ok(())
    }

    /// Pinned messages, newest pin first.
    pub fn pinned(&self, group: &GroupId) -> Vec<MessageView> {
        self.inner.engine.lock().unwrap().pinned_view(group)
    }
    pub fn typing(&self, group: &GroupId) -> Vec<String> {
        self.inner.engine.lock().unwrap().typing_view(group)
    }
    pub fn emoji(&self, server: &str) -> Vec<crate::emoji::Segment> {
        self.inner.engine.lock().unwrap().emoji_view(server)
    }
    /// Those of other servers that messages here have (`guest_emoji.rs`),
    /// for its settings: nothing else offers them.
    pub fn guest_emoji(&self, server: &ServerId) -> Vec<crate::emoji::Segment> {
        self.manifest(server).map(|m| m.guest_emoji().map(crate::emoji::custom_segment).collect()).unwrap_or_default()
    }
    /// The names of a server's animated emoji (APNG or animated WebP), so
    /// pickers and messages can play them.
    pub fn animated_emoji(&self, server: &ServerId) -> BTreeSet<String> {
        self.manifest(server).map(|m| m.emoji.iter().filter(|e| e.animated).map(|e| e.name.clone()).collect()).unwrap_or_default()
    }
    pub fn manifest(&self, server: &ServerId) -> Option<Manifest> {
        self.inner.engine.lock().unwrap().manifest(server).cloned()
    }
    pub fn server_of_group(&self, group: &GroupId) -> Option<ServerId> {
        self.inner.engine.lock().unwrap().locate(group).map(|(s, _)| s.manifest.server_id.clone())
    }
    pub fn group_info(&self, group: &GroupId) -> Option<GroupInfo> {
        self.inner.engine.lock().unwrap().group(group).cloned()
    }
    pub fn display_name(&self, who: &Aci) -> String {
        self.inner.engine.lock().unwrap().display_name(who, None)
    }

    async fn cached_profile(&self, who: &Aci) -> (Profile, Option<Arc<Vec<u8>>>) {
        const FRESH: std::time::Duration = PROFILE_FRESH;
        if let Some((p, a, at)) = self.inner.profiles.lock().unwrap().get(who) {
            if at.elapsed() < FRESH {
                return (p.clone(), a.clone());
            }
        }
        let changes = || self.inner.profile_changes.load(std::sync::atomic::Ordering::SeqCst);
        let asked = changes();
        let mut failed = false;
        let p = match self.inner.backend.profile(who).await {
            Ok(p) => p,
            Err(e) => {
                if !matches!(e, BackendError::Unsupported(_)) {
                    failed = true;
                    tracing::debug!("profile lookup failed: {e}");
                }
                Profile::default()
            }
        };
        let avatar = if p.has_avatar { self.inner.cdn.fetch("avatar", self.inner.backend.avatar(who)).await.ok().flatten().map(Arc::new) } else { None };
        failed |= p.has_avatar && avatar.is_none();
        let mut cache = self.inner.profiles.lock().unwrap();
        // Their profile key came meanwhile, say: the next ask gets more.
        if changes() != asked {
            return (p, avatar);
        }
        // Old ones are asked for again anyway.
        let photos: usize = cache.values().filter_map(|c| c.1.as_ref()).map(|b| b.len()).sum();
        if cache.len() > 2000 || photos > PHOTOS_KEPT {
            cache.retain(|_, (_, _, at)| at.elapsed() < FRESH);
        }
        let misses = {
            let mut all = self.inner.profile_misses.lock().unwrap();
            match failed {
                true => *all.entry(who.clone()).and_modify(|n| *n += 1).or_insert(1),
                false => {
                    all.remove(who);
                    0
                }
            }
        };
        cache.insert(who.clone(), (p.clone(), avatar.clone(), asked_at(std::time::Instant::now(), misses)));
        (p, avatar)
    }

    /// The system is short of memory: let go of what's on the disk, or can
    /// be asked for again.
    pub fn let_go_of_memory(&self) {
        self.inner.sticker_cache.lock().unwrap().clear();
        self.inner.profiles.lock().unwrap().retain(|_, (_, _, at)| at.elapsed() < PROFILE_FRESH);
    }

    /// Share our presence (online, idle, do not disturb), or stop.
    pub async fn set_share_presence(&self, share: bool) {
        let cmds = self.inner.engine.lock().unwrap().update_presence(|p| p.share = share, false);
        self.run(cmds).await;
    }

    /// Our chosen presence. Sharing has to be on for others to see it.
    pub async fn set_presence(&self, state: crate::presence::PresenceState) {
        let cmds = self.inner.engine.lock().unwrap().update_presence(|p| p.state = state, false);
        self.run(cmds).await;
    }

    /// A custom status (both empty clears it), until a time (ms) or not.
    pub async fn set_custom_status(&self, text: Option<String>, emoji: Option<String>, until: Option<u64>) {
        let clean = |s: Option<String>| s.map(|x| x.trim().chars().take(crate::limits::MAX_CUSTOM_STATUS).collect::<String>()).filter(|x| !x.is_empty());
        let (text, emoji) = (clean(text), clean(emoji));
        let cmds = self.inner.engine.lock().unwrap().update_presence(
            |p| {
                p.until = until.filter(|_| text.is_some() || emoji.is_some());
                (p.text, p.emoji) = (text, emoji);
            },
            false,
        );
        self.run(cmds).await;
    }

    /// Say we're offline (the app is closing) without changing the chosen
    /// state, which comes back on the next start.
    pub async fn go_offline(&self) {
        let cmds = self.inner.engine.lock().unwrap().update_presence(|_| {}, true);
        self.run(cmds).await;
    }

    /// Our presence settings.
    pub fn my_presence(&self) -> crate::presence::MyPresence {
        self.inner.engine.lock().unwrap().my_presence().clone()
    }

    /// Our presence as both apps show it: the line under our name, our
    /// dot, the picker, and the custom status unless it ran out.
    pub fn my_presence_view(&self) -> crate::presence::MyPresenceView {
        self.inner.engine.lock().unwrap().my_presence_view()
    }

    /// Someone's profile card: their name here, Signal profile name,
    /// About, its emoji and whether they have a photo.
    pub async fn profile(&self, who: &Aci) -> ProfileView {
        let (p, avatar) = self.cached_profile(who).await;
        ProfileView {
            aci: who.0.clone(),
            name: self.display_name(who),
            profile_name: p.name.unwrap_or_default(),
            about: p.about.unwrap_or_default(),
            about_emoji: p.about_emoji.unwrap_or_default(),
            has_avatar: avatar.is_some(),
        }
    }

    /// Their profile photo (JPEG or PNG), if they have one.
    pub async fn avatar(&self, who: &Aci) -> Option<Arc<Vec<u8>>> {
        self.cached_profile(who).await.1
    }

    /// Our own profile, for the "My Profile" form. Read from the backend,
    /// not through the cache, which takes a failed read as an empty profile:
    /// a form filled from that would save blanks over the real one.
    pub async fn my_profile(&self) -> CResult<crate::my_profile::MyProfileView> {
        let p = self.inner.backend.profile(&self.me()).await?;
        Ok(crate::my_profile::MyProfileView {
            given_name: p.given_name.or(p.name).unwrap_or_default(),
            family_name: p.family_name.unwrap_or_default(),
            about: p.about.unwrap_or_default(),
            about_emoji: p.about_emoji.unwrap_or_default(),
            has_avatar: p.has_avatar,
        })
    }

    /// Set our own Signal profile: Signal's rules are checked here and the
    /// photo made ready (see [`crate::my_profile`]). Our other devices are
    /// told to fetch it again, and our name and photo here change at once.
    pub async fn set_my_profile(&self, edit: crate::my_profile::ProfileEdit) -> CResult<()> {
        let update = tokio::task::spawn_blocking(move || crate::my_profile::check(&edit))
            .await
            .map_err(|e| ClientError::Invalid(e.to_string().into()))?
            .map_err(|e| ClientError::said(|| e.to_string()))?;
        self.inner.backend.set_profile(&update).await?;
        let me = self.me();
        let name = update.joined_name();
        {
            let mut cache = self.inner.profiles.lock().unwrap();
            // Our photo now, if we know it.
            let avatar = match update.avatar {
                AvatarUpdate::Keep => cache.get(&me).map(|c| c.1.clone()),
                AvatarUpdate::Remove => Some(None),
                AvatarUpdate::Set(jpeg) => Some(Some(Arc::new(jpeg))),
            };
            match avatar {
                // A kept photo we never fetched: fetch it all when asked.
                None => {
                    cache.remove(&me);
                }
                Some(avatar) => {
                    let p = Profile {
                        name: Some(name.clone()),
                        about: update.about,
                        about_emoji: update.about_emoji,
                        has_avatar: avatar.is_some(),
                        given_name: Some(update.given_name),
                        family_name: update.family_name,
                    };
                    cache.insert(me.clone(), (p, avatar, std::time::Instant::now()));
                }
            }
        }
        let changes = self.inner.engine.lock().unwrap().set_my_name(Some(name));
        self.emit(changes);
        Ok(())
    }

    /// A profile change on the way in: forget our copy of it, so it's
    /// fetched again when next shown. Ours (another of our devices changed
    /// it) is fetched at once, for our name. Someone's new name means a new
    /// profile too.
    fn profile_event(&self, e: &Engine, ev: &BackendEvent) {
        let who = match ev {
            BackendEvent::ProfileChanged { who } => who.clone(),
            BackendEvent::Contact { contact } if contact.aci != self.me() && !contact.name.is_empty() => {
                match e.contact_name(&contact.aci) {
                    Some(n) if n == contact.name => return,
                    Some(_) => {}
                    // Their first name: of note only if their profile was
                    // asked for before, in vain.
                    None if self.inner.profiles.lock().unwrap().get(&contact.aci).is_some_and(|c| c.0 == Profile::default()) => {}
                    None => return,
                }
                contact.aci.clone()
            }
            _ => return,
        };
        {
            let mut cache = self.inner.profiles.lock().unwrap();
            cache.remove(&who);
            self.inner.profile_misses.lock().unwrap().remove(&who);
            self.inner.profile_changes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        if who != self.me() {
            self.emit(vec![Change::Profile { who }]);
            return;
        }
        let c = self.clone();
        tokio::spawn(async move {
            let (p, _) = c.cached_profile(&who).await;
            let changes = c.inner.engine.lock().unwrap().set_my_name(p.name);
            c.emit(changes);
        });
    }
    pub fn rejected(&self, server: &ServerId) -> Vec<(Aci, u64, String)> {
        self.inner.engine.lock().unwrap().server_state(server).map(|s| s.rejected.clone()).unwrap_or_default()
    }
    pub async fn contacts(&self) -> Vec<Contact> {
        self.inner.backend.contacts().await.unwrap_or_default()
    }

    /// The stickers in a pack (packs never change, so it's kept on disk).
    pub async fn sticker_pack(&self, pack: &PackRef) -> CResult<StickerPackInfo> {
        let blob_key = format!("p:{}", pack.pack_id);
        if let Some(info) = self.cached_blob(&blob_key).and_then(|b| serde_json::from_slice(&b).ok()) {
            return Ok(info);
        }
        // Not translated: for the log.
        let info = self.inner.cdn.fetch("sticker pack", self.inner.backend.sticker_pack(pack)).await?;
        if let Ok(b) = serde_json::to_vec(&info) {
            self.keep_blob(&blob_key, &b);
        }
        Ok(info)
    }

    /// The sticker packs installed in our Signal (Signal's own sticker
    /// picker's packs), newest last.
    pub async fn installed_sticker_packs(&self) -> Vec<StickerPackEntry> {
        match self.inner.backend.installed_sticker_packs().await {
            Ok(packs) => packs.into_iter().map(|(pack, title)| StickerPackEntry { pack, title }).collect(),
            Err(e) => {
                tracing::debug!("installed sticker packs: {e}");
                vec![]
            }
        }
    }

    /// Add a pack to our Signal's stickers (or take it out), on all our devices.
    pub async fn install_sticker_pack(&self, pack: &PackRef, install: bool) -> CResult<()> {
        Ok(self.inner.backend.install_sticker_pack(pack, install).await?)
    }

    fn cached_blob(&self, key: &str) -> Option<Vec<u8>> {
        let store = self.inner.store.lock().unwrap().clone()?;
        store.blob(key)
    }

    fn keep_blob(&self, key: &str, bytes: &[u8]) {
        if let Some(store) = self.inner.store.lock().unwrap().clone() {
            if let Err(e) = store.put_blob(key, bytes, self.inner.opts.blob_budget) {
                tracing::warn!("{e}");
            }
        }
    }

    // ------------------------------------------------------------ messaging

    /// Send a text and wait for it to go (bots, bridges, commands). The
    /// apps' composers use [`Client::start_text`], which keeps one that
    /// fails in the chat to retry.
    pub async fn send_text(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        if let Some(app) = self.text_route(group, text, reply_to)? {
            return self.use_app(group, &app, text).await;
        }
        self.send_rich(group, text, reply_to).await
    }

    /// Where a text goes: refused (a forum takes posts), to an installed
    /// app whose command it uses (Some), or here as a message (None).
    fn text_route(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>) -> CResult<Option<Aci>> {
        self.posts_only(group, false, reply_to.is_some())?;
        if reply_to.is_none() {
            if let Some(app) = self.app_use_target(group, text) {
                return Ok(Some(app));
            }
        }
        self.command_budget(group, text)?;
        Ok(None)
    }

    /// Bots answer each person's commands at most 5 a minute and ignore
    /// the rest, so say so here rather than send one that gets no answer.
    fn command_budget(&self, group: &GroupId, text: &str) -> CResult<()> {
        let Some(rest) = text.trim_start().strip_prefix('/') else { return Ok(()) };
        let name = rest.split(char::is_whitespace).next().unwrap_or("");
        let is_command = self.inner.engine.lock().unwrap().locate(group).is_some_and(|(s, c)| c.is_some() && s.manifest.commands.iter().any(|c| c.name == name));
        if !is_command {
            return Ok(());
        }
        let mut posts = self.inner.webhook_posts.lock().unwrap();
        let q = posts.entry("mine:commands".into()).or_default();
        let now = std::time::Instant::now();
        while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
            q.pop_front();
        }
        if q.len() >= 5 {
            return Err(ClientError::Invalid(word!("Slow down: bots answer at most 5 commands a minute").into()));
        }
        q.push_back(now);
        Ok(())
    }

    async fn send_rich(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let msg = self.text_message(group, text, reply_to)?;
        let seen = self.acting(group);
        let sent = self.inner.backend.send_full(group, msg.clone()).await.map_err(|e| self.send_refusal(group, e))?;
        let (at, cards) = (sent.sent_at, sent.previews.clone());
        let ch = self.inner.engine.lock().unwrap().record_sent_with(*group, &msg, sent);
        self.follow_with_video(group, at, &msg, &cards);
        self.emit(ch);
        self.acted(group, seen);
        self.run_deferred().await;
        Ok(at)
    }

    /// A text as it goes out (mentions, formatting, :shortcodes:, the
    /// quote it replies to, the chat's timer), after the checks a send
    /// makes first.
    fn text_message(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>) -> CResult<OutgoingMessage> {
        self.may_post(group)?;
        let (body, ranges) = self.prepare_text(group, text, false)?;
        let quote = reply_to.map(|r| self.quote_of(r)).transpose()?;
        Ok(self.with_timer(group, OutgoingMessage { body, ranges, quote, ..Default::default() }))
    }

    /// Run what recording our own sends asked for.
    async fn run_deferred(&self) {
        let cmds = self.inner.engine.lock().unwrap().take_deferred();
        if !cmds.is_empty() {
            self.run(cmds).await;
        }
    }

    pub async fn send_sticker(&self, group: &GroupId, sticker: Sticker) -> CResult<u64> {
        self.may_post(group)?;
        self.posts_only(group, false, false)?;
        self.slowmode_queued(group)?;
        self.note_sticker_sent(&sticker);
        let msg = self.with_timer(group, OutgoingMessage { sticker: Some(sticker), ..Default::default() });
        let seen = self.acting(group);
        let at = self.inner.backend.send(group, msg.clone()).await.map_err(|e| self.send_refusal(group, e))?;
        let ch = self.inner.engine.lock().unwrap().record_sent(*group, at, &msg);
        self.emit(ch);
        self.acted(group, seen);
        Ok(at)
    }

    pub async fn send_attachment(&self, group: &GroupId, path: &str, caption: &str) -> CResult<u64> {
        self.may_post_files(group, false)?;
        self.send_file(group, path, caption, false).await
    }

    /// Send a recorded voice message (AAC in an .m4a, as Signal's apps
    /// record; Ogg Opus also plays in them).
    /// A photo or video the recipients' phones show once. Signal's apps
    /// take no caption with it, and our own copy keeps nothing to reopen.
    pub async fn send_view_once(&self, group: &GroupId, path: &str) -> CResult<u64> {
        self.may_post_files(group, false)?;
        let msg = self.view_once_message(group, path)?;
        self.send_queued(group, msg, vec![]).await
    }

    pub async fn send_voice(&self, group: &GroupId, path: &str) -> CResult<u64> {
        self.may_post_files(group, false)?;
        self.send_file(group, path, "", true).await
    }

    // ------------------------------------------------------- favourite GIFs

    /// Where saved GIFs live: the data folder, or (with none, as in demo
    /// mode) a temporary folder of this account's.
    fn gif_dir(&self) -> PathBuf {
        match &self.inner.opts.data_dir {
            Some(d) => d.join("gifs"),
            None => std::env::temp_dir().join("signal-guilds-gifs").join(&self.me().0),
        }
    }

    fn with_gifs<T>(&self, f: impl FnOnce(&mut Vec<crate::views::GifView>) -> T) -> T {
        let mut g = self.inner.gifs.lock().unwrap();
        let list = g.get_or_insert_with(|| {
            let index = self.gif_dir().join("index.json");
            let mut list: Vec<crate::views::GifView> = self.vault().read(&index).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            // Where they are now: the folder may have moved (another
            // install, updates.md, The move).
            for v in &mut list {
                if let Some(name) = std::path::Path::new(&v.path).file_name() {
                    v.path = self.gif_dir().join(name).to_string_lossy().into_owned();
                }
            }
            list.retain(|v| crate::files::exists(&v.path));
            list
        });
        f(list)
    }

    fn save_gif_index(&self, list: &[crate::views::GifView]) -> CResult<()> {
        let dir = self.gif_dir();
        std::fs::create_dir_all(&dir).map_err(|e| ClientError::Io(e.to_string()))?;
        self.vault().write(dir.join("index.json"), &serde_json::to_vec(list).expect("gif list to json")).map_err(|e| ClientError::Io(e.to_string()))
    }

    /// A saved GIF's bytes, to show. The apps read its file themselves
    /// where it's plain ([`GifView::sealed`](crate::views::GifView)).
    pub fn gif_file(&self, id: &str) -> CResult<Vec<u8>> {
        self.vault().read(self.saved_gif_path(id)?).map_err(|e| ClientError::Io(e.to_string()))
    }

    /// Our saved GIFs, newest first.
    pub fn gifs(&self) -> Vec<crate::views::GifView> {
        self.with_gifs(|l| {
            l.iter().cloned().map(|g| crate::views::GifView { sealed: self.vault().encrypts(), ..g }).collect()
        })
    }

    /// Save a message's GIF (its `index`th attachment) to send again.
    /// Saving one we have moves it to the front.
    pub async fn save_gif(&self, r: &MessageRef, index: usize) -> CResult<crate::views::GifView> {
        let msg = self.inner.engine.lock().unwrap().message_copy(r).ok_or_else(|| ClientError::Invalid(word!("no such message").into()))?;
        let a = msg.attachments.get(index).ok_or_else(|| ClientError::Invalid(word!("no such attachment").into()))?.clone();
        let Some(ext) = crate::media::gif_ext(&a) else {
            return Err(ClientError::Invalid(word!("that isn't a GIF").into()));
        };
        if a.size > MAX_GIF_BYTES {
            return Err(ClientError::Invalid(word!("that GIF is too big to save").into()));
        }
        let bytes = self.attachment(&a.id).await?;
        self.store_gif(&bytes, ext, &a.content_type, a.width, a.height)
    }

    /// Keep a GIF's bytes as a favourite.
    fn store_gif(&self, bytes: &[u8], ext: &str, content_type: &str, width: u32, height: u32) -> CResult<crate::views::GifView> {
        if bytes.len() as u64 > MAX_GIF_BYTES {
            return Err(ClientError::Invalid(word!("that GIF is too big to save").into()));
        }
        let id = crate::control::sha256_hex(bytes)[..32].to_string();
        let dir = self.gif_dir();
        std::fs::create_dir_all(&dir).map_err(|e| ClientError::Io(e.to_string()))?;
        let path = dir.join(format!("{id}.{ext}"));
        self.vault().write(&path, bytes).map_err(|e| ClientError::Io(e.to_string()))?;
        let view = crate::views::GifView {
            id: id.clone(),
            path: path.to_string_lossy().into_owned(),
            content_type: content_type.to_string(),
            width,
            height,
            size: bytes.len() as u64,
            added_at: crate::now_ms(),
            sealed: self.vault().encrypts(),
        };
        let (list, dropped) = self.with_gifs(|l| {
            l.retain(|g| g.id != id);
            l.insert(0, view.clone());
            let dropped: Vec<_> = if l.len() > MAX_GIFS { l.split_off(MAX_GIFS) } else { vec![] };
            (l.clone(), dropped)
        });
        for g in dropped {
            let _ = std::fs::remove_file(&g.path);
        }
        self.save_gif_index(&list)?;
        Ok(view)
    }

    /// Forget a saved GIF.
    pub fn remove_gif(&self, id: &str) -> CResult<()> {
        let (list, gone) = self.with_gifs(|l| {
            let gone: Vec<_> = l.iter().filter(|g| g.id == id).cloned().collect();
            l.retain(|g| g.id != id);
            (l.clone(), gone)
        });
        if gone.is_empty() {
            return Err(ClientError::Invalid(word!("no such GIF").into()));
        }
        for g in gone {
            let _ = std::fs::remove_file(&g.path);
        }
        self.save_gif_index(&list)
    }

    // ------------------------------------------------------------ GIF search

    fn gif_key_file(&self) -> Option<PathBuf> {
        self.inner.opts.data_dir.as_ref().map(|d| d.join("gif-search.json"))
    }

    fn gif_key(&self) -> Option<String> {
        let mut k = self.inner.gif_key.lock().unwrap();
        k.get_or_insert_with(|| {
            let saved = self.gif_key_file().and_then(|f| self.vault().read(f).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
            saved.and_then(|v| v["giphy_key"].as_str().map(str::to_string)).or_else(|| self.inner.opts.gif_key.clone())
        })
        .clone()
    }

    /// Whether GIF search is on (a GIPHY key is set).
    pub fn gif_search_on(&self) -> bool {
        self.gif_key().is_some()
    }

    /// Turn GIF search on with your own GIPHY API key, or off with `None`.
    /// Searches then go straight to GIPHY, which sees your IP address and
    /// what you search for (Signal's apps go through Signal's proxy).
    pub fn set_gif_search_key(&self, key: Option<&str>) -> CResult<()> {
        let key = key.map(str::trim).filter(|k| !k.is_empty());
        if let Some(k) = key {
            if !crate::gifsearch::valid_key(k) {
                return Err(ClientError::Invalid(word!("that doesn't look like a GIPHY API key").into()));
            }
        }
        if let Some(f) = self.gif_key_file() {
            match key {
                Some(k) => {
                    if let Some(dir) = f.parent() {
                        std::fs::create_dir_all(dir).map_err(|e| ClientError::Io(e.to_string()))?;
                    }
                    self.vault().write(&f, serde_json::json!({ "giphy_key": k }).to_string().as_bytes()).map_err(|e| ClientError::Io(e.to_string()))?;
                }
                None => {
                    let _ = std::fs::remove_file(&f);
                }
            }
        }
        *self.inner.gif_key.lock().unwrap() = Some(key.map(str::to_string));
        Ok(())
    }

    /// Search GIPHY (trending GIFs for an empty query), a page at a time.
    pub async fn search_gifs(&self, query: &str, offset: u32) -> CResult<Vec<crate::gifsearch::FoundGif>> {
        let key = self.gif_key().ok_or_else(|| ClientError::Invalid(word!("GIF search needs a GIPHY API key: add yours in settings").into()))?;
        let body = self.inner.backend.http_get(&crate::gifsearch::search_url(&key, query, offset), 2 * 1024 * 1024).await?;
        crate::gifsearch::parse(&body).map_err(|e| ClientError::Invalid(e.into()))
    }

    /// A found GIF's bytes (its preview or the GIF itself), kept so it
    /// shows again without asking GIPHY.
    pub async fn gif_bytes(&self, url: &str) -> CResult<Vec<u8>> {
        if !crate::gifsearch::allowed(url) {
            // Not translated: a caller's mistake.
            return Err(ClientError::Invalid("not a GIPHY address".into()));
        }
        let key = format!("g:{url}");
        if let Some(b) = self.cached_blob(&key) {
            return Ok(b);
        }
        // Six at a time, kind to slow networks; a wait may find it cached.
        let _turn = self.inner.gif_fetches.acquire().await.map_err(|e| ClientError::Io(e.to_string()))?;
        if let Some(b) = self.cached_blob(&key) {
            return Ok(b);
        }
        let b = self.inner.backend.http_get(url, crate::gifsearch::MAX_BYTES).await?;
        self.keep_blob(&key, &b);
        Ok(b)
    }

    /// Send a GIF found by search, flagged so Signal loops it.
    pub async fn send_found_gif(&self, group: &GroupId, gif: &crate::gifsearch::FoundGif) -> CResult<u64> {
        self.may_post_files(group, false)?;
        let (msg, path) = self.found_gif_message(group, gif).await?;
        self.send_queued(group, msg, vec![path]).await
    }

    /// Save a GIF found by search as a favourite.
    pub async fn save_found_gif(&self, gif: &crate::gifsearch::FoundGif) -> CResult<crate::views::GifView> {
        let bytes = self.gif_bytes(&gif.url).await?;
        self.store_gif(&bytes, "gif", "image/gif", gif.width, gif.height)
    }

    /// Send a saved GIF, flagged so Signal loops it.
    pub async fn send_gif(&self, group: &GroupId, id: &str) -> CResult<u64> {
        self.may_post_files(group, false)?;
        let path = self.saved_gif_path(id)?;
        self.send_file_as(group, &path, "", OutgoingMessage { gif: true, ..Default::default() }).await
    }

    async fn send_file(&self, group: &GroupId, path: &str, caption: &str, voice: bool) -> CResult<u64> {
        self.send_file_as(group, path, caption, OutgoingMessage { voice, ..Default::default() }).await
    }

    /// Send a file and wait for it to go; `kind` carries its flags (voice,
    /// GIF). It shows as sending meanwhile (client/sending.rs).
    async fn send_file_as(&self, group: &GroupId, path: &str, caption: &str, kind: OutgoingMessage) -> CResult<u64> {
        let msg = self.file_message(group, path, caption, kind)?;
        self.send_queued(group, msg, vec![]).await
    }

    /// Edit one of our messages: the new text is made as a sent one is
    /// ([`Client::prepare_text`]), so an edit can't go out emptied, as a
    /// control message, or with its `:shortcodes:` left raw.
    pub async fn edit_message(&self, group: &GroupId, sent_at: u64, text: &str) -> CResult<()> {
        let r = MessageRef { group: *group, author: self.me(), sent_at };
        self.not_yet_sent(&r)?;
        self.in_chat(group)?;
        // As the view's can_edit says: an edit carries text alone.
        if !self.inner.engine.lock().unwrap().may_edit(&r) {
            return Err(ClientError::Invalid(word!("only the text of your own messages can be edited").into()));
        }
        // An archived thread's are read-only (its view's can_edit).
        if self.inner.engine.lock().unwrap().in_archived_thread(&r) {
            return Err(ClientError::ThreadArchived);
        }
        let (body, ranges) = self.prepare_text(group, text, false)?;
        let seen = self.acting(group);
        let ch = self.send_edit(group, sent_at, OutgoingMessage { body, ranges, ..Default::default() }).await.map_err(|e| self.refusal(group, Attempt::Edit, e))?;
        self.emit(ch);
        self.acted(group, seen);
        Ok(())
    }

    pub async fn delete_message(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        self.delete_for_everyone(&MessageRef { group: *group, author: self.me(), sent_at }).await
    }

    /// Start a poll: a question and 2 to 10 options (Signal's limits).
    pub async fn send_poll(&self, group: &GroupId, question: &str, options: &[String], allow_multiple: bool) -> CResult<u64> {
        self.may_post(group)?;
        self.posts_only(group, false, false)?;
        // As a text's: one still on its way counts (the view's countdown).
        self.slowmode_queued(group)?;
        self.automod_check(group, &format!("{question} {}", options.join(" ")))?;
        let question = question.trim();
        let options: Vec<String> = options.iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
        if question.is_empty() || !(crate::limits::POLL_MIN_OPTIONS..=crate::limits::POLL_MAX_OPTIONS).contains(&options.len()) {
            return Err(ClientError::Invalid(word!("a poll needs a question and 2 to 10 options").into()));
        }
        // Signal's lengths, as the apps' boxes stop at (crate::poll_words).
        if question.chars().count() > crate::poll_words::QUESTION_MAX || options.iter().any(|o| o.chars().count() > crate::poll_words::OPTION_MAX) {
            return Err(ClientError::Invalid(word!("a poll's question and answers are 100 characters at most").into()));
        }
        let poll = PollSpec { question: question.into(), options, allow_multiple };
        let msg = self.with_timer(group, OutgoingMessage { poll: Some(poll), ..Default::default() });
        let seen = self.acting(group);
        let at = self.inner.backend.send(group, msg.clone()).await.map_err(|e| self.send_refusal(group, e))?;
        let ch = self.inner.engine.lock().unwrap().record_sent(*group, at, &msg);
        self.emit(ch);
        self.acted(group, seen);
        Ok(at)
    }

    /// Vote in a poll, replacing our earlier vote. No options withdraws it.
    pub async fn vote(&self, poll: &MessageRef, options: &[u32]) -> CResult<()> {
        let me = self.me();
        let count = {
            let e = self.inner.engine.lock().unwrap();
            // Not translated: a caller's mistake.
            let p = e.lookup(poll).and_then(|m| m.poll).ok_or_else(|| ClientError::Invalid("not a poll".into()))?;
            if p.ended {
                return Err(ClientError::Invalid(word!("the poll has ended").into()));
            }
            if options.iter().any(|o| *o as usize >= p.options.len()) || (!p.allow_multiple && options.len() > 1) {
                // Not translated: a caller's mistake.
                return Err(ClientError::Invalid("not an option of this poll".into()));
            }
            p.votes.iter().find(|v| v.voter == me).map(|v| v.count).unwrap_or(0) + 1
        };
        self.in_chat(&poll.group)?;
        let seen = self.acting(&poll.group);
        self.inner.backend.vote(&poll.group, poll, options, count).await.map_err(|e| self.refusal(&poll.group, Attempt::Vote, e))?;
        self.apply(BackendEvent::PollVote { group: poll.group, author: me, target: poll.clone(), options: options.to_vec(), count }).await;
        self.acted(&poll.group, seen);
        Ok(())
    }

    /// Close one of our polls.
    pub async fn end_poll(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        self.in_chat(group)?;
        self.inner.backend.end_poll(group, sent_at).await.map_err(|e| self.refusal(group, Attempt::EndPoll, e))?;
        self.apply(BackendEvent::PollEnd { group: *group, author: self.me(), target_sent_at: sent_at }).await;
        Ok(())
    }

    /// Pin a message for everyone in the chat (until unpinned), or unpin it.
    pub async fn pin(&self, target: &MessageRef, pinned: bool) -> CResult<()> {
        // A timeout holds pins as it does reactions (the view's can_pin).
        if let Err(e @ ClientError::TimedOut { .. }) = self.may_post(&target.group) {
            return Err(e);
        }
        self.in_chat(&target.group)?;
        self.inner.backend.pin(&target.group, target, pinned, None).await.map_err(|e| self.refusal(&target.group, if pinned { Attempt::Pin } else { Attempt::Unpin }, e))?;
        self.apply(BackendEvent::Pin { group: target.group, author: self.me(), target: target.clone(), pinned, until: None }).await;
        Ok(())
    }

    /// Can we delete this message for everyone? Our own, or anyone's if
    /// we're an admin of the Signal group.
    pub fn can_delete(&self, target: &MessageRef) -> bool {
        self.inner.engine.lock().unwrap().may_delete(target)
    }

    /// Delete a message for everyone: ours, or (as a group admin) anyone's.
    /// The video in its card first (client/card_video.rs).
    pub async fn delete_for_everyone(&self, target: &MessageRef) -> CResult<()> {
        self.in_chat(&target.group)?;
        self.video_goes_first(target).await?;
        self.delete_one(target).await
    }

    async fn delete_one(&self, target: &MessageRef) -> CResult<()> {
        let (me, group) = (self.me(), &target.group);
        if target.author == me {
            self.inner.backend.delete(group, target.sent_at).await.map_err(|e| self.refusal(group, Attempt::Delete, e))?;
            self.apply(BackendEvent::Delete { group: *group, author: me, target_sent_at: target.sent_at }).await;
            return Ok(());
        }
        if !self.can_delete(target) {
            return Err(ClientError::Invalid(word!("only the group's admins can delete others' messages").into()));
        }
        self.inner.backend.admin_delete(&target.group, target).await.map_err(|e| self.refusal(&target.group, Attempt::Delete, e))?;
        self.apply(BackendEvent::AdminDelete { group: target.group, author: me, target: target.clone() }).await;
        Ok(())
    }

    pub async fn react(&self, target: &MessageRef, emoji: ReactionEmoji, add: bool) -> CResult<()> {
        // The message's can_react: timeouts hold reactions too; slowmode
        // and an announcement channel don't.
        self.may_react(target, add)?;
        let seen = self.acting(&target.group);
        let used = add.then(|| emoji.clone());
        let (ch, cmds) = self.inner.engine.lock().unwrap().react(target, emoji, add).map_err(|e| ClientError::Invalid(e.into()))?;
        self.emit(ch);
        for cmd in cmds {
            self.run_one(cmd).await.map_err(|e| self.refusal(&target.group, Attempt::React, e))?;
        }
        self.acted(&target.group, seen);
        if let Some(e) = used {
            self.note_reaction(target, &e);
        }
        Ok(())
    }

    /// Super-react (Discord's burst reaction), or take it back.
    pub async fn super_react(&self, target: &MessageRef, emoji: ReactionEmoji, add: bool) -> CResult<()> {
        self.may_react(target, add)?;
        let seen = self.acting(&target.group);
        let used = add.then(|| emoji.clone());
        let (ch, cmds) = self.inner.engine.lock().unwrap().super_react(target, emoji, add).map_err(|e| ClientError::Invalid(e.into()))?;
        self.emit(ch);
        for cmd in cmds {
            self.run_one(cmd).await.map_err(|e| self.refusal(&target.group, Attempt::React, e))?;
        }
        self.acted(&target.group, seen);
        if let Some(e) = used {
            self.note_reaction(target, &e);
        }
        Ok(())
    }

    pub async fn typing_started(&self, group: &GroupId, started: bool) {
        // Not to someone whose request we haven't accepted.
        if self.inner.engine.lock().unwrap().is_request(group) {
            return;
        }
        let _ = self.inner.backend.typing(group, started).await;
    }

    /// Discord's "NEW" line: where the chat's unread messages start. Ask
    /// as it's opened, before [`Client::mark_read`] moves the read position
    /// to the end. See [`crate::engine::unread`].
    pub fn unread_marker(&self, group: &GroupId) -> Option<crate::engine::unread::UnreadMarker> {
        self.inner.engine.lock().unwrap().unread_marker(group)
    }

    /// How many of its chat's newest messages to show (`messages`'s limit)
    /// to reach a message, to jump to it; `None` if the chat doesn't show
    /// it (gone, in a thread, or too far back).
    pub fn message_depth(&self, target: &MessageRef) -> Option<usize> {
        self.inner.engine.lock().unwrap().message_depth(target)
    }

    /// Where a message shows: itself, or the one whose card it's the video
    /// of. Jumps go there.
    pub fn row_of(&self, target: &MessageRef) -> MessageRef {
        self.inner.engine.lock().unwrap().row_of(target)
    }

    /// The page after `sent_at` in a chat, for a list that has let go of its
    /// newest end. See [`crate::engine::unread::Newer`].
    pub fn newer_than(&self, group: &GroupId, sent_at: u64) -> crate::engine::unread::Newer {
        self.inner.engine.lock().unwrap().newer_than(group, sent_at)
    }

    /// Discord's inbox: the newest `limit` messages that mention us (or
    /// reply to us), newest first. Reads each chat's recent history from
    /// disk, so off the UI thread. See [`crate::engine::inbox`].
    pub async fn inbox(&self, limit: usize) -> Vec<crate::engine::inbox::InboxItem> {
        let c = self.clone();
        tokio::task::spawn_blocking(move || c.inner.engine.lock().unwrap().inbox(limit)).await.unwrap_or_default()
    }

    /// The inbox's Mark all read: every chat with an unread mention is read
    /// (as opening it would). How many were.
    pub async fn mark_inbox_read(&self) -> usize {
        let c = self.clone();
        let chats = tokio::task::spawn_blocking(move || c.inner.engine.lock().unwrap().inbox_unread_chats()).await.unwrap_or_default();
        for g in &chats {
            self.mark_read(g);
        }
        chats.len()
    }

    pub fn mark_read(&self, group: &GroupId) {
        let (newly, receipts) = self.read_here(group);
        self.report_read(group, newly, receipts);
    }

    /// `mark_read` in memory: what's newly read, and whether its senders
    /// may get read receipts (not in a message request).
    fn read_here(&self, group: &GroupId) -> (Vec<MessageRef>, bool) {
        let (newly, receipts) = {
            let mut e = self.inner.engine.lock().unwrap();
            let newly = e.mark_read(group);
            self.tell_notes(&mut e);
            (newly, !e.is_request(group))
        };
        self.save_what_was_read();
        self.emit(vec![Change::Servers]);
        (newly, receipts)
    }

    /// We read these here: tell our other devices, and with `receipts`
    /// (not in a message request) the senders, as the account's setting
    /// allows (`Backend::mark_read`).
    fn report_read(&self, group: &GroupId, newly: Vec<MessageRef>, receipts: bool) {
        if newly.is_empty() {
            return;
        }
        let (b, g) = (self.inner.backend.clone(), *group);
        self.inner.rt.spawn(async move {
            if let Err(e) = b.mark_read(&g, &newly, receipts).await {
                tracing::debug!("could not report messages as read: {e}");
            }
        });
    }

    pub async fn request_sync(&self, server: &ServerId) -> CResult<()> {
        let (control, version) = {
            let e = self.inner.engine.lock().unwrap();
            let m = e.manifest(server).ok_or(ClientError::NoServer)?;
            (m.control_group.id, m.version)
        };
        self.run_one(Command::SendControl {
            group: control,
            event: ControlEvent::SyncRequest { server_id: server.clone(), have_version: version },
        })
        .await
    }

    // --------------------------------------------------- server management

    fn require_admin_backend(&self, what: &'static str) -> CResult<()> {
        if self.capabilities().group_admin {
            Ok(())
        } else {
            Err(ClientError::Backend(BackendError::Unsupported(what)))
        }
    }

    /// Validate, publish and apply an edit made by `f`.
    pub async fn edit<F>(&self, server: &ServerId, f: F) -> CResult<Manifest>
    where
        F: FnOnce(&mut Manifest) -> CResult<()>,
    {
        self.edit_and(server, f, |_| {}).await
    }

    /// [`Client::edit`], with what else the engine is to note (`and`) in
    /// one go with it, before anything goes out.
    async fn edit_and<F>(&self, server: &ServerId, f: F, and: impl FnOnce(&mut Engine)) -> CResult<Manifest>
    where
        F: FnOnce(&mut Manifest) -> CResult<()>,
    {
        let (base, mut next) = {
            let e = self.inner.engine.lock().unwrap();
            (e.manifest(server).cloned().ok_or(ClientError::NoServer)?, e.begin_edit(server).ok_or(ClientError::NoServer)?)
        };
        let before = next.clone();
        f(&mut next)?;
        if next == before {
            // Nothing changed (a channel dropped where it was): don't send
            // a new version to everyone.
            return Ok(self.inner.engine.lock().unwrap().manifest(server).cloned().unwrap_or(next));
        }
        let (cmds, next) = {
            let mut e = self.inner.engine.lock().unwrap();
            let cur = e.manifest(server).cloned().ok_or(ClientError::NoServer)?;
            // Someone else's edit landed while we made ours: put ours on
            // top of it, as for a lost race.
            let next = if cur.as_parent() != base.as_parent() { crate::delta::rebase(&base, &next, &cur, e.me()) } else { next };
            let cmds = e.publish(next)?;
            and(&mut e);
            (cmds, e.manifest(server).cloned().ok_or(ClientError::NoServer)?)
        };
        self.emit(vec![
            Change::Servers,
            Change::Channels { server: server.0.clone() },
            Change::Members { server: server.0.clone() },
        ]);
        self.run(cmds).await;
        Ok(next)
    }

    /// Create a server: a control group, a #general channel and a manifest.
    pub async fn create_server(&self, name: &str, icon_emoji: Option<&str>) -> CResult<ServerId> {
        // Not translated: only bots have another.
        self.require_admin_backend("creating servers needs a backend that can create Signal groups")?;
        let name = name.trim();
        if name.is_empty() {
            return Err(ClientError::Invalid(word!("server needs a name").into()));
        }
        let me = self.me();
        let b = &self.inner.backend;
        let mut draft = Manifest::new(name, me.clone(), GroupRef { id: GroupId([0; 32]), master_key: None });
        draft.icon_emoji = icon_emoji.map(String::from);
        let made = |e| self.group_failed(|| tr!("Couldn't make the server's Signal groups"), e);
        let control = b.create_group(&planner::control_title(&draft), &planner::control_description(&draft), &[]).await.map_err(made)?;
        draft.control_group = control;
        // Not translated: it's the new server's, for all its members.
        let cat = Category { id: CategoryId::random(), name: "Text Channels".into(), position: 0 };
        let mut general = Channel {
            id: ChannelId::random(),
            group: GroupRef { id: GroupId([0; 32]), master_key: None },
            name: "general".into(),
            topic: String::new(),
            category: Some(cat.id.clone()),
            position: 0,
            kind: ChannelKind::Text,
            visibility: Visibility::Everyone,
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        };
        general.group = b
            .create_group(&planner::channel_title(&draft, &general), &planner::channel_description(&draft, &general), &[])
            .await
            .map_err(made)?;
        draft.categories.push(cat);
        draft.channels.push_back(general);
        let sid = draft.server_id.clone();
        let cmds = self.inner.engine.lock().unwrap().publish(draft)?;
        self.refresh().await;
        self.emit(vec![Change::Servers]);
        self.run(cmds).await;
        Ok(sid)
    }

    /// The server's template, as JSON to share (needs manage_server).
    pub fn export_template(&self, server: &ServerId) -> CResult<String> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::MANAGE_SERVER) {
            return Err(Rejection::MissingPermission("manage_server").into());
        }
        serde_json::to_string_pretty(&crate::template::Template::of(&m)).map_err(|e| ClientError::Invalid(e.to_string().into()))
    }

    /// A new server, ours, built from a template: its roles, categories
    /// and channels, each channel with its own new Signal group.
    pub async fn create_server_from_template(&self, json: &str, name: Option<&str>) -> CResult<ServerId> {
        // Not translated: only bots have another.
        self.require_admin_backend("creating servers needs a backend that can create Signal groups")?;
        let t = crate::template::Template::parse(json).map_err(|e| ClientError::Invalid(e.into()))?;
        let name = name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(t.name.trim()).to_string();
        if name.is_empty() {
            return Err(ClientError::Invalid(word!("server needs a name").into()));
        }
        let me = self.me();
        let b = &self.inner.backend;
        let mut draft = Manifest::new(&name, me.clone(), GroupRef { id: GroupId([0; 32]), master_key: None });
        draft.description = t.description;
        draft.icon_emoji = t.icon_emoji;
        draft.everyone_permissions = t.everyone_permissions;
        draft.roles = t.roles;
        draft.categories = t.categories;
        draft.automod = t.automod;
        if !t.rules.is_empty() {
            draft.rules = t.rules;
            draft.rules_rev = 1;
        }
        let made = |e| self.group_failed(|| tr!("Couldn't make the server's Signal groups"), e);
        draft.control_group = b.create_group(&planner::control_title(&draft), &planner::control_description(&draft), &[]).await.map_err(made)?;
        let mut channels = t.channels;
        if channels.is_empty() {
            channels.push(crate::template::TemplateChannel {
                name: "general".into(),
                topic: String::new(),
                category: draft.categories.first().map(|c| c.id.clone()),
                position: 0,
                kind: ChannelKind::Text,
                visibility: Visibility::Everyone,
                opt_in: false,
                slowmode: 0,
                forum: false,
                media: false,
                age_restricted: false,
                tags: vec![],
                overrides: vec![],
            });
        }
        for c in channels {
            let mut ch = Channel {
                id: ChannelId::random(),
                group: GroupRef { id: GroupId([0; 32]), master_key: None },
                name: channel_name(&c.name, c.kind),
                topic: c.topic,
                category: c.category,
                position: c.position,
                kind: c.kind,
                visibility: c.visibility,
                opt_in: c.opt_in,
                slowmode: c.slowmode,
                forum: c.forum,
                media: c.media,
                age_restricted: c.age_restricted,
                tags: c.tags,
                overrides: c.overrides,
            };
            if ch.name.is_empty() {
                continue;
            }
            ch.group = b.create_group(&planner::channel_title(&draft, &ch), &planner::channel_description(&draft, &ch), &[]).await.map_err(made)?;
            draft.channels.push_back(ch);
        }
        let sid = draft.server_id.clone();
        let cmds = self.inner.engine.lock().unwrap().publish(draft)?;
        self.refresh().await;
        self.emit(vec![Change::Servers]);
        self.run(cmds).await;
        Ok(sid)
    }

    pub async fn edit_server(&self, server: &ServerId, name: Option<String>, description: Option<String>, icon: Option<Option<String>>) -> CResult<()> {
        self.edit(server, |m| {
            if let Some(n) = name {
                m.name = n;
            }
            if let Some(d) = description {
                m.description = d;
            }
            if let Some(i) = icon {
                m.icon_emoji = i;
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Move a channel to `index` among the channels of `category` (`None`:
    /// the uncategorised ones at the top), renumbering them in one edit.
    pub async fn move_channel(&self, server: &ServerId, channel: &ChannelId, category: Option<CategoryId>, index: usize) -> CResult<()> {
        self.edit(server, |m| {
            if m.channel(channel).is_none() {
                return Err(ClientError::Invalid(word!("no such channel").into()));
            }
            if category.as_ref().is_some_and(|c| !m.categories.iter().any(|k| &k.id == c)) {
                return Err(ClientError::Invalid(word!("no such category").into()));
            }
            let order: Vec<ChannelId> = {
                let siblings = m.channel_tree().into_iter().find(|(c, _)| c.map(|c| &c.id) == category.as_ref()).map(|(_, chans)| chans).unwrap_or_default();
                let mut ids: Vec<ChannelId> = siblings.iter().map(|c| c.id.clone()).filter(|id| id != channel).collect();
                ids.insert(index.min(ids.len()), channel.clone());
                ids
            };
            for (i, id) in order.iter().enumerate() {
                if let Some(c) = m.channels.iter_mut().find(|c| &c.id == id) {
                    c.position = i as i32;
                    if id == channel {
                        c.category = category.clone();
                    }
                }
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Move a category to `index` among the categories.
    pub async fn move_category(&self, server: &ServerId, category: &CategoryId, index: usize) -> CResult<()> {
        self.edit(server, |m| {
            let mut cats: Vec<(i32, String, CategoryId)> = m.categories.iter().map(|c| (c.position, c.name.clone(), c.id.clone())).collect();
            cats.sort();
            let Some(from) = cats.iter().position(|c| &c.2 == category) else {
                return Err(ClientError::Invalid(word!("no such category").into()));
            };
            let moved = cats.remove(from);
            cats.insert(index.min(cats.len()), moved);
            for (i, (_, _, id)) in cats.iter().enumerate() {
                if let Some(c) = m.categories.iter_mut().find(|c| &c.id == id) {
                    c.position = i as i32;
                }
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Rename a category.
    pub async fn rename_category(&self, server: &ServerId, category: &CategoryId, name: &str) -> CResult<()> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(ClientError::Invalid(word!("a category needs a name").into()));
        }
        self.edit(server, |m| {
            let Some(c) = m.categories.iter_mut().find(|c| &c.id == category) else {
                return Err(ClientError::Invalid(word!("no such category").into()));
            };
            c.name = name;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Delete a category. As in Discord, its channels stay: they join the
    /// uncategorised ones at the top, after those already there, in their
    /// order. One edit, so nobody sees a channel in a missing category.
    pub async fn delete_category(&self, server: &ServerId, category: &CategoryId) -> CResult<()> {
        self.edit(server, |m| {
            if !m.categories.iter().any(|c| &c.id == category) {
                return Err(ClientError::Invalid(word!("no such category").into()));
            }
            let known = |c: &Option<CategoryId>| c.as_ref().is_some_and(|id| m.categories.iter().any(|k| &k.id == id));
            let next = m.channels.iter().filter(|c| !known(&c.category)).map(|c| c.position).max().unwrap_or(-1) + 1;
            let mut moved: Vec<(i32, ChannelId)> =
                m.channels.iter().filter(|c| c.category.as_ref() == Some(category)).map(|c| (c.position, c.id.clone())).collect();
            moved.sort();
            for (i, (_, id)) in moved.iter().enumerate() {
                if let Some(c) = m.channels.iter_mut().find(|c| &c.id == id) {
                    c.category = None;
                    c.position = next + i as i32;
                }
            }
            m.categories.retain(|c| &c.id != category);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn create_category(&self, server: &ServerId, name: &str) -> CResult<CategoryId> {
        let id = CategoryId::random();
        let id2 = id.clone();
        self.edit(server, |m| {
            let pos = m.categories.iter().map(|c| c.position).max().unwrap_or(-1) + 1;
            m.categories.push(Category { id: id2, name: name.trim().to_string(), position: pos });
            Ok(())
        })
        .await?;
        Ok(id)
    }

    pub async fn create_channel(
        &self,
        server: &ServerId,
        name: &str,
        category: Option<CategoryId>,
        kind: ChannelKind,
        visibility: Visibility,
    ) -> CResult<ChannelId> {
        self.create_channel_opt_in(server, name, category, kind, visibility, false).await
    }

    /// [`Client::create_channel`], opt-in from the start: only followers
    /// are added (nobody is added and then removed).
    pub async fn create_channel_opt_in(
        &self,
        server: &ServerId,
        name: &str,
        category: Option<CategoryId>,
        kind: ChannelKind,
        visibility: Visibility,
        opt_in: bool,
    ) -> CResult<ChannelId> {
        // Not translated: only bots have another.
        self.require_admin_backend("creating channels needs a backend that can create Signal groups")?;
        let name = channel_name(name, kind);
        if name.is_empty() {
            return Err(ClientError::Invalid(word!("channel needs a name").into()));
        }
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::MANAGE_CHANNELS) {
            return Err(Rejection::MissingPermission("manage_channels").into());
        }
        let mut ch = Channel {
            id: ChannelId::random(),
            group: GroupRef { id: GroupId([0; 32]), master_key: None },
            name,
            topic: String::new(),
            category: category.clone(),
            position: m.channels.iter().filter(|c| c.category == category).map(|c| c.position).max().unwrap_or(-1) + 1,
            kind,
            visibility,
            opt_in,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        };
        ch.group = self
            .inner
            .backend
            .create_group(&planner::channel_title(&m, &ch), &planner::channel_description(&m, &ch), &[])
            .await
            .map_err(|e| self.group_failed(|| tr!("Couldn't make the channel's Signal group"), e))?;
        let id = ch.id.clone();
        self.refresh_group(&ch.group.id).await;
        self.edit(server, move |m| {
            m.channels.push_back(ch);
            Ok(())
        })
        .await?;
        Ok(id)
    }

    async fn refresh_group(&self, gid: &GroupId) {
        if let Ok(groups) = self.inner.backend.groups().await {
            for info in groups.into_iter().filter(|g| &g.group.id == gid) {
                let (ch, _) = self.inner.engine.lock().unwrap().handle(BackendEvent::GroupUpdated { info });
                self.emit(ch);
            }
        }
    }

    pub async fn edit_channel(&self, server: &ServerId, channel: &ChannelId, edit: ChannelEdit) -> CResult<()> {
        self.edit(server, |m| {
            let ch = m.channels.iter_mut().find(|c| &c.id == channel).ok_or_else(|| ClientError::Invalid(word!("no such channel").into()))?;
            let kind = edit.kind.unwrap_or(ch.kind);
            if let Some(n) = &edit.name {
                ch.name = channel_name(n, kind);
                if ch.name.is_empty() {
                    return Err(ClientError::Invalid(word!("channel needs a name").into()));
                }
            } else if kind != ch.kind {
                // Text channels' names are slugs: "Study Hall" -> "study-hall".
                ch.name = channel_name(&ch.name, kind);
            }
            if let Some(t) = edit.topic {
                ch.topic = t;
            }
            if let Some(c) = edit.category {
                ch.category = c;
            }
            if let Some(k) = edit.kind {
                ch.kind = k;
            }
            if let Some(v) = edit.visibility {
                ch.visibility = v;
            }
            if let Some(p) = edit.position {
                ch.position = p;
            }
            if let Some(o) = edit.opt_in {
                ch.opt_in = o;
            }
            if let Some(s) = edit.slowmode {
                ch.slowmode = s.min(6 * 3600);
            }
            if let Some(x) = edit.age_restricted {
                ch.age_restricted = x;
            }
            if let Some(x) = edit.media {
                ch.media = x;
                if x {
                    ch.forum = true;
                }
            }
            if let Some(f) = edit.forum {
                ch.forum = f;
                if !f {
                    ch.media = false;
                }
            }
            if let Some(o) = edit.overrides {
                ch.overrides = o;
            }
            if let Some(t) = edit.tags {
                let mut seen = BTreeSet::new();
                ch.tags = t.into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && seen.insert(x.clone())).take(crate::limits::MAX_FORUM_TAGS).collect();
            }
            // A kind that can't be a directory isn't one any more, whoever
            // changed it (both apps cleared it; an older app or a bot
            // wouldn't), as set_directory refuses to make one.
            let key = crate::channel_editor::key_of(ch);
            if !crate::channel_editor::directory_ok(&key) {
                m.directories.remove(channel);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Bring someone onto a stage channel's stage (`on`), or send them down.
    /// Moderators (manage_channels or moderate_members) do either; anyone
    /// steps down by themselves.
    pub async fn set_speaker(&self, server: &ServerId, channel: &ChannelId, who: &Aci, on: bool) -> CResult<()> {
        self.edit(server, |m| {
            if m.channel(channel).map(|c| c.kind) != Some(ChannelKind::Stage) {
                return Err(ClientError::Invalid(word!("that isn't a stage channel").into()));
            }
            let speakers = m.stages.entry(channel.clone()).or_default();
            if on {
                speakers.insert(who.clone());
            } else {
                speakers.remove(who);
            }
            if speakers.is_empty() {
                m.stages.remove(channel);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// End a stage: everyone off it.
    pub async fn end_stage(&self, server: &ServerId, channel: &ChannelId) -> CResult<()> {
        self.edit(server, |m| {
            m.stages.remove(channel);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Remove a channel: drop it from the manifest, empty its group, leave.
    /// What Signal doesn't take of that is done later (client/unfinished.rs).
    pub async fn delete_channel(&self, server: &ServerId, channel: &ChannelId) -> CResult<()> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let ch = m.channel(channel).cloned().ok_or_else(|| ClientError::Invalid(word!("no such channel").into()))?;
        let admin = self.capabilities().group_admin;
        let left = vec![LeftGroup { group: ch.group.id, deleted: Some(ch.name.clone()) }];
        let change = |m: &mut Manifest| {
            m.channels.retain(|c| &c.id != channel);
            m.stages.remove(channel);
            let gone: Vec<String> = m.threads.values().filter(|t| &t.channel == channel).map(|t| t.id.clone()).collect();
            for id in gone {
                m.threads.remove(&id);
            }
            Ok(())
        };
        self.edit_and(server, change, |e| {
            if admin {
                e.leave_later(server, &m.name, left);
            }
        })
        .await?;
        if admin {
            self.carry_on_now(server).await;
        }
        Ok(())
    }

    pub async fn create_role(&self, server: &ServerId, name: &str, color: u32, permissions: Permissions, hoist: bool) -> CResult<RoleId> {
        let me = self.me();
        let id = RoleId::random();
        let id2 = id.clone();
        self.edit(server, |m| {
            let mine = m.top_position(&me);
            let mut pos = m.roles.iter().map(|r| r.position).max().unwrap_or(0) + 1;
            if (pos as i64) >= mine {
                pos = (mine - 1).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            }
            m.roles.push(Role { id: id2, name: name.trim().into(), color, emoji: None, position: pos, permissions, hoist, mentionable: false });
            Ok(())
        })
        .await?;
        Ok(id)
    }

    pub async fn edit_role(&self, server: &ServerId, role: &RoleId, edit: RoleEdit) -> CResult<()> {
        self.edit(server, |m| {
            let r = m.roles.iter_mut().find(|r| &r.id == role).ok_or_else(|| ClientError::Invalid(word!("no such role").into()))?;
            if let Some(v) = edit.name {
                r.name = v;
            }
            if let Some(v) = edit.color {
                r.color = v;
            }
            if let Some(v) = edit.emoji {
                r.emoji = v;
            }
            if let Some(v) = edit.permissions {
                r.permissions = v;
            }
            if let Some(v) = edit.hoist {
                r.hoist = v;
            }
            if let Some(v) = edit.mentionable {
                r.mentionable = v;
            }
            if let Some(v) = edit.position {
                r.position = v;
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn delete_role(&self, server: &ServerId, role: &RoleId) -> CResult<()> {
        self.edit(server, |m| {
            m.drop_roles(&[role.clone()].into());
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn set_role(&self, server: &ServerId, who: &Aci, role: &RoleId, on: bool) -> CResult<()> {
        self.edit(server, |m| {
            let mm = m.members.get_mut(who).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            if on {
                mm.roles.insert(role.clone());
            } else {
                mm.roles.remove(role);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn invite(&self, server: &ServerId, who: &Aci, sync: bool) -> CResult<()> {
        self.edit(server, |m| {
            if m.bans.contains(who) {
                return Err(ClientError::Invalid(word!("that person is banned").into()));
            }
            if m.members.contains_key(who) {
                return Err(ClientError::Invalid(word!("already a member", in "why somebody can't be invited to a server").into()));
            }
            m.removed.remove(who);
            m.members.insert(who.clone(), Member { sync, joined_at: now_ms(), ..Default::default() });
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn kick(&self, server: &ServerId, who: &Aci) -> CResult<()> {
        self.kick_with_reason(server, who, "").await
    }

    pub async fn ban(&self, server: &ServerId, who: &Aci) -> CResult<()> {
        self.ban_with_reason(server, who, "").await
    }

    pub async fn unban(&self, server: &ServerId, who: &Aci) -> CResult<()> {
        self.edit(server, |m| {
            m.bans.remove(who);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Leave a server and its Signal groups; those Signal doesn't let us
    /// out of now, later (client/unfinished.rs).
    pub async fn leave_server(&self, server: &ServerId) -> CResult<()> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if m.owner == me {
            return Err(ClientError::Invalid(word!("the owner can't leave; transfer ownership first").into()));
        }
        // The control group last: the edit goes out there.
        let groups = m.channels.iter().map(|c| c.group.id).chain([m.control_group.id]).map(|group| LeftGroup { group, deleted: None }).collect();
        let change = |m: &mut Manifest| {
            m.members.remove(&me);
            m.removed.insert(me.clone());
            Ok(())
        };
        self.edit_and(server, change, |e| e.leave_later(server, &m.name, groups)).await?;
        self.carry_on_now(server).await;
        Ok(())
    }

    pub async fn set_nickname(&self, server: &ServerId, nickname: Option<String>) -> CResult<()> {
        self.set_member_nickname(server, &self.me(), nickname).await
    }

    /// Set a member's nickname in a server: anyone may set their own;
    /// another's needs Manage Roles and a higher role than theirs.
    /// The server's audit log, newest first: what this client has seen
    /// change since it joined. Discord shows it to people who manage the
    /// server; it's no secret here (every member's client can work it out).
    pub fn audit_log(&self, server: &str) -> Vec<AuditView> {
        self.inner.engine.lock().unwrap().audit_view(server)
    }

    pub fn events(&self, server: &str) -> Vec<EventView> {
        self.inner.engine.lock().unwrap().events_view(server)
    }

    /// Schedule an event; returns its id.
    pub async fn create_event(&self, server: &ServerId, spec: EventSpec) -> CResult<String> {
        let id = ChannelId::random().0;
        let me = self.me();
        let e = spec.into_event(id.clone(), me)?;
        self.edit(server, move |m| {
            m.events.push(e);
            Ok(())
        })
        .await?;
        Ok(id)
    }

    pub async fn edit_event(&self, server: &ServerId, id: &str, spec: EventSpec) -> CResult<()> {
        self.edit(server, |m| {
            let e = m.events.iter_mut().find(|e| e.id == id).ok_or_else(|| ClientError::Invalid(word!("no such event").into()))?;
            let next = spec.into_event(e.id.clone(), e.created_by.clone())?;
            *e = Event { cancelled: e.cancelled, ..next };
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Cancel (it stays listed, marked) or, with `delete`, remove it.
    pub async fn cancel_event(&self, server: &ServerId, id: &str, delete: bool) -> CResult<()> {
        self.edit(server, |m| {
            let i = m.events.iter().position(|e| e.id == id).ok_or_else(|| ClientError::Invalid(word!("no such event").into()))?;
            if delete {
                m.events.remove(i);
            } else {
                m.events[i].cancelled = true;
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Mark ourselves interested in an event, or not.
    pub async fn set_interested(&self, server: &ServerId, id: &str, interested: bool) -> CResult<()> {
        let me = self.me();
        self.edit(server, |m| {
            if !m.events.iter().any(|e| e.id == id) {
                return Err(ClientError::Invalid(word!("no such event").into()));
            }
            let mm = m.members.get_mut(&me).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            // Drop interest in events that are gone, while we're here.
            let live: BTreeSet<String> = m.events.iter().map(|e| e.id.clone()).collect();
            mm.interested.retain(|x| live.contains(x));
            if interested {
                mm.interested.insert(id.to_string());
            } else {
                mm.interested.remove(id);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Time a member out until `until` (ms), or lift it with None. They
    /// can still read; our apps won't let them post or react.
    pub async fn timeout_member(&self, server: &ServerId, who: &Aci, until: Option<u64>) -> CResult<()> {
        self.timeout_with_reason(server, who, until, "").await
    }

    /// Refuse text AutoMod blocks in this chat's server.
    fn automod_check(&self, group: &GroupId, text: &str) -> CResult<()> {
        let (body, ranges) = crate::rich::compose(text);
        self.automod_check_made(group, &body, &ranges)
    }

    /// [`Self::automod_check`] on a message as it goes out.
    fn automod_check_made(&self, group: &GroupId, body: &str, ranges: &[crate::rich::BodyRange]) -> CResult<()> {
        let e = self.inner.engine.lock().unwrap();
        let Some((s, _)) = e.locate(group) else { return Ok(()) };
        let why = s
            .manifest
            .automod_reason(e.me(), body, ranges)
            .or_else(|| e.spam_reason(*group, e.me(), now_ms(), body).map(|spam| crate::automod::Reason::Spam { spam }));
        match why {
            Some(reason) => Err(ClientError::AutoMod { reason }),
            None => Ok(()),
        }
    }

    /// AutoMod's filters: preset word lists (`automod::PRESETS` ids), words
    /// they shouldn't catch, and the spam rule.
    pub async fn set_automod_filters(&self, server: &ServerId, presets: BTreeSet<String>, allow: Vec<String>, spam: bool) -> CResult<()> {
        if let Some(p) = presets.iter().find(|p| crate::automod::preset(p).is_none()) {
            // Not translated: a caller's mistake.
            return Err(ClientError::Invalid(format!("no preset called {p}").into()));
        }
        let allow: Vec<String> = allow.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
        self.edit(server, |m| {
            m.automod.presets = presets;
            m.automod.allow = allow;
            m.automod.spam = spam;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// The preset word lists: (id, label, how many words).
    pub fn automod_presets() -> Vec<(String, String, usize)> {
        crate::automod::PRESETS.iter().map(|(id, label, w)| (id.to_string(), label.to_string(), w.len())).collect()
    }

    /// AutoMod's actions: mention spam, alerts and timeouts (and who runs
    /// them). Keeps the word list and exempt roles.
    pub async fn set_automod_actions(
        &self,
        server: &ServerId,
        mention_limit: Option<u32>,
        alert_channel: Option<ChannelId>,
        timeout_secs: Option<u32>,
        responder: Option<Aci>,
    ) -> CResult<()> {
        if mention_limit == Some(0) {
            return Err(ClientError::Invalid(word!("allow at least one mention").into()));
        }
        if mention_limit.is_some_and(|n| n > crate::automod_mentions::MAX) {
            return Err(ClientError::Invalid(word!("the mention limit is 50 at most").into()));
        }
        if timeout_secs.is_some_and(|s| s == 0 || s > 28 * 86_400) {
            return Err(ClientError::Invalid(word!("timeouts run from a second to 28 days").into()));
        }
        self.edit(server, |m| {
            if alert_channel.as_ref().is_some_and(|c| m.channel(c).is_none()) {
                return Err(ClientError::Invalid(word!("no such channel").into()));
            }
            if responder.as_ref().is_some_and(|a| !m.is_member(a)) {
                return Err(ClientError::Invalid(word!("the responder must be a member", in "the responder is the member whose app acts for AutoMod").into()));
            }
            m.automod.mention_limit = mention_limit;
            m.automod.alert_channel = alert_channel;
            m.automod.timeout_secs = timeout_secs;
            m.automod.responder = responder;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Set AutoMod's blocked words and the roles it skips.
    pub async fn set_automod(&self, server: &ServerId, words: Vec<String>, exempt_roles: BTreeSet<RoleId>) -> CResult<()> {
        let words: Vec<String> = words.into_iter().map(|w| w.trim().to_string()).filter(|w| !w.trim_matches('*').is_empty()).take(1000).collect();
        self.edit(server, |m| {
            m.automod.words = words;
            m.automod.exempt_roles = exempt_roles;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Set the server's rules (empty: none). Everyone agrees again.
    pub async fn set_rules(&self, server: &ServerId, rules: Vec<String>) -> CResult<()> {
        let rules: Vec<String> = rules.into_iter().map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
        if rules.len() > crate::limits::MAX_RULES {
            return Err(ClientError::said(|| tr_n!(n = crate::limits::MAX_RULES, "a server has at most {n} rules")));
        }
        // Only here, as we send: rules that come to us longer still show.
        if rules.iter().any(|r| r.chars().count() > crate::limits::MAX_RULE_CHARS) {
            return Err(ClientError::said(|| tr_n!(n = crate::limits::MAX_RULE_CHARS, "a rule is at most {n} characters")));
        }
        self.edit(server, |m| {
            if m.rules != rules {
                m.rules = rules;
                m.rules_rev += 1;
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Set one channel override: bits taken away (`deny`) and given
    /// (`allow`) for @everyone, a role or a member. Both empty removes it.
    pub async fn set_channel_override(
        &self,
        server: &ServerId,
        channel: &ChannelId,
        target: OverrideTarget,
        allow: Permissions,
        deny: Permissions,
    ) -> CResult<()> {
        let (allow, deny) = (allow.intersection(Permissions::CHANNEL_SCOPED), deny.intersection(Permissions::CHANNEL_SCOPED));
        let allow = allow.difference(deny);
        self.edit(server, |m| {
            let i = m.channels.iter().position(|c| &c.id == channel).ok_or_else(|| ClientError::Invalid(word!("no such channel").into()))?;
            let mut ch = m.channels[i].clone();
            ch.overrides.retain(|o| o.target != target);
            if allow != Permissions::NONE || deny != Permissions::NONE {
                ch.overrides.push(Override { target: target.clone(), allow, deny });
                ch.overrides.sort_by(|a, b| a.target.cmp(&b.target));
            }
            m.channels.set(i, ch);
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// What we may @mention as a group here, for the composer's list:
    /// "everyone" and "here" with mention_everyone, then role names.
    pub fn group_mention_names(&self, server: &ServerId) -> Vec<String> {
        let Some(m) = self.manifest(server) else { return vec![] };
        let all = m.permissions_of(&self.me()).contains(Permissions::MENTION_EVERYONE);
        let mut out: Vec<String> = if all { vec!["everyone".into(), "here".into()] } else { vec![] };
        let mut roles: Vec<&Role> = m.roles.iter().filter(|r| all || r.mentionable).collect();
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        out.extend(roles.into_iter().map(|r| r.name.clone()));
        out
    }

    /// A channel's overrides, for its settings.
    pub fn channel_overrides(&self, server: &ServerId, channel: &ChannelId) -> Vec<OverrideView> {
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return vec![] };
        let Some(ch) = m.channel(channel) else { return vec![] };
        let names = |p: Permissions| p.names().into_iter().map(String::from).collect();
        ch.overrides
            .iter()
            .map(|o| {
                let (kind, id, name) = match &o.target {
                    OverrideTarget::Everyone => ("everyone", String::new(), "@everyone".to_string()),
                    OverrideTarget::Role(r) => ("role", r.0.clone(), m.role(r).map(|x| x.name.clone()).unwrap_or_else(|| "deleted role".into())),
                    OverrideTarget::Member(a) => ("member", a.0.clone(), e.display_name(a, Some(m))),
                };
                OverrideView { kind: kind.into(), id, name, allow: names(o.allow), deny: names(o.deny) }
            })
            .collect()
    }

    /// Who the server's invite link lets in. Turning it on gets the control
    /// group a Signal invite link (reconciliation does).
    pub async fn set_invites(&self, server: &ServerId, mode: InviteMode) -> CResult<()> {
        self.edit(server, |m| {
            m.invites = mode;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    // ------------------------------------------------------ vanity, discovery

    /// Give the server a name to join by (Discord's vanity URL): the Signal
    /// username of a member's account, which answers a message "join" with
    /// the invite link (run guild-admind on it). `None` removes it.
    pub async fn set_vanity(&self, server: &ServerId, name: Option<&str>) -> CResult<()> {
        let name = name.map(|n| n.trim().trim_start_matches('@').to_lowercase()).filter(|n| !n.is_empty());
        let vanity = match name {
            None => None,
            Some(n) => {
                if !crate::manifest::valid_username(&n) {
                    return Err(ClientError::Invalid(word!("a vanity name is a Signal username, like nightowls.01", in "a vanity name is what a server can be found by").into()));
                }
                let host = self.find_by_username(&n).await?.ok_or_else(|| ClientError::Invalid(word!("no Signal account has that username").into()))?;
                if !self.manifest(server).ok_or(ClientError::NoServer)?.is_member(&host) {
                    return Err(ClientError::Invalid(word!("that username's account isn't in this server: add it first").into()));
                }
                Some(crate::manifest::Vanity { name: n, host })
            }
        };
        self.edit(server, |m| {
            m.vanity = vanity;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// The invite link behind a vanity name: we message its account "join"
    /// and wait (up to 20 s) for the link.
    pub async fn resolve_vanity(&self, name: &str) -> CResult<String> {
        let name = name.trim().trim_start_matches('@');
        let name = name.rsplit('/').next().unwrap_or(name);
        if !crate::manifest::valid_username(&name.to_lowercase()) {
            return Err(ClientError::Invalid(word!("that isn't a server's name (they look like nightowls.01)").into()));
        }
        let host = self.find_by_username(name).await?.ok_or_else(|| ClientError::Invalid(word!("no server has that name").into()))?;
        let g = crate::ids::dm_group(&host).ok_or_else(|| ClientError::Invalid(word!("not a Signal account id").into()))?;
        let theirs = |c: &Client| -> Vec<MessageView> { c.messages(&g, 20, None).into_iter().filter(|m| m.author == host.0).collect() };
        let before: BTreeSet<u64> = theirs(self).iter().map(|m| m.sent_at).collect();
        self.send_text(&g, "join", None).await?;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(crate::invite_words::RESOLVE_WAIT_SECS);
        loop {
            if let Some(m) = theirs(self).into_iter().find(|m| !before.contains(&m.sent_at)) {
                return match find_invite_url(&m.body) {
                    Some(url) => Ok(url),
                    None => Err(ClientError::Invalid(m.body.lines().next().map_or_else(|| word!("no invite link came back").into(), Into::into))),
                };
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(ClientError::Invalid(word!("no answer from that name: its host may be offline", in "why a server wasn't found by its name: its host is the member whose app answers").into()));
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    /// How the server describes itself in directories; `None` unlists it.
    pub async fn set_listing(&self, server: &ServerId, listing: Option<(&str, &[String])>) -> CResult<()> {
        let listing = listing.map(|(d, tags)| {
            let mut seen = BTreeSet::new();
            let tags = tags.iter().map(|t| t.trim().trim_start_matches('#').to_lowercase().replace(' ', "-")).filter(|t| !t.is_empty() && seen.insert(t.clone())).collect();
            crate::manifest::Listing { description: d.trim().to_string(), tags }
        });
        self.edit(server, |m| {
            m.listing = listing;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Make a channel a directory (or not): invite links posted there show
    /// in members' Discover view.
    pub async fn set_directory(&self, server: &ServerId, channel: &ChannelId, on: bool) -> CResult<()> {
        self.edit(server, |m| {
            let Some(c) = m.channel(channel) else {
                return Err(ClientError::Invalid(word!("no such channel").into()));
            };
            // Listings are messages: a chat, not a call's or a forum's
            // (channel_editor::directory_ok, where both apps show the switch).
            if on && !crate::channel_editor::directory_ok(&crate::channel_editor::key_of(c)) {
                return Err(ClientError::Invalid(word!("only a text or announcement channel can be a directory").into()));
            }
            if on {
                m.directories.insert(channel.clone());
            } else {
                m.directories.remove(channel);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Post the server's listing in a directory channel (of any server
    /// we're in), replacing our earlier post of it there.
    pub async fn post_listing(&self, server: &ServerId, directory: &GroupId) -> CResult<u64> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::MANAGE_SERVER) {
            return Err(Rejection::MissingPermission("manage_server").into());
        }
        let listing = m.listing.clone().ok_or_else(|| ClientError::Invalid(word!("write the server's listing first").into()))?;
        let url = self.inner.engine.lock().unwrap().invite_url(server).filter(|_| m.invite_live(crate::now_ms()));
        let url = url.ok_or_else(|| ClientError::Invalid(word!("turn on the server's invite link first").into()))?;
        if !self.inner.engine.lock().unwrap().directory_groups().iter().any(|(g, _, _)| g == directory) {
            return Err(ClientError::Invalid(word!("that channel isn't a directory").into()));
        }
        let me = self.me();
        let head = format!("🧭 {}", m.name);
        for old in self.messages(directory, 200, None).iter().filter(|x| x.author == me.0 && (x.body.lines().next() == Some(head.as_str()) || x.body.contains(&url))) {
            let _ = self.delete_message(directory, old.sent_at).await;
        }
        let mut text = format!("{head}\n{}", listing.description);
        if !listing.tags.is_empty() {
            // Not translated: it goes into the directory's channel, and is read back there.
            text.push_str(&format!("\nTags: {}", listing.tags.join(", ")));
        }
        // Not translated: it goes into the directory's channel, and is read back there.
        text.push_str(&format!("\nJoin: {url}"));
        if let Some(v) = &m.vanity {
            // Not translated: it goes into the directory's channel, and is read back there.
            text.push_str(&format!("\nJoin by name: {}", v.name));
        }
        self.send_text(directory, &text, None).await
    }

    /// Commands we (a bot) answer in any 1:1 chat, so people may install
    /// us for themselves (Discord's user-installed apps) and use them
    /// anywhere. Chat commands only. Empty: only in servers.
    // Not translated: for whoever runs a bot.
    pub fn set_dm_commands(&self, commands: Vec<SlashCommand>) -> CResult<()> {
        if commands.len() > MAX_COMMANDS
            || commands.iter().any(|c| !valid_command_name(&c.name) || c.kind != crate::manifest::CommandKind::Chat || !crate::options::valid_options(&c.options))
        {
            return Err(ClientError::Invalid("1:1 commands are chat commands with valid names and options".into()));
        }
        self.inner.engine.lock().unwrap().dm_commands = commands;
        Ok(())
    }

    /// We're a bot that works anywhere (see set_dm_commands).
    pub fn works_anywhere(&self) -> bool {
        !self.inner.engine.lock().unwrap().dm_commands.is_empty()
    }

    /// Our activities (we're a bot): web pages people start in a call
    /// (Discord's activities), named in our listing. See [`crate::activity`].
    // Not translated: for whoever runs a bot.
    pub fn set_activities(&self, list: Vec<crate::activity::ActivityDef>) -> CResult<()> {
        if list.len() > crate::activity::MAX_ACTIVITIES || !list.iter().all(crate::activity::valid) {
            return Err(ClientError::Invalid("an activity is a name (up to 40 characters, no brackets) and an https address".into()));
        }
        self.inner.engine.lock().unwrap().activities = list;
        Ok(())
    }

    /// Our listing's text, as [`Client::post_app_listing`] posts it.
    pub fn app_listing(&self, description: &str, commands: &[String]) -> String {
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        app_listing_text(&e.display_name(&me, None), description.trim(), commands, !e.dm_commands.is_empty(), &e.activities)
    }

    fn apps_path(&self) -> PathBuf {
        match &self.inner.opts.data_dir {
            Some(d) => d.join("apps.json"),
            None => std::env::temp_dir().join("signal-guilds-apps").join(format!("{}.json", self.me().0)),
        }
    }

    fn with_apps<T>(&self, f: impl FnOnce(&mut Vec<crate::views::InstalledAppView>) -> T) -> T {
        let mut a = self.inner.apps.lock().unwrap();
        let list = a.get_or_insert_with(|| self.vault().read(self.apps_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        f(list)
    }

    fn save_apps(&self, list: &[crate::views::InstalledAppView]) -> CResult<()> {
        let path = self.apps_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| ClientError::Io(e.to_string()))?;
        }
        self.vault().write(&path, &serde_json::to_vec(list).expect("apps to json")).map_err(|e| ClientError::Io(e.to_string()))
    }

    /// The apps we installed for ourselves.
    pub fn installed_apps(&self) -> Vec<crate::views::InstalledAppView> {
        self.with_apps(|l| l.clone())
    }

    /// Install an app listed in our directories that works anywhere: its
    /// commands then show in every chat. A use where the app isn't goes to
    /// it 1:1, and its answer is posted there under our name, headed with
    /// its name and the use.
    pub fn install_app(&self, bot: &Aci) -> CResult<()> {
        let l = self.app_directory("").into_iter().find(|l| l.bot == bot.0).ok_or_else(|| ClientError::Invalid(word!("that app isn't listed in your directories").into()))?;
        if !l.installable {
            return Err(ClientError::said(|| tr!("{app} works only in servers: add it to one", app = l.name)));
        }
        let app = crate::views::InstalledAppView { bot: l.bot, name: l.name, description: l.description, commands: l.commands };
        let list = self.with_apps(|list| {
            list.retain(|a| a.bot != app.bot);
            list.push(app);
            if list.len() > 50 {
                list.remove(0);
            }
            list.clone()
        });
        self.save_apps(&list)
    }

    pub fn uninstall_app(&self, bot: &Aci) -> CResult<()> {
        let list = self.with_apps(|list| {
            list.retain(|a| a.bot != bot.0);
            list.clone()
        });
        self.save_apps(&list)
    }

    /// Post our app's listing (Discord's App Directory) in a directory
    /// channel: our name, what we do, our commands and activities,
    /// replacing our earlier listing there. The listing's author is the
    /// app, so no one can list someone else's account.
    // Not translated: for whoever runs a bot.
    pub async fn post_app_listing(&self, directory: &GroupId, description: &str, commands: &[String]) -> CResult<u64> {
        let description = description.trim();
        if description.is_empty()
            || description.chars().count() > 300
            || description.lines().any(|l| l.starts_with("Commands: ") || crate::activity::parse_listing_line(l).is_some() || l == WORKS_ANYWHERE)
        {
            return Err(ClientError::Invalid("say what the app does, in up to 300 characters".into()));
        }
        let has_activities = !self.inner.engine.lock().unwrap().activities.is_empty();
        if (commands.is_empty() && !has_activities) || commands.len() > MAX_COMMANDS || commands.iter().any(|c| !valid_command_name(c)) {
            return Err(ClientError::Invalid("list the app's commands or activities".into()));
        }
        if !self.inner.engine.lock().unwrap().directory_groups().iter().any(|(g, _, _)| g == directory) {
            return Err(ClientError::Invalid(word!("that channel isn't a directory").into()));
        }
        let me = self.me();
        for old in self.messages(directory, 200, None).iter().filter(|x| x.author == me.0 && parse_app_listing(&x.body).is_some()) {
            let _ = self.delete_message(directory, old.sent_at).await;
        }
        self.send_text(directory, &self.app_listing(description, commands), None).await
    }

    /// Apps listed in our directory channels, newest listing per app;
    /// `query` matches names, descriptions and commands.
    pub fn app_directory(&self, query: &str) -> Vec<crate::views::AppListingView> {
        let q = query.trim().to_lowercase();
        let dirs = self.inner.engine.lock().unwrap().directory_groups();
        let mut out: Vec<crate::views::AppListingView> = vec![];
        for (g, server_name, channel_name) in dirs {
            for msg in self.messages(&g, 200, None) {
                let Some(l) = parse_app_listing(&msg.body) else { continue };
                if msg.deleted {
                    continue;
                }
                out.push(crate::views::AppListingView {
                    bot: msg.author.clone(),
                    name: l.name,
                    description: l.description,
                    commands: l.commands,
                    installable: l.anywhere,
                    activities: l.activities,
                    directory: server_name.clone(),
                    channel: channel_name.clone(),
                    sent_at: msg.sent_at,
                    ..Default::default()
                });
            }
        }
        out.sort_by(|a, b| b.sent_at.cmp(&a.sent_at));
        let mut seen = BTreeSet::new();
        out.retain(|l| seen.insert(l.bot.clone()));
        if !q.is_empty() {
            out.retain(|l| {
                l.name.to_lowercase().contains(&q)
                    || l.description.to_lowercase().contains(&q)
                    || l.commands.iter().any(|c| c.contains(&q))
                    || l.activities.iter().any(|a| a.name.to_lowercase().contains(&q))
            });
        }
        let installed = self.installed_apps();
        let e = self.inner.engine.lock().unwrap();
        let me = e.me().clone();
        // By name: the engine has them in no order.
        let mut servers: Vec<_> = e.servers_list().filter(|s| s.is_member(&me)).collect();
        servers.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.server_id.0.cmp(&b.server_id.0)));
        for l in out.iter_mut() {
            l.installed = installed.iter().any(|a| a.bot == l.bot);
            let bot = Aci(l.bot.clone());
            for s in &servers {
                if s.is_member(&bot) {
                    l.added.push(s.name.clone());
                } else if s.permissions_of(&me).contains(Permissions(Permissions::MANAGE_SERVER.0 | Permissions::MANAGE_ROLES.0)) && bot != me {
                    l.addable.push(crate::views::AppTarget { server: s.server_id.0.clone(), name: s.name.clone() });
                }
            }
        }
        out
    }

    /// Activities we may start in `group` (Discord's activity shelf): those
    /// listed in our directories by apps in its server, or by apps we
    /// installed.
    pub fn activities_here(&self, group: &GroupId) -> Vec<crate::views::ActivityView> {
        let listings = self.app_directory("");
        let installed = self.installed_apps();
        let e = self.inner.engine.lock().unwrap();
        let mut out = vec![];
        for l in listings.iter().filter(|l| !l.activities.is_empty()) {
            let bot = Aci(l.bot.clone());
            let in_server = e.locate(group).is_some_and(|(s, _)| s.manifest.is_member(&bot));
            if !in_server && !installed.iter().any(|a| a.bot == l.bot) {
                continue;
            }
            out.extend(l.activities.iter().map(|a| crate::views::ActivityView {
                bot: l.bot.clone(),
                app: l.name.clone(),
                name: a.name.clone(),
                url: a.url.clone(),
                host: crate::activity::host(&a.url).to_string(),
            }));
        }
        out
    }

    /// Start an activity here: post its line with a fresh session link
    /// (official Signal users can open it too), and return the link, to
    /// open.
    pub async fn start_activity(&self, group: &GroupId, bot: &Aci, name: &str) -> CResult<String> {
        self.may_post(group)?;
        let a = self
            .activities_here(group)
            .into_iter()
            .find(|a| a.bot == bot.0 && a.name == name)
            .ok_or_else(|| ClientError::Invalid(word!("that activity isn't available here").into()))?;
        let session = crate::activity::session_url(&a.url);
        self.send_text(group, &crate::activity::start_text(&a.app, &a.name, &session), None).await?;
        Ok(session)
    }

    /// Activities started in `group` in the last hours, newest first.
    pub fn running_activities(&self, group: &GroupId) -> Vec<crate::views::RunningActivityView> {
        let now = crate::now_ms();
        let mut seen = BTreeSet::new();
        self.messages(group, 200, None)
            .into_iter()
            .rev()
            .filter(|m| !m.deleted && now.saturating_sub(m.sent_at) < crate::activity::RUNNING_MS)
            .filter_map(|m| {
                let s = m.activity?;
                Some(crate::views::RunningActivityView { app: s.app, name: s.name, url: s.url, host: s.host, by: m.author, by_name: m.author_name, at: m.sent_at })
            })
            .filter(|r| seen.insert(r.url.clone()))
            .collect()
    }

    /// Add an app to a server (Discord's "Add App"): ask its account, 1:1,
    /// to join through the server's invite link; let it in if the link
    /// needs approval; and once it's in, give it the Apps role
    /// (manage_webhooks), so it can register its commands. Needs
    /// manage_server and manage_roles. We watch for its join for 15
    /// minutes; adding it again asks again.
    pub async fn add_app(&self, server: &ServerId, bot: &Aci) -> CResult<()> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions(Permissions::MANAGE_SERVER.0 | Permissions::MANAGE_ROLES.0)) {
            return Err(ClientError::said(|| tr!("You need the {permission} and {other} permissions for that.", permission = Permissions::label("manage_server").unwrap_or_default(), other = Permissions::label("manage_roles").unwrap_or_default())));
        }
        if m.bans.contains(bot) {
            return Err(ClientError::Invalid(word!("that app's account is banned here").into()));
        }
        if m.is_member(bot) {
            return self.grant_app_role(server, bot).await;
        }
        let url = self.inner.engine.lock().unwrap().invite_url(server).filter(|_| m.invite_live(crate::now_ms()));
        let url = url.ok_or_else(|| ClientError::Invalid(word!("turn on the server's invite link first").into()))?;
        // Not translated: a caller's mistake.
        let dm = crate::ids::dm_group(bot).ok_or_else(|| ClientError::Invalid("not an account".into()))?;
        self.send_text(&dm, &app_invite_text(&m.name, &url), None).await?;
        let (c, server, bot) = (self.clone(), server.clone(), bot.clone());
        tokio::spawn(async move {
            let until = std::time::Instant::now() + Duration::from_secs(15 * 60);
            while std::time::Instant::now() < until {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if c.join_requests(&server.0).iter().any(|r| r.aci == bot.0) {
                    if let Err(e) = c.approve_join(&server, &bot, true).await {
                        tracing::warn!("letting an app in failed: {e}");
                    }
                }
                if c.manifest(&server).is_some_and(|m| m.is_member(&bot)) {
                    if let Err(e) = c.grant_app_role(&server, &bot).await {
                        tracing::warn!("giving an app its role failed: {e}");
                    }
                    return;
                }
            }
        });
        Ok(())
    }

    /// The Apps role (made if need be: manage_webhooks only) for `bot`.
    async fn grant_app_role(&self, server: &ServerId, bot: &Aci) -> CResult<()> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let role = match m.roles.iter().find(|r| r.name == APPS_ROLE && r.permissions.contains(Permissions::MANAGE_WEBHOOKS)) {
            Some(r) => r.id.clone(),
            None => self.create_role(server, APPS_ROLE, 0x5865F2, Permissions::MANAGE_WEBHOOKS, false).await?,
        };
        if self.manifest(server).and_then(|m| m.members.get(bot).map(|x| x.roles.contains(&role))) == Some(true) {
            return Ok(());
        }
        self.set_role(server, bot, &role, true).await
    }

    /// People asking our (bot) account to join their servers.
    pub fn app_invites(&self) -> broadcast::Receiver<crate::views::AppInviteView> {
        self.inner.app_invites.subscribe()
    }

    /// The directory channels of all our servers.
    pub fn directories(&self) -> Vec<crate::views::DirectoryView> {
        self.inner
            .engine
            .lock()
            .unwrap()
            .directory_groups()
            .into_iter()
            .map(|(g, server, channel)| crate::views::DirectoryView { group: g.to_base64(), server, channel })
            .collect()
    }

    /// Re-post our listings of `server` whose link is no longer its link
    /// (after a reset). Only the poster can replace a post, so each poster's
    /// app does its own.
    pub async fn refresh_listings(&self, server: &ServerId) -> CResult<()> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if m.listing.is_none() || !m.permissions_of(&self.me()).contains(Permissions::MANAGE_SERVER) {
            return Ok(());
        }
        let Some(url) = self.inner.engine.lock().unwrap().invite_url(server) else { return Ok(()) };
        let me = self.me();
        let head = format!("🧭 {}", m.name);
        for d in self.directories() {
            let Ok(g) = group_id(&d.group) else { continue };
            let stale = self.messages(&g, 200, None).iter().any(|x| x.author == me.0 && x.body.lines().next() == Some(head.as_str()) && !x.body.contains(&url));
            if stale {
                self.post_listing(server, &g).await?;
            }
        }
        Ok(())
    }

    /// Servers listed in our directory channels, newest first, one per
    /// link; `query` matches names, descriptions and tags.
    pub fn discover(&self, query: &str) -> Vec<crate::views::ListingView> {
        let q = query.trim().to_lowercase();
        let dirs = self.inner.engine.lock().unwrap().directory_groups();
        let mut out: Vec<crate::views::ListingView> = vec![];
        for (g, server_name, channel_name) in dirs {
            for msg in self.messages(&g, 200, None) {
                let Some(l) = parse_listing(&msg.body) else { continue };
                out.push(crate::views::ListingView {
                    directory: server_name.clone(),
                    channel: channel_name.clone(),
                    group: g.to_base64(),
                    author: msg.author.clone(),
                    author_name: msg.author_name.clone(),
                    sent_at: msg.sent_at,
                    ..l
                });
            }
        }
        out.sort_by(|a, b| b.sent_at.cmp(&a.sent_at));
        let mut seen = BTreeSet::new();
        out.retain(|l| seen.insert(l.url.clone()));
        if !q.is_empty() {
            out.retain(|l| l.name.to_lowercase().contains(&q) || l.description.to_lowercase().contains(&q) || l.tags.iter().any(|t| t.contains(&q)));
        }
        out
    }

    /// A new invite link: the old one stops working.
    pub async fn reset_invite_link(&self, server: &ServerId) -> CResult<()> {
        let control = self.may_invite(server)?;
        self.inner
            .backend
            .update_group(&control, GroupChange { reset_invite_link: true, ..Default::default() })
            .await
            .map_err(|e| self.group_failed(|| tr!("Couldn't reset the invite link"), e))?;
        Ok(())
    }

    fn may_invite(&self, server: &ServerId) -> CResult<GroupId> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::INVITE_MEMBERS) {
            return Err(ClientError::Invalid(word!("you may not invite people here").into()));
        }
        Ok(m.control_group.id)
    }

    /// People asking to join through the invite link.
    pub fn join_requests(&self, server: &str) -> Vec<JoinRequestView> {
        let e = self.inner.engine.lock().unwrap();
        let sid = ServerId(server.into());
        let m = e.manifest(&sid);
        e.join_requests(&sid).into_iter().map(|a| JoinRequestView { name: e.display_name(&a, m), aci: a.0 }).collect()
    }

    /// Let someone who asked through the link in. `sync` as for invite:
    /// off for people on the official Signal app, who then join the
    /// channels but not the control group.
    pub async fn approve_join(&self, server: &ServerId, who: &Aci, sync: bool) -> CResult<()> {
        self.admit(server, who, sync).await
    }

    /// Let someone in through the link: as an invite, counting a use.
    async fn admit(&self, server: &ServerId, who: &Aci, sync: bool) -> CResult<()> {
        self.edit(server, |m| {
            if m.bans.contains(who) {
                return Err(ClientError::Invalid(word!("that person is banned").into()));
            }
            if m.members.contains_key(who) {
                return Err(ClientError::Invalid(word!("already a member", in "why somebody can't be invited to a server").into()));
            }
            m.removed.remove(who);
            m.members.insert(who.clone(), Member { sync, joined_at: now_ms(), ..Default::default() });
            if !m.invite_limits.is_none() {
                m.invite_limits.uses = m.invite_limits.uses.saturating_add(1);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Limit the invite link (Discord's expiry and max uses): it stops
    /// working at `expires_at` (ms) or once `max_uses` people have come in
    /// through it, whichever is first. Both `None` lifts the limits.
    /// Setting them starts the count again.
    pub async fn set_invite_limits(&self, server: &ServerId, expires_at: Option<u64>, max_uses: Option<u32>) -> CResult<()> {
        if expires_at.is_some_and(|t| t <= now_ms()) {
            return Err(ClientError::Invalid(word!("that time has passed", in "why an invite's end can't be set").into()));
        }
        if max_uses == Some(0) {
            return Err(ClientError::Invalid(word!("at least one use", in "why an invite's limit can't be set: how often it can be used").into()));
        }
        self.edit(server, |m| {
            m.invite_limits = InviteLimits { expires_at, max_uses, uses: 0 };
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Turn a request to join down.
    pub async fn deny_join(&self, server: &ServerId, who: &Aci) -> CResult<()> {
        let control = self.may_invite(server)?;
        self.inner
            .backend
            .update_group(&control, GroupChange { remove_members: vec![who.clone()], ..Default::default() })
            .await
            .map_err(|e| self.group_failed(|| tr!("Couldn't turn the request down"), e))?;
        Ok(())
    }

    /// What an invite link leads to.
    pub async fn preview_invite(&self, url: &str) -> CResult<InvitePreview> {
        let (plain, _) = crate::invite_code::split(url.trim());
        // Signal says no more of a link that's wrong, off or reset.
        let found = self.inner.backend.invite_preview(&plain).await.map_err(|e| match e {
            BackendError::NotFound(_) => ClientError::Invalid(crate::server_words::invites::WORDS.not_working.into()),
            e => e.into(),
        })?;
        Ok(server_preview(found))
    }

    /// Join a server through its invite link, or ask to. Once in its control
    /// group we ask for its manifest, as with any invite. A link carrying an
    /// invite code: we tell the code's maker, whose app lets us in.
    pub async fn join_by_link(&self, url: &str) -> CResult<InvitePreview> {
        let (plain, carried) = crate::invite_code::split(url.trim());
        // A link that's off or reset, or isn't one, keeps the backend's
        // own words; what Signal said beyond that gets core's.
        let p = server_preview(self.inner.backend.join_by_link(&plain).await.map_err(|e| match e {
            BackendError::Forbidden(_) | BackendError::NotFound(_) | BackendError::Challenge(_) | BackendError::Unsupported(_) => ClientError::Backend(e),
            e => self.group_failed(|| tr!("Couldn't join through that link"), e),
        })?);
        if let Some(c) = carried.filter(|c| c.by != self.me() && (p.requested || p.joined)) {
            if let Some(dm) = crate::ids::dm_group(&c.by) {
                let msg = OutgoingMessage { body: crate::invite_code::claim_text(&c.code), ..Default::default() };
                if let Err(e) = self.inner.backend.send(&dm, msg).await {
                    tracing::warn!("telling an invite's maker we came failed: {e}");
                }
            }
        }
        Ok(p)
    }

    /// Make an invite (Discord's): a code riding on the server's link, with
    /// its own expiry (ms) and uses. Returns the link to share. Our app lets
    /// in people who come with it, while it's good, if the server's link
    /// asks for approval; an open link lets everyone in anyway.
    pub async fn create_invite_code(&self, server: &ServerId, expires_at: Option<u64>, max_uses: Option<u32>) -> CResult<String> {
        self.may_invite(server)?;
        if expires_at.is_some_and(|t| t <= now_ms()) {
            return Err(ClientError::Invalid(word!("that time has passed", in "why an invite's end can't be set").into()));
        }
        if max_uses == Some(0) {
            return Err(ClientError::Invalid(word!("at least one use", in "why an invite's limit can't be set: how often it can be used").into()));
        }
        let link = {
            let e = self.inner.engine.lock().unwrap();
            e.invite_url(server).filter(|_| e.manifest(server).is_some_and(|m| m.invite_live(now_ms())))
        }
        .ok_or_else(|| ClientError::Invalid(word!("turn the server's invite link on first").into()))?;
        let me = self.me();
        let code = crate::invite_code::new_code();
        let url = crate::invite_code::with_code(&link, &code, &me).ok_or_else(|| ClientError::Invalid(word!("couldn't read the server's link").into()))?;
        let c = crate::manifest::InviteCode { code, by: me, created_at: now_ms(), limits: InviteLimits { expires_at, max_uses, uses: 0 } };
        self.edit(server, |m| {
            m.invite_codes.push(c);
            Ok(())
        })
        .await?;
        Ok(url)
    }

    /// Delete an invite: its links stop counting (the server's own link
    /// still lets people ask).
    pub async fn delete_invite_code(&self, server: &ServerId, code: &str) -> CResult<()> {
        self.edit(server, |m| {
            let before = m.invite_codes.len();
            m.invite_codes.retain(|c| c.code != code);
            if m.invite_codes.len() == before {
                return Err(ClientError::Invalid(word!("no such invite").into()));
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Let in someone who came with our invite `code`, counting a use of it
    /// (and of the link, if that's limited).
    // Not translated: for the log.
    async fn admit_by_code(&self, server: &ServerId, who: &Aci, code: &str) -> CResult<()> {
        let me = self.me();
        self.edit(server, |m| {
            let now = now_ms();
            let Some(c) = m.invite_codes.iter_mut().find(|c| c.code == code && c.by == me) else {
                return Err(ClientError::Invalid(word!("no such invite").into()));
            };
            if !c.live(now) {
                return Err(ClientError::Invalid("that invite has run out".into()));
            }
            c.limits.uses = c.limits.uses.saturating_add(1);
            if m.bans.contains(who) || m.members.contains_key(who) {
                return Err(ClientError::Invalid("banned, or already in".into()));
            }
            if !m.invite_live(now) {
                return Err(ClientError::Invalid("the server's link is off or has run out".into()));
            }
            m.removed.remove(who);
            m.members.insert(who.clone(), Member { sync: true, joined_at: now, ..Default::default() });
            if !m.invite_limits.is_none() {
                m.invite_limits.uses = m.invite_limits.uses.saturating_add(1);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Agree to the server's current rules.
    /// Set the server's onboarding questions (needs manage_server and
    /// manage_roles). Empty ids are filled in. Options may give roles that
    /// carry no permissions beyond @everyone's but sending and reacting,
    /// and follow opt-in channels.
    pub async fn set_onboarding(&self, server: &ServerId, mut questions: Vec<OnboardingQuestion>) -> CResult<()> {
        let short = || uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        for q in &mut questions {
            if q.id.is_empty() {
                q.id = short();
            }
            q.title = q.title.trim().to_string();
            for o in &mut q.options {
                if o.id.is_empty() {
                    o.id = short();
                }
                o.label = o.label.trim().to_string();
            }
        }
        self.edit(server, |m| {
            m.onboarding = questions;
            m.check_onboarding().map_err(|e| ClientError::from(e))
        })
        .await
        .map(|_| ())
    }

    pub fn onboarding(&self, server: &ServerId) -> crate::views::OnboardingView {
        self.inner.engine.lock().unwrap().onboarding_view(server)
    }

    /// Answer onboarding (question id → picked option ids): the picked
    /// options' roles and channels are ours, the others' roles and
    /// channels aren't. Also how to change answers later.
    pub async fn answer_onboarding(&self, server: &ServerId, answers: BTreeMap<String, Vec<String>>) -> CResult<()> {
        let me = self.me();
        self.edit(server, |m| {
            let mut picked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for q in &m.onboarding {
                let chosen: BTreeSet<String> =
                    answers.get(&q.id).into_iter().flatten().filter(|o| q.options.iter().any(|x| &x.id == *o)).cloned().collect();
                if q.required && chosen.is_empty() {
                    return Err(ClientError::said(|| tr!("“{question}” needs an answer", question = q.title)));
                }
                if !q.multiple && chosen.len() > 1 {
                    return Err(ClientError::said(|| tr!("“{question}” takes one answer", question = q.title)));
                }
                if !chosen.is_empty() {
                    picked.insert(q.id.clone(), chosen);
                }
            }
            let (roles, chans) = m.answers_give(&picked);
            let all_roles: BTreeSet<RoleId> = m.onboarding_roles().into_iter().filter(|r| m.self_assignable(r)).cloned().collect();
            let all_chans: BTreeSet<ChannelId> = m.onboarding.iter().flat_map(|q| &q.options).flat_map(|o| o.channels.iter().cloned()).collect();
            let opt_in: BTreeSet<ChannelId> = m.channels.iter().filter(|c| c.opt_in).map(|c| c.id.clone()).collect();
            let mm = m.members.get_mut(&me).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            for r in &all_roles {
                if roles.contains(r) {
                    mm.roles.insert(r.clone());
                } else {
                    mm.roles.remove(r);
                }
            }
            for c in all_chans.iter().filter(|c| opt_in.contains(*c)) {
                if chans.contains(c) {
                    mm.follows.insert(c.clone());
                } else {
                    mm.follows.remove(c);
                }
            }
            mm.answers = picked;
            mm.onboarded = true;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn agree_to_rules(&self, server: &ServerId) -> CResult<()> {
        let me = self.me();
        self.edit(server, |m| {
            let rev = m.rules_rev;
            let mm = m.members.get_mut(&me).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            mm.agreed_rules = rev;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Whether we can post here now; the reason if not (the chat's
    /// `can_send`, its age gate, slowmode: client/send_rules.rs).
    fn may_post(&self, group: &GroupId) -> CResult<()> {
        let hold = self.inner.engine.lock().unwrap().posting_hold(group);
        hold.map_or(Ok(()), |h| Err(h.into()))
    }

    pub async fn set_member_nickname(&self, server: &ServerId, who: &Aci, nickname: Option<String>) -> CResult<()> {
        if nickname.as_ref().is_some_and(|n| n.trim().chars().count() > crate::limits::MAX_NICKNAME) {
            return Err(ClientError::said(|| tr_n!(n = crate::limits::MAX_NICKNAME, "a nickname is at most {n} characters")));
        }
        self.edit(server, |m| {
            let mm = m.members.get_mut(who).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            mm.nickname = nickname.filter(|n| !n.trim().is_empty());
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Follow or unfollow an opt-in channel. A Signal admin's client then
    /// adds us to (or removes us from) its group.
    pub async fn follow_channel(&self, server: &ServerId, channel: &ChannelId, follow: bool) -> CResult<()> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let ch = m.channel(channel).ok_or_else(|| ClientError::Invalid(word!("no such channel").into()))?;
        if follow && !m.can_view(&me, ch) {
            return Err(Rejection::MissingPermission("view_channel").into());
        }
        self.edit(server, |m| {
            let mm = m.members.get_mut(&me).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            if follow {
                mm.follows.insert(channel.clone());
            } else {
                mm.follows.remove(channel);
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn set_sync(&self, server: &ServerId, who: &Aci, sync: bool) -> CResult<()> {
        self.edit(server, |m| {
            let mm = m.members.get_mut(who).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            mm.sync = sync;
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn transfer_ownership(&self, server: &ServerId, to: &Aci) -> CResult<()> {
        self.edit(server, |m| {
            if !m.members.contains_key(to) {
                return Err(ClientError::Invalid(word!("new owner must be a member").into()));
            }
            m.owner = to.clone();
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Upload new server emoji as one Signal sticker pack (packs are
    /// immutable, so each batch becomes its own pack).
    pub async fn upload_emoji(&self, server: &ServerId, emoji: Vec<NewEmoji>) -> CResult<PackRef> {
        if !self.capabilities().sticker_upload {
            // Not translated: only bots can't.
            return Err(BackendError::Unsupported("sticker pack upload").into());
        }
        if emoji.is_empty() || emoji.len() > 200 {
            return Err(ClientError::Invalid(word!("a pack holds 1–200 emoji").into()));
        }
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::MANAGE_EMOJI) {
            return Err(Rejection::MissingPermission("manage_emoji").into());
        }
        let mut names = BTreeSet::new();
        for e in &emoji {
            if !crate::emoji::is_valid_emoji_name(&e.name) || m.emoji_named(&e.name).is_some() || !names.insert(e.name.clone()) {
                return Err(ClientError::said(|| tr!(":{emoji}: is taken or not a valid name", emoji = e.name)));
            }
            if !crate::emoji::is_signal_reaction_emoji(&e.fallback) {
                return Err(ClientError::said(|| tr!("fallback for :{emoji}: must be a real emoji", in "one of a server's own emoji, and the usual one shown where it can't be", emoji = e.name)));
            }
            if e.image.len() > crate::sticker_maker::MAX_BYTES {
                return Err(ClientError::said(|| tr!(":{emoji}: is over Signal's 300 KB sticker limit", emoji = e.name)));
            }
            if crate::emoji::image_format(&e.image).is_none() {
                return Err(ClientError::said(|| tr!(":{emoji}: must be a PNG, APNG or WebP image (GIFs need converting)", emoji = e.name)));
            }
        }
        // Not translated: the pack's title, which Signal keeps.
        let title = format!("{} emoji", m.name);
        let upload = StickerUpload {
            title: title.clone(),
            author: self.display_name(&self.me()),
            stickers: emoji.iter().map(|e| (e.image.clone(), e.fallback.clone())).collect(),
            cover: None,
        };
        let upload = crate::clean_media::clean_pack(upload).map_err(BackendError::from)?;
        let pack = self.inner.backend.upload_sticker_pack(upload).await?;
        let p2 = pack.clone();
        self.edit(server, move |m| {
            for (i, e) in emoji.into_iter().enumerate() {
                let animated = crate::emoji::image_format(&e.image).is_some_and(|f| f.animated());
                m.emoji.push(CustomEmoji { name: e.name, pack: p2.clone(), sticker_id: i as u32, fallback: e.fallback, animated });
            }
            m.sticker_packs.push(StickerPackEntry { pack: p2, title });
            Ok(())
        })
        .await?;
        Ok(pack)
    }

    pub async fn remove_emoji(&self, server: &ServerId, name: &str) -> CResult<()> {
        self.edit(server, |m| {
            let packs: Vec<PackRef> = m.emoji.iter().filter(|e| e.name == name).map(|e| e.pack.clone()).collect();
            m.emoji.retain(|e| e.name != name);
            // An emoji pack with no emoji left goes too.
            let emoji = &m.emoji;
            m.sticker_packs.retain(|p| !packs.contains(&p.pack) || emoji.iter().any(|e| e.pack == p.pack));
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub async fn add_sticker_pack(&self, server: &ServerId, pack: PackRef, title: &str) -> CResult<()> {
        self.edit(server, |m| {
            if !m.sticker_packs.iter().any(|p| p.pack == pack) {
                m.sticker_packs.push(StickerPackEntry { pack, title: title.into() });
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Set our Signal member label in every group of the server to our top
    /// role, so official clients show it too. Best effort.
    pub async fn sync_member_label(&self, server: &ServerId) -> CResult<()> {
        if !self.capabilities().member_labels {
            return Ok(());
        }
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let me = self.me();
        let (emoji, text) = match m.top_role(&me) {
            Some(r) => (r.emoji.clone(), r.name.clone()),
            None => (None, String::new()),
        };
        for g in m.channels.iter().map(|c| c.group.id) {
            let _ = self.inner.backend.set_member_label(&g, emoji.as_deref(), &text).await;
        }
        Ok(())
    }
}

/// A channel's name as stored: text channels as Discord's (lowercase,
/// hyphens), voice and stage channels as typed (Discord's "Lounge",
/// "Study Hall").
pub fn channel_name(name: &str, kind: ChannelKind) -> String {
    if !matches!(kind, ChannelKind::Voice | ChannelKind::Stage) {
        return normalize_channel_name(name);
    }
    name.trim().trim_start_matches('#').split_whitespace().collect::<Vec<_>>().join(" ").chars().take(64).collect()
}

pub fn normalize_channel_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().trim_start_matches('#').chars() {
        if c.is_whitespace() || c == '_' {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out.trim_matches('-').chars().take(64).collect()
}

/// Parse the base64 group ids the views hand out.
pub fn group_id(s: &str) -> CResult<GroupId> {
    GroupId::from_base64(s).map_err(|e| ClientError::Invalid(e.to_string().into()))
}

/// A username link in Signal's form, `https://signal.me/#eu/` then 64
/// characters of URL-safe base64 (the 32-byte key, then the 16-byte handle),
/// A link's preview as our apps show it. A server's link is its control
/// group's: show the server's name (whole in the description) rather than
/// the group's title, and an open server as one you just join.
pub fn server_preview(mut p: InvitePreview) -> InvitePreview {
    if p.description.contains(planner::CONTROL_MARKER) {
        p.server = true;
        if p.description.contains(planner::OPEN_LINE) {
            p.approval = false;
        }
        if let Some(name) = p.description.split_once('“').and_then(|(_, r)| r.split_once("” server")).map(|(n, _)| n.to_string()) {
            p.title = name;
        } else {
            let t = p.title.trim_start_matches('⚙').trim();
            p.title = t.strip_suffix(planner::CONTROL_TITLE_SUFFIX).unwrap_or(t).trim().to_string();
        }
        p.description = String::new();
    }
    p
}

/// The role an added app gets: manage_webhooks, to register its commands.
// Not translated: a server has one, found by its name.
pub const APPS_ROLE: &str = "Apps";

/// An app's directory listing: "🤖 Name", what it does, "Commands: /a,
/// /b", and "Works anywhere" if people may install it for themselves.
// Not translated: it goes into the directory's channel, and is read back there.
pub fn app_listing_text(name: &str, description: &str, commands: &[String], anywhere: bool, activities: &[crate::activity::ActivityDef]) -> String {
    let mut t = format!("🤖 {name}\n{description}");
    if !commands.is_empty() {
        t.push_str(&format!("\nCommands: {}", commands.iter().map(|c| format!("/{c}")).collect::<Vec<_>>().join(", ")));
    }
    for a in activities {
        t.push('\n');
        t.push_str(&crate::activity::listing_line(a));
    }
    if anywhere {
        t.push('\n');
        t.push_str(WORKS_ANYWHERE);
    }
    t
}

// Not translated: it goes into the directory's channel, and is read back there.
const WORKS_ANYWHERE: &str = "Works anywhere: install it for yourself";

/// An app's listing, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppListing {
    pub name: String,
    pub description: String,
    pub commands: Vec<String>,
    /// It works anywhere: people may install it for themselves.
    pub anywhere: bool,
    pub activities: Vec<crate::activity::ActivityDef>,
}

pub fn parse_app_listing(body: &str) -> Option<AppListing> {
    let rest = body.strip_prefix("🤖 ")?;
    let mut lines = rest.lines();
    let name = lines.next()?.trim().to_string();
    let mut desc = vec![];
    let mut l = AppListing::default();
    for line in lines {
        if line == WORKS_ANYWHERE {
            l.anywhere = true;
        } else if let Some(c) = line.strip_prefix("Commands: ") {
            l.commands = c.split(',').map(|c| c.trim().trim_start_matches('/').to_string()).filter(|c| valid_command_name(c)).collect();
        } else if let Some(a) = crate::activity::parse_listing_line(line) {
            if l.activities.len() < crate::activity::MAX_ACTIVITIES {
                l.activities.push(a);
            }
        } else {
            desc.push(line);
        }
    }
    // An app's answer posted for someone ("🤖 Ada · /weather") isn't one.
    if name.is_empty() || name.starts_with("Add to ") || name.contains(" · /") || (l.commands.is_empty() && l.activities.is_empty()) {
        return None;
    }
    l.name = name;
    l.description = desc.join("\n").trim().to_string();
    Some(l)
}

/// Whether an installed app's commands go to it from `group`: a chat it
/// isn't in (a server channel of a server it's not in, a 1:1 or a plain
/// group), or our 1:1 with it.
fn app_reaches(e: &Engine, group: &GroupId, app: &Aci) -> bool {
    match e.locate(group) {
        Some((s, Some(_))) => !s.manifest.is_member(app),
        Some((_, None)) => false,
        None => true,
    }
}

/// An installed app's command, described as it registered it in any of
/// our servers, else by name.
fn app_command_view(e: &Engine, a: &crate::views::InstalledAppView, name: &str) -> crate::views::CommandView {
    let bot = Aci(a.bot.clone());
    let registered = e.servers_list().flat_map(|m| m.commands.iter()).find(|c| c.bot == bot && c.name == name && c.kind == crate::manifest::CommandKind::Chat);
    crate::views::CommandView {
        app: a.name.clone(),
        name: name.to_string(),
        description: registered.map(|c| c.description.clone()).unwrap_or_default(),
        usage: registered.map(|c| if c.usage.is_empty() { crate::options::usage(&c.options) } else { c.usage.clone() }).unwrap_or_default(),
        bot: a.bot.clone(),
        bot_name: a.name.clone(),
        kind: "chat".into(),
        options: registered.map(|c| c.options.clone()).unwrap_or_default(),
        access: lang::facts([tr!("Your app", in "under a command: it's from an app you installed for yourself, whose name follows"), a.name.as_str()]),
        ..Default::default()
    }
}

/// A directory post: ours ("🧭 Name", description, "Tags:", "Join:",
/// "Join by name:") or any message with an invite link.
pub fn parse_listing(body: &str) -> Option<crate::views::ListingView> {
    let url = find_invite_url(body)?;
    let mut l = crate::views::ListingView { url: url.clone(), ..Default::default() };
    let mut lines = body.lines();
    let mut desc = vec![];
    match body.strip_prefix("🧭 ") {
        Some(rest) => {
            l.name = rest.lines().next().unwrap_or("").trim().to_string();
            lines.next();
            for line in lines {
                if let Some(t) = line.strip_prefix("Tags: ") {
                    l.tags = t.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                } else if let Some(v) = line.strip_prefix("Join by name: ") {
                    l.vanity = Some(v.trim().to_string());
                } else if !line.starts_with("Join: ") {
                    desc.push(line);
                }
            }
        }
        // A bare link: its text is the description.
        None => {}
    }
    if l.name.is_empty() {
        l.description = body.replace(&url, "").trim().to_string();
    } else {
        l.description = desc.join("\n").trim().to_string();
    }
    Some(l)
}

/// A command as the apps show it, with who may use it and where.
fn command_view(e: &Engine, m: &Manifest, c: &SlashCommand) -> crate::views::CommandView {
    let roles: Vec<&crate::manifest::Role> = m.roles.iter().filter(|r| c.roles.contains(&r.id)).collect();
    let channels: Vec<&crate::manifest::Channel> = m.channels.iter().filter(|ch| c.channels.contains(&ch.id)).collect();
    let who = if c.roles.is_empty() {
        tr!("Everyone", in "who may use a command").to_string()
    } else if roles.is_empty() {
        tr!("Only managers", in "who may use a command").to_string()
    } else {
        lang::commas(&roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>())
    };
    let access = lang::facts([who, lang::commas(&channels.iter().map(|ch| format!("#{}", ch.name)).collect::<Vec<_>>())]);
    crate::views::CommandView {
        app: String::new(),
        name: c.name.clone(),
        description: c.description.clone(),
        usage: if c.usage.is_empty() { crate::options::usage(&c.options) } else { c.usage.clone() },
        bot: c.bot.0.clone(),
        bot_name: e.display_name(&c.bot, Some(m)),
        kind: c.kind.as_str().to_string(),
        options: c.options.clone(),
        roles: roles.iter().map(|r| r.id.to_string()).collect(),
        channels: channels.iter().map(|ch| ch.id.to_string()).collect(),
        access,
        builtin: false,
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn a_profile_that_couldnt_be_had_is_asked_for_again_soon() {
        // Far enough on that there's a time before it.
        let now = std::time::Instant::now() + PROFILE_FRESH;
        let wait = |misses| (PROFILE_FRESH - now.duration_since(asked_at(now, misses))).as_secs();
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 40].map(wait), [600, 20, 40, 80, 160, 300, 300, 300]);
    }
}
