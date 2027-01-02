//! C ABI over guild-core for the Flutter app: JSON in, JSON out.
//!
//! ```text
//! u64   sg_start(const char *config_json)          // 0 on failure
//! char *sg_call(u64 handle, const char *request)   // {"ok":...} or {"err":"..."}
//! char *sg_next_change(u64 handle, u32 timeout_ms) // a change as JSON, or NULL on timeout
//! void  sg_free(char *)
//! void  sg_stop(u64 handle)
//! ```
//!
//! Every call blocks, so the Dart side calls from a background isolate.
//! Config is `{"mode":"demo"}` or (with the `presage` feature)
//! `{"mode":"presage","db_path":"...","device_name":"..."}`.
//!
//! Changes are guild-core's [`guild_core::Change`] values (`{"type":"messages","group":...}`
//! and so on) plus `{"type":"ready","me":...}`, `{"type":"link_url","url":...}`,
//! `{"type":"linked"}` and `{"type":"error","text":...}`.

mod admin;
mod at_rest;
mod call_state;
mod calls;
mod challenge;
mod chats;
mod chat_words;
mod choices;
mod channel_editor;
mod event_rules;
mod invite_words;
mod copy_ids;
mod debug_log;
mod delete_server;
mod demo_slowmode;
mod emoji_search;
mod emoji_use;
mod held;
mod chat_media;
mod chat_pages;
mod forward;
mod in_common;
mod app_badge;
mod app_lock;
mod inbox;
mod lanes;
mod language;
mod map;
mod map_extras;
mod map_picture;
mod chat_style;
mod data_settings;
mod mark_unread;
mod mention;
mod message_view;
mod move_demo;
mod my_profile;
mod picker;
mod plain_group;
mod pure;
mod notify_profiles;
mod reaction_notes;
mod read_elsewhere;
mod refusal;
mod reports;
mod scheduled;
mod sending;
mod server_folders;
mod server_words;
mod share;
mod share_contact;
mod stickers;
mod sticker_maker;
mod stories;
mod switcher;
mod unread;
mod update_demo;
mod updates;
mod video_reactions;
mod play;
mod view_once;
mod viewed;
mod stopping;
mod backup_import;
mod history_card;
mod link_demo;
mod linking;
mod areas;
mod attach_menu;
mod pure_route;
mod pictures;
mod poll_words;
mod search_words;
mod debug_log_words;
mod thread_words;
mod automod_mentions;
mod story_compose;
mod present;
mod copied;
mod map_share_editor;
mod map_stage;
mod app_words;
mod app_pages;
mod entry;
mod spoken;
mod notify_buttons;
mod notify_menu;
mod dm_words;
mod channel_icon;
mod find_person;
mod new_group;
mod screen_words;
mod admin_words;

use base64::Engine as _;
use guild_core::client::{group_id, ChannelEdit, NewEmoji, RoleEdit};
use guild_core::{
    Aci, CategoryId, ChannelId, ChannelKind, Client, MessageRef, PackRef, Permissions, ReactionEmoji, RequestAnswer, RoleId,
    ServerId, Sticker, Visibility,
};
use guild_core::{lang, tr, tr_n, word, ClientError};
use refusal::no;
use guild_core::manifest::{InviteMode, OnboardingQuestion, OverrideTarget};
use guild_core::views::{NotifyLevel, NotifySetting};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "mode", rename_all = "snake_case")]
enum Config {
    Demo {
        #[serde(default = "yes")]
        live: bool,
        /// The same each run, for pictures that are compared
        /// (guild_core::demo::same_each_run).
        #[serde(default)]
        still: bool,
        /// Where the demo keeps "your" data, so backups work: a fresh
        /// `sg-demo` folder in here each start. Without it, memory only.
        #[serde(default)]
        data_dir: Option<String>,
        /// Not the demo's world: an install just linked to this account
        /// (an ACI), waiting to restore a backup (move_demo.rs).
        #[serde(default)]
        linked_as: Option<String>,
        /// The world in the stores' pictures instead, with the drawings in
        /// this folder (guild_core::demo::garden).
        #[cfg(feature = "pictures")]
        #[serde(default)]
        pictures: Option<String>,
        /// That install again, as the app left it.
        #[serde(default)]
        resume: bool,
    },
    /// Nothing linked yet, and linking made up (link_demo.rs).
    LinkDemo { data_dir: String },
    Presage {
        db_path: String,
        #[serde(default = "default_device_name")]
        #[cfg_attr(not(feature = "presage"), allow(dead_code))]
        device_name: String,
    },
}

/// In either mode, where the app copies what's to be sent, picked, pasted,
/// shared or recorded (guild-core's client/picked.rs).
#[derive(Deserialize, Debug, Default)]
struct Picks {
    #[serde(default)]
    picked_dir: Option<std::path::PathBuf>,
    /// Where earlier versions put pasted pictures.
    #[serde(default)]
    pasted_before: Option<std::path::PathBuf>,
    /// Where an iPhone's Files picker leaves copies of its own, and Android
    /// one of a picked backup.
    #[serde(default)]
    picker_dir: Option<std::path::PathBuf>,
}

fn yes() -> bool {
    true
}
fn default_device_name() -> String {
    "sigcord".into()
}

struct Session {
    rt: stopping::Rt,
    config: Config,
    picks: std::sync::OnceLock<Picks>,
    client: Mutex<Option<Client>>,
    tx: mpsc::Sender<String>,
    rx: Mutex<mpsc::Receiver<String>>,
    demo: Mutex<Option<guild_core::demo::Demo>>,
    demo_attachments: std::sync::atomic::AtomicBool,
    /// Ada's app is answering the demo's slash commands.
    demo_commands: std::sync::atomic::AtomicBool,
    /// Grace's sticker pack and the sticker she sent from it.
    demo_stickers: Mutex<Option<Value>>,
    demo_extras: std::sync::atomic::AtomicBool,
    /// Linked, with no data of ours yet: waiting to hear whether to restore
    /// a backup first (`restore_backup`) or start fresh (`skip_restore`).
    pending: Mutex<Option<PendingStart>>,
    /// The demo's calls (see calls.rs), once asked for.
    calls: Mutex<Option<Arc<guild_core::calls::DemoCalls>>>,
    /// Its files are being encrypted, or can't be opened yet (at_rest.rs).
    opening: Mutex<Option<at_rest::Opening>>,
    /// How the account's files are written, once they're open.
    #[cfg_attr(not(feature = "presage"), allow(dead_code))]
    kept: Mutex<Option<guild_core::at_rest::Opened>>,
    /// Linking in progress: stopped by `link_cancel` or a new `link`.
    linking: Mutex<Option<linking::Linking>>,
}

struct PendingStart {
    backend: Arc<dyn guild_core::backend::Backend>,
    data_dir: std::path::PathBuf,
    vault: guild_core::at_rest::Vault,
}

static SESSIONS: LazyLock<Mutex<HashMap<u64, Arc<Session>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT: AtomicU64 = AtomicU64::new(1);

fn session(h: u64) -> Option<Arc<Session>> {
    SESSIONS.lock().unwrap().get(&h).cloned()
}

impl Session {
    fn push(&self, v: Value) {
        let _ = self.tx.send(v.to_string());
    }

    fn client(&self) -> anyhow::Result<Client> {
        // Not translated: the app's own mistake.
        self.client.lock().unwrap().clone().ok_or_else(|| anyhow::anyhow!("not ready: link a Signal account first"))
    }

    /// The world in the stores' pictures, not the demo's.
    fn for_pictures(&self) -> bool {
        #[cfg(feature = "pictures")]
        return matches!(self.config, Config::Demo { pictures: Some(_), .. });
        #[cfg(not(feature = "pictures"))]
        false
    }

    /// Install a started client and forward its changes to the queue.
    fn attach(self: &Arc<Self>, client: Client) {
        let me = client.me();
        if let Some(Picks { picked_dir: Some(dir), pasted_before, picker_dir }) = self.picks.get() {
            client.picked_in(dir.clone(), pasted_before.clone());
            if let Some(d) = picker_dir {
                client.picker_left_in(d.clone());
            }
        }
        *self.client.lock().unwrap() = Some(client.clone());
        let tx = self.tx.clone();
        let mut sub = client.subscribe();
        self.rt.spawn(async move {
            loop {
                match sub.recv().await {
                    Ok(c) => {
                        if tx.send(serde_json::to_string(&c).unwrap_or_default()).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        // We dropped some; tell the UI to refresh everything.
                        let _ = tx.send(json!({"type": "servers"}).to_string());
                    }
                    Err(_) => break,
                }
            }
        });
        // Notifications core decided to show (settings already applied),
        // and chats read since (read_elsewhere.rs), in order, as
        // {"type":"notification", ...Notification}.
        let tx = self.tx.clone();
        let mut notes = client.notifications();
        let c = client.clone();
        self.rt.spawn(async move {
            loop {
                let got = match notes.recv().await {
                    Ok(n) => vec![n],
                    // Some of what's read may be among those dropped.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => c.read_chats(),
                    Err(_) => break,
                };
                for n in got {
                    let mut v = serde_json::to_value(&n).unwrap_or_default();
                    v["type"] = json!("notification");
                    if tx.send(v.to_string()).is_err() {
                        return;
                    }
                }
            }
        });
        // Bots' forms for us, as {"type":"modal","modal":ModalView}.
        let tx = self.tx.clone();
        let mut forms = client.modal_requests();
        self.rt.spawn(async move {
            loop {
                match forms.recv().await {
                    Ok(f) => {
                        if tx.send(json!({"type": "modal", "modal": f}).to_string()).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        // Incoming call messages, for the phone's RingRTC (see calls.rs).
        calls::forward_signals(self, &client);
        // The friend map's moments (map.rs).
        map::forward_events(self, &client);
        self.push(json!({"type": "ready", "me": me.0}));
    }
}

/// Start a session. Returns 0 if the config can't be parsed or startup fails.
fn new_session(config: Config) -> anyhow::Result<Arc<Session>> {
    let rt: stopping::Rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?.into();
    let (tx, rx) = mpsc::channel();
    Ok(Arc::new(Session {
        rt,
        config,
        picks: Default::default(),
        client: Mutex::new(None),
        tx,
        rx: Mutex::new(rx),
        demo: Mutex::new(None),
        demo_attachments: Default::default(),
        demo_commands: Default::default(),
        demo_stickers: Default::default(),
        demo_extras: Default::default(),
        pending: Mutex::new(None),
        opening: Mutex::new(None),
        kept: Mutex::new(None),
        linking: Mutex::new(None),
        calls: Mutex::new(None),
    }))
}

// Not translated: the app's own setup, and the demo's posts.
fn start(config_json: &str) -> anyhow::Result<u64> {
    let config: Config = serde_json::from_str(config_json)?;
    let picks: Picks = serde_json::from_str(config_json)?;
    let dirs = [&picks.picked_dir, &picks.pasted_before, &picks.picker_dir];
    anyhow::ensure!(dirs.into_iter().flatten().all(|d| guild_core::files::is_absolute(d)), "picked_dir, pasted_before and picker_dir must be absolute");
    tracing::info!(demo = matches!(config, Config::Demo { .. }), "session starting");
    let s = new_session(config.clone())?;
    let _ = s.picks.set(picks);
    match &config {
        Config::Demo { data_dir, linked_as: Some(aci), resume, .. } => move_demo::linked(&s, aci, data_dir.as_deref(), *resume)?,
        #[cfg(feature = "pictures")]
        Config::Demo { data_dir, pictures: Some(art), .. } => {
            let demo = s.rt.block_on(guild_core::demo::garden::start(data_dir.as_ref().map(Into::into), art.as_ref()))?;
            s.attach(demo.you.clone());
            *s.demo.lock().unwrap() = Some(demo);
        }
        Config::Demo { live, still, data_dir, .. } => {
            if *still {
                guild_core::demo::same_each_run();
            }
            // A clean folder each time: the demo's world is made anew.
            let dir = data_dir.as_ref().map(|d| std::path::Path::new(d).join("sg-demo"));
            let mut last = None;
            if let Some(d) = &dir {
                anyhow::ensure!(guild_core::files::is_absolute(d), "the demo's data_dir must be absolute");
                last = sending::demo_set_aside(d);
                let _ = std::fs::remove_dir_all(d);
                std::fs::create_dir_all(d)?;
            }
            let mut demo = s.rt.block_on(guild_core::demo::start(dir, *live))?;
            sending::demo_carry(&mut demo, last);
            // Linus's Signal profile (a photo and an about), before anything
            // asks for it: guild-core caches profiles.
            demo.network.set_profile(
                &demo.vanilla,
                Some("plain Signal, plain coffee"),
                Some("☕"),
                Some(guild_core::png::draw_emoji(160, 0xE67E22, guild_core::png::Face::Eyes)),
            );
            // And a username to find him by.
            demo.network.set_username(&demo.vanilla, "linus.42");
            demo.network.set_username_link(&demo.vanilla, DEMO_LINUS_LINK);
            s.attach(demo.you.clone());
            *s.demo.lock().unwrap() = Some(demo);
        }
        Config::LinkDemo { .. } => s.push(json!({"type": "needs_link"})),
        Config::Presage { db_path, .. } => start_presage(&s, db_path)?,
    }
    let h = NEXT.fetch_add(1, Ordering::SeqCst);
    SESSIONS.lock().unwrap().insert(h, s);
    Ok(h)
}

#[cfg(feature = "presage")]
fn start_presage(s: &Arc<Session>, db_path: &str) -> anyhow::Result<()> {
    at_rest::start(s, std::path::PathBuf::from(db_path))
}

/// Our data's folder, beside the account's database.
#[cfg(feature = "presage")]
fn data_dir_of(db: &std::path::Path) -> std::path::PathBuf {
    db.parent().map(|p| p.join("guild")).unwrap_or_else(|| std::path::PathBuf::from("guild"))
}

/// The account at `path`, its files open: its client, the question whether
/// to restore a backup if that's still to be answered, or linking.
#[cfg(feature = "presage")]
fn open_account(s: &Arc<Session>, path: &std::path::Path) -> anyhow::Result<()> {
    let vault = at_rest::vault(s);
    let opened = s.rt.block_on(guild_presage::PresageBackend::open_in(path, &vault))?;
    if let Some(backend) = opened {
        s.rt.block_on(linking::open(s, Arc::new(backend), data_dir_of(path), vault))?;
    } else {
        s.push(json!({"type": "needs_link"}));
    }
    Ok(())
}

// Not translated: a build of ours without Signal.
#[cfg(not(feature = "presage"))]
fn start_presage(_s: &Arc<Session>, _db_path: &str) -> anyhow::Result<()> {
    anyhow::bail!("this build has no Signal backend (built without the `presage` feature)")
}

#[cfg(feature = "presage")]
fn link(s: &Arc<Session>, device_name: Option<String>) -> anyhow::Result<Value> {
    let Config::Presage { db_path, device_name: default_name } = s.config.clone() else {
        // Not translated: the app's own mistake.
        anyhow::bail!("linking only works in presage mode");
    };
    let name = device_name.unwrap_or(default_name);
    let path = std::path::PathBuf::from(&db_path);
    let vault = at_rest::vault(s);
    let data_dir = data_dir_of(&path);
    let v2 = vault.clone();
    linking::begin(s, data_dir, vault, move |registered, fresh, say| async move {
        let b = guild_presage::PresageBackend::link_in(&path, &v2, &name, &registered, &fresh, say).await?;
        Ok(Arc::new(b) as Arc<dyn guild_core::backend::Backend>)
    });
    Ok(Value::Null)
}

// Not translated: a build of ours without Signal.
#[cfg(not(feature = "presage"))]
fn link(_s: &Arc<Session>, _device_name: Option<String>) -> anyhow::Result<Value> {
    anyhow::bail!("this build has no Signal backend (built without the `presage` feature)")
}

// ------------------------------------------------------------------ requests

#[derive(Deserialize, Debug)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    // ---- calls (calls.rs)
    CallSignalSend { peer: String, #[serde(default)] to_device: Option<u32>, signal: Value },
    CallKeys { peer: String },
    CallRelays,
    GroupCallAuth { group: String },
    CallLinkAuth { root_key: String },
    CallLinkCreateAuth { root_key: String, room_id: String },
    CallLinkKeep { room_id: String, admin: String },
    CallLinkAdmin { room_id: String },
    CallLinksMoveIn { keys: std::collections::BTreeMap<String, String> },
    CallLog { peer: String, call: String, at: u64, outgoing: bool, accepted: bool, reason: String },
    CallPlace { peer: String },
    CallAccept { call: String },
    CallHangup,
    CallBusy { peer: String, call: String },
    CallMute { muted: bool },
    CallJoinGroup { group: String, #[serde(default)] muted: bool },
    CallLeaveGroup,
    CallPeekGroup { group: String },
    CallReact { value: String },
    CallRaiseHand { raise: bool },
    CallRemoteMute { aci: String },
    CallLinkCreate { #[serde(default)] name: String },
    CallLinkAsk { link: String, #[serde(default)] admin: Option<String>, #[serde(default)] change: Option<guild_core::calls::links::LinkChange> },
    CallLinks { ask: guild_core::client::LinkAsk },
    CallAnswerRequest { aci: String, let_in: bool },
    CallRemove { aci: String, #[serde(default)] block: bool },
    CallLinkJoin { link: String },
    Soundboard,
    SoundWav { emoji: String },
    DemoCallHandBy { who: String, raised: bool },
    DemoCallMuteMeBy { who: String },
    DemoCallSpeaking { who: String, on: bool },
    CallRingGroup,
    CallDeclineRing { group: String, ring: String },
    DemoCallGroupRing { group: String, who: String },
    DemoCallRing { peer: String },
    DemoCallReactBy { who: String, value: String },
    DemoCallSeat { group: String, who: String },
    DemoCallJoinBy { who: String, muted: bool },
    DemoCallRemoteMuted { muted: bool },
    DemoCallRemoteEnd { reason: String },
    DemoCallVideoBy { who: String, video: bool, #[serde(default)] presenting: bool },
    DemoCallRemoteVideo { on: bool, #[serde(default)] screen: bool },
    Status,
    /// What the person chose where the account's files can't be opened
    /// (at_rest.rs).
    AtRestDo { #[serde(rename = "do")] what: guild_core::at_rest::words::Do },
    Me,
    Capabilities,
    Servers,
    Channels { server: String },
    Members { server: String },
    Messages { group: String, #[serde(default = "fifty")] limit: usize, #[serde(default)] before: Option<u64> },
    Typing { group: String },
    Emoji { server: String },
    Contacts,
    Manifest { server: String },
    ServerOfGroup { group: String },
    /// Every standard emoji in Discord picker order, plus the category names.
    #[serde(rename = "emoji.catalog")]
    EmojiCatalog,
    /// Split any string into text / Twemoji / custom-emoji segments. With
    /// `server`, that server's custom `:names:` are resolved too.
    #[serde(rename = "emoji.segment")]
    EmojiSegment { text: String, #[serde(default)] server: Option<String> },
    /// The picker's search, the desktop's too (emoji_search.rs).
    #[serde(rename = "emoji.search")]
    EmojiSearch { query: String, #[serde(default)] server: Option<String>, #[serde(default)] limit: Option<usize> },
    StickerImage { pack_id: String, pack_key: String, sticker_id: u32 },
    Attachment { id: String },
    /// Name, description, icon, owner, your nickname and top role position,
    /// and the ban list with names: what the settings screens need, without
    /// shipping the whole manifest.
    ServerSettings { server: String },
    /// A channel's editable settings, including its role visibility and
    /// category, which the channel view leaves out.
    ChannelSettings { server: String, channel: String },

    SendText { group: String, text: String, #[serde(default)] reply_to: Option<RefJson> },
    React { group: String, author: String, sent_at: u64, emoji: ReactionEmoji, #[serde(default = "yes")] add: bool },
    /// A super reaction (Discord's burst), in server channels only.
    SuperReact { group: String, author: String, sent_at: u64, emoji: ReactionEmoji, #[serde(default = "yes")] add: bool },
    SendSticker { group: String, pack_id: String, pack_key: String, sticker_id: u32, #[serde(default)] emoji: String },
    // Stickers: stickers.rs.
    StartSticker { group: String, pack_id: String, pack_key: String, sticker_id: u32, #[serde(default)] emoji: String, #[serde(default)] reply_to: Option<RefJson>, server: Option<String>, thread: Option<String> },
    StickerShelf { #[serde(default)] server: Option<String> },
    // The expression panel: picker.rs.
    StickerSections { #[serde(default)] server: Option<String> },
    SuggestStickers { #[serde(default)] server: Option<String>, text: String },
    PanelPrefs,
    SetPanelPrefs { prefs: guild_core::picker::PanelPrefs },
    RecentStickers,
    SearchStickers { #[serde(default)] server: Option<String>, query: String },
    SetStickerOrder { packs: Vec<String> },
    RemoveStickerPack { server: String, pack_id: String },
    MoveStickerPack { server: String, pack_id: String, to: usize },
    #[serde(rename = "demo.sticker_chat")]
    DemoStickerChat { #[serde(default)] count: Option<usize> },
    StickerPackView { pack_id: String, pack_key: String, #[serde(default)] server: Option<String>, #[serde(default)] sticker_id: Option<u32> },
    StickerPackAct { pack_id: String, pack_key: String, action: guild_core::views::sticker_pack::PackAction, #[serde(default)] server: Option<String> },
    /// `path`: an absolute path to a regular file of at most 100 MiB (the app
    /// copies what the user picked into its own cache first). Like every
    /// file send here, it returns the message's timestamp once it's queued:
    /// the message shows as sending (`sending` in its view) while the file
    /// uploads (see DESIGN.md, Sending files). With `reply_to`, the file
    /// quotes that message, as the desktop's does.
    SendAttachment { group: String, path: String, #[serde(default)] caption: String, #[serde(default)] reply_to: Option<RefJson> },
    /// Stop a message whose files are still uploading.
    CancelSend { group: String, sent_at: u64 },
    /// Try a message that couldn't send again.
    RetrySend { group: String, sent_at: u64 },
    /// Drop a message that couldn't send.
    DiscardSend { group: String, sent_at: u64 },
    /// A photo or video that can be opened once, with no caption; we keep
    /// no copy.
    SendViewOnce { group: String, path: String, #[serde(default)] photos: Option<guild_core::photo_quality::Quality> },
    // ---- opening view-once media (view_once.rs)
    OpenViewOnce { group: String, author: String, sent_at: u64 },
    CloseViewOnce,
    // ---- viewed receipts (viewed.rs): someone's voice message played
    Viewed { group: String, author: String, sent_at: u64 },
    // ---- groups in common (in_common.rs)
    GroupsInCommon { member: String, #[serde(default)] request: bool, #[serde(default)] query: Option<String> },
    // ---- the number on the app's icon (app_badge.rs)
    AppBadge { #[serde(default)] group: Option<String> },
    // ---- Delete Server (delete_server.rs)
    DeleteServer { server: String },
    // ---- reporting (reports.rs)
    SpamTarget { group: String },
    ReportSpam { group: String, #[serde(default)] block: bool },
    ReportMessageAudience { group: String, author: String, sent_at: u64 },
    ReportMemberAudience { server: String, member: String },
    ReportMessage { group: String, author: String, sent_at: u64, reason: String, #[serde(default)] note: String },
    ReportMember { server: String, member: String, reason: String, #[serde(default)] note: String },
    Reports { server: String },
    ActOnReport { server: String, id: String, action: String, #[serde(default)] timeout_secs: Option<u64>, #[serde(default)] reason: String },
    // ---- recent emoji and quick reactions (emoji_use.rs)
    RecentEmoji { #[serde(default)] server: Option<String>, #[serde(default)] limit: Option<usize> },
    QuickReactions,
    SetQuickReactions { emoji: Vec<String> },
    ResetQuickReactions,
    CallReactions,
    NoteReactionUsed { emoji: ReactionEmoji, #[serde(default)] server: Option<String> },
    // ---- videos and GIFs (play.rs): a file for the native player
    PlayFile { attachment: guild_core::Attachment },
    /// Move a channel into `category` (none: the loose ones at the top),
    /// just before the channel `before` (none: at the end), or at `index`.
    MoveChannel {
        server: String,
        channel: String,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Move a category before the category `before` (none: last), or to
    /// `index`.
    MoveCategory {
        server: String,
        category: String,
        #[serde(default)]
        before: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Add someone else's Signal sticker pack to a server's sticker picker.
    AddStickerPack { server: String, pack_id: String, pack_key: String, #[serde(default)] title: String },
    Edit { group: String, sent_at: u64, text: String },
    Delete { group: String, sent_at: u64 },
    MarkRead { group: String },
    /// A notification's Mark As Read (and its Reply's read): answered once
    /// it's saved and told, as the press's background time lasts till then.
    MarkReadReported { group: String },
    TypingStarted { group: String, started: bool },

    CreateServer { name: String, #[serde(default)] icon: Option<String> },
    /// A server's layout (channels, categories, roles, settings; no people
    /// or messages) as JSON to share. Needs manage_server.
    ExportTemplate { server: String },
    /// A new server laid out like a template (one Signal group per channel).
    CreateServerFromTemplate { template: String, #[serde(default)] name: Option<String> },
    EditServer { server: String, #[serde(default)] name: Option<String>, #[serde(default)] description: Option<String>, #[serde(default)] icon: Option<String> },
    CreateChannel {
        server: String,
        name: String,
        #[serde(default)]
        category: Option<String>,
        #[serde(default = "text_kind")]
        kind: String,
        /// Role ids; empty means everyone.
        #[serde(default)]
        roles: Vec<String>,
        /// Only followers are put in its Signal group.
        #[serde(default)]
        opt_in: bool,
        /// A forum: posts (threads) with tags instead of a chat.
        #[serde(default)]
        forum: bool,
        #[serde(default)]
        tags: Vec<String>,
        /// A media channel: a forum of image and video posts.
        #[serde(default)]
        media: bool,
        /// Members say they're 18 or over before it shows.
        #[serde(default)]
        age_restricted: bool,
    },
    EditChannel {
        server: String,
        channel: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        topic: Option<String>,
        #[serde(default)]
        roles: Option<Vec<String>>,
        #[serde(default)]
        opt_in: Option<bool>,
        /// "text" or "announcement".
        #[serde(default)]
        kind: Option<String>,
        /// A category id, or "" for none.
        #[serde(default)]
        category: Option<String>,
        /// Slowmode seconds, 0 for off.
        #[serde(default)]
        slowmode: Option<u32>,
        #[serde(default)]
        forum: Option<bool>,
        /// A forum's tags, replacing the old ones.
        #[serde(default)]
        tags: Option<Vec<String>>,
        /// A media channel (also a forum), or not.
        #[serde(default)]
        media: Option<bool>,
        #[serde(default)]
        age_restricted: Option<bool>,
    },
    DeleteChannel { server: String, channel: String },
    SetSpeaker { server: String, channel: String, aci: String, on: bool },
    EndStage { server: String, channel: String },
    CreateCategory { server: String, name: String },
    RenameCategory { server: String, category: String, name: String },
    /// Delete a category; its channels move to the uncategorised ones.
    DeleteCategory { server: String, category: String },
    CreateRole {
        server: String,
        name: String,
        #[serde(default)]
        color: u32,
        #[serde(default)]
        permissions: Vec<String>,
        #[serde(default)]
        hoist: bool,
        #[serde(default)]
        emoji: Option<String>,
        #[serde(default)]
        mentionable: bool,
    },
    EditRole {
        server: String,
        role: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        color: Option<u32>,
        /// "" removes the badge.
        #[serde(default)]
        emoji: Option<String>,
        #[serde(default)]
        permissions: Option<Vec<String>>,
        #[serde(default)]
        hoist: Option<bool>,
        #[serde(default)]
        position: Option<i32>,
        /// Anyone may @mention it.
        #[serde(default)]
        mentionable: Option<bool>,
    },
    DeleteRole { server: String, role: String },
    /// What we may @mention as a group: "everyone" and "here" (with
    /// mention_everyone), then role names.
    SetRole { server: String, member: String, role: String, on: bool },
    Invite { server: String, member: String, #[serde(default = "yes")] sync: bool },
    Kick { server: String, member: String, #[serde(default)] reason: String },
    Ban { server: String, member: String, #[serde(default)] reason: String },
    Unban { server: String, member: String },
    SetNickname { server: String, #[serde(default)] nickname: Option<String> },
    FollowChannel { server: String, channel: String, #[serde(default = "yes")] follow: bool },
    LeaveServer { server: String },
    TransferOwnership { server: String, member: String },
    UploadEmoji { server: String, emoji: Vec<EmojiJson> },
    /// Names of the server's animated (APNG / animated WebP) emoji.
    AnimatedEmoji { server: String },
    GuestEmoji { server: String },
    RemoveEmoji { server: String, name: String },
    RequestSync { server: String },
    Reconcile { server: String },
    PendingPlan { server: String },
    /// Try Again on people still being taken out (`members`' `removing`).
    RetryRemovals { server: String },
    /// Try Again on what's left of our changes (`home`'s `unfinished`).
    RetryUnfinished,
    Link { #[serde(default)] device_name: Option<String> },
    /// Leaving the link screen: stop fetching codes.
    LinkCancel,
    /// A brand new code at once, for one that's about to be sent somewhere.
    LinkFresh,
    /// Linking made up: what the phone, or the network, does (link_demo.rs).
    LinkDemo { play: link_demo::Play },
    /// Demo mode only, once per session: two demo bots post an image and a
    /// file into #general (written to `dir`, an existing absolute
    /// directory), so attachments can be tried without a Signal account.
    /// The demo's bots post an image and a log from `dir`, and a voice
    /// message if `dir/owl-hoot.m4a` exists (once per session).
    #[serde(rename = "demo.attachments")]
    DemoAttachments { dir: String },
    /// Photos by the hundred in #memes (guild_core::demo::photos), by way
    /// of `dir`, to measure what pictures cost.
    #[serde(rename = "demo.photos")]
    DemoPhotos { dir: String, count: usize },
    /// The demo's bots post a poll, pin it, mention you, share a link and
    /// send you a message request (once per session).
    #[serde(rename = "demo.extras")]
    DemoExtras {
        /// Wait for the bots to finish; otherwise they post in the
        /// background, so the app's other calls aren't held up.
        #[serde(default)]
        wait: bool,
    },
    Search { query: String, #[serde(default)] scope: Option<String>, #[serde(default = "search_shown")] limit: usize },
    SendPoll { group: String, question: String, options: Vec<String>, #[serde(default)] allow_multiple: bool },
    Vote { group: String, author: String, sent_at: u64, options: Vec<u32> },
    EndPoll { group: String, sent_at: u64 },
    Pin { group: String, author: String, sent_at: u64, #[serde(default = "yes")] pinned: bool },
    Pinned { group: String },
    CanDelete { group: String, author: String, sent_at: u64 },
    DeleteForEveryone { group: String, author: String, sent_at: u64 },
    OpenDm { member: String },
    AnswerRequest { group: String, answer: String },
    SetBlocked { member: String, #[serde(default = "yes")] blocked: bool },
    Blocked,
    DeleteChat { group: String },
    /// Seconds, or null to turn disappearing messages off.
    SetDmTimer { group: String, #[serde(default)] seconds: Option<u32> },
    // ---- plain Signal chats under Home (chats.rs)
    Home {
        #[serde(default)]
        folder: String,
        #[serde(default)]
        reveal: bool,
        #[serde(default)]
        open: Option<String>,
    },
    HidePlainChats,
    SetHidePlainChats { on: bool },
    // ---- Developer Mode, and what each menu offers to copy (copy_ids.rs)
    DeveloperMode,
    SetDeveloperMode { on: bool },
    CopyItems { target: guild_core::engine::copy_ids::CopyTarget },
    // ---- "Enter key sends" (guild_core::engine::enter_key)
    EnterSends,
    SetEnterSends { on: bool },
    // ---- replies that wait for App lock (guild_core::engine::waiting_replies)
    KeepReply { group: String, text: String },
    /// [[group, text]], once: for the chats' drafts, now it's unlocked.
    TakeReplies,
    // ---- texts from the composer (sending.rs)
    StartText { group: String, text: String, #[serde(default)] reply_to: Option<RefJson> },
    StartInThread { server: String, id: String, text: String, #[serde(default)] group: Option<String>, #[serde(default)] reply_to: Option<RefJson> },
    StartAttachmentInThread { server: String, id: String, path: String, #[serde(default)] caption: String, #[serde(default)] group: Option<String>, #[serde(default)] reply_to: Option<RefJson> },
    SendAttachments { group: String, paths: Vec<String>, #[serde(default)] caption: String, #[serde(default)] reply_to: Option<RefJson>, #[serde(default)] photos: Option<guild_core::photo_quality::Quality> },
    StartAttachmentsInThread { server: String, id: String, paths: Vec<String>, #[serde(default)] caption: String, #[serde(default)] group: Option<String>, #[serde(default)] reply_to: Option<RefJson>, #[serde(default)] photos: Option<guild_core::photo_quality::Quality> },
    SendOutcome { group: String, sent_at: u64, #[serde(default)] wait_ms: Option<u64> },
    DemoSendTrouble { #[serde(default)] plan: Vec<(u64, bool)>, #[serde(default)] uploads: u32 },
    DemoChat { group: String },
    StartPost { group: String, title: String, #[serde(default)] body: String, #[serde(default)] tags: Vec<String> },
    StartMediaPost { group: String, title: String, #[serde(default)] body: String, #[serde(default)] tags: Vec<String>, path: String },
    // ---- the "NEW" line and jumps to a message (unread.rs)
    UnreadMarker { group: String },
    MessageDepth { group: String, author: String, sent_at: u64 },
    NewerThan { group: String, sent_at: u64 },
    ActedIn { group: String },
    MarkServerRead { server: String },
    NewMessagePeople,
    // ---- the share picker's chats (share.rs)
    ShareTargets,
    // ---- the inbox of recent mentions (inbox.rs)
    Inbox {
        #[serde(default = "inbox::default_limit")]
        limit: usize,
    },
    MarkInboxRead,
    /// `{level, muted_until?, forever, muted}`: `forever` is a mute until
    /// turned off (core's `u64::MAX`, which JSON numbers in Dart can't hold).
    NotifySetting { target: String },
    SetNotify {
        target: String,
        #[serde(default)]
        level: NotifyLevel,
        #[serde(default)]
        muted_until: Option<u64>,
        #[serde(default)]
        forever: bool,
    },
    SetMemberNickname { server: String, member: String, #[serde(default)] nickname: Option<String> },
    StickerPack { pack_id: String, pack_key: String },
    /// The packs installed in our Signal: [{pack: {pack_id, pack_key}, title}].
    InstalledStickerPacks,
    InstallStickerPack { pack_id: String, pack_key: String, #[serde(default = "yes")] install: bool },
    /// A recorded voice message (an .m4a), quoting `reply_to` as a file
    /// does; in `server`'s `thread` with them. Once it's queued the file is core's, moved and then removed
    /// (Client::start_recorded_voice); refused, it's still the app's.
    SendVoice { group: String, path: String, #[serde(default)] reply_to: Option<RefJson>, server: Option<String>, thread: Option<String> },
    /// Time a member out until `until` (ms), or lift it with null.
    TimeoutMember { server: String, member: String, #[serde(default)] until: Option<u64>, #[serde(default)] reason: String },
    Events { server: String },
    /// Someone's profile card: {aci, name, profile_name, about, about_emoji, has_avatar}.
    Profile { member: String },
    /// Their profile photo, base64 (null without one).
    Avatar { member: String },
    // ---- our own profile (my_profile.rs)
    MyProfile,
    /// Our Signal username and its link, with their words
    /// (guild_core::own_username); "servers" says to ask again.
    OwnUsername,
    SetMyProfile {
        given_name: String,
        #[serde(default)]
        family_name: String,
        #[serde(default)]
        about: String,
        #[serde(default)]
        about_emoji: String,
        #[serde(default)]
        photo: my_profile::PhotoReq,
    },
    PhotoOpen { path: String },
    PhotoPrepare { path: String, #[serde(default)] crop: Option<guild_core::my_profile::SquareCrop> },
    /// Presence: whether we share it (off by default), our state, a custom
    /// status, and going offline while the app is in the background.
    SetSharePresence { share: bool },
    SetPresence { state: String },
    SetCustomStatus { #[serde(default)] text: Option<String>, #[serde(default)] emoji: Option<String>, #[serde(default)] until: Option<u64> },
    MyPresence,
    GoOffline,
    /// Short of memory, or off the screen: what can be read again goes.
    LetGoOfMemory,
    /// Who changed what in a server, newest first.
    AuditLog { server: String },
    /// AutoMod's blocked words (`*` wildcards) and the roles it skips.
    SetAutomod { server: String, words: Vec<String>, #[serde(default)] exempt_roles: Vec<String> },
    /// AutoMod's preset word lists, the words they shouldn't catch, and
    /// the spam rule.
    SetAutomodFilters {
        server: String,
        #[serde(default)]
        presets: Vec<String>,
        #[serde(default)]
        allow: Vec<String>,
        #[serde(default)]
        spam: bool,
    },
    /// Press a bot's button under its message, or pick from its select
    /// menu (`values`: the choices' values).
    PressButton { group: String, author: String, sent_at: u64, id: String, #[serde(default)] values: Vec<String> },
    /// Use a message command (from a message's Apps): `/command` replying
    /// to it. Returns when it was sent.
    UseOnMessage { group: String, target: RefJson, command: String },
    /// Put away a bot's answer only we could see (`ephemeral` in a
    /// message): `author` is the bot.
    DismissEphemeral { group: String, author: String, sent_at: u64 },
    /// Our favourite GIFs (kept on this device), newest first.
    Gifs,
    /// A saved GIF's bytes, where its file is encrypted.
    GifFile { id: String },
    /// Save a message's GIF (its `index`th attachment) to the favourites.
    SaveGif { group: String, author: String, sent_at: u64, #[serde(default)] index: usize },
    RemoveGif { id: String },
    /// Send a favourite GIF (looped, as Signal does), quoting `reply_to`
    /// as a file does.
    SendGif { group: String, id: String, #[serde(default)] reply_to: Option<RefJson>, server: Option<String>, thread: Option<String> },
    /// A name to join the server by (a member account's Signal username);
    /// null removes it.
    SetVanity { server: String, #[serde(default)] name: Option<String> },
    /// The invite link behind a vanity name (asks its account; up to 20 s).
    ResolveVanity { name: String },
    /// The server's directory listing; a null description unlists it.
    SetListing {
        server: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    /// Make a channel a directory (invite links there show in Discover).
    SetDirectory { server: String, channel: String, on: bool },
    /// The directory channels of all our servers.
    Directories,
    /// Post the server's listing in a directory channel (`group`).
    PostListing { server: String, group: String },
    /// Servers listed in our directories, newest first.
    Discover { #[serde(default)] query: String },
    /// Apps listed in our directories (Discord's App Directory).
    AppDirectory { #[serde(default)] query: String },
    /// Add an app (its bot account) to one of our servers.
    AddApp { server: String, bot: String },
    /// Apps we installed for ourselves, whose commands work in any chat.
    InstalledApps,
    /// Activities we may start in a chat (in a call: Discord's activities).
    ActivitiesHere { group: String },
    /// Start one: posts its line, returns the session link to open.
    StartActivity { group: String, bot: String, name: String },
    /// Activities started in a chat in the last hours.
    RunningActivities { group: String },
    /// Install a listed app that works anywhere, or remove one.
    InstallApp { bot: String },
    UninstallApp { bot: String },
    /// Whether GIF search is on (a GIPHY API key is set).
    GifSearchOn,
    /// Our own GIPHY API key, or null to turn GIF search off.
    SetGifSearchKey { #[serde(default)] key: Option<String> },
    /// GIPHY's results for `query` (trending if empty), 24 at a time.
    SearchGifs { #[serde(default)] query: String, #[serde(default)] offset: u32 },
    /// A found GIF's bytes (GIPHY addresses only), base64.
    GifBytes { url: String },
    /// Send a found GIF (`reply_to`, `server` and `thread` as send_gif's);
    /// or save it to the favourites.
    SendFoundGif { group: String, gif: guild_core::gifsearch::FoundGif, #[serde(default)] reply_to: Option<RefJson>, server: Option<String>, thread: Option<String> },
    SaveFoundGif { gif: guild_core::gifsearch::FoundGif },
    /// Bots' forms waiting for us.
    Modals,
    /// A form's answers (field id → text), or null to put it away.
    SubmitModal { id: String, #[serde(default)] values: Option<std::collections::BTreeMap<String, String>> },
    /// AutoMod's actions; each null turns that one off (the responder
    /// then defaults to the owner).
    SetAutomodActions {
        server: String,
        #[serde(default)]
        mention_limit: Option<u32>,
        #[serde(default)]
        alert_channel: Option<String>,
        #[serde(default)]
        timeout_secs: Option<u32>,
        #[serde(default)]
        responder: Option<String>,
    },
    /// The rules members agree to before posting; empty turns screening off.
    SetRules { server: String, rules: Vec<String> },
    AgreeToRules { server: String },
    /// A channel's permission overrides: [{kind, id, name, allow, deny}].
    ChannelOverrides { server: String, channel: String },
    /// Allow or deny send_messages / add_reactions for everyone, a role or a
    /// member in one channel; both lists empty removes the override.
    SetChannelOverride {
        server: String,
        channel: String,
        target_kind: String,
        #[serde(default)]
        target_id: String,
        #[serde(default)]
        allow: Vec<String>,
        #[serde(default)]
        deny: Vec<String>,
    },
    /// Invite links: "off", "approval" (asks; someone lets them in) or "open".
    SetInvites { server: String, mode: String },
    /// Make an invite (Discord's): a code on the server's link with its own
    /// expiry (ms) and most uses. Returns the link to share.
    CreateInviteCode {
        server: String,
        #[serde(default)]
        expires_at: Option<u64>,
        #[serde(default)]
        max_uses: Option<u32>,
    },
    DeleteInviteCode { server: String, code: String },
    /// Expiry (ms since 1970) and most uses; both null lifts the limits.
    SetInviteLimits {
        server: String,
        #[serde(default)]
        expires_at: Option<u64>,
        #[serde(default)]
        max_uses: Option<u32>,
    },
    ResetInviteLink { server: String },
    JoinRequests { server: String },
    /// `sync: false` lets in someone on the official Signal app: they get
    /// the channels but not the control group.
    ApproveJoin { server: String, member: String, #[serde(default = "yes")] sync: bool },
    DenyJoin { server: String, member: String },
    PreviewInvite { url: String },
    JoinByLink { url: String },
    /// Demo only: someone new asks to join through our invite link, and a
    /// bot's server to join, whose invite link comes back.
    #[serde(rename = "demo.invites")]
    DemoInvites,
    /// Demo only: Grace lets in whoever asked to join her server (us), so
    /// its history is shared with us, then says hello.
    #[serde(rename = "demo.welcome")]
    DemoWelcome,
    /// A thread on a message; returns its id.
    CreateThread { group: String, author: String, sent_at: u64, name: String },
    /// A channel's threads (a forum's posts).
    Threads { group: String },
    /// A forum post: a thread with a title, first message and tags; its id.
    CreatePost { group: String, title: String, #[serde(default)] body: String, #[serde(default)] tags: Vec<String> },
    SetThreadTags { server: String, id: String, tags: Vec<String> },
    /// A media channel's post: an image or video (an absolute path) with a
    /// title; its thread's id.
    CreateMediaPost {
        group: String,
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        tags: Vec<String>,
        path: String,
    },
    /// We're 18 or over: age-restricted channels show (this app only).
    ConfirmAge,
    /// Onboarding questions as a member sees them (names, our picks).
    Onboarding { server: String },
    /// Question id → picked option ids. An empty map skips optional ones.
    AnswerOnboarding { server: String, #[serde(default)] answers: std::collections::BTreeMap<String, Vec<String>> },
    /// For the editor: the questions with role and channel ids, and the
    /// roles and channels an option may give.
    OnboardingSettings { server: String },
    /// Replace the questions (empty ids are filled in).
    SetOnboarding { server: String, questions: Vec<OnboardingQuestion> },
    /// Where an announcement channel could be followed into: channels of
    /// other servers we manage channels in. Empty for other channels.
    FollowTargets { group: String },
    /// Pass an announcement channel's new posts on into another server's
    /// channel; the follow's id.
    FollowInto { group: String, server: String, channel: String },
    /// Stop one (in the server it passes posts into).
    RemoveChannelFollow { server: String, id: String },
    /// The announcement channels followed into a server's channels.
    ChannelFollows { server: String },
    /// An encrypted backup of this app's data written to `path`; returns
    /// the recovery key (shown once, kept nowhere). `moving`: for the other
    /// sigcord on this phone, with what a backup leaves out.
    ExportBackup {
        path: String,
        #[serde(default)]
        moving: bool,
    },
    /// Right after linking, into the fresh data folder: restore a backup
    /// (`key` is its recovery key), then start.
    RestoreBackup { path: String, key: String },
    /// Right after linking: start without restoring anything.
    SkipRestore,
    /// Someone by Signal username ("name.42", with or without @): their
    /// account id, or null when nobody has it.
    FindByUsername { username: String },
    /// What's above the oldest message here of a chat: {begins, line,
    /// asking}, core's `above::Top`.
    Above { group: String },
    /// Someone's reading there: the same, with the page before asked for if
    /// there may be one.
    ReachedTop { group: String },
    /// A server's incoming webhooks.
    Webhooks { server: String },
    /// Members whose apps take webhook posts for a server, and where.
    WebhookHosts { server: String },
    /// A webhook into a channel, hosted by `host`: {id, token, url}. The
    /// token (and so the URL) is only ever shown this once.
    CreateWebhook { server: String, channel: String, name: String, host: String },
    DeleteWebhook { server: String, id: String },
    /// Demo only: Ada's app takes webhook posts (at a made-up address);
    /// with `id` and `token`, it takes one, as a CI bot would send it.
    #[serde(rename = "demo.webhooks")]
    DemoWebhooks {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        token: Option<String>,
        #[serde(default)]
        content: Option<String>,
        #[serde(default)]
        username: Option<String>,
    },
    /// Demo only: Ada posts in Night Owls' announcement channel (our own
    /// posts aren't passed on to followers by our own app).
    #[serde(rename = "demo.announce")]
    DemoAnnounce { text: String },
    /// Slash commands starting with `prefix` (as typed, "/" or not), for
    /// the composer's autocomplete; "" for all of a server's. With `group`
    /// (a channel), only those we may use there (roles and channels).
    Commands { server: String, #[serde(default)] prefix: String, #[serde(default)] group: Option<String>, #[serde(default)] in_thread: bool },
    /// Who may use a command, and where: role ids (none: everyone) and
    /// channel ids (none: all). Needs manage_webhooks.
    SetCommandAccess { server: String, name: String, #[serde(default)] roles: Vec<String>, #[serde(default)] channels: Vec<String> },
    /// What the command being typed in `text` takes, for the hint above the
    /// box: {name, description, options: [{name, description, kind,
    /// required, filled}], current, typed, choices, problem}, or null.
    CommandHint { group: String, text: String, #[serde(default)] in_thread: bool },
    /// Set the commands `bot` answers in a server (replacing its others);
    /// none removes them.
    RegisterCommands { server: String, bot: String, commands: Vec<CommandJson> },
    /// Demo only: Ada's app answers /weather, /roll and /hoot in Night Owls.
    #[serde(rename = "demo.commands")]
    DemoCommands,
    /// Demo only: Grace sends a sticker from her own Signal pack in
    /// #general (once); its pack and message.
    #[serde(rename = "demo.stickers")]
    DemoStickers,
    /// Demo only: Grace asks new members of her server some questions.
    #[serde(rename = "demo.onboarding")]
    DemoOnboarding,
    /// The root, then the replies, oldest first.
    ThreadMessages { server: String, id: String },
    /// `group` (the thread's channel) only places `reply_to`.
    SendInThread {
        server: String,
        id: String,
        text: String,
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        reply_to: Option<RefJson>,
    },
    EditThread { server: String, id: String, #[serde(default)] name: Option<String>, #[serde(default)] archived: Option<bool> },
    DeleteThread { server: String, id: String },
    /// 60 digits; an error until messages have been exchanged.
    SafetyNumber { member: String },
    /// Dismiss a 1:1 chat's "safety number changed" banner.
    AckSafety { member: String },
    /// `start`/`end` in ms; in `channel` (an id) or at `location`.
    CreateEvent {
        server: String,
        name: String,
        #[serde(default)]
        description: String,
        start: u64,
        #[serde(default)]
        end: Option<u64>,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        location: Option<String>,
    },
    EditEvent {
        server: String,
        id: String,
        name: String,
        #[serde(default)]
        description: String,
        start: u64,
        #[serde(default)]
        end: Option<u64>,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        location: Option<String>,
    },
    /// Cancel (kept, marked cancelled) or with `delete`, remove.
    CancelEvent { server: String, id: String, #[serde(default)] delete: bool },
    SetInterested { server: String, id: String, #[serde(default = "yes")] interested: bool },
}

/// Both apps ask message search for as many.
fn search_shown() -> usize {
    guild_core::search::SHOWN
}

fn fifty() -> usize {
    50
}
fn text_kind() -> String {
    "text".into()
}

#[derive(Deserialize, Debug)]
struct CommandJson {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    usage: String,
    /// "chat" (or none), "message" or "user".
    #[serde(default)]
    kind: String,
    /// What it takes after its name: [{name, description, kind, required, choices}].
    #[serde(default)]
    options: Vec<guild_core::options::CommandOption>,
}

#[derive(Deserialize, Debug)]
struct RefJson {
    author: String,
    sent_at: u64,
    /// Its chat, if that may be another: a private reply's.
    #[serde(default)]
    group: Option<String>,
}

#[derive(Deserialize, Debug)]
struct EmojiJson {
    name: String,
    /// Base64 PNG/WebP/APNG.
    image: String,
    fallback: String,
}

pub fn permission_from_name(n: &str) -> Option<Permissions> {
    Permissions::from_name(n)
}

// Not translated: the app's own mistake.
fn permissions(names: &[String]) -> anyhow::Result<Permissions> {
    let mut p = Permissions::NONE;
    for n in names {
        p = p.union(permission_from_name(n).ok_or_else(|| anyhow::anyhow!("unknown permission {n}"))?);
    }
    Ok(p)
}

fn channel_kind(kind: &str) -> ChannelKind {
    match kind {
        "announcement" => ChannelKind::Announcement,
        "voice" => ChannelKind::Voice,
        "stage" => ChannelKind::Stage,
        _ => ChannelKind::Text,
    }
}

/// The message a request's `reply_to` names: in `group`, if it names no
/// other chat.
fn replied(group: guild_core::GroupId, reply_to: Option<RefJson>) -> anyhow::Result<Option<MessageRef>> {
    reply_to
        .map(|r| {
            let group = r.group.as_deref().map(group_id).transpose()?.unwrap_or(group);
            Ok(MessageRef { group, author: parse_aci(&r.author)?, sent_at: r.sent_at })
        })
        .transpose()
}

/// Signal's attachment size limit (core's, for staging too).
pub const MAX_ATTACHMENT: u64 = guild_core::staging::MAX_FILE_BYTES;

/// Paths to send come from the app, but check them anyway: an absolute path
/// to a regular file (not a device such as /dev/zero, which would be read
/// forever) within Signal's size limit.
pub fn check_attachment_path(path: &str) -> anyhow::Result<()> {
    let p = std::path::Path::new(path);
    if !guild_core::files::is_absolute(p) {
        // Not translated: the app's own mistake.
        anyhow::bail!("attachment path must be absolute");
    }
    let meta = std::fs::metadata(p).map_err(|e| ClientError::said(|| lang::because(tr!("can't read the file"), &e.to_string())))?;
    if !meta.is_file() {
        // Not translated: the phone's picker gives files.
        anyhow::bail!("not a regular file");
    }
    if meta.len() > MAX_ATTACHMENT {
        let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        anyhow::bail!(ClientError::said(|| tr!("{name} is over Signal's 100 MB limit for a file.")));
    }
    Ok(())
}

fn visibility(roles: Vec<String>) -> Visibility {
    if roles.is_empty() {
        Visibility::Everyone
    } else {
        Visibility::Roles(roles.into_iter().map(RoleId).collect())
    }
}

/// Signal ACIs are UUID strings. Anything else is rejected here, before it
/// reaches guild-core (which slices ids by byte for display and would panic on
/// a non-ASCII one).
// Not translated: the app's own mistake: nobody types one.
pub fn parse_aci(s: &str) -> anyhow::Result<Aci> {
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b'.' | b'_' | b'+'));
    if !ok {
        anyhow::bail!("not a valid account id");
    }
    Ok(Aci(s.to_string()))
}

fn to_value<T: serde::Serialize>(t: T) -> anyhow::Result<Value> {
    Ok(serde_json::to_value(t)?)
}

fn handle(s: &Arc<Session>, req: Req) -> anyhow::Result<Value> {
    if let (Req::Link { .. }, Config::LinkDemo { data_dir }) = (&req, &s.config) {
        link_demo::link(s, data_dir)?;
        return Ok(Value::Null);
    }
    if let Req::LinkDemo { play } = req {
        // Not translated: the demo.
        anyhow::ensure!(matches!(s.config, Config::LinkDemo { .. }), "only the demo makes linking up");
        link_demo::play(play);
        return Ok(Value::Null);
    }
    if let Req::Link { device_name } = req {
        return link(s, device_name);
    }
    if let Req::LinkCancel = req {
        return Ok(json!({"linked": linking::cancel(s)}));
    }
    if let Req::LinkFresh = req {
        linking::fresh(s);
        return Ok(Value::Null);
    }
    if let Req::EmojiCatalog = req {
        return Ok(emoji_catalog().clone());
    }
    if let Req::EmojiSegment { text, server: None } = &req {
        return to_value(guild_core::emoji::segment(text, None));
    }
    if let Req::DemoAttachments { dir } = &req {
        return demo_attachments(s, dir);
    }
    if let Req::DemoPhotos { dir, count } = &req {
        // Not translated: the demo.
        let (net, ada, sid) = {
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
            (d.network.clone(), d.bots[0].clone(), d.server.clone())
        };
        // Not translated: the demo.
        let memes = ada.manifest(&sid).and_then(|m| m.channels.iter().find(|c| c.name == "memes").map(|c| c.group.id.clone())).ok_or_else(|| anyhow::anyhow!("no #memes"))?;
        s.rt.block_on(guild_core::demo::photos::post(&net, &ada, &memes, *count, std::path::Path::new(dir)))?;
        return Ok(Value::Null);
    }
    if let Req::DemoInvites = req {
        return demo_invites(s);
    }
    if let Req::DemoWelcome = req {
        return demo_welcome(s);
    }
    if let Req::DemoOnboarding = req {
        return demo_onboarding(s);
    }
    if let Req::DemoWebhooks { id, token, content, username } = &req {
        let ada = {
            let d = s.demo.lock().unwrap();
            // Not translated: the demo.
            d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?.bots[0].clone()
        };
        return Ok(match (id, token) {
            (Some(id), Some(token)) => {
                // Once the new webhook has reached Ada's app.
                settle(|| ada.servers().into_iter().any(|v| ada.webhooks(&ServerId(v.id)).iter().any(|w| &w.id == id)));
                let payload = guild_core::webhook::WebhookPayload { content: content.clone(), username: username.clone(), ..Default::default() };
                json!(s.rt.block_on(ada.webhook_post(id, token, &payload))?)
            }
            _ => {
                s.rt.block_on(ada.host_webhooks("https://hooks.night-owls.example"))?;
                Value::Null
            }
        });
    }
    // Not translated: the demo.
    if let Req::DemoStickers = req {
        if let Some(v) = s.demo_stickers.lock().unwrap().clone() {
            return Ok(v);
        }
        let (grace, sid) = {
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
            (d.bots[1].clone(), d.server.clone())
        };
        let general = grace.manifest(&sid).and_then(|m| m.channels.iter().find(|c| c.name == "general").map(|c| c.group.id)).ok_or_else(|| anyhow::anyhow!("no #general"))?;
        let v = s.rt.block_on(async {
            use guild_core::png::{draw_emoji, Face};
            let pack = grace
                .backend()
                .upload_sticker_pack(guild_core::StickerUpload {
                    title: "Night Birds".into(),
                    author: "Grace".into(),
                    stickers: vec![
                        (draw_emoji(256, 0x8E6E53, Face::Eyes), "🦉".into()),
                        (draw_emoji(256, 0x3D5AFE, Face::Star), "⭐".into()),
                        (draw_emoji(256, 0xB57EDC, Face::Heart), "💜".into()),
                    ],
                    cover: None,
                })
                .await
                .map_err(guild_core::ClientError::from)?;
            let at = grace.send_sticker(&general, Sticker { pack: pack.clone(), sticker_id: 0, emoji: "🦉".into() }).await?;
            anyhow::Ok(json!({"pack_id": pack.pack_id, "pack_key": pack.pack_key, "sent_at": at}))
        })?;
        *s.demo_stickers.lock().unwrap() = Some(v.clone());
        return Ok(v);
    }
    if let Req::DemoAnnounce { text } = &req {
        // Not translated: the demo.
        let (ada, sid) = {
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
            (d.bots[0].clone(), d.server.clone())
        };
        // Not translated: the demo.
        let m = ada.manifest(&sid).ok_or_else(|| anyhow::anyhow!("demo server is gone"))?;
        // Not translated: the demo.
        let ch = m.channels.iter().find(|c| c.kind == ChannelKind::Announcement).ok_or_else(|| anyhow::anyhow!("no announcement channel"))?;
        let text: String = text.chars().take(2000).collect();
        return Ok(json!(s.rt.block_on(ada.send_text(&ch.group.id, &text, None))?));
    }
    if let Req::DemoExtras { wait } = req {
        if wait {
            return demo_extras(s);
        }
        let s = s.clone();
        std::thread::spawn(move || {
            if let Err(e) = demo_extras(&s) {
                eprintln!("demo extras: {e:#}");
            }
        });
        return Ok(Value::Null);
    }
    if let Req::Status = req {
        let c = s.client.lock().unwrap().clone();
        let mode = match &s.config {
            Config::Demo { .. } | Config::LinkDemo { .. } => "demo",
            Config::Presage { .. } => "presage",
        };
        // Linked, and asked whether to restore a backup: whose it must be.
        let asked = s.pending.lock().unwrap().as_ref().map(|p| p.backend.me());
        let restore = asked.is_some();
        return Ok(json!({"mode": mode, "ready": c.is_some(), "me": c.map(|c| c.me()).or(asked).map(|a| a.0), "restore": restore, "opening": at_rest::showing(s), "at_rest": at_rest::status(s)}));
    }
    if let Req::AtRestDo { what } = &req {
        return at_rest::press(s, *what);
    }
    if let Req::RestoreBackup { path, key } = &req {
        return restore_and_start(s, Some((path, key)));
    }
    if let Req::SkipRestore = req {
        return restore_and_start(s, None);
    }
    let c = s.client()?;
    let sid = |x: &str| ServerId(x.to_string());
    let rt = &s.rt;
    Ok(match req {
        r @ (Req::CallSignalSend { .. }
        | Req::CallKeys { .. }
        | Req::CallRelays
        | Req::GroupCallAuth { .. }
        | Req::CallLinkAuth { .. }
        | Req::CallLinkCreateAuth { .. }
        | Req::CallLinkKeep { .. }
        | Req::CallLinkAdmin { .. }
        | Req::CallLinksMoveIn { .. }
        | Req::CallLog { .. }
        | Req::CallPlace { .. }
        | Req::CallAccept { .. }
        | Req::CallHangup
        | Req::CallBusy { .. }
        | Req::CallMute { .. }
        | Req::CallJoinGroup { .. }
        | Req::CallLeaveGroup
        | Req::CallPeekGroup { .. }
        | Req::CallReact { .. }
        | Req::CallRaiseHand { .. }
        | Req::CallRemoteMute { .. }
        | Req::CallLinkCreate { .. }
        | Req::CallLinkAsk { .. }
        | Req::CallLinks { .. }
        | Req::CallAnswerRequest { .. }
        | Req::CallRemove { .. }
        | Req::CallLinkJoin { .. }
        | Req::Soundboard
        | Req::SoundWav { .. }
        | Req::DemoCallHandBy { .. }
        | Req::DemoCallMuteMeBy { .. }
        | Req::DemoCallSpeaking { .. }
        | Req::CallRingGroup
        | Req::CallDeclineRing { .. }
        | Req::DemoCallGroupRing { .. }
        | Req::DemoCallRing { .. }
        | Req::DemoCallReactBy { .. }
        | Req::DemoCallSeat { .. }
        | Req::DemoCallJoinBy { .. }
        | Req::DemoCallRemoteMuted { .. }
        | Req::DemoCallRemoteEnd { .. }
        | Req::DemoCallVideoBy { .. }
        | Req::DemoCallRemoteVideo { .. }) => calls::handle(s, &c, r)?,
        r @ (Req::Home { .. } | Req::HidePlainChats | Req::SetHidePlainChats { .. }) => chats::handle(&c, r)?,
        Req::EnterSends => Value::Bool(c.enter_sends()),
        Req::SetEnterSends { on } => {
            c.set_enter_sends(on);
            Value::Null
        }
        Req::KeepReply { group, text } => {
            c.keep_reply(&group_id(&group)?, &text);
            Value::Null
        }
        Req::TakeReplies => json!(c.take_replies().into_iter().map(|(g, text)| (g.to_base64(), text)).collect::<Vec<_>>()),
        r @ (Req::DeveloperMode | Req::SetDeveloperMode { .. } | Req::CopyItems { .. }) => copy_ids::handle(&c, r)?,
        r @ (Req::UnreadMarker { .. } | Req::MessageDepth { .. } | Req::NewerThan { .. } | Req::ActedIn { .. } | Req::MarkServerRead { .. }) => unread::handle(&c, r)?,
        Req::NewMessagePeople => to_value(rt.block_on(c.new_message_people()))?,
        Req::ShareTargets => to_value(c.share_targets())?,
        r @ (Req::OpenViewOnce { .. } | Req::CloseViewOnce) => view_once::handle(s, &c, r)?,
        r @ Req::Viewed { .. } => viewed::handle(&c, r)?,
        r @ Req::GroupsInCommon { .. } => in_common::handle(&c, r)?,
        r @ Req::AppBadge { .. } => app_badge::handle(&c, r)?,
        r @ Req::DeleteServer { .. } => delete_server::handle(s, &c, r)?,
        r @ (Req::SpamTarget { .. }
        | Req::ReportSpam { .. }
        | Req::ReportMessageAudience { .. }
        | Req::ReportMemberAudience { .. }
        | Req::ReportMessage { .. }
        | Req::ReportMember { .. }
        | Req::Reports { .. }
        | Req::ActOnReport { .. }) => reports::handle(s, &c, r)?,
        r @ (Req::RecentEmoji { .. } | Req::QuickReactions | Req::SetQuickReactions { .. } | Req::ResetQuickReactions | Req::CallReactions | Req::NoteReactionUsed { .. }) => {
            emoji_use::handle(&c, r)?
        }
        r @ Req::EmojiSearch { .. } => emoji_search::handle(&c, r)?,
        r @ Req::PlayFile { .. } => play::handle(s, &c, r)?,
        r @ (Req::StartText { .. } | Req::StartInThread { .. } | Req::StartAttachmentInThread { .. } | Req::SendAttachments { .. } | Req::StartAttachmentsInThread { .. } | Req::SendOutcome { .. } | Req::DemoSendTrouble { .. } | Req::DemoChat { .. } | Req::StartPost { .. } | Req::StartMediaPost { .. }) => sending::handle(s, &c, r)?,
        r @ (Req::Inbox { .. } | Req::MarkInboxRead) => inbox::handle(s, &c, r)?,
        r @ (Req::StickerSections { .. } | Req::SuggestStickers { .. } | Req::PanelPrefs | Req::SetPanelPrefs { .. }) => picker::handle(s, &c, r)?,
        r @ (Req::StartSticker { .. }
        | Req::StickerShelf { .. }
        | Req::RecentStickers
        | Req::SearchStickers { .. }
        | Req::SetStickerOrder { .. }
        | Req::RemoveStickerPack { .. }
        | Req::MoveStickerPack { .. }
        | Req::DemoStickerChat { .. }
        | Req::StickerPackView { .. }
        | Req::StickerPackAct { .. }) => stickers::handle(s, &c, r)?,
        r @ (Req::MyProfile | Req::OwnUsername | Req::SetMyProfile { .. } | Req::PhotoOpen { .. } | Req::PhotoPrepare { .. }) => my_profile::handle(s, &c, r)?,
        Req::Status
        | Req::AtRestDo { .. }
        | Req::Link { .. }
        | Req::LinkCancel
        | Req::LinkFresh
        | Req::LinkDemo { .. }
        | Req::EmojiCatalog
        | Req::EmojiSegment { server: None, .. }
        | Req::DemoAttachments { .. }
        | Req::DemoPhotos { .. }
        | Req::DemoExtras { .. }
        | Req::DemoInvites
        | Req::DemoWelcome
        | Req::DemoOnboarding
        | Req::DemoAnnounce { .. }
        | Req::DemoStickers
        | Req::DemoWebhooks { .. }
        | Req::RestoreBackup { .. }
        | Req::SkipRestore => unreachable!(),
        Req::Commands { server, prefix, group, in_thread } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(prefix.len() <= 64, "that isn't a command");
            match group {
                Some(g) => to_value(c.commands_at(&group_id(&g)?, in_thread, &prefix))?,
                None => to_value(c.commands(&sid(&server), &prefix))?,
            }
        }
        Req::CommandHint { group, text, in_thread } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(text.len() <= 8000, "too long");
            to_value(c.command_hint_at(&group_id(&group)?, in_thread, &text))?
        }
        Req::SetCommandAccess { server, name, roles, channels } => {
            let max = guild_core::manifest::MAX_COMMAND_LIMITS;
            anyhow::ensure!(roles.len() <= max && channels.len() <= max, ClientError::said(|| tr_n!(max = max, "at most {max} roles and {max} channels", in "who may use a bot's command, and where")));
            // Not translated: the app's own mistake.
            anyhow::ensure!(guild_core::manifest::valid_command_name(&name), "that isn't a command");
            rt.block_on(c.set_command_access(&sid(&server), &name, roles.into_iter().map(RoleId).collect(), channels.into_iter().map(ChannelId).collect()))?;
            Value::Null
        }
        Req::RegisterCommands { server, bot, commands } => {
            // Not translated: a bot's own mistake.
            anyhow::ensure!(commands.len() <= guild_core::manifest::MAX_COMMANDS, "too many commands");
            let bot = parse_aci(&bot)?;
            let list = commands
                .into_iter()
                .map(|c| {
                    // Not translated: a bot's own mistake.
                    let kind = guild_core::manifest::CommandKind::parse(&c.kind).ok_or_else(|| anyhow::anyhow!("a command's kind is chat, message or user"))?;
                    Ok(guild_core::manifest::SlashCommand { name: c.name, description: c.description, usage: c.usage, bot: bot.clone(), kind, options: c.options, ..Default::default() })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            rt.block_on(c.register_command_list(&sid(&server), &bot, list))?;
            Value::Null
        }
        // Not translated: the demo's own.
        Req::DemoCommands => {
            let (ada, server) = {
                let d = s.demo.lock().unwrap();
                let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
                (d.bots[0].clone(), d.server.clone())
            };
            use guild_core::manifest::{CommandKind, SlashCommand};
            let list = [
                ("weather", "Tonight's sky, for owl spotting", "<city>", CommandKind::Chat),
                ("roll", "Roll a die", "[sides]", CommandKind::Chat),
                ("hoot", "Ada hoots back", "", CommandKind::Chat),
                ("vote", "Ask a yes-or-no question, with buttons", "<question>", CommandKind::Chat),
                ("report", "Report a problem to the mods", "", CommandKind::Chat),
                ("lunch", "Pick where to get lunch", "", CommandKind::Chat),
                ("moon", "Tonight's moon, just for you", "", CommandKind::Chat),
                ("quote", "Save as a quote", "", CommandKind::Message),
                ("highfive", "High-five", "", CommandKind::User),
            ]
            .map(|(n, d, u, kind)| SlashCommand { name: n.into(), description: d.into(), usage: u.into(), bot: ada.me(), kind, ..Default::default() })
            .to_vec();
            // Typed options for two of them.
            use guild_core::options::{CommandOption, OptionKind};
            let mut list = list;
            for c in list.iter_mut() {
                let o = |name: &str, description: &str, kind, choices: &[&str]| CommandOption {
                    name: name.into(),
                    description: description.into(),
                    kind,
                    choices: choices.iter().map(|c| c.to_string()).collect(),
                    ..Default::default()
                };
                match c.name.as_str() {
                    "weather" => c.options = vec![o("city", "Where to look", OptionKind::String, &[]), o("units", "Degrees in", OptionKind::String, &["celsius", "fahrenheit"])],
                    "roll" => c.options = vec![o("sides", "How many sides", OptionKind::Integer, &["4", "6", "8", "10", "12", "20"])],
                    _ => continue,
                }
                c.usage.clear();
            }
            let names: Vec<String> = list.iter().map(|c| c.name.clone()).collect();
            // Ada works anywhere: people may install her for themselves.
            let chat: Vec<SlashCommand> = list.iter().filter(|c| c.kind == CommandKind::Chat).cloned().collect();
            ada.set_dm_commands(chat)?;
            // And an activity (example.com is reserved: nothing real there).
            ada.set_activities(vec![guild_core::activity::ActivityDef { name: "Sketch Together".into(), url: "https://example.com/sketch".into() }])?;
            rt.block_on(c.register_command_list(&server, &ada.me(), list))?;
            if !s.demo_commands.swap(true, std::sync::atomic::Ordering::SeqCst) {
                // Ada lists herself in the directory, and joins the servers
                // she's added to.
                let mut invites = ada.app_invites();
                let joiner = ada.clone();
                rt.spawn(async move {
                    loop {
                        match invites.recv().await {
                            Ok(i) => {
                                if let Err(e) = joiner.join_by_link(&i.url).await {
                                    eprintln!("demo app: {e}");
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                });
                if let Some(dir) = ada.directories().first().and_then(|d| group_id(&d.group).ok()) {
                    if let Err(e) = rt.block_on(ada.post_app_listing(&dir, "Tonight's sky, lunch votes and the moon.", &names)) {
                        eprintln!("demo app listing: {e}");
                    }
                }
                let mut asked = ada.interactions();
                rt.spawn(async move {
                    loop {
                        let i = match asked.recv().await {
                            Ok(i) => i,
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        };
                        // /report: a form; its answers come back with `modal` set.
                        if i.command == "report" {
                            use guild_core::modal::ModalField;
                            let fields = vec![
                                ModalField {
                                    id: "what".into(),
                                    label: "What happened?".into(),
                                    long: true,
                                    required: true,
                                    placeholder: "Tell the mods what you saw".into(),
                                    max: 1000,
                                },
                                ModalField { id: "where".into(), label: "Where?".into(), placeholder: "#channel or a link".into(), max: 100, ..Default::default() },
                            ];
                            if let Err(e) = ada.open_modal(&i, "Report a problem", fields).await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        if !i.modal.is_empty() {
                            let where_ = i.values.get("where").map(|w| w.trim()).filter(|w| !w.is_empty());
                            let text = format!("Thanks, {}: the mods will look{}.", i.author_name, where_.map(|w| format!(" at {w}")).unwrap_or_default());
                            if let Err(e) = ada.reply_to(&i, &text).await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        // /vote: a question with Yes and No buttons.
                        if i.command == "vote" {
                            let q = if i.args.is_empty() { "Pizza tonight?" } else { i.args.as_str() };
                            let b = |id: &str, label: &str, style: &str| (id.to_string(), label.to_string(), style.to_string());
                            let buttons = vec![b("yes", "Yes", "success"), b("no", "No", "danger")];
                            if let Err(e) = ada.reply_with_buttons(&i, &format!("🗳️ {q} (or reply /vote yes)"), buttons).await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        // /lunch: a select menu (one or two) and a button.
                        if i.command == "lunch" {
                            use guild_core::control::{Button, SelectOption};
                            let o = |v: &str, l: &str, d: &str| SelectOption { value: v.into(), label: l.into(), description: d.into() };
                            let menu = Button {
                                id: "where".into(),
                                label: "Where to?".into(),
                                options: vec![o("tacos", "🌮 Tacos", "Two blocks away"), o("ramen", "🍜 Ramen", "Opens at noon"), o("salad", "🥗 Salad bar", ""), o("pizza", "🍕 Pizza", "By the slice")],
                                min: 1,
                                max: 2,
                                ..Default::default()
                            };
                            let skip = Button { id: "skip".into(), label: "Not today".into(), ..Default::default() };
                            if let Err(e) = ada.reply_with_components(&i, "🍽️ Lunch? Pick one or two (or reply /lunch tacos)", vec![menu, skip]).await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        if !i.invalid.is_empty() {
                            if let Err(e) = ada.reply_privately(&i, &format!("⚠️ {}", i.invalid)).await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        if i.command == "moon" {
                            if let Err(e) = ada.reply_privately(&i, "🌔 Waxing gibbous, 87% lit. Moonrise 3:12 PM, so it'll wash out the faint meteors until it sets.").await {
                                eprintln!("demo commands: {e}");
                            }
                            continue;
                        }
                        let answer = match i.command.as_str() {
                            "" if i.button == "where" => format!("{} picked {}", i.author_name, i.selected.join(" and ")),
                            "" if i.button == "skip" => format!("{} skipped lunch", i.author_name),
                            "" if !i.button.is_empty() => format!("{} voted {}", i.author_name, if i.button == "yes" { "yes ✅" } else { "no ❌" }),
                            "quote" if !i.target_text.is_empty() => format!("📌 Saved: “{}” · {}", i.target_text, i.target_author_name),
                            "highfive" if !i.target_user_name.is_empty() => format!("🙌 High five from {} to {}", i.author_name, i.target_user_name),
                            "weather" => {
                                let city = i.options.get("city").map(String::as_str).unwrap_or("Night Owls HQ");
                                let temp = if i.options.get("units").is_some_and(|u| u == "fahrenheit") { "48°F" } else { "9°C" };
                                format!("🌙 {city}: clear skies tonight, {temp}, light wind. Good for owl spotting, {}.", i.author_name)
                            }
                            "roll" => {
                                let sides = i.options.get("sides").and_then(|n| n.parse::<u64>().ok()).unwrap_or(6);
                                format!("🎲 {} rolled {} (d{sides})", i.author_name, i.sent_at % sides + 1)
                            }
                            _ => "Hoo hoo! 🦉".to_string(),
                        };
                        if let Err(e) = ada.reply_to(&i, &answer).await {
                            eprintln!("demo commands: {e}");
                        }
                    }
                });
            }
            Value::Null
        }
        Req::ExportBackup { path, moving } => {
            let p = std::path::Path::new(&path);
            // Not translated: the app's own mistake.
            anyhow::ensure!(guild_core::files::is_absolute(p) && p.file_name().is_some(), "the backup path must be an absolute file path");
            json!(rt.block_on(async { if moving { c.export_move(p).await } else { c.export_backup(p).await } })?)
        }
        Req::EmojiSegment { text, server: Some(server) } => {
            to_value(guild_core::emoji::segment(&text, c.manifest(&sid(&server)).as_ref()))?
        }
        Req::Me => json!({"aci": c.me().0, "name": c.display_name(&c.me())}),
        Req::Capabilities => to_value(c.capabilities())?,
        Req::Servers => to_value(c.servers())?,
        Req::Channels { server } => {
            let mut v = to_value(c.channels(&server))?;
            // 1:1 chats under Signal carry whom they're with, for the
            // member-style actions (block, safety number) on them.
            if let Some(cats) = v["categories"].as_array_mut() {
                for ch in cats.iter_mut().flat_map(|c| c["channels"].as_array_mut().into_iter().flatten()) {
                    let peer = ch["group"].as_str().and_then(|g| group_id(g).ok()).and_then(|g| guild_core::ids::dm_peer(&g));
                    if let Some(p) = peer {
                        ch["peer"] = json!(p.0);
                    }
                }
            }
            v
        }
        Req::Members { server } => to_value(c.members(&server))?,
        Req::Messages { group, limit, before } => to_value(c.messages(&group_id(&group)?, limit, before))?,
        Req::Typing { group } => to_value(c.typing(&group_id(&group)?))?,
        Req::Emoji { server } => to_value(c.emoji(&server))?,
        Req::Contacts => to_value(rt.block_on(c.contacts()))?,
        Req::Manifest { server } => to_value(c.manifest(&sid(&server)))?,
        Req::ServerOfGroup { group } => to_value(c.server_of_group(&group_id(&group)?).map(|s| s.0))?,
        Req::StickerImage { pack_id, pack_key, sticker_id } => {
            let bytes = rt.block_on(c.sticker_image(&PackRef { pack_id, pack_key }, sticker_id))?;
            Value::String(B64.encode(bytes))
        }
        Req::Attachment { id } => Value::String(B64.encode(rt.block_on(c.attachment(&id))?)),
        Req::ServerSettings { server } => {
            let m = c.manifest(&sid(&server)).ok_or(ClientError::NoServer)?;
            let me = c.me();
            let is_owner = m.owner == me;
            json!({
                "name": m.name,
                "description": m.description,
                "icon_emoji": m.icon_emoji,
                "owner": m.owner.0,
                "is_owner": is_owner,
                "nickname": m.members.get(&me).and_then(|mm| mm.nickname.clone()),
                // The owner outranks every role; null stands for that.
                "top_position": if is_owner { Value::Null } else { json!(m.top_position(&me)) },
                "bans": m.bans.iter().map(|a| json!({"aci": a.0, "name": c.display_name(a)})).collect::<Vec<_>>(),
                "automod_words": m.automod.words,
                "automod_exempt": m.automod.exempt_roles.iter().map(|r| r.0.clone()).collect::<Vec<_>>(),
                "automod_mention_limit": m.automod.mention_limit,
                "automod_alert_channel": m.automod.alert_channel.as_ref().map(|c| c.0.clone()),
                "automod_timeout_secs": m.automod.timeout_secs,
                "automod_responder": m.automod.responder.as_ref().map(|a| a.0.clone()),
                "automod_presets": m.automod.presets,
                "automod_allow": m.automod.allow,
                "automod_spam": m.automod.spam,
                "rules": m.rules,
                "vanity": m.vanity.as_ref().map(|v| v.name.clone()),
                "vanity_host": m.vanity.as_ref().map(|v| json!({"aci": v.host.0, "name": c.display_name(&v.host)})),
                "listing": m.listing.as_ref().map(|l| json!({"description": l.description, "tags": l.tags})),
                "directories": m.directories.iter().map(|d| d.0.clone()).collect::<Vec<_>>(),
            })
        }

        Req::SendText { group, text, reply_to } => {
            let g = group_id(&group)?;
            let r = replied(g, reply_to)?;
            json!(rt.block_on(c.send_text(&g, &text, r.as_ref()))?)
        }
        Req::React { group, author, sent_at, emoji, add } => {
            let target = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            rt.block_on(c.react(&target, emoji, add))?;
            Value::Null
        }
        Req::SuperReact { group, author, sent_at, emoji, add } => {
            let target = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            rt.block_on(c.super_react(&target, emoji, add))?;
            Value::Null
        }
        Req::SendSticker { group, pack_id, pack_key, sticker_id, emoji } => {
            let st = Sticker { pack: PackRef { pack_id, pack_key }, sticker_id, emoji };
            json!(rt.block_on(c.send_sticker(&group_id(&group)?, st))?)
        }
        Req::ChannelSettings { server, channel } => {
            let m = c.manifest(&sid(&server)).ok_or(ClientError::NoServer)?;
            let id = ChannelId(channel);
            let ch = m.channel(&id).ok_or_else(|| no(word!("There's no such channel.")))?;
            json!({
                "name": ch.name,
                "topic": ch.topic,
                "kind": match ch.kind {
                    ChannelKind::Text => "text",
                    ChannelKind::Announcement => "announcement",
                    ChannelKind::Voice => "voice",
                    ChannelKind::Stage => "stage",
                },
                "category": ch.category.as_ref().map(|c| c.0.clone()),
                // Empty: everyone can see it.
                "roles": match &ch.visibility {
                    Visibility::Everyone => vec![],
                    Visibility::Roles(rs) => rs.iter().map(|r| r.0.clone()).collect::<Vec<_>>(),
                },
                "opt_in": ch.opt_in,
                "slowmode": ch.slowmode,
                "forum": ch.forum,
                "tags": ch.tags,
                "media": ch.media,
                "age_restricted": ch.age_restricted,
                "directory": m.directories.contains(&id),
            })
        }
        Req::SendAttachment { group, path, caption, reply_to } => {
            let g = group_id(&group)?;
            check_attachment_path(&path)?;
            let r = replied(g, reply_to)?;
            json!(rt.block_on(c.start_attachment_reply(&g, &path, &caption, r.as_ref()))?)
        }
        Req::CancelSend { group, sent_at } => {
            c.cancel_send(&group_id(&group)?, sent_at)?;
            Value::Null
        }
        Req::RetrySend { group, sent_at } => {
            c.retry_send(&group_id(&group)?, sent_at)?;
            Value::Null
        }
        Req::DiscardSend { group, sent_at } => {
            c.discard_send(&group_id(&group)?, sent_at)?;
            Value::Null
        }
        Req::SendViewOnce { group, path, photos } => {
            let g = group_id(&group)?;
            check_attachment_path(&path)?;
            json!(rt.block_on(c.start_view_once_at(&g, &path, photos))?)
        }
        Req::MoveChannel { server, channel, category, before, index } => {
            let server = sid(&server);
            let m = c.manifest(&server).ok_or(ClientError::NoServer)?;
            let category = category.map(CategoryId);
            // The position among all of that category's channels, hidden
            // ones included.
            let index = match before {
                Some(b) => m
                    .channel_tree()
                    .into_iter()
                    .find(|(k, _)| k.map(|k| &k.id) == category.as_ref())
                    .and_then(|(_, chans)| chans.iter().filter(|c| c.id.0 != channel).position(|c| c.id.0 == b))
                    .ok_or_else(|| no(word!("There's no such channel.")))?,
                None => index.unwrap_or(usize::MAX),
            };
            rt.block_on(c.move_channel(&server, &ChannelId(channel), category, index))?;
            Value::Null
        }
        Req::MoveCategory { server, category, before, index } => {
            let server = sid(&server);
            let m = c.manifest(&server).ok_or(ClientError::NoServer)?;
            let index = match before {
                Some(b) => {
                    let mut cats: Vec<_> = m.categories.iter().filter(|k| k.id.0 != category).collect();
                    cats.sort_by_key(|k| (k.position, k.name.clone()));
                    cats.iter().position(|k| k.id.0 == b).ok_or_else(|| no(word!("There's no such category.")))?
                }
                None => index.unwrap_or(usize::MAX),
            };
            rt.block_on(c.move_category(&server, &CategoryId(category), index))?;
            Value::Null
        }
        Req::AddStickerPack { server, pack_id, pack_key, title } => {
            anyhow::ensure!(pack_id.len() <= 128 && pack_key.len() <= 128, no(word!("That isn't a sticker pack.")));
            let title: String = title.trim().chars().take(100).collect();
            // Not translated: it's the server's own from then on, and everyone's.
            let title = if title.is_empty() { "Stickers".to_string() } else { title };
            rt.block_on(c.add_sticker_pack(&sid(&server), PackRef { pack_id, pack_key }, &title))?;
            Value::Null
        }
        Req::Edit { group, sent_at, text } => {
            rt.block_on(c.edit_message(&group_id(&group)?, sent_at, &text))?;
            Value::Null
        }
        Req::Delete { group, sent_at } => {
            rt.block_on(c.delete_message(&group_id(&group)?, sent_at))?;
            Value::Null
        }
        Req::MarkRead { group } => {
            c.mark_read(&group_id(&group)?);
            Value::Null
        }
        Req::MarkReadReported { group } => {
            rt.block_on(c.mark_read_reported(&group_id(&group)?));
            Value::Null
        }
        Req::TypingStarted { group, started } => {
            rt.block_on(c.typing_started(&group_id(&group)?, started));
            Value::Null
        }

        Req::CreateServer { name, icon } => json!(rt.block_on(c.create_server(&name, icon.as_deref()))?.0),
        Req::ExportTemplate { server } => json!(c.export_template(&sid(&server))?),
        Req::CreateServerFromTemplate { template, name } => {
            anyhow::ensure!(template.len() <= 1 << 20, no(word!("That template is too big.", in "a server's template: a file")));
            json!(rt.block_on(c.create_server_from_template(&template, name.as_deref()))?.0)
        }
        Req::EditServer { server, name, description, icon } => {
            rt.block_on(c.edit_server(&sid(&server), name, description, icon.map(|i| Some(i).filter(|s| !s.is_empty()))))?;
            Value::Null
        }
        Req::CreateChannel { server, name, category, kind, roles, opt_in, forum, tags, media, age_restricted } => {
            let server = sid(&server);
            let id = rt.block_on(c.create_channel_opt_in(
                &server,
                &name,
                category.map(CategoryId),
                channel_kind(&kind),
                visibility(roles),
                opt_in,
            ))?;
            if forum || media || age_restricted {
                let edit = ChannelEdit {
                    forum: (forum || media).then_some(true),
                    media: media.then_some(true),
                    tags: (forum || media).then_some(tags),
                    age_restricted: age_restricted.then_some(true),
                    ..Default::default()
                };
                rt.block_on(c.edit_channel(&server, &id, edit))?;
            }
            json!(id.0)
        }
        Req::EditChannel { server, channel, name, topic, roles, opt_in, kind, category, slowmode, forum, tags, media, age_restricted } => {
            let edit = ChannelEdit {
                name,
                topic,
                visibility: roles.map(visibility),
                opt_in,
                kind: kind.as_deref().map(channel_kind),
                category: category.map(|c| Some(CategoryId(c)).filter(|c| !c.0.is_empty())),
                slowmode,
                forum,
                tags,
                media,
                age_restricted,
                ..Default::default()
            };
            rt.block_on(c.edit_channel(&sid(&server), &ChannelId(channel), edit))?;
            Value::Null
        }
        Req::DeleteChannel { server, channel } => {
            rt.block_on(c.delete_channel(&sid(&server), &ChannelId(channel)))?;
            Value::Null
        }
        Req::SetSpeaker { server, channel, aci, on } => {
            rt.block_on(c.set_speaker(&sid(&server), &ChannelId(channel), &parse_aci(&aci)?, on))?;
            Value::Null
        }
        Req::EndStage { server, channel } => {
            rt.block_on(c.end_stage(&sid(&server), &ChannelId(channel)))?;
            Value::Null
        }
        Req::CreateCategory { server, name } => json!(rt.block_on(c.create_category(&sid(&server), &name))?.0),
        Req::RenameCategory { server, category, name } => {
            rt.block_on(c.rename_category(&sid(&server), &CategoryId(category), &name))?;
            json!(null)
        }
        Req::DeleteCategory { server, category } => {
            rt.block_on(c.delete_category(&sid(&server), &CategoryId(category)))?;
            json!(null)
        }
        Req::CreateRole { server, name, color, permissions: perms, hoist, emoji, mentionable } => {
            let p = permissions(&perms)?;
            let id = rt.block_on(c.create_role(&sid(&server), &name, color, p, hoist))?;
            let emoji = emoji.filter(|e| !e.is_empty());
            if emoji.is_some() || mentionable {
                let edit = RoleEdit { emoji: emoji.map(Some), mentionable: mentionable.then_some(true), ..Default::default() };
                rt.block_on(c.edit_role(&sid(&server), &id, edit))?;
            }
            json!(id.0)
        }
        Req::EditRole { server, role, name, color, emoji, permissions: perms, hoist, position, mentionable } => {
            if name.as_deref().map(|n| n.trim().is_empty()).unwrap_or(false) {
                anyhow::bail!(no(word!("A role needs a name.")));
            }
            let edit = RoleEdit {
                name: name.map(|n| n.trim().to_string()),
                color: color.map(|c| c & 0xFF_FFFF),
                emoji: emoji.map(|e| Some(e.trim().to_string()).filter(|e| !e.is_empty())),
                permissions: perms.as_deref().map(permissions).transpose()?,
                hoist,
                position,
                mentionable,
            };
            rt.block_on(c.edit_role(&sid(&server), &RoleId(role), edit))?;
            Value::Null
        }
        Req::DeleteRole { server, role } => {
            rt.block_on(c.delete_role(&sid(&server), &RoleId(role)))?;
            Value::Null
        }
        Req::SetRole { server, member, role, on } => {
            rt.block_on(c.set_role(&sid(&server), &parse_aci(&member)?, &RoleId(role), on))?;
            Value::Null
        }
        Req::Invite { server, member, sync } => {
            // What to say of it, in core's words.
            json!(rt.block_on(c.invite_told(&sid(&server), &parse_aci(&member)?, sync))?)
        }
        Req::Kick { server, member, reason } => {
            rt.block_on(c.kick_with_reason(&sid(&server), &parse_aci(&member)?, &reason))?;
            Value::Null
        }
        Req::Ban { server, member, reason } => {
            rt.block_on(c.ban_with_reason(&sid(&server), &parse_aci(&member)?, &reason))?;
            Value::Null
        }
        Req::Search { query, scope, limit } => {
            if query.len() > 1024 {
                anyhow::bail!(no(word!("Search for something shorter.")));
            }
            to_value(rt.block_on(c.search(&query, scope.as_deref().filter(|s| !s.is_empty()), limit.clamp(1, 200))))?
        }
        Req::SendPoll { group, question, options, allow_multiple } => {
            json!(rt.block_on(c.send_poll(&group_id(&group)?, &question, &options, allow_multiple))?)
        }
        Req::Vote { group, author, sent_at, options } => {
            let target = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            rt.block_on(c.vote(&target, &options))?;
            Value::Null
        }
        Req::EndPoll { group, sent_at } => {
            rt.block_on(c.end_poll(&group_id(&group)?, sent_at))?;
            Value::Null
        }
        Req::Pin { group, author, sent_at, pinned } => {
            let target = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            rt.block_on(c.pin(&target, pinned))?;
            Value::Null
        }
        Req::Pinned { group } => to_value(c.pinned(&group_id(&group)?))?,
        Req::CanDelete { group, author, sent_at } => {
            json!(c.can_delete(&MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at }))
        }
        Req::DeleteForEveryone { group, author, sent_at } => {
            let target = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            rt.block_on(c.delete_for_everyone(&target))?;
            Value::Null
        }
        Req::OpenDm { member } => json!(c.open_dm(&parse_aci(&member)?)?.to_base64()),
        Req::AnswerRequest { group, answer } => {
            let answer = match answer.as_str() {
                "accept" => RequestAnswer::Accept,
                "block" => RequestAnswer::Block,
                "delete" => RequestAnswer::Delete,
                "block_and_delete" => RequestAnswer::BlockAndDelete,
                // Not translated: the app's own mistake.
                other => anyhow::bail!("unknown answer {other:?}: accept, block, delete or block_and_delete"),
            };
            rt.block_on(c.answer_request(&group_id(&group)?, answer))?;
            Value::Null
        }
        Req::SetBlocked { member, blocked } => {
            rt.block_on(c.set_blocked(&parse_aci(&member)?, blocked))?;
            Value::Null
        }
        Req::Blocked => {
            Value::Array(c.blocked().into_iter().map(|a| json!({"aci": a.0.to_string(), "name": c.display_name(&a)})).collect())
        }
        Req::DeleteChat { group } => {
            c.delete_chat(&group_id(&group)?);
            Value::Null
        }
        Req::SetDmTimer { group, seconds } => {
            rt.block_on(c.set_dm_timer(&group_id(&group)?, seconds.filter(|s| *s > 0)))?;
            Value::Null
        }
        Req::NotifySetting { target } => {
            let n = c.notify_setting(&target);
            let forever = n.muted_until.is_some_and(|u| u > i64::MAX as u64);
            let now = guild_core::ids::now_ms();
            json!({
                "level": n.level,
                "muted_until": n.muted_until.filter(|_| !forever),
                "forever": forever,
                "muted": n.muted_until.is_some_and(|u| u > now),
            })
        }
        Req::SetNotify { target, level, muted_until, forever } => {
            if target.is_empty() {
                // Not translated: the app's own mistake.
                anyhow::bail!("target must be a server id or a group");
            }
            let muted_until = if forever { Some(u64::MAX) } else { muted_until.map(|u| u.min(i64::MAX as u64)) };
            c.set_notify(&target, NotifySetting { level, muted_until });
            Value::Null
        }
        Req::SetMemberNickname { server, member, nickname } => {
            let nickname = nickname.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            rt.block_on(c.set_member_nickname(&sid(&server), &parse_aci(&member)?, nickname))?;
            Value::Null
        }
        Req::SendVoice { group, path, reply_to, server, thread } => {
            let g = group_id(&group)?;
            check_attachment_path(&path)?;
            let r = replied(g, reply_to)?;
            json!(match (server, thread) {
                (Some(server), Some(id)) => rt.block_on(c.start_recorded_voice_in_thread(&sid(&server), &id, &path, r.as_ref()))?,
                _ => rt.block_on(c.start_recorded_voice(&g, &path, r.as_ref()))?,
            })
        }
        Req::TimeoutMember { server, member, until, reason } => {
            let until = until.filter(|u| *u > guild_core::ids::now_ms());
            rt.block_on(c.timeout_with_reason(&sid(&server), &parse_aci(&member)?, until, &reason))?;
            Value::Null
        }
        Req::Events { server } => to_value(c.events(&server))?,
        Req::AuditLog { server } => to_value(c.audit_log(&server))?,
        Req::Profile { member } => to_value(rt.block_on(c.profile(&parse_aci(&member)?)))?,
        Req::Avatar { member } => match rt.block_on(c.avatar(&parse_aci(&member)?)) {
            Some(b) => json!(base64::engine::general_purpose::STANDARD.encode(b.as_slice())),
            None => Value::Null,
        },
        Req::SetSharePresence { share } => {
            rt.block_on(c.set_share_presence(share));
            Value::Null
        }
        Req::SetPresence { state } => {
            // Not translated: the app's own mistake.
            let state = guild_core::presence::PresenceState::parse(&state).ok_or_else(|| anyhow::anyhow!("presence is online, idle, dnd or offline"))?;
            rt.block_on(c.set_presence(state));
            Value::Null
        }
        Req::SetCustomStatus { text, emoji, until } => {
            rt.block_on(c.set_custom_status(text, emoji, until));
            Value::Null
        }
        // As both apps show it (guild_core::presence::MyPresenceView).
        Req::MyPresence => to_value(c.my_presence_view())?,
        Req::LetGoOfMemory => {
            c.let_go_of_memory();
            Value::Null
        }
        Req::GoOffline => {
            rt.block_on(c.go_offline());
            Value::Null
        }
        Req::SetAutomod { server, words, exempt_roles } => {
            let exempt = exempt_roles.into_iter().map(RoleId).collect();
            rt.block_on(c.set_automod(&sid(&server), words, exempt))?;
            Value::Null
        }
        Req::SetAutomodFilters { server, presets, allow, spam } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(presets.len() <= 32, "too many");
            anyhow::ensure!(allow.len() <= 1000, no(word!("AutoMod can allow 1000 words at most.")));
            rt.block_on(c.set_automod_filters(&sid(&server), presets.into_iter().collect(), allow, spam))?;
            Value::Null
        }
        Req::Modals => to_value(c.modals())?,
        Req::Gifs => to_value(c.gifs())?,
        Req::GifFile { id } => json!(B64.encode(c.gif_file(&id)?)),
        Req::SaveGif { group, author, sent_at, index } => {
            let r = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            to_value(rt.block_on(c.save_gif(&r, index))?)?
        }
        Req::RemoveGif { id } => {
            c.remove_gif(&id)?;
            Value::Null
        }
        Req::SendGif { group, id, reply_to, server, thread } => {
            let g = group_id(&group)?;
            let r = replied(g, reply_to)?;
            json!(match (server, thread) {
                (Some(server), Some(t)) => rt.block_on(c.start_gif_in_thread(&sid(&server), &t, &id, r.as_ref()))?,
                _ => rt.block_on(c.start_gif_reply(&g, &id, r.as_ref()))?,
            })
        }
        Req::SetVanity { server, name } => {
            anyhow::ensure!(name.as_ref().map_or(true, |n| n.len() <= 64), no(word!("That's too long for a Signal username.")));
            rt.block_on(c.set_vanity(&sid(&server), name.as_deref()))?;
            Value::Null
        }
        Req::ResolveVanity { name } => {
            anyhow::ensure!(name.len() <= 300, no(word!("That isn't a server's name (they look like nightowls.01).")));
            json!(rt.block_on(c.resolve_vanity(&name))?)
        }
        Req::SetListing { server, description, tags } => {
            if let Some(d) = &description {
                anyhow::ensure!(d.trim().chars().count() <= guild_core::manifest::MAX_LISTING && tags.len() <= guild_core::manifest::MAX_LISTING_TAGS, no(word!("A server's listing needs a description of up to 300 characters, and has 5 tags at most.")));
                anyhow::ensure!(tags.iter().all(|t| t.len() <= 40), no(word!("Keep tags short.", in "the tags of a server's listing")));
            }
            rt.block_on(c.set_listing(&sid(&server), description.as_deref().map(|d| (d, tags.as_slice()))))?;
            Value::Null
        }
        Req::SetDirectory { server, channel, on } => {
            rt.block_on(c.set_directory(&sid(&server), &ChannelId(channel), on))?;
            Value::Null
        }
        Req::Directories => to_value(c.directories())?,
        Req::PostListing { server, group } => json!(rt.block_on(c.post_listing(&sid(&server), &group_id(&group)?))?),
        Req::GifSearchOn => json!(c.gif_search_on()),
        Req::SetGifSearchKey { key } => {
            anyhow::ensure!(key.as_ref().map_or(true, |k| k.len() <= 200), no(word!("That doesn't look like a GIPHY API key.")));
            c.set_gif_search_key(key.as_deref())?;
            json!(c.gif_search_on())
        }
        Req::SearchGifs { query, offset } => {
            anyhow::ensure!(query.chars().count() <= 100, no(word!("Search for something shorter.")));
            anyhow::ensure!(offset <= 5000, no(word!("That's as far as GIF search goes.")));
            to_value(rt.block_on(c.search_gifs(&query, offset))?)?
        }
        Req::GifBytes { url } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(url.len() <= 2048, "not a GIPHY address");
            Value::String(B64.encode(rt.block_on(c.gif_bytes(&url))?))
        }
        Req::SendFoundGif { group, gif, reply_to, server, thread } => {
            let g = group_id(&group)?;
            let r = replied(g, reply_to)?;
            json!(match (server, thread) {
                (Some(server), Some(t)) => rt.block_on(c.start_found_gif_in_thread(&sid(&server), &t, &gif, r.as_ref()))?,
                _ => rt.block_on(c.start_found_gif_reply(&g, &gif, r.as_ref()))?,
            })
        }
        Req::SaveFoundGif { gif } => to_value(rt.block_on(c.save_found_gif(&gif))?)?,
        Req::Discover { query } => {
            anyhow::ensure!(query.len() <= 200, no(word!("Search for something shorter.")));
            to_value(c.discover(&query))?
        }
        Req::AppDirectory { query } => {
            anyhow::ensure!(query.len() <= 200, no(word!("Search for something shorter.")));
            to_value(c.app_directory(&query))?
        }
        Req::AddApp { server, bot } => {
            rt.block_on(c.add_app(&sid(&server), &parse_aci(&bot)?))?;
            Value::Null
        }
        Req::InstalledApps => to_value(c.installed_apps())?,
        Req::ActivitiesHere { group } => to_value(c.activities_here(&group_id(&group)?))?,
        Req::StartActivity { group, bot, name } => Value::String(rt.block_on(c.start_activity(&group_id(&group)?, &parse_aci(&bot)?, &name))?),
        Req::RunningActivities { group } => to_value(c.running_activities(&group_id(&group)?))?,
        Req::InstallApp { bot } => {
            c.install_app(&parse_aci(&bot)?)?;
            Value::Null
        }
        Req::UninstallApp { bot } => {
            c.uninstall_app(&parse_aci(&bot)?)?;
            Value::Null
        }
        Req::SubmitModal { id, values } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(id.len() <= 100, "no such form");
            // Not translated: the app's own mistake.
            anyhow::ensure!(values.as_ref().map_or(true, |v| v.len() <= 10 && v.values().all(|t| t.len() <= 16_000)), "too long");
            rt.block_on(c.submit_modal(&id, values))?;
            Value::Null
        }
        Req::PressButton { group, author, sent_at, id, values } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(id.len() <= 100 && values.len() <= guild_core::control::MAX_OPTIONS, "no such button");
            rt.block_on(c.pick(&group_id(&group)?, &parse_aci(&author)?, sent_at, &id, values))?;
            Value::Null
        }
        Req::UseOnMessage { group, target, command } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(guild_core::manifest::valid_command_name(&command), "that isn't a command");
            let r = MessageRef { group: group_id(&group)?, author: parse_aci(&target.author)?, sent_at: target.sent_at };
            json!(rt.block_on(c.use_on_message(&r, &command))?)
        }
        Req::DismissEphemeral { group, author, sent_at } => {
            c.dismiss_ephemeral(&group_id(&group)?, &parse_aci(&author)?, sent_at);
            Value::Null
        }
        Req::SetAutomodActions { server, mention_limit, alert_channel, timeout_secs, responder } => {
            let responder = responder.map(|a| parse_aci(&a)).transpose()?;
            rt.block_on(c.set_automod_actions(&sid(&server), mention_limit, alert_channel.map(ChannelId), timeout_secs, responder))?;
            Value::Null
        }
        Req::SetRules { server, rules } => {
            rt.block_on(c.set_rules(&sid(&server), rules))?;
            Value::Null
        }
        Req::AgreeToRules { server } => {
            rt.block_on(c.agree_to_rules(&sid(&server)))?;
            Value::Null
        }
        Req::ChannelOverrides { server, channel } => to_value(c.channel_overrides(&sid(&server), &ChannelId(channel)))?,
        Req::SetChannelOverride { server, channel, target_kind, target_id, allow, deny } => {
            let target = match target_kind.as_str() {
                "everyone" => OverrideTarget::Everyone,
                "role" if !target_id.is_empty() => OverrideTarget::Role(RoleId(target_id)),
                "member" => OverrideTarget::Member(parse_aci(&target_id)?),
                // Not translated: the app's own mistake.
                _ => anyhow::bail!("an override is for everyone, a role or a member"),
            };
            rt.block_on(c.set_channel_override(&sid(&server), &ChannelId(channel), target, permissions(&allow)?, permissions(&deny)?))?;
            Value::Null
        }
        Req::SetInvites { server, mode } => {
            let mode = match mode.as_str() {
                "off" => InviteMode::Off,
                "approval" => InviteMode::Approval,
                "open" => InviteMode::Open,
                // Not translated: the app's own mistake.
                _ => anyhow::bail!("invite mode is off, approval or open"),
            };
            rt.block_on(c.set_invites(&sid(&server), mode))?;
            Value::Null
        }
        Req::CreateInviteCode { server, expires_at, max_uses } => json!(rt.block_on(c.create_invite_code(&sid(&server), expires_at, max_uses))?),
        Req::DeleteInviteCode { server, code } => {
            rt.block_on(c.delete_invite_code(&sid(&server), &code))?;
            Value::Null
        }
        Req::SetInviteLimits { server, expires_at, max_uses } => {
            rt.block_on(c.set_invite_limits(&sid(&server), expires_at, max_uses))?;
            Value::Null
        }
        Req::ResetInviteLink { server } => {
            rt.block_on(c.reset_invite_link(&sid(&server)))?;
            Value::Null
        }
        Req::JoinRequests { server } => to_value(c.join_requests(&server))?,
        Req::ApproveJoin { server, member, sync } => {
            rt.block_on(c.approve_join(&sid(&server), &parse_aci(&member)?, sync))?;
            Value::Null
        }
        Req::DenyJoin { server, member } => {
            rt.block_on(c.deny_join(&sid(&server), &parse_aci(&member)?))?;
            Value::Null
        }
        // The backend's own preview: core's names the server but drops the
        // description that says it's a server's link.
        Req::PreviewInvite { url } => invite_json(rt.block_on(c.preview_invite(&invite_url(&url)?))?),
        Req::JoinByLink { url } => invite_json(rt.block_on(c.join_by_link(&invite_url(&url)?))?),
        Req::CreateThread { group, author, sent_at, name } => {
            let root = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            json!(rt.block_on(c.create_thread(&root, &name))?)
        }
        Req::Threads { group } => to_value(c.threads(&group_id(&group)?))?,
        Req::CreatePost { group, title, body, tags } => json!(rt.block_on(c.create_post(&group_id(&group)?, &title, &body, &tags))?),
        Req::SetThreadTags { server, id, tags } => {
            rt.block_on(c.set_thread_tags(&sid(&server), &id, &tags))?;
            Value::Null
        }
        Req::CreateMediaPost { group, title, body, tags, path } => {
            let g = group_id(&group)?;
            check_attachment_path(&path)?;
            json!(rt.block_on(c.create_media_post(&g, &title, &body, &tags, &path))?)
        }
        Req::ConfirmAge => {
            c.confirm_age();
            Value::Null
        }
        // A chat core can't place (a DM's) has none, as on the desktop.
        Req::FollowTargets { group } => Value::Array(
            group_id(&group)
                .map(|g| c.follow_targets(&g))
                .unwrap_or_default()
                .into_iter()
                .map(|(server, channel, label)| json!({"server": server.0, "channel": channel.0, "label": label}))
                .collect(),
        ),
        Req::FollowInto { group, server, channel } => {
            json!(rt.block_on(c.follow_into(&group_id(&group)?, &sid(&server), &ChannelId(channel)))?)
        }
        Req::RemoveChannelFollow { server, id } => {
            rt.block_on(c.unfollow(&sid(&server), &id))?;
            Value::Null
        }
        Req::ChannelFollows { server } => to_value(c.channel_follows(&sid(&server)))?,
        Req::Above { group } => to_value(c.above(&group_id(&group)?).top())?,
        Req::ReachedTop { group } => to_value(c.reached_top(&group_id(&group)?).top())?,
        Req::FindByUsername { username } => {
            // A username, or a signal.me username link.
            // Not translated: the app asks find_person, which says it itself.
            anyhow::ensure!(username.len() <= 256, "that isn't a Signal username");
            json!(rt.block_on(c.find_by_username(&username))?.map(|a| a.0))
        }
        Req::Webhooks { server } => to_value(c.webhooks(&sid(&server)))?,
        Req::WebhookHosts { server } => to_value(c.webhook_hosts(&sid(&server)))?,
        Req::CreateWebhook { server, channel, name, host } => {
            let host = parse_aci(&host)?;
            let base = c.webhook_hosts(&sid(&server)).into_iter().find(|h| h.aci == host.0).map(|h| h.base_url);
            let (id, token) = rt.block_on(c.create_webhook(&sid(&server), &ChannelId(channel), &name, &host))?;
            let url = base.map(|b| format!("{}/api/webhooks/{id}/{token}", b.trim_end_matches('/')));
            json!({"id": id, "token": token, "url": url})
        }
        Req::DeleteWebhook { server, id } => {
            rt.block_on(c.delete_webhook(&sid(&server), &id))?;
            Value::Null
        }
        Req::Onboarding { server } => to_value(c.onboarding(&sid(&server)))?,
        Req::AnswerOnboarding { server, answers } => {
            // Not translated: the app's own mistake.
            anyhow::ensure!(answers.len() <= 64 && answers.values().all(|v| v.len() <= 64), "too many answers");
            rt.block_on(c.answer_onboarding(&sid(&server), answers))?;
            Value::Null
        }
        Req::OnboardingSettings { server } => {
            anyhow::ensure!(c.manifest(&sid(&server)).is_some(), ClientError::NoServer);
            // The questions as set_onboarding takes them, from the view.
            let questions: Vec<OnboardingQuestion> = c
                .onboarding(&sid(&server))
                .questions
                .into_iter()
                .map(|q| OnboardingQuestion {
                    id: q.id,
                    title: q.title,
                    multiple: q.multiple,
                    required: q.required,
                    options: q
                        .options
                        .into_iter()
                        .map(|o| guild_core::manifest::OnboardingOption {
                            id: o.id,
                            label: o.label,
                            description: o.description,
                            emoji: o.emoji,
                            roles: o.role_ids.into_iter().map(RoleId).collect(),
                            channels: o.channel_ids.into_iter().map(ChannelId).collect(),
                        })
                        .collect(),
                })
                .collect();
            let tree = c.channels(&server);
            json!({
                "questions": questions,
                "max_questions": guild_core::manifest::ONBOARDING_MAX_QUESTIONS,
                "max_options": guild_core::manifest::ONBOARDING_MAX_OPTIONS,
                // Only roles that give nothing beyond @everyone's but
                // sending and reacting may be handed out by answers.
                "roles": c.members(&server).roles.into_iter().filter(|r| r.self_assignable).map(|r| json!({
                    "id": r.id, "name": r.name, "color": r.color, "emoji": r.emoji,
                })).collect::<Vec<_>>(),
                "channels": tree.categories.iter().flat_map(|k| &k.channels).map(|ch| json!({
                    "id": ch.id, "name": ch.name, "opt_in": ch.opt_in,
                })).collect::<Vec<_>>(),
            })
        }
        Req::SetOnboarding { server, questions } => {
            anyhow::ensure!(questions.len() <= guild_core::manifest::ONBOARDING_MAX_QUESTIONS, no(word!("Onboarding can ask 15 questions at most.")));
            rt.block_on(c.set_onboarding(&sid(&server), questions))?;
            Value::Null
        }
        Req::ThreadMessages { server, id } => to_value(c.thread_messages(&sid(&server), &id))?,
        Req::SendInThread { server, id, text, group, reply_to } => {
            let r = match (group, reply_to) {
                (Some(g), Some(r)) => Some(MessageRef { group: group_id(&g)?, author: parse_aci(&r.author)?, sent_at: r.sent_at }),
                _ => None,
            };
            json!(rt.block_on(c.send_in_thread(&sid(&server), &id, &text, r.as_ref()))?)
        }
        Req::EditThread { server, id, name, archived } => {
            rt.block_on(c.edit_thread(&sid(&server), &id, name, archived))?;
            Value::Null
        }
        Req::DeleteThread { server, id } => {
            rt.block_on(c.delete_thread(&sid(&server), &id))?;
            Value::Null
        }
        Req::SafetyNumber { member } => json!(rt.block_on(c.safety_number(&parse_aci(&member)?))?),
        Req::AckSafety { member } => {
            c.ack_safety(&parse_aci(&member)?);
            Value::Null
        }
        Req::CreateEvent { server, name, description, start, end, channel, location } => {
            let spec = event_spec(name, description, start, end, channel, location);
            json!(rt.block_on(c.create_event(&sid(&server), spec))?)
        }
        Req::EditEvent { server, id, name, description, start, end, channel, location } => {
            let spec = event_spec(name, description, start, end, channel, location);
            rt.block_on(c.edit_event(&sid(&server), &id, spec))?;
            Value::Null
        }
        Req::CancelEvent { server, id, delete } => {
            rt.block_on(c.cancel_event(&sid(&server), &id, delete))?;
            Value::Null
        }
        Req::SetInterested { server, id, interested } => {
            rt.block_on(c.set_interested(&sid(&server), &id, interested))?;
            Value::Null
        }
        Req::StickerPack { pack_id, pack_key } => to_value(rt.block_on(c.sticker_pack(&PackRef { pack_id, pack_key }))?)?,
        Req::InstalledStickerPacks => to_value(rt.block_on(c.installed_sticker_packs()))?,
        Req::InstallStickerPack { pack_id, pack_key, install } => {
            rt.block_on(c.install_sticker_pack(&PackRef { pack_id, pack_key }, install))?;
            Value::Null
        }
        Req::Unban { server, member } => {
            rt.block_on(c.unban(&sid(&server), &parse_aci(&member)?))?;
            Value::Null
        }
        Req::SetNickname { server, nickname } => {
            rt.block_on(c.set_nickname(&sid(&server), nickname))?;
            Value::Null
        }
        Req::FollowChannel { server, channel, follow } => {
            rt.block_on(c.follow_channel(&sid(&server), &ChannelId(channel), follow))?;
            Value::Null
        }
        Req::LeaveServer { server } => {
            rt.block_on(c.leave_server(&sid(&server)))?;
            Value::Null
        }
        Req::TransferOwnership { server, member } => {
            rt.block_on(c.transfer_ownership(&sid(&server), &parse_aci(&member)?))?;
            Value::Null
        }
        Req::AnimatedEmoji { server } => json!(c.animated_emoji(&sid(&server))),
        Req::GuestEmoji { server } => to_value(c.guest_emoji(&sid(&server)))?,
        Req::UploadEmoji { server, emoji } => {
            let mut list = vec![];
            for e in emoji {
                list.push(NewEmoji { name: e.name, image: B64.decode(e.image.trim())?, fallback: e.fallback });
            }
            to_value(rt.block_on(c.upload_emoji(&sid(&server), list))?)?
        }
        Req::RemoveEmoji { server, name } => {
            rt.block_on(c.remove_emoji(&sid(&server), &name))?;
            Value::Null
        }
        Req::RequestSync { server } => {
            rt.block_on(c.request_sync(&sid(&server)))?;
            Value::Null
        }
        Req::Reconcile { server } => {
            let plan = rt.block_on(c.reconcile(&sid(&server)))?;
            json!({"ops": plan.ops.len(), "blocked": plan.blocked.iter().map(|(g, why)| json!({"group": g.to_base64(), "why": why})).collect::<Vec<_>>()})
        }
        Req::RetryUnfinished => {
            c.retry_unfinished();
            Value::Null
        }
        Req::RetryRemovals { server } => {
            c.retry_removals(&sid(&server));
            Value::Null
        }
        Req::PendingPlan { server } => match c.pending_plan(&sid(&server)) {
            Some(plan) => json!({
                "ops": plan.ops.len(),
                "blocked": plan.blocked.iter().map(|(g, why)| json!({"group": g.to_base64(), "why": why})).collect::<Vec<_>>(),
                "strangers": plan.strangers.iter().map(|(g, a)| json!({"group": g.to_base64(), "aci": a.0})).collect::<Vec<_>>(),
            }),
            None => Value::Null,
        },
    })
}

// Not translated: the demo's own.
fn demo_attachments(s: &Arc<Session>, dir: &str) -> anyhow::Result<Value> {
    let (ada, grace, general) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots to post attachments"))?;
        let m = d.you.manifest(&d.server).ok_or_else(|| anyhow::anyhow!("demo server is gone"))?;
        let general = m.channels.iter().find(|c| c.name == "general").ok_or_else(|| anyhow::anyhow!("no #general"))?.group.id;
        (d.bots[0].clone(), d.bots[1].clone(), general)
    };
    let dir = std::path::Path::new(dir);
    if !guild_core::files::is_absolute(dir) || !guild_core::files::is_dir(dir) {
        anyhow::bail!("dir must be an existing absolute directory");
    }
    if s.demo_attachments.swap(true, Ordering::SeqCst) {
        return Ok(Value::Null);
    }
    let png = dir.join("owl-cam.png");
    let log = dir.join("build-2am.log");
    let r = (|| -> anyhow::Result<()> {
        std::fs::write(&png, guild_core::png::draw_emoji(384, 0x8E6E53, guild_core::png::Face::Eyes))?;
        let mut text = String::from("2am build\n");
        for i in 1..=40 {
            text.push_str(&format!("[{i:02}/40] compiling crate {i}... ok\n"));
        }
        text.push_str("finished: 0 warnings, 0 errors\n");
        std::fs::write(&log, text)?;
        s.rt.block_on(grace.send_attachment(&general, &png.to_string_lossy(), "the owl cam caught this at 2am"))?;
        s.rt.block_on(ada.send_attachment(&general, &log.to_string_lossy(), "full log from last night"))?;
        // A view-once photo to open, once (see DESIGN.md, View-once media).
        let once = dir.join("night-sky.png");
        std::fs::write(&once, guild_core::png::draw_emoji(384, 0x2B3A67, guild_core::png::Face::Star))?;
        s.rt.block_on(grace.send_view_once(&general, &once.to_string_lossy()))?;
        // The app puts a recorded clip here first (we can't encode AAC).
        let hoot = dir.join("owl-hoot.m4a");
        if guild_core::files::is_file(&hoot) {
            s.rt.block_on(grace.send_voice(&general, &hoot.to_string_lossy()))?;
        }
        Ok(())
    })();
    if r.is_err() {
        s.demo_attachments.store(false, Ordering::SeqCst);
    }
    r.map(|_| Value::Null)
}

fn event_spec(
    name: String,
    description: String,
    start: u64,
    end: Option<u64>,
    channel: Option<String>,
    location: Option<String>,
) -> guild_core::client::EventSpec {
    guild_core::client::EventSpec {
        name,
        description,
        start,
        end,
        channel: channel.filter(|c| !c.is_empty()).map(ChannelId),
        location: location.map(|l| l.trim().to_string()).filter(|l| !l.is_empty()),
    }
}

/// Wait (up to two seconds) for a bot to see something.
/// What an invite link shows before joining (not the group's keys).
/// Core's preview (`Client::preview_invite`/`join_by_link`) has already
/// turned a server's control-group link into the server's name.
fn invite_json(p: guild_core::InvitePreview) -> Value {
    json!({
        // The group's id (never its master key): the app's updater hides
        // the update group it joins by link.
        "group": p.group.id,
        "title": p.title,
        "description": p.description,
        "server": p.server,
        "member_count": p.member_count,
        "approval": p.approval,
        "requested": p.requested,
        "joined": p.joined,
    })
}

/// A pasted invite link, trimmed; only Signal group links.
fn invite_url(url: &str) -> anyhow::Result<String> {
    let url = url.trim();
    anyhow::ensure!(url.len() <= 2048, no(word!("That link is too long.")));
    anyhow::ensure!(url.starts_with("https://") && !url.contains(char::is_whitespace), no(word!("That isn't an invite link. Paste one that begins with “https://”.")));
    Ok(url.to_string())
}

/// Hedy (new to the demo) asks to join through our link, and Grace makes
/// a server of her own whose link we can preview and join.
// Not translated: the demo's own.
fn demo_invites(s: &Arc<Session>) -> anyhow::Result<Value> {
    let (you, grace, net, server) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
        (d.you.clone(), d.bots[1].clone(), d.network.clone(), d.server.clone())
    };
    let link = you.channels(&server.0).invite_link.ok_or_else(|| anyhow::anyhow!("turn the invite link on first"))?;
    let hedy = net.account("Hedy");
    net.set_profile(&hedy, Some("new here, mostly lurking"), Some("👋"), Some(guild_core::png::draw_emoji(160, 0x1ABC9C, guild_core::png::Face::Smile)));
    let asked = s.rt.block_on(guild_core::backend::Backend::join_by_link(&hedy, &link))?;
    let theirs = s.rt.block_on(async {
        let sid = grace.create_server("Owl Watchers", Some("🦉")).await?;
        grace.set_invites(&sid, InviteMode::Approval).await?;
        // Some history for whoever joins later.
        if let Some(first) = grace.manifest(&sid).and_then(|m| m.channels.iter().next().map(|c| c.group.id)) {
            for text in ["first sighting logged: barn owl, north field, 01:40", "camera 2 is back up", "two tawnies on the fence 🦉🦉"] {
                grace.send_text(&first, text, None).await?;
            }
        }
        anyhow::Ok(sid)
    })?;
    settle(|| grace.channels(&theirs.0).invite_link.is_some());
    Ok(json!({"requested": asked.requested, "link": grace.channels(&theirs.0).invite_link}))
}

// Not translated: the demo's own.
fn demo_welcome(s: &Arc<Session>) -> anyhow::Result<Value> {
    let (you, grace) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
        (d.you.clone(), d.bots[1].clone())
    };
    let sid = grace.servers().into_iter().find(|v| v.name == "Owl Watchers").map(|v| ServerId(v.id)).ok_or_else(|| anyhow::anyhow!("no Owl Watchers yet"))?;
    let me = you.me();
    let asked = || grace.join_requests(&sid.0).iter().any(|r| r.aci == me.0);
    settle(asked);
    anyhow::ensure!(asked(), "ask to join Owl Watchers first");
    s.rt.block_on(grace.approve_join(&sid, &me, true))?;
    settle(|| you.servers().iter().any(|v| v.id == sid.0));
    let first = grace.manifest(&sid).and_then(|m| m.channels.iter().next().map(|c| c.group.id));
    // Once the shared history is in, a fresh message.
    if let Some(g) = first {
        settle(|| you.messages(&g, 10, None).iter().any(|m| m.imported));
        s.rt.block_on(grace.send_text(&g, "welcome in! owl log is pinned in here somewhere", None))?;
    }
    Ok(json!(sid.0))
}

/// After linking: restore a backup into the fresh data folder (when
/// given), then start the client there. A failed restore (wrong key,
/// another account's backup) leaves the choice open.
/// Linus's username link in the demo (as Signal's share sheet gives it).
const DEMO_LINUS_LINK: &str = "https://signal.me/#eu/LinusOwlNightLinusOwlNightLinusOwlNightLinusOwlNightLinusOwlNigh";

fn restore_and_start(s: &Arc<Session>, backup: Option<(&String, &String)>) -> anyhow::Result<Value> {
    let mut pending = s.pending.lock().unwrap();
    let p = pending.as_ref().ok_or_else(|| no(word!("A backup can only be restored right after linking.")))?;
    if let Some((path, key)) = backup {
        let f = std::path::Path::new(path);
        anyhow::ensure!(guild_core::files::is_absolute(f), no(word!("Pick the backup file.")));
        anyhow::ensure!(guild_core::files::is_file(f), no(word!("That copy is gone: pick the file again.", in "a backup's file")));
        std::fs::create_dir_all(&p.data_dir)?;
        Client::restore_backup(std::path::Path::new(path), key, &p.data_dir, &p.backend.me(), &p.vault)
            .map_err(|e| anyhow::anyhow!(guild_core::backup::not_restored(&e)))?;
    }
    // Before anything of this account is taken in.
    guild_core::linking::restore::answered(&p.data_dir)?;
    let p = pending.take().expect("checked above");
    drop(pending);
    let client = s.rt.block_on(Client::start(p.backend, guild_core::ClientOptions { data_dir: Some(p.data_dir), vault: p.vault, ..Default::default() }));
    s.attach(client);
    Ok(Value::Null)
}

/// Grace's server asks newcomers what brings them (required, and it gives
/// a role and an opt-in channel) and when they're out (optional).
// Not translated: the demo's own.
fn demo_onboarding(s: &Arc<Session>) -> anyhow::Result<Value> {
    use guild_core::manifest::OnboardingOption;
    let grace = {
        let d = s.demo.lock().unwrap();
        d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?.bots[1].clone()
    };
    let sid = grace.servers().into_iter().find(|v| v.name == "Owl Watchers").map(|v| ServerId(v.id)).ok_or_else(|| anyhow::anyhow!("no Owl Watchers yet"))?;
    let m = grace.manifest(&sid).ok_or_else(|| anyhow::anyhow!("no Owl Watchers yet"))?;
    if !m.onboarding.is_empty() {
        return Ok(json!(sid.0));
    }
    let rt = &s.rt;
    let spotter = rt.block_on(grace.create_role(&sid, "Owl Spotter", 0xC27C0E, guild_core::Permissions::NONE, true))?;
    rt.block_on(grace.edit_role(&sid, &spotter, RoleEdit { emoji: Some(Some("🦉".into())), ..Default::default() }))?;
    let photos = rt.block_on(grace.create_channel_opt_in(&sid, "owl-photos", None, ChannelKind::Text, Visibility::Everyone, true))?;
    let opt = |id: &str, label: &str, emoji: &str, description: &str| OnboardingOption {
        id: id.into(),
        label: label.into(),
        emoji: Some(emoji.into()),
        description: description.into(),
        ..Default::default()
    };
    let questions = vec![
        OnboardingQuestion {
            id: "why".into(),
            title: "What brings you to Owl Watchers?".into(),
            multiple: true,
            required: true,
            options: vec![
                OnboardingOption { roles: vec![spotter.clone()], ..opt("spot", "Spotting owls", "🔭", "Log sightings with the other spotters") },
                OnboardingOption { channels: vec![photos.clone()], ..opt("photos", "Owl photos", "📷", "Share and see the night's best shots") },
                opt("curious", "Just curious", "👀", "Lurk for a while, no pressure"),
            ],
        },
        OnboardingQuestion {
            id: "when".into(),
            title: "When are you usually out?".into(),
            multiple: false,
            required: false,
            options: vec![opt("dusk", "At dusk", "🌆", ""), opt("late", "After midnight", "🌙", ""), opt("dawn", "Before dawn", "🌅", "")],
        },
    ];
    rt.block_on(grace.set_onboarding(&sid, questions))?;
    Ok(json!(sid.0))
}

fn settle(f: impl Fn() -> bool) {
    for _ in 0..100 {
        if f() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Things for the demo's bots to show off: a poll Ada has voted in, a
/// pinned message with a link and a mention of you, a spoiler, a message
/// request from Linus (who isn't on the server's client), and two
/// upcoming events.
// Not translated: the demo's own.
fn demo_extras(s: &Arc<Session>) -> anyhow::Result<Value> {
    use guild_core::backend::{Backend, OutgoingMessage};
    let (you, ada, grace, linus, general) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
        let m = d.you.manifest(&d.server).ok_or_else(|| anyhow::anyhow!("demo server is gone"))?;
        let general = m.channels.iter().find(|c| c.name == "general").ok_or_else(|| anyhow::anyhow!("no #general"))?.group.id;
        (d.you.clone(), d.bots[0].clone(), d.bots[1].clone(), d.vanilla.clone(), general)
    };
    if s.demo_extras.swap(true, Ordering::SeqCst) {
        return Ok(Value::Null);
    }
    let me = you.me();
    let r = (|| -> anyhow::Result<()> {
        let options = ["🍕 pizza", "🍜 ramen", "☕ just coffee"].map(String::from);
        let poll_at = s.rt.block_on(grace.send_poll(&general, "Snack for the 2am build?", &options, false))?;
        let poll = MessageRef { group: general, author: grace.me(), sent_at: poll_at };
        settle(|| ada.messages(&general, 20, None).iter().any(|m| m.sent_at == poll_at));
        s.rt.block_on(ada.vote(&poll, &[1]))?;
        let text = format!(
            "**heads up** <@{}>: the ~~nightly~~ build notes are up at https://github.com/signalapp/libsignal — pinned so nobody loses them",
            me.0
        );
        let at = s.rt.block_on(ada.send_text(&general, &text, None))?;
        s.rt.block_on(ada.pin(&MessageRef { group: general, author: ada.me(), sent_at: at }, true))?;
        s.rt.block_on(grace.send_text(&general, "spoiler for anyone who missed last night: ||the owl cam is a cardboard owl||", None))?;
        let dm = guild_core::ids::dm_group(&me).ok_or_else(|| anyhow::anyhow!("bad account id"))?;
        let hi = "hey! I'm in Night Owls too but on plain Signal. are you running the 2am build tonight?";
        s.rt.block_on(linus.send(&dm, OutgoingMessage { body: hi.into(), ..Default::default() }))?;
        // Presence: Ada and Grace share theirs, with custom statuses.
        s.rt.block_on(async {
            ada.set_share_presence(true).await;
            ada.set_custom_status(Some("reviewing the nightly".into()), Some("🔍".into()), None).await;
            grace.set_share_presence(true).await;
            grace.set_presence(guild_core::presence::PresenceState::Dnd).await;
            grace.set_custom_status(Some("on owl watch".into()), Some("🦉".into()), None).await;
        });
        // Two upcoming events (ours: we own the server), one Ada is into.
        let hour = 3_600_000;
        let now = guild_core::ids::now_ms() / hour * hour;
        let general_id = {
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("demo is gone"))?;
            let m = d.you.manifest(&d.server).ok_or_else(|| anyhow::anyhow!("demo server is gone"))?;
            let sid = d.server.clone();
            (sid, m.channels.iter().find(|c| c.name == "general").map(|c| c.id.clone()))
        };
        let (sid, gid) = general_id;
        let party = guild_core::client::EventSpec {
            name: "2am build watch party".into(),
            description: "Watch the nightly build go green together. Snacks per the poll.".into(),
            start: now + 26 * hour,
            end: Some(now + 28 * hour),
            channel: gid,
            location: None,
        };
        let id = s.rt.block_on(you.create_event(&sid, party))?;
        let walk = guild_core::client::EventSpec {
            name: "Owl spotting walk".into(),
            description: "Bring a red torch.".into(),
            start: now + 74 * hour,
            end: None,
            channel: None,
            location: Some("Riverside Park, north gate".into()),
        };
        s.rt.block_on(you.create_event(&sid, walk))?;
        settle(|| ada.events(&sid.0).iter().any(|e| e.id == id));
        let _ = s.rt.block_on(ada.set_interested(&sid, &id, true));
        let you2 = you.clone();
        settle(move || you2.messages(&general, 50, None).iter().any(|m| m.poll.is_some()));
        Ok(())
    })();
    if r.is_err() {
        s.demo_extras.store(false, Ordering::SeqCst);
    }
    r.map(|_| Value::Null)
}

/// The Rust side of `sg_call`, usable from tests.
pub fn call(h: u64, request: &str) -> String {
    let Some(s) = session(h) else {
        // Not translated: the app's own mistake.
        return json!({"err": "unknown handle"}).to_string();
    };
    // First: it answers story_backgrounds, which stories.rs would refuse.
    if let Some(out) = pure::route(request) {
        return out;
    }
    if let Some(out) = admin::route(&s, request) {
        return out;
    }
    if let Some(out) = map_extras::route(h, &s, request) {
        return out;
    }
    if let Some(out) = map::route(&s, request) {
        return out;
    }
    if let Some(out) = stories::route(&s, request) {
        return out;
    }
    if let Some(out) = switcher::route(&s, request) {
        return out;
    }
    if let Some(out) = backup_import::route(&s, request) {
        return out;
    }
    if let Some(out) = history_card::route(&s, request) {
        return out;
    }
    if let Some(out) = scheduled::session_route(&s, request) {
        return out;
    }
    if let Some(out) = server_folders::session_route(&s, request) {
        return out;
    }
    if let Some(out) = data_settings::session_route(&s, request) {
        return out;
    }
    if let Some(out) = chat_style::session_route(&s, request) {
        return out;
    }
    if let Some(out) = share_contact::session_route(&s, request) {
        return out;
    }
    if let Some(out) = notify_profiles::session_route(&s, request) {
        return out;
    }
    if let Some(out) = mark_unread::route(&s, request) {
        return out;
    }
    if let Some(out) = chat_media::route(&s, request) {
        return out;
    }
    if let Some(out) = forward::route(&s, request) {
        return out;
    }
    if let Some(out) = reaction_notes::route(&s, request) {
        return out;
    }
    if let Some(out) = debug_log::route(&s, request) {
        return out;
    }
    if let Some(out) = challenge::route(&s, request) {
        return out;
    }
    if let Some(out) = lanes::route(&s, request) {
        return out;
    }
    if let Some(out) = mention::route(&s, request) {
        return out;
    }
    if let Some(out) = update_demo::route(&s, request) {
        return out;
    }
    if let Some(out) = demo_slowmode::route(&s, request) {
        return out;
    }
    if let Some(out) = read_elsewhere::route(&s, request) {
        return out;
    }
    if let Some(out) = updates::route(&s, request) {
        return out;
    }
    if let Some(out) = sticker_maker::route(&s, request) {
        return out;
    }
    if let Some(out) = plain_group::route(&s, request) {
        return out;
    }
    if let Some(out) = find_person::route(&s, request) {
        return out;
    }
    if let Some(out) = new_group::route(&s, request) {
        return out;
    }
    let req: Req = match serde_json::from_str(request) {
        Ok(r) => r,
        Err(e) => return json!({"err": refusal::bad_request(e).to_string()}).to_string(),
    };
    match handle(&s, req) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => refusal::err_json(&e),
    }
}

/// Built once per process: about 1,900 entries.
fn emoji_catalog() -> &'static Value {
    static CATALOG: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        json!({
            "categories": guild_core::emoji::CATEGORIES,
            "entries": guild_core::emoji::catalog(),
        })
    })
}

/// The Rust side of `sg_next_change`.
pub fn next_change(h: u64, timeout: Duration) -> Option<String> {
    let s = session(h)?;
    let rx = s.rx.lock().unwrap();
    rx.recv_timeout(timeout).ok()
}

pub fn start_session(config: &str) -> anyhow::Result<u64> {
    start(config)
}

pub fn stop(h: u64) {
    let s = SESSIONS.lock().unwrap().remove(&h);
    map::forget(h);
    if let Some(s) = s {
        stopping::stop(s);
    }
}

// ------------------------------------------------------------------- C ABI

fn into_c(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

unsafe fn from_c<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// # Safety
/// `config` must be a valid NUL-terminated string.
#[no_mangle]
// Not translated: the app's own mistake.
pub unsafe extern "C" fn sg_start(config: *const c_char) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        let set_err = |e: String| {
            if let Ok(mut l) = LAST_ERROR.lock() {
                *l = e;
            }
        };
        let Some(cfg) = from_c(config) else {
            set_err("config is missing or not UTF-8".into());
            return 0;
        };
        match start(cfg) {
            Ok(h) => h,
            Err(e) => {
                set_err(refusal::words(&e));
                0
            }
        }
    }))
    .unwrap_or(0)
}

static LAST_ERROR: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

/// Why the last `sg_start` returned 0. Free with `sg_free`.
#[no_mangle]
pub extern "C" fn sg_last_error() -> *mut c_char {
    catch_unwind(|| into_c(LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default())).unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `request` must be a valid NUL-terminated string. Free the result with `sg_free`.
#[no_mangle]
// Not translated: the app's own mistake.
pub unsafe extern "C" fn sg_call(h: u64, request: *const c_char) -> *mut c_char {
    let out = catch_unwind(AssertUnwindSafe(|| match from_c(request) {
        Some(req) => call(h, req),
        None => json!({"err": "request is missing or not UTF-8"}).to_string(),
    }))
    .unwrap_or_else(|_| json!({"err": refusal::panicked().to_string()}).to_string());
    into_c(out)
}

/// Returns NULL on timeout. Free the result with `sg_free`.
#[no_mangle]
pub extern "C" fn sg_next_change(h: u64, timeout_ms: u32) -> *mut c_char {
    catch_unwind(|| next_change(h, Duration::from_millis(timeout_ms as u64)))
        .ok()
        .flatten()
        .map(into_c)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `p` must come from this library (or be NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_free(p: *mut c_char) {
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(CString::from_raw(p))));
    }
}

#[no_mangle]
pub extern "C" fn sg_stop(h: u64) {
    let _ = catch_unwind(|| stop(h));
}

/// Tests' waits, shared with guild-core's tests.
#[cfg(test)]
#[path = "../../../../crates/guild-core/tests/support/mod.rs"]
mod test_wait;

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn drain_until(h: u64, pred: impl Fn(&Value) -> bool) -> bool {
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if let Some(s) = next_change(h, Duration::from_millis(100)) {
                if pred(&serde_json::from_str(&s).unwrap()) {
                    return true;
                }
            }
        }
        false
    }

    /// A session just linked to `backend`, its data folder fresh: as
    /// `link` leaves one, waiting for restore_backup or skip_restore.
    fn just_linked(backend: Arc<dyn guild_core::backend::Backend>, data_dir: std::path::PathBuf) -> u64 {
        let s = new_session(Config::Demo { live: false, still: false, data_dir: None, linked_as: None, resume: false }).unwrap();
        *s.pending.lock().unwrap() = Some(PendingStart { backend, data_dir, vault: Default::default() });
        let h = NEXT.fetch_add(1, Ordering::SeqCst);
        SESSIONS.lock().unwrap().insert(h, s);
        h
    }

    #[test]
    fn backups_export_then_restore_after_linking() {
        let root = std::env::temp_dir().join(format!("guild-ffi-backup-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let h = start(&json!({"mode": "demo", "live": false, "data_dir": root.join("a")}).to_string()).unwrap();
        assert!(start(&json!({"mode": "demo", "data_dir": "relative"}).to_string()).is_err());
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        ok(h, json!({"method": "send_text", "group": general, "text": "kept for later"}));
        let file = root.join("night-owls.sgbackup");
        assert!(err(h, json!({"method": "export_backup", "path": "night-owls.sgbackup"})).contains("absolute"));
        let key = ok(h, json!({"method": "export_backup", "path": file})).as_str().unwrap().to_string();
        assert!(key.len() >= 20, "{key}");
        assert!(!std::fs::read(&file).unwrap().windows(14).any(|w| w == b"kept for later"), "encrypted");
        assert!(err(h, json!({"method": "skip_restore"})).contains("right after linking"));
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        sg_stop(h);

        // A new install of the same account, on a network of its own.
        let net = guild_core::mock::MockNetwork::new();
        let fresh = root.join("b");
        let h2 = just_linked(Arc::new(net.account_with_aci("You", guild_core::Aci(me.clone()))), fresh.clone());
        assert_eq!(ok(h2, json!({"method": "status"}))["restore"], true);
        assert!(err(h2, json!({"method": "restore_backup", "path": file, "key": "not a key"})).starts_with("Couldn't restore: that isn't a recovery key"));
        let (wrong, _) = guild_core::backup::new_key().unwrap();
        assert!(err(h2, json!({"method": "restore_backup", "path": file, "key": wrong})).len() > 0, "wrong key");
        assert!(err(h2, json!({"method": "restore_backup", "path": "/nonexistent/x.sgbackup", "key": key})).contains("copy is gone"));
        assert!(err(h2, json!({"method": "restore_backup", "path": "", "key": key})).contains("Pick the backup file"));
        assert_eq!(ok(h2, json!({"method": "status"}))["ready"], false, "still waiting");
        ok(h2, json!({"method": "restore_backup", "path": file, "key": key.to_uppercase()}));
        let st = ok(h2, json!({"method": "status"}));
        assert_eq!((st["ready"].as_bool(), st["restore"].as_bool()), (Some(true), Some(false)));
        assert!(ok(h2, json!({"method": "servers"})).as_array().unwrap().iter().any(|s| s["name"] == "Night Owls"));
        let bodies: Vec<_> = ok(h2, json!({"method": "messages", "group": general, "limit": 20}))
            .as_array()
            .unwrap()
            .iter().map(|m| m["body"].as_str().unwrap_or("").to_string()).collect();
        assert!(bodies.iter().any(|b| b == "kept for later"), "{bodies:?}");
        sg_stop(h2);

        // Another account's backup, and a folder that already has data.
        let h3 = just_linked(Arc::new(net.account("Eve")), root.join("c"));
        assert!(err(h3, json!({"method": "restore_backup", "path": file, "key": key})).contains("another"));
        ok(h3, json!({"method": "skip_restore"}));
        assert!(!ok(h3, json!({"method": "servers"})).as_array().unwrap().iter().any(|s| s["name"] == "Night Owls"));
        sg_stop(h3);
        let h4 = just_linked(Arc::new(net.account_with_aci("You", guild_core::Aci(me))), fresh);
        assert!(err(h4, json!({"method": "restore_backup", "path": file, "key": key})).contains("already has data"));
        sg_stop(h4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn demo_through_json_api() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        assert_eq!(ok(h, json!({"method": "status"}))["mode"], "demo");
        let caps = ok(h, json!({"method": "capabilities"}));
        assert_eq!(caps["group_admin"], true);

        let servers = ok(h, json!({"method": "servers"}));
        let owls = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap().clone();
        let sid = owls["id"].as_str().unwrap().to_string();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        assert_eq!(tree["is_owner"], true);
        let general = tree["categories"][0]["channels"][0]["group"].as_str().unwrap().to_string();

        let msgs = ok(h, json!({"method": "messages", "group": general, "limit": 20}));
        let with_custom = msgs
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["reactions"].as_array().unwrap().iter().any(|r| !r["custom"].is_null()))
            .expect("a message with a custom reaction");
        let custom = with_custom["reactions"].as_array().unwrap().iter().find(|r| !r["custom"].is_null()).unwrap();
        let seg = &custom["custom"];
        let png = ok(
            h,
            json!({"method": "sticker_image", "pack_id": seg["pack_id"], "pack_key": seg["pack_key"], "sticker_id": seg["sticker_id"]}),
        );
        let bytes = B64.decode(png.as_str().unwrap()).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");

        // Send, then react with a custom emoji.
        let at = ok(h, json!({"method": "send_text", "group": general, "text": "hello from ffi :owl_eyes:"}));
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        ok(
            h,
            json!({"method": "react", "group": general, "author": me, "sent_at": at, "emoji": {"t": "custom", "v": "gold_star"}}),
        );
        let msgs = ok(h, json!({"method": "messages", "group": general, "limit": 5}));
        let mine = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap();
        assert_eq!(mine["segments"][1]["t"], "custom");
        assert_eq!(mine["reactions"][0]["label"], ":gold_star:");

        // A super reaction: counted with the others, and marked as ours.
        let fire = json!({"t": "unicode", "v": "🔥"});
        ok(h, json!({"method": "super_react", "group": general, "author": me, "sent_at": at, "emoji": fire}));
        let fire_view = || {
            ok(h, json!({"method": "messages", "group": general, "limit": 5})).as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap()["reactions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["label"] == "🔥")
                .cloned()
        };
        let f = fire_view().expect("the super reaction shows");
        assert_eq!((f["count"].as_u64(), f["burst_count"].as_u64(), f["me_burst"].as_bool()), (Some(1), Some(1), Some(true)), "{f}");
        assert_eq!(f["burst_users"].as_array().map(|a| a.len()), Some(1));
        ok(h, json!({"method": "super_react", "group": general, "author": me, "sent_at": at, "emoji": fire, "add": false}));
        assert!(fire_view().is_none_or(|f| f["burst_count"] == 0));

        // Management: a role and a gated channel.
        let role = ok(
            h,
            json!({"method": "create_role", "server": sid, "name": "Testers", "color": 0x123456, "permissions": ["send_messages"], "hoist": true}),
        );
        let ch = ok(h, json!({"method": "create_channel", "server": sid, "name": "Test Lab", "roles": [role]}));
        assert!(ch.is_string());
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let lab = tree["categories"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["channels"].as_array().unwrap().clone())
            .find(|c| c["name"] == "test-lab")
            .unwrap();
        assert_eq!(lab["locked"], true);
        let members = ok(h, json!({"method": "members", "server": sid}));
        assert!(members["roles"].as_array().unwrap().iter().any(|r| r["name"] == "Testers"));

        // Errors come back as {"err": ...}.
        let bad: Value = serde_json::from_str(&call(h, r#"{"method":"messages","group":"nope"}"#)).unwrap();
        assert!(bad["err"].is_string());
        let unknown: Value = serde_json::from_str(&call(h, r#"{"method":"frobnicate"}"#)).unwrap();
        assert!(unknown["err"].as_str().unwrap().contains("bad request"));
        stop(h);
    }

    #[test]
    fn emoji_catalog_and_segment() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let cat = ok(h, json!({"method": "emoji.catalog"}));
        assert_eq!(cat["categories"].as_array().unwrap().len(), 8);
        let entries = cat["entries"].as_array().unwrap();
        assert!(entries.len() > 1000);
        let thumbs = entries.iter().find(|e| e["emoji"] == "👍").unwrap();
        assert_eq!(thumbs["files"][0], "1f44d.png");
        assert_eq!(thumbs["shortcode"], "thumbsup");

        // Every catalog entry should have a Twemoji image (when the assets
        // have been fetched with scripts/fetch-twemoji.sh).
        let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../assets/twemoji/72x72");
        if dir.is_dir() {
            let missing: Vec<&str> = entries
                .iter()
                .filter(|e| !e["files"].as_array().unwrap().iter().any(|f| dir.join(f.as_str().unwrap()).is_file()))
                .map(|e| e["emoji"].as_str().unwrap())
                .collect();
            assert!(missing.len() * 100 <= entries.len(), "{} without images: {missing:?}", missing.len());
        }

        let segs = ok(h, json!({"method": "emoji.segment", "text": "hi 👋🏽 :party_parrot:"}));
        assert_eq!(segs[1], json!({"t": "emoji", "text": "👋🏽", "files": ["1f44b-1f3fd.png"]}));
        let servers = ok(h, json!({"method": "servers"}));
        let owls = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let segs = ok(h, json!({"method": "emoji.segment", "text": "hi :party_parrot:", "server": owls}));
        assert_eq!(segs[1]["t"], "custom");
        stop(h);
    }

    #[test]
    fn home_folders_and_hiding_plain_chats() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        // The demo's phone has a People folder, Family pinned and Book Club
        // archived.
        let start = std::time::Instant::now();
        let mut home = ok(h, json!({"method": "home"}));
        while home["folders"].as_array().unwrap().is_empty() && start.elapsed() < crate::test_wait::WAIT {
            std::thread::sleep(Duration::from_millis(20));
            home = ok(h, json!({"method": "home"}));
        }
        let names = |v: &Value, list: &str| v[list].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(home["folders"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect::<Vec<_>>(), ["All", "People"]);
        assert_eq!(names(&home, "chats")[0], "Family", "pinned first");
        assert_eq!(names(&home, "archived"), ["Book Club"]);
        let people = ok(h, json!({"method": "home", "folder": "demo-people"}));
        assert!(people["chats"].as_array().unwrap().iter().all(|c| c["kind"] == "dm" && c["peer"].is_string()), "{people}");

        assert_eq!(ok(h, json!({"method": "hide_plain_chats"})), json!(false));
        ok(h, json!({"method": "set_hide_plain_chats", "on": true}));
        assert!(drain_until(h, |v| v["type"] == "channels" && v["server"] == "home"));
        assert_eq!(ok(h, json!({"method": "hide_plain_chats"})), json!(true));
        let hidden = ok(h, json!({"method": "home"}));
        assert_eq!((hidden["hidden"].clone(), hidden["chats"].as_array().unwrap().len()), (json!(true), 0));
        assert!(hidden["hidden_count"].as_u64().unwrap() >= 3);
        assert_eq!(ok(h, json!({"method": "home", "reveal": true}))["chats"].as_array().unwrap().len(), home["chats"].as_array().unwrap().len());
        let servers = ok(h, json!({"method": "servers"}));
        let signal = servers.as_array().unwrap().iter().find(|s| s["id"] == "home").unwrap();
        assert_eq!((signal["unread"].clone(), signal["mentions"].clone(), signal["muted"].clone()), (json!(0), json!(0), json!(true)));
        stop(h);
    }

    #[test]
    fn c_abi_roundtrip() {
        unsafe {
            let cfg = CString::new(r#"{"mode":"demo","live":false}"#).unwrap();
            let h = sg_start(cfg.as_ptr());
            assert_ne!(h, 0);
            let req = CString::new(r#"{"method":"servers"}"#).unwrap();
            let out = sg_call(h, req.as_ptr());
            let s = CStr::from_ptr(out).to_str().unwrap().to_string();
            sg_free(out);
            assert!(s.contains("Night Owls"));
            let bad = CString::new(r#"{"mode":"nope"}"#).unwrap();
            assert_eq!(sg_start(bad.as_ptr()), 0);
            let e = sg_last_error();
            assert!(!CStr::from_ptr(e).to_str().unwrap().is_empty());
            sg_free(e);
            sg_stop(h);
            assert_eq!(sg_call(h, req.as_ptr()).is_null(), false);
        }
    }

    fn night_owls(h: u64) -> String {
        let servers = ok(h, json!({"method": "servers"}));
        servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string()
    }

    fn channel_named(h: u64, sid: &str, name: &str) -> Value {
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        tree["categories"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["channels"].as_array().unwrap().clone())
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no #{name} in {tree}"))
    }

    /// "My profile" through the JSON API, on the demo: pick, preview and
    /// crop a photo, save, and Signal's rules as errors.
    #[test]
    fn own_username_through_json_api() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        // Read from the demo's storage as it starts.
        let mut u = ok(h, json!({"method": "own_username"}));
        for _ in 0..200 {
            if !u["name"].is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            u = ok(h, json!({"method": "own_username"}));
        }
        assert_eq!((u["title"].as_str(), u["name"].as_str()), (Some("Username"), Some("moonlit.27")));
        let link = u["link"].as_str().unwrap();
        assert_eq!(guild_core::client::username_link(link).as_deref(), Some(link));
        assert!(u["none"].is_null() && u["link_note"].is_string());
        sg_stop(h);
    }

    #[test]
    fn my_profile_through_json_api() {
        let dir = std::env::temp_dir().join(format!("guild-ffi-profile-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let before = ok(h, json!({"method": "my_profile"}));
        assert!(before["given_name"].as_str().is_some_and(|n| !n.is_empty()), "{before}");

        // A wide picture, as a picker hands it over.
        let pic = dir.join("wide.png");
        let px: Vec<u8> = (0..600 * 1200).flat_map(|i| if i % 1200 < 600 { [200, 40, 40, 255] } else { [40, 40, 200, 255] }).collect();
        std::fs::write(&pic, guild_core::png::encode_rgba(1200, 600, &px)).unwrap();
        let opened = ok(h, json!({"method": "photo_open", "path": pic}));
        assert_eq!((opened["width"].as_u64(), opened["height"].as_u64()), (Some(1200), Some(600)));
        let preview = B64.decode(opened["preview"].as_str().unwrap()).unwrap();
        assert_eq!(guild_core::my_profile::jpeg_info(&preview).map(|j| (j.width, j.height)), Some((1024, 512)));
        let crop = json!({"x": 0.0, "y": 0.0, "size": 1.0});
        let jpeg = B64.decode(ok(h, json!({"method": "photo_prepare", "path": pic, "crop": crop})).as_str().unwrap()).unwrap();
        let info = guild_core::my_profile::jpeg_info(&jpeg).unwrap();
        assert_eq!((info.width, info.height, info.clean), (600, 600, true));

        ok(
            h,
            json!({"method": "set_my_profile", "given_name": "Grace", "family_name": "Hopper", "about": "Compilers",
                   "about_emoji": "🐛", "photo": {"kind": "set", "path": pic, "crop": crop}}),
        );
        assert!(drain_until(h, |v| v["type"] == "profile" && v["who"] == me.as_str()));
        assert_eq!(ok(h, json!({"method": "me"}))["name"], "Grace Hopper");
        let now = ok(h, json!({"method": "my_profile"}));
        assert_eq!(now, json!({"given_name": "Grace", "family_name": "Hopper", "about": "Compilers", "about_emoji": "🐛", "has_avatar": true}));
        let avatar = B64.decode(ok(h, json!({"method": "avatar", "member": me})).as_str().unwrap()).unwrap();
        assert_eq!(avatar, jpeg);
        ok(h, json!({"method": "set_my_profile", "given_name": "Grace", "photo": {"kind": "remove"}}));
        assert!(ok(h, json!({"method": "avatar", "member": me})).is_null());
        assert_eq!(ok(h, json!({"method": "my_profile"}))["about"], "");

        assert_eq!(err(h, json!({"method": "set_my_profile", "given_name": " "})), "Enter a first name: Signal needs one.");
        assert!(err(h, json!({"method": "set_my_profile", "given_name": "G", "about": "x".repeat(141)})).contains("140 characters"));
        assert!(err(h, json!({"method": "set_my_profile", "given_name": "G", "about_emoji": "no"})).contains("single emoji"));
        let text = dir.join("notes.txt");
        std::fs::write(&text, "not a picture").unwrap();
        assert!(err(h, json!({"method": "photo_open", "path": text})).contains("isn't a JPEG"));
        assert!(err(h, json!({"method": "photo_open", "path": "wide.png"})).contains("absolute"));
        assert!(err(h, json!({"method": "photo_open", "path": dir})).contains("not a picture file"));
        assert!(err(h, json!({"method": "set_my_profile", "given_name": "G", "photo": {"kind": "set", "path": text}})).contains("isn't a JPEG"));
        assert_eq!(ok(h, json!({"method": "me"}))["name"], "Grace", "nothing saved by a refused edit");
        sg_stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn err(h: u64, req: Value) -> String {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        out["err"].as_str().unwrap_or_else(|| panic!("{req} should fail: {out}")).to_string()
    }

    /// Whether the server's invite link is on and lets people ask. The
    /// group's own state, which a preview reads, can trail ours a moment:
    /// turned off and on, the link we show is the one it had, not on yet.
    fn link_opens(h: u64, server: &str) -> bool {
        let Some(url) = ok(h, json!({"method": "channels", "server": server}))["invite_link"].as_str().map(String::from) else { return false };
        let out: Value = serde_json::from_str(&call(h, &json!({"method": "preview_invite", "url": url}).to_string())).unwrap();
        out["ok"]["approval"] == true
    }

    fn wait_for(f: impl Fn() -> bool) -> bool {
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        false
    }

    #[test]
    fn channel_and_role_management() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);

        // Opt-in channel: created as one, followed and unfollowed.
        let id = ok(h, json!({"method": "create_channel", "server": sid, "name": "book club", "opt_in": true}));
        let ch = channel_named(h, &sid, "book-club");
        assert_eq!(ch["id"], id);
        assert_eq!(ch["opt_in"], true);
        assert_eq!(ch["locked"], false, "visible to everyone once it is opt-in");
        assert_eq!(ch["following"], false);
        let st = ok(h, json!({"method": "channel_settings", "server": sid, "channel": id}));
        assert_eq!(st["opt_in"], true);
        assert_eq!(st["roles"], json!([]));
        assert!(st["category"].is_null());
        ok(h, json!({"method": "follow_channel", "server": sid, "channel": id}));
        assert_eq!(channel_named(h, &sid, "book-club")["following"], true);
        ok(h, json!({"method": "follow_channel", "server": sid, "channel": id, "follow": false}));
        assert_eq!(channel_named(h, &sid, "book-club")["following"], false);

        // Edit: rename, topic, announcement, open again, no category.
        ok(
            h,
            json!({"method": "edit_channel", "server": sid, "channel": id, "name": "Reading Room", "topic": "books",
                   "kind": "announcement", "opt_in": false, "category": ""}),
        );
        let ch = channel_named(h, &sid, "reading-room");
        assert_eq!((ch["topic"].as_str(), ch["kind"].as_str(), ch["opt_in"].as_bool()), (Some("books"), Some("announcement"), Some(false)));
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        assert!(tree["categories"][0]["id"].is_null(), "uncategorised channels come first");
        // Deleted while its Signal group can't be changed: Home says what's
        // left, and Try Again there does it.
        let trouble = |t| {
            let s = session(h).unwrap();
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().unwrap();
            d.network.trouble_groups(&d.you.me(), t);
        };
        let left = || ok(h, json!({"method": "home"}))["unfinished"].clone();
        assert!(left().is_null());
        trouble(Some(guild_core::mock::GroupTrouble::Down));
        ok(h, json!({"method": "delete_channel", "server": sid, "channel": id}));
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        assert!(!tree.to_string().contains("reading-room"));
        assert!(wait_for(|| left()["retry"] == "Try Again"), "{}", left());
        assert_eq!(left()["people"][0]["name"], "#reading-room");
        trouble(None);
        ok(h, json!({"method": "retry_unfinished"}));
        assert!(wait_for(|| left().is_null()), "{}", left());

        // Reordering, as dragging does: a channel before another, into a
        // category, at the end; a category before another.
        let layout = || -> Vec<(Option<String>, Vec<String>)> {
            ok(h, json!({"method": "channels", "server": sid}))["categories"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| (k["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string), k["channels"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()))
                .collect()
        };
        let one = ok(h, json!({"method": "create_category", "server": sid, "name": "One"})).as_str().unwrap().to_string();
        let a = ok(h, json!({"method": "create_channel", "server": sid, "name": "alpha", "category": one}));
        let b = ok(h, json!({"method": "create_channel", "server": sid, "name": "beta", "category": one}));
        ok(h, json!({"method": "move_channel", "server": sid, "channel": b, "category": one, "before": a}));
        assert_eq!(layout().iter().find(|(k, _)| k.as_deref() == Some("One")).unwrap().1, ["beta", "alpha"]);
        let general = channel_named(h, &sid, "general");
        ok(h, json!({"method": "move_channel", "server": sid, "channel": general["id"], "category": one}));
        assert_eq!(layout().iter().find(|(k, _)| k.as_deref() == Some("One")).unwrap().1, ["beta", "alpha", "general"]);
        assert!(err(h, json!({"method": "move_channel", "server": sid, "channel": a, "category": one, "before": "nope"})).contains("no such channel"));
        assert!(err(h, json!({"method": "move_channel", "server": sid, "channel": a, "category": "nope"})).contains("category"));
        let cats = || layout().into_iter().filter_map(|(k, _)| k).collect::<Vec<_>>();
        let first = cats()[0].clone();
        let first_id = ok(h, json!({"method": "channels", "server": sid}))["categories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["name"] == first.as_str())
            .unwrap()["id"]
            .clone();
        ok(h, json!({"method": "move_category", "server": sid, "category": one, "before": first_id}));
        assert_eq!(cats()[0], "One");
        ok(h, json!({"method": "move_category", "server": sid, "category": one}));
        assert_eq!(cats().last().map(String::as_str), Some("One"));
        assert!(err(h, json!({"method": "move_category", "server": sid, "category": "nope"})).contains("category"));
        // Rename, then delete: its channels stay, uncategorised, in order.
        ok(h, json!({"method": "rename_category", "server": sid, "category": one, "name": "Work"}));
        assert!(cats().contains(&"Work".to_string()));
        assert!(err(h, json!({"method": "rename_category", "server": sid, "category": one, "name": " "})).contains("name"));
        ok(h, json!({"method": "delete_category", "server": sid, "category": one}));
        assert!(!cats().contains(&"Work".to_string()));
        let top = layout().into_iter().find(|(k, _)| k.is_none()).unwrap().1;
        assert_eq!(top[top.len() - 3..], ["beta", "alpha", "general"]);
        assert!(err(h, json!({"method": "delete_category", "server": sid, "category": one})).contains("category"));

        // Roles: edit every field, clear the badge, then delete.
        let role = ok(h, json!({"method": "create_role", "server": sid, "name": "Readers", "emoji": "📚"}));
        let gated = ok(h, json!({"method": "create_channel", "server": sid, "name": "stacks", "roles": [role], "kind": "announcement"}));
        let st = ok(h, json!({"method": "channel_settings", "server": sid, "channel": gated}));
        assert_eq!((st["roles"].clone(), st["kind"].as_str(), st["opt_in"].as_bool()), (json!([role]), Some("announcement"), Some(false)));
        assert!(err(h, json!({"method": "channel_settings", "server": sid, "channel": "nope"})).contains("no such channel"));
        ok(
            h,
            json!({"method": "edit_role", "server": sid, "role": role, "name": " Librarians ", "color": 0x2ECC71,
                   "permissions": ["send_messages", "manage_emoji"], "hoist": false}),
        );
        let roles = ok(h, json!({"method": "members", "server": sid}))["roles"].clone();
        let r = roles.as_array().unwrap().iter().find(|r| r["id"] == role).unwrap();
        assert_eq!(r["name"], "Librarians");
        assert_eq!(r["color"], 0x2ECC71);
        assert_eq!(r["emoji"], "📚");
        assert_eq!(r["permissions"], json!(["send_messages", "manage_emoji"]));
        assert_eq!(r["hoist"], false);
        ok(h, json!({"method": "edit_role", "server": sid, "role": role, "emoji": ""}));
        let roles = ok(h, json!({"method": "members", "server": sid}))["roles"].clone();
        assert!(roles.as_array().unwrap().iter().find(|r| r["id"] == role).unwrap()["emoji"].is_null());
        assert!(err(h, json!({"method": "edit_role", "server": sid, "role": role, "permissions": ["fly"]})).contains("unknown permission"));
        assert!(err(h, json!({"method": "edit_role", "server": sid, "role": role, "name": "  "})).contains("name"));
        ok(h, json!({"method": "delete_role", "server": sid, "role": role}));
        let roles = ok(h, json!({"method": "members", "server": sid}))["roles"].clone();
        assert!(!roles.as_array().unwrap().iter().any(|r| r["id"] == role));
        stop(h);
    }

    #[test]
    fn server_settings_nickname_bans_and_ownership() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();

        ok(h, json!({"method": "edit_server", "server": sid, "name": "Night Owls", "description": "for owls", "icon": "🌙"}));
        ok(h, json!({"method": "set_nickname", "server": sid, "nickname": "Owl Boss"}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!((st["description"].as_str(), st["icon_emoji"].as_str(), st["nickname"].as_str()), (Some("for owls"), Some("🌙"), Some("Owl Boss")));
        assert_eq!(st["is_owner"], true);
        assert!(st["top_position"].is_null());
        assert_eq!(st["owner"], me.as_str());

        // Ban Linus (named in the ban list), then unban.
        let members = ok(h, json!({"method": "members", "server": sid}));
        let all: Vec<Value> = members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().clone()).collect();
        let aci_of = |n: &str| all.iter().find(|m| m["name"] == n).unwrap()["aci"].as_str().unwrap().to_string();
        let (linus, ada) = (aci_of("Linus"), aci_of("Ada"));
        ok(h, json!({"method": "ban", "server": sid, "member": linus}));
        let bans = ok(h, json!({"method": "server_settings", "server": sid}))["bans"].clone();
        assert_eq!(bans, json!([{"aci": linus, "name": "Linus"}]));
        ok(h, json!({"method": "unban", "server": sid, "member": linus}));
        assert_eq!(ok(h, json!({"method": "server_settings", "server": sid}))["bans"], json!([]));

        // The owner can't leave; after handing the server to Ada we can.
        assert!(err(h, json!({"method": "leave_server", "server": sid})).contains("owner"));
        assert!(err(h, json!({"method": "transfer_ownership", "server": sid, "member": "not an aci!"})).contains("account id"));
        ok(h, json!({"method": "transfer_ownership", "server": sid, "member": ada}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!(st["is_owner"], false);
        assert!(st["top_position"].is_i64());
        ok(h, json!({"method": "leave_server", "server": sid}));
        assert!(wait_for(|| !ok(h, json!({"method": "servers"})).to_string().contains("Night Owls")));
        stop(h);
    }

    /// A bot's select menu and a message command, through the bridge (a
    /// fresh demo: bots answer each person 5 times a minute).
    #[test]
    fn select_menus_and_app_commands() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        let msgs = |g: &str| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().clone();
        ok(h, json!({"method": "demo.commands"}));
        // /lunch: a select menu; two picked.
        ok(h, json!({"method": "send_text", "group": general, "text": "/lunch"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["buttons"][0]["options"].as_array().is_some_and(|o| o.len() == 4))));
        let lunch = msgs(&general).into_iter().find(|m| m["buttons"][0]["options"].as_array().is_some_and(|o| o.len() == 4)).unwrap();
        assert_eq!((lunch["buttons"][0]["min"].as_u64(), lunch["buttons"][0]["max"].as_u64()), (Some(1), Some(2)), "{lunch}");
        let pick = |v: Value| json!({"method": "press_button", "group": general, "author": lunch["author"], "sent_at": lunch["sent_at"], "id": "where", "values": v});
        assert!(err(h, pick(json!(["tacos", "ramen", "salad"]))).len() > 0, "two at most");
        ok(h, pick(json!(["ramen", "tacos"])));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"].as_str().is_some_and(|b| b.ends_with("picked ramen and tacos")))));
        // A message command, on Ada's answer.
        ok(h, json!({"method": "use_on_message", "group": general, "target": {"author": lunch["author"], "sent_at": lunch["sent_at"]}, "command": "quote"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"].as_str().is_some_and(|b| b.starts_with("📌 Saved: “🍽️ Lunch?")))));
        // An answer only we see, in the channel, until dismissed.
        ok(h, json!({"method": "send_text", "group": general, "text": "/moon"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["ephemeral"] == true)));
        let moon = msgs(&general).into_iter().find(|m| m["ephemeral"] == true).unwrap();
        assert!(moon["body"].as_str().unwrap().starts_with("🌔 Waxing"), "{moon}");
        ok(h, json!({"method": "dismiss_ephemeral", "group": general, "author": moon["author"], "sent_at": moon["sent_at"]}));
        assert!(!msgs(&general).iter().any(|m| m["ephemeral"] == true));

        // The App Directory: Ada lists herself. Adding her to a new server
        // sends her its link; she joins, is let in and gets the Apps role.
        let ada_listing = || ok(h, json!({"method": "app_directory", "query": "moon"})).as_array().unwrap().iter().find(|l| l["name"] == "Ada").cloned();
        assert!(wait_for(|| ada_listing().is_some()), "Ada is listed");
        let l = ada_listing().unwrap();
        assert!(l["commands"].as_array().unwrap().iter().any(|c| c == "weather"), "{l}");
        assert_eq!(l["added"], json!(["Night Owls"]), "{l}");
        let den = ok(h, json!({"method": "create_server", "name": "Owl Den"})).as_str().unwrap().to_string();
        assert!(wait_for(|| ada_listing().is_some_and(|l| l["addable"][0]["name"] == "Owl Den")));
        assert!(err(h, json!({"method": "add_app", "server": den, "bot": l["bot"]})).contains("invite link"));
        ok(h, json!({"method": "set_invites", "server": den, "mode": "approval"}));
        let add = || serde_json::from_str::<Value>(&call(h, &json!({"method": "add_app", "server": den, "bot": l["bot"]}).to_string())).unwrap().get("err").is_none();
        assert!(wait_for(add), "once the link is on, Ada is asked");
        assert!(wait_for(|| ada_listing().is_some_and(|l| l["added"].as_array().unwrap().len() == 2 && l["addable"].as_array().unwrap().is_empty())), "Ada joins the den");
        let roles = || ok(h, json!({"method": "members", "server": den}))["roles"].clone();
        assert!(wait_for(|| roles().as_array().unwrap().iter().any(|r| r["name"] == "Apps")), "{}", roles());

        // Installed for ourselves, Ada's commands work in any chat: in our
        // 1:1 with Grace, /moon goes to Ada and her private answer shows there.
        assert_eq!(l["installable"], true, "{l}");
        ok(h, json!({"method": "install_app", "bot": l["bot"]}));
        assert_eq!(ok(h, json!({"method": "installed_apps"}))[0]["name"], "Ada");
        let dms: Vec<Value> = ok(h, json!({"method": "channels", "server": "home"}))["categories"].as_array().unwrap().iter().flat_map(|k| k["channels"].as_array().unwrap().clone()).collect();
        let g = dms.iter().find(|c| c["name"] == "Grace").unwrap_or_else(|| panic!("{dms:?}"))["group"].as_str().unwrap().to_string();
        let cmds = ok(h, json!({"method": "commands", "server": "", "prefix": "/mo", "group": g}));
        assert_eq!((cmds[0]["name"].as_str(), cmds[0]["app"].as_str()), (Some("moon"), Some("Ada")), "{cmds}");
        assert_eq!(ok(h, json!({"method": "command_hint", "group": g, "text": "/moon "}))["app"], "Ada");
        ok(h, json!({"method": "send_text", "group": g, "text": "/moon"}));
        assert!(wait_for(|| msgs(&g).iter().any(|m| m["ephemeral"] == true && m["body"].as_str().is_some_and(|b| b.starts_with("🌔")))), "{:?}", msgs(&g));

        // Her activity: offered here, started with a fresh session link, and
        // shown as a card and as running.
        assert_eq!(l["activities"][0]["name"], "Sketch Together", "{l}");
        let here = ok(h, json!({"method": "activities_here", "group": g}));
        assert_eq!((here[0]["app"].as_str(), here[0]["host"].as_str()), (Some("Ada"), Some("example.com")), "{here}");
        let url = ok(h, json!({"method": "start_activity", "group": g, "bot": l["bot"], "name": "Sketch Together"}));
        assert!(url.as_str().unwrap().starts_with("https://example.com/sketch?instance="), "{url}");
        assert!(wait_for(|| msgs(&g).iter().any(|m| m["activity"]["url"] == url)), "{:?}", msgs(&g));
        let card = msgs(&g).into_iter().find(|m| m["activity"]["url"] == url).unwrap();
        assert_eq!(card["previews"], json!([]), "the card says where Join goes: {card}");
        assert_eq!(ok(h, json!({"method": "running_activities", "group": g}))[0]["url"], url);
        assert!(err(h, json!({"method": "start_activity", "group": g, "bot": l["bot"], "name": "Chess"})).contains("isn't available"));
        ok(h, json!({"method": "uninstall_app", "bot": l["bot"]}));
        assert_eq!(ok(h, json!({"method": "activities_here", "group": g})), json!([]), "not installed, and Grace's 1:1 is no server of hers");
        assert!(ok(h, json!({"method": "commands", "server": "", "prefix": "/mo", "group": g})).as_array().unwrap().is_empty());
    }

    #[test]
    fn polls_pins_dms_requests_and_notifications() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let sid = night_owls(h);
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        let msgs = |g: &str| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().clone();

        // Rich text: markdown in, spans and source out.
        let at = ok(h, json!({"method": "send_text", "group": general, "text": "**big** ||secret||"}));
        let mine = msgs(&general).into_iter().find(|m| m["sent_at"] == at).unwrap();
        assert_eq!(mine["source"], "**big** ||secret||");
        assert!(mine["spans"].as_array().unwrap().iter().any(|s| s["style"]["spoiler"] == true));

        // Polls: 2 to 10 options; vote; end.
        assert!(err(h, json!({"method": "send_poll", "group": general, "question": "q?", "options": ["one"]})).contains("2 to 10"));
        let poll_at = ok(h, json!({"method": "send_poll", "group": general, "question": "Tea?", "options": ["yes", "no"]}));
        ok(h, json!({"method": "vote", "group": general, "author": me, "sent_at": poll_at, "options": [0]}));
        assert!(err(h, json!({"method": "vote", "group": general, "author": me, "sent_at": poll_at, "options": [0, 1]})).contains("option"));
        let poll = msgs(&general).into_iter().find(|m| m["sent_at"] == poll_at).unwrap()["poll"].clone();
        assert_eq!(poll["options"][0]["votes"], 1);
        assert_eq!(poll["options"][0]["me"], true);
        ok(h, json!({"method": "end_poll", "group": general, "sent_at": poll_at}));
        assert!(err(h, json!({"method": "vote", "group": general, "author": me, "sent_at": poll_at, "options": [1]})).contains("ended"));

        // Pins and deleting for everyone.
        ok(h, json!({"method": "pin", "group": general, "author": me, "sent_at": at}));
        assert!(ok(h, json!({"method": "pinned", "group": general})).as_array().unwrap().iter().any(|m| m["sent_at"] == at));
        assert_eq!(ok(h, json!({"method": "can_delete", "group": general, "author": me, "sent_at": at})), true);
        ok(h, json!({"method": "delete_for_everyone", "group": general, "author": me, "sent_at": at}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["sent_at"] == at && m["deleted"] == true)));

        // The demo extras: a poll, a pin, a mention of us, a link preview and
        // a message request.
        ok(h, json!({"method": "demo.extras", "wait": true}));
        ok(h, json!({"method": "demo.extras", "wait": true})); // once

        // Profiles and presence.
        let linus = ok(h, json!({"method": "contacts"})).as_array().unwrap().iter().find(|c| c["name"] == "Linus").unwrap()["aci"].clone();
        let p = ok(h, json!({"method": "profile", "member": linus}));
        assert_eq!((p["about"].as_str(), p["has_avatar"].as_bool()), (Some("plain Signal, plain coffee"), Some(true)), "{p}");
        let png = ok(h, json!({"method": "avatar", "member": linus}));
        assert!(base64::engine::general_purpose::STANDARD.decode(png.as_str().unwrap()).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(ok(h, json!({"method": "my_presence"}))["share"], false);
        assert!(err(h, json!({"method": "set_presence", "state": "asleep"})).contains("idle"));
        ok(h, json!({"method": "set_share_presence", "share": true}));
        ok(h, json!({"method": "set_presence", "state": "dnd"}));
        ok(h, json!({"method": "set_custom_status", "text": "  building  ", "emoji": "🛠️", "until": 4_000_000_000_000u64}));
        let me_p = ok(h, json!({"method": "my_presence"}));
        assert_eq!((me_p["share"].as_bool(), me_p["state"].as_str(), me_p["text"].as_str()), (Some(true), Some("dnd"), Some("building")), "{me_p}");
        // Core's view of it, as both apps draw it.
        assert_eq!((me_p["line"].as_str(), me_p["line_kind"].as_str(), me_p["dot"].as_str(), me_p["dnd"].as_bool()), (Some("🛠️ building"), Some("status"), Some("dnd"), Some(true)), "{me_p}");
        assert_eq!(me_p["choices"][2]["label"], "Do Not Disturb");
        assert_eq!(me_p["clear_after"][0], "Today");
        ok(h, json!({"method": "go_offline"}));
        assert_eq!(ok(h, json!({"method": "my_presence"}))["state"], "dnd", "going offline keeps the chosen state");
        assert!(wait_for(|| {
            let m = ok(h, json!({"method": "members", "server": sid}));
            m["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().iter()).any(|m| m["name"] == "Grace" && m["presence"] == "dnd" && m["status_text"] == "on owl watch")
        }));
        // Someone kicked while Signal can't be reached: core's words come
        // with the members, and Try Again once it can takes them out.
        let (net, you) = {
            let s = session(h).unwrap();
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().unwrap();
            (d.network.clone(), d.you.me())
        };
        net.trouble_groups(&you, Some(guild_core::mock::GroupTrouble::Down));
        ok(h, json!({"method": "kick", "server": sid, "member": linus}));
        let removing = || ok(h, json!({"method": "members", "server": sid}))["removing"].clone();
        assert!(wait_for(|| removing()["retry"] == "Try Again"), "{}", removing());
        assert_eq!((removing()["title"].as_str(), removing()["people"][0]["aci"].as_str()), (Some("Still Being Removed"), linus.as_str()));
        net.trouble_groups(&you, None);
        ok(h, json!({"method": "retry_removals", "server": sid}));
        assert!(wait_for(|| removing().is_null()), "{}", removing());
        // Core's notifications come through as changes: the mention, and the
        // message request.
        assert!(drain_until(h, |v| v["type"] == "notification" && v["mention"] == true && v["author_name"] == "Ada"));
        assert!(drain_until(h, |v| v["type"] == "notification" && v["request"] == true));

        // Invites in the demo: Hedy asks through our link; we let her in on
        // the Signal app only. Grace's server we ask to join. (The demo's
        // link starts on, for its directory listing.)
        ok(h, json!({"method": "set_invites", "server": sid, "mode": "off"}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["invite_link"].is_null()));
        assert!(err(h, json!({"method": "demo.invites"})).contains("invite link"));
        ok(h, json!({"method": "set_invites", "server": sid, "mode": "approval"}));
        assert!(wait_for(|| link_opens(h, &sid)));
        let d = ok(h, json!({"method": "demo.invites"}));
        assert_eq!(d["requested"], true, "{d}");
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["join_requests"] == 1));
        let reqs = ok(h, json!({"method": "join_requests", "server": sid}));
        assert_eq!(reqs[0]["name"], "Hedy", "{reqs}");
        let hedy = reqs[0]["aci"].as_str().unwrap().to_string();
        ok(h, json!({"method": "approve_join", "server": sid, "member": hedy, "sync": false}));
        assert!(wait_for(|| ok(h, json!({"method": "members", "server": sid}))["sections"]
            .as_array()
            .is_some_and(|ss| ss.iter().flat_map(|s| s["members"].as_array().into_iter().flatten()).any(|m| m["aci"] == hedy.as_str()))));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["join_requests"] == 0));
        let theirs = d["link"].as_str().unwrap();
        let p = ok(h, json!({"method": "preview_invite", "url": theirs}));
        assert_eq!((p["title"].as_str(), p["joined"].as_bool(), p["approval"].as_bool()), (Some("Owl Watchers"), Some(false), Some(true)), "{p}");
        let asked = ok(h, json!({"method": "join_by_link", "url": theirs}));
        assert_eq!(asked["requested"], true);
        assert!(asked["group"].as_str().is_some_and(|g| g.len() == 44), "{asked}");
        assert_eq!(ok(h, json!({"method": "preview_invite", "url": theirs}))["requested"], true);
        // Let in, we get Owl Watchers' earlier messages marked imported.
        let owls = ok(h, json!({"method": "demo.welcome"}));
        let owls = owls.as_str().unwrap().to_string();
        let og = wait_for(|| ok(h, json!({"method": "channels", "server": owls}))["categories"].as_array().is_some_and(|c| !c.is_empty()));
        assert!(og);
        let tree = ok(h, json!({"method": "channels", "server": owls}));
        let og = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().iter()).next().unwrap()["group"].as_str().unwrap().to_string();
        assert!(wait_for(|| msgs(&og).iter().any(|m| m["imported"] == true)), "{:?}", msgs(&og));
        // Scrolling up past it asks for the page before.
        let above = ok(h, json!({"method": "above", "group": og}));
        assert_eq!(above, json!({"begins": false, "line": "That's everything shared so far", "asking": false}), "it was less than a page");
        for _ in 0..2 {
            let above = ok(h, json!({"method": "reached_top", "group": og}));
            assert_eq!(above, json!({"begins": false, "line": "Asking for earlier messages…", "asking": true}));
        }
        // #general is bridged, by Ada's account: once we open it, that says
        // that it begins here.
        assert_eq!(ok(h, json!({"method": "above", "group": general}))["begins"], false);
        ok(h, json!({"method": "open_chat", "group": general}));
        assert!(wait_for(|| ok(h, json!({"method": "above", "group": general})) == json!({"begins": true, "line": null, "asking": false})));

        // Onboarding: Grace's questions hold our posting until answered.
        assert_eq!(ok(h, json!({"method": "demo.onboarding"})), json!(owls));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": owls}))["must_onboard"] == true));
        let out: Value = serde_json::from_str(&call(h, &json!({"method": "send_text", "group": og, "text": "hoo"}).to_string())).unwrap();
        assert_eq!(out["code"], "onboard_first", "{out}");
        let o = ok(h, json!({"method": "onboarding", "server": owls}));
        assert_eq!((o["done"].as_bool(), o["required"].as_bool()), (Some(false), Some(true)), "{o}");
        assert_eq!(o["questions"][0]["options"][0]["roles"], json!(["Owl Spotter"]));
        assert_eq!(o["questions"][0]["options"][1]["channels"], json!(["owl-photos"]));
        assert!(err(h, json!({"method": "answer_onboarding", "server": owls, "answers": {}})).contains("needs an answer"));
        assert!(err(h, json!({"method": "answer_onboarding", "server": owls, "answers": {"why": ["spot"], "when": ["dusk", "late"]}})).contains("one answer"));
        ok(h, json!({"method": "answer_onboarding", "server": owls, "answers": {"why": ["spot", "photos"], "when": ["late"]}}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": owls}))["must_onboard"] == false));
        let o = ok(h, json!({"method": "onboarding", "server": owls}));
        assert_eq!((o["done"].as_bool(), o["questions"][0]["options"][0]["selected"].as_bool()), (Some(true), Some(true)));
        ok(h, json!({"method": "send_text", "group": og, "text": "hoo"}));

        // Templates: export Night Owls, make a copy from it.
        let t = ok(h, json!({"method": "export_template", "server": sid}));
        let t = t.as_str().expect("template json").to_string();
        assert!(t.contains("general"));
        assert!(err(h, json!({"method": "create_server_from_template", "template": "{not json"})).len() > 0);
        let copy = ok(h, json!({"method": "create_server_from_template", "template": t, "name": "Night Owls II"}));
        let copy = copy.as_str().unwrap().to_string();
        assert!(wait_for(|| ok(h, json!({"method": "servers"})).as_array().unwrap().iter().any(|s| s["id"] == copy.as_str() && s["name"] == "Night Owls II")));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": copy}))["categories"]
            .as_array()
            .is_some_and(|cs| cs.iter().flat_map(|c| c["channels"].as_array().into_iter().flatten()).any(|c| c["name"] == "general"))));

        // Following Night Owls' announcements into the copy's #general.
        let news = channel_named(h, &sid, "announcements")["group"].as_str().unwrap().to_string();
        assert!(ok(h, json!({"method": "follow_targets", "group": general})).as_array().unwrap().is_empty(), "only announcement channels");
        // Nor a Home chat: the phone asks for every chat, as the computer does,
        // and core answers none outside our servers.
        let home: Vec<Value> = ok(h, json!({"method": "channels", "server": "home"}))["categories"].as_array().unwrap().iter().flat_map(|k| k["channels"].as_array().unwrap().clone()).collect();
        assert!(!home.is_empty());
        for chat in &home {
            assert!(ok(h, json!({"method": "follow_targets", "group": chat["group"]})).as_array().unwrap().is_empty(), "{chat}");
        }
        let targets = ok(h, json!({"method": "follow_targets", "group": news}));
        let t = targets.as_array().unwrap().iter().find(|t| t["label"] == "Night Owls II #general").expect("the copy is a target").clone();
        assert_eq!(t["server"], copy.as_str());
        let fid = ok(h, json!({"method": "follow_into", "group": news, "server": t["server"], "channel": t["channel"]}));
        assert!(err(h, json!({"method": "follow_into", "group": news, "server": t["server"], "channel": t["channel"]})).len() > 0, "once");
        let follows = ok(h, json!({"method": "channel_follows", "server": copy}));
        assert_eq!((follows[0]["id"].clone(), follows[0]["source"].as_str(), follows[0]["mine"].as_bool()), (fid.clone(), Some("Night Owls #announcements"), Some(true)));
        ok(h, json!({"method": "demo.announce", "text": "Big news!"}));
        let copy_general = channel_named(h, &copy, "general")["group"].as_str().unwrap().to_string();
        assert!(
            wait_for(|| msgs(&copy_general).iter().any(|m| m["body"] == "Big news!" && m["crosspost"].as_str().is_some_and(|c| c.starts_with("Night Owls #announcements")))),
            "{:?}",
            msgs(&copy_general)
        );
        ok(h, json!({"method": "remove_channel_follow", "server": copy, "id": fid}));

        // Finding Linus by his Signal username.
        let linus = ok(h, json!({"method": "find_by_username", "username": "@Linus.42"}));
        assert!(linus.as_str().is_some_and(|a| !a.is_empty()), "{linus}");
        assert!(ok(h, json!({"method": "find_by_username", "username": "nobody.11"})).is_null());
        assert!(err(h, json!({"method": "find_by_username", "username": "linus"})).len() > 0);
        let by_link = ok(h, json!({"method": "find_by_username", "username": DEMO_LINUS_LINK.trim_start_matches("https://")}));
        assert_eq!(by_link, linus, "a signal.me link, without https:// too");
        let dm = ok(h, json!({"method": "open_dm", "member": linus}));
        assert!(dm.as_str().is_some());

        // Webhooks: Ada's app takes posts; we make one into #general.
        assert!(ok(h, json!({"method": "webhook_hosts", "server": sid})).as_array().unwrap().is_empty());
        ok(h, json!({"method": "demo.webhooks"}));
        assert!(wait_for(|| !ok(h, json!({"method": "webhook_hosts", "server": sid})).as_array().unwrap().is_empty()));
        let host = ok(h, json!({"method": "webhook_hosts", "server": sid}))[0].clone();
        assert_eq!((host["name"].as_str(), host["base_url"].as_str()), (Some("Ada"), Some("https://hooks.night-owls.example")));
        let gid_general = channel_named(h, &sid, "general")["id"].as_str().unwrap().to_string();
        assert!(err(h, json!({"method": "create_webhook", "server": sid, "channel": gid_general, "name": " ", "host": host["aci"]})).contains("name"));
        let hook = ok(h, json!({"method": "create_webhook", "server": sid, "channel": gid_general, "name": "Builds", "host": host["aci"]}));
        let (wid, token) = (hook["id"].as_str().unwrap().to_string(), hook["token"].as_str().unwrap().to_string());
        assert_eq!(hook["url"].as_str(), Some(format!("https://hooks.night-owls.example/api/webhooks/{wid}/{token}").as_str()));
        assert!(wait_for(|| ok(h, json!({"method": "webhooks", "server": sid}))[0]["channel_name"] == "general"));
        ok(h, json!({"method": "demo.webhooks", "id": wid, "token": token, "content": "Build passed", "username": "CI"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"] == "Build passed" && m["webhook"] == "CI")));
        ok(h, json!({"method": "delete_webhook", "server": sid, "id": wid}));
        assert!(ok(h, json!({"method": "webhooks", "server": sid})).as_array().unwrap().is_empty());

        // Slash commands: Ada's app answers them, quoting the question.
        ok(h, json!({"method": "demo.commands"}));
        let we = ok(h, json!({"method": "commands", "server": sid, "prefix": "/we"}));
        assert_eq!((we[0]["name"].as_str(), we[0]["bot_name"].as_str(), we[0]["usage"].as_str()), (Some("weather"), Some("Ada"), Some("[city] [units]")), "{we}");
        let ada = we[0]["bot"].as_str().unwrap().to_string();
        let all = ok(h, json!({"method": "commands", "server": sid, "prefix": ""}));
        assert_eq!(all.as_array().unwrap().len(), 9);
        // Typed options: the hint, and the answer from them.
        let hint = ok(h, json!({"method": "command_hint", "group": general, "text": "/weather Paris units: f"}));
        assert_eq!((hint["current"].as_str(), hint["choices"][0].as_str(), hint["problem"].as_str()), (Some("units"), Some("fahrenheit"), Some("units is one of: celsius, fahrenheit")), "{hint}");
        assert!(ok(h, json!({"method": "command_hint", "group": general, "text": "hello"})).is_null());
        ok(h, json!({"method": "send_text", "group": general, "text": "/weather Paris units: fahrenheit"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"].as_str().is_some_and(|b| b.starts_with("🌙 Paris: clear skies tonight, 48°F")))));
        ok(h, json!({"method": "send_text", "group": general, "text": "/roll sides: 7"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["ephemeral"] == true && m["body"].as_str().is_some_and(|b| b.contains("sides is one of")))));
        // Limited to #memes: not offered in #general, even to the owner.
        let memes = channel_named(h, &sid, "memes");
        assert!(err(h, json!({"method": "set_command_access", "server": sid, "name": "weather", "roles": ["nope"]})).contains("no such role"));
        ok(h, json!({"method": "set_command_access", "server": sid, "name": "weather", "channels": [memes["id"]]}));
        // The bots' commands (built-in ones are offered too: slash_builtin.rs).
        let here = |g: &str| ok(h, json!({"method": "commands", "server": sid, "prefix": "", "group": g})).as_array().unwrap().iter().filter(|c| c["builtin"] != true).map(|c| c["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(!here(&general).contains(&"weather".to_string()) && here(&general).len() == 8, "{:?}", here(&general));
        assert!(here(memes["group"].as_str().unwrap()).contains(&"weather".to_string()));
        assert_eq!(ok(h, json!({"method": "commands", "server": sid, "prefix": "/we"}))[0]["access"], "Everyone · #memes");
        ok(h, json!({"method": "set_command_access", "server": sid, "name": "weather"}));
        assert_eq!(here(&general).len(), 9);
        assert!(all.as_array().unwrap().iter().any(|c| c["name"] == "quote" && c["kind"] == "message"), "{all}");
        let bad = json!([{"name": "Bad Name!"}]);
        assert!(err(h, json!({"method": "register_commands", "server": sid, "bot": ada, "commands": [{"name": "x", "kind": "sideways"}]})).contains("kind"));
        assert!(err(h, json!({"method": "register_commands", "server": sid, "bot": ada, "commands": bad})).contains("command name"));
        ok(h, json!({"method": "send_text", "group": general, "text": "/weather Paris"}));
        assert!(wait_for(|| msgs(&general)
            .iter()
            .any(|m| m["body"].as_str().is_some_and(|b| b.starts_with("🌙 Paris")) && m["quote"]["text"].as_str().is_some_and(|q| q.starts_with("/weather")))));
        // /vote: Ada answers with buttons; pressing one gets her reply.
        ok(h, json!({"method": "send_text", "group": general, "text": "/vote owls or bats?"}));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["buttons"].as_array().is_some_and(|b| b.len() == 2))));
        let vote = msgs(&general).into_iter().find(|m| m["buttons"].as_array().is_some_and(|b| b.len() == 2)).unwrap();
        assert_eq!((vote["buttons"][0]["label"].as_str(), vote["buttons"][0]["style"].as_str()), (Some("Yes"), Some("success")), "{vote}");
        let press = |id: &str| json!({"method": "press_button", "group": general, "author": vote["author"], "sent_at": vote["sent_at"], "id": id});
        assert!(err(h, press("maybe")).len() > 0);
        ok(h, press("yes"));
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"].as_str().is_some_and(|b| b.ends_with("voted yes ✅")))));
        ok(h, json!({"method": "register_commands", "server": sid, "bot": ada, "commands": []}));
        assert!(ok(h, json!({"method": "commands", "server": sid})).as_array().unwrap().is_empty());

        // Someone else's sticker pack, added from their sticker.
        let st = ok(h, json!({"method": "demo.stickers"}));
        assert_eq!(ok(h, json!({"method": "demo.stickers"})), st, "once");
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["sent_at"] == st["sent_at"] && m["sticker"]["pack"]["pack_id"] == st["pack_id"])));
        // (The mock keeps no pack titles, so the app asks for one.)
        let info = ok(h, json!({"method": "sticker_pack", "pack_id": st["pack_id"], "pack_key": st["pack_key"]}));
        assert_eq!(info["stickers"].as_array().map(Vec::len), Some(3));
        ok(h, json!({"method": "add_sticker_pack", "server": sid, "pack_id": st["pack_id"], "pack_key": st["pack_key"], "title": " Night Birds "}));
        ok(h, json!({"method": "add_sticker_pack", "server": sid, "pack_id": st["pack_id"], "pack_key": st["pack_key"], "title": "again"}));
        let packs = ok(h, json!({"method": "manifest", "server": sid}))["sticker_packs"].clone();
        let ours: Vec<_> = packs.as_array().unwrap().iter().filter(|p| p["pack"]["pack_id"] == st["pack_id"]).collect();
        assert_eq!((ours.len(), ours[0]["title"].as_str()), (1, Some("Night Birds")), "added once: {packs}");
        assert!(ok(h, json!({"method": "channel_follows", "server": copy})).as_array().unwrap().is_empty());
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["mentions_me"] == true && m["pinned"] == true)));
        let linked = msgs(&general).into_iter().find(|m| m["mentions_me"] == true).unwrap();
        assert!(linked["previews"][0]["url"].as_str().unwrap().starts_with("https://"));
        assert!(msgs(&general).iter().any(|m| m["poll"]["question"] == "Snack for the 2am build?"));
        let events = ok(h, json!({"method": "events", "server": sid}));
        let party = events.as_array().unwrap().iter().find(|e| e["name"] == "2am build watch party").unwrap().clone();
        assert_eq!(party["channel_name"], "general");
        assert_eq!(party["status"], "scheduled");
        assert!(wait_for(|| ok(h, json!({"method": "events", "server": sid}))[0]["interested"].as_u64() >= Some(1)
            || ok(h, json!({"method": "events", "server": sid})).as_array().unwrap().iter().any(|e| e["interested"] == 1)));
        let request = || {
            let home = ok(h, json!({"method": "channels", "server": "home"}));
            home["categories"][0]["channels"].as_array().unwrap().iter().find(|c| c["kind"] == "dm" && c["request"] == true).cloned()
        };
        assert!(wait_for(|| request().is_some()));
        let dm = request().unwrap();
        let dm_group = dm["group"].as_str().unwrap().to_string();
        assert_eq!(dm["name"], "Linus");
        assert!(dm["peer"].as_str().is_some_and(|p| p.len() == 36));
        assert!(err(h, json!({"method": "answer_request", "group": dm_group, "answer": "maybe"})).contains("unknown answer"));
        assert!(err(h, json!({"method": "answer_request", "group": general, "answer": "accept"})).contains("1:1"));
        ok(h, json!({"method": "answer_request", "group": dm_group, "answer": "accept"}));
        assert!(request().is_none());

        // DMs: open one, set its timer, block and unblock, delete it.
        let ada = msgs(&general).into_iter().find(|m| m["author_name"] == "Ada").unwrap()["author"].as_str().unwrap().to_string();
        let ada_dm = ok(h, json!({"method": "open_dm", "member": ada})).as_str().unwrap().to_string();
        ok(h, json!({"method": "set_dm_timer", "group": ada_dm, "seconds": 300}));
        assert!(err(h, json!({"method": "set_dm_timer", "group": general, "seconds": 300})).contains("1:1"));
        let home_dm = |g: &str| {
            let home = ok(h, json!({"method": "channels", "server": "home"}));
            home["categories"][0]["channels"].as_array().unwrap().iter().find(|c| c["group"] == g).cloned()
        };
        assert!(wait_for(|| home_dm(&ada_dm).is_some_and(|c| c["disappearing"] == 300)));
        ok(h, json!({"method": "send_text", "group": ada_dm, "text": "hi"}));
        assert!(msgs(&ada_dm).iter().any(|m| m["expires_in"] == 300));
        ok(h, json!({"method": "set_blocked", "member": ada}));
        assert!(ok(h, json!({"method": "blocked"})).as_array().unwrap().iter().any(|b| b["aci"] == ada && b["name"] == "Ada"));
        assert!(home_dm(&ada_dm).unwrap()["blocked"] == true);
        ok(h, json!({"method": "set_blocked", "member": ada, "blocked": false}));
        assert!(ok(h, json!({"method": "blocked"})).as_array().unwrap().is_empty());
        let digits = ok(h, json!({"method": "safety_number", "member": ada}));
        assert!(digits.as_str().is_some_and(|d| d.len() == 60 && d.bytes().all(|b| b.is_ascii_digit())), "{digits}");
        ok(h, json!({"method": "ack_safety", "member": ada}));
        assert!(home_dm(&ada_dm).unwrap()["safety_changed"] == false);
        ok(h, json!({"method": "delete_chat", "group": ada_dm}));
        assert!(wait_for(|| home_dm(&ada_dm).is_none()));

        // Notification settings round trip, including "until turned off".
        ok(h, json!({"method": "set_notify", "target": general, "level": "mentions", "forever": true}));
        let n = ok(h, json!({"method": "notify_setting", "target": general}));
        assert_eq!((n["level"].as_str(), n["forever"].as_bool(), n["muted"].as_bool()), (Some("mentions"), Some(true), Some(true)));
        assert!(n["muted_until"].is_null());
        assert!(wait_for(|| channel_named(h, &sid, "general")["muted"] == true));
        ok(h, json!({"method": "set_notify", "target": sid, "level": "all", "muted_until": 1}));
        assert_eq!(ok(h, json!({"method": "notify_setting", "target": sid}))["muted"], false);
        assert!(err(h, json!({"method": "set_notify", "target": "", "level": "all"})).contains("target"));
        assert!(err(h, json!({"method": "set_notify", "target": sid, "level": "loud"})).contains("bad request"));

        // Search, scoped to the server and everywhere.
        let hits = ok(h, json!({"method": "search", "query": "has:poll", "scope": sid}));
        assert!(hits.as_array().unwrap().iter().any(|x| x["message"]["poll"]["question"] == "Snack for the 2am build?"));
        assert!(!ok(h, json!({"method": "search", "query": "owl"})).as_array().unwrap().is_empty());
        assert!(err(h, json!({"method": "search", "query": "x".repeat(2000)})).contains("shorter"));

        // The quick switcher: switcher.rs's tests.

        stop(h);
    }

    #[test]
    fn events_timeouts_slowmode_and_voice() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let general = channel_named(h, &sid, "general");
        let (gid, group) = (general["id"].as_str().unwrap().to_string(), general["group"].as_str().unwrap().to_string());

        // Events: create, edit, interest, cancel, delete.
        let start = guild_core::ids::now_ms() + 3_600_000;
        assert!(err(h, json!({"method": "create_event", "server": sid, "name": " ", "start": start})).contains("name"));
        let id = ok(h, json!({"method": "create_event", "server": sid, "name": "Standup", "start": start, "channel": gid}));
        let id = id.as_str().unwrap().to_string();
        let event = |h| ok(h, json!({"method": "events", "server": sid})).as_array().unwrap().iter().find(|e| e["id"] == id).cloned();
        assert_eq!(event(h).unwrap()["channel_name"], "general");
        assert_eq!(event(h).unwrap()["can_manage"], true);
        ok(h, json!({"method": "edit_event", "server": sid, "id": id, "name": "Standup!", "start": start, "location": "  the roof "}));
        let e = event(h).unwrap();
        assert_eq!((e["name"].as_str(), e["location"].as_str(), e["channel"].is_null()), (Some("Standup!"), Some("the roof"), true));
        ok(h, json!({"method": "set_interested", "server": sid, "id": id}));
        assert_eq!(event(h).unwrap()["me_interested"], true);
        ok(h, json!({"method": "cancel_event", "server": sid, "id": id}));
        assert_eq!(event(h).unwrap()["status"], "cancelled");
        ok(h, json!({"method": "cancel_event", "server": sid, "id": id, "delete": true}));
        assert!(event(h).is_none());

        // Threads: on a message, listed, replied in, renamed, archived, deleted.
        let root_at = ok(h, json!({"method": "send_text", "group": group, "text": "thread me"})).as_u64().unwrap();
        let me = ok(h, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        let tid = ok(h, json!({"method": "create_thread", "group": group, "author": me, "sent_at": root_at, "name": "ideas"}));
        let tid = tid.as_str().unwrap().to_string();
        assert!(err(h, json!({"method": "create_thread", "group": group, "author": me, "sent_at": root_at, "name": "again"})).contains("already"));
        let reply_at = ok(h, json!({"method": "send_in_thread", "server": sid, "id": tid, "text": "first!"}));
        ok(h, json!({"method": "send_in_thread", "server": sid, "id": tid, "text": "second", "group": group,
                     "reply_to": {"author": me, "sent_at": reply_at}}));
        let thread = ok(h, json!({"method": "thread_messages", "server": sid, "id": tid}));
        let bodies: Vec<_> = thread.as_array().unwrap().iter().map(|m| m["body"].as_str().unwrap().to_string()).collect();
        assert_eq!(bodies, ["thread me", "first!", "second"]);
        let msgs = ok(h, json!({"method": "messages", "group": group, "limit": 20}));
        assert!(!msgs.as_array().unwrap().iter().any(|m| m["body"] == "first!"), "replies stay out of the channel");
        assert!(msgs.as_array().unwrap().iter().any(|m| m["sent_at"] == root_at && m["thread"]["name"] == "ideas"));
        let threads = ok(h, json!({"method": "threads", "group": group}));
        assert_eq!(threads[0]["count"], 2);
        assert_eq!(threads[0]["can_manage"], true);
        ok(h, json!({"method": "edit_thread", "server": sid, "id": tid, "name": "big ideas", "archived": true}));
        let t = &ok(h, json!({"method": "threads", "group": group}))[0];
        assert_eq!((t["name"].as_str(), t["archived"].as_bool()), (Some("big ideas"), Some(true)));
        ok(h, json!({"method": "delete_thread", "server": sid, "id": tid}));
        assert!(ok(h, json!({"method": "threads", "group": group})).as_array().unwrap().is_empty());

        // Forums: a channel of posts with tags.
        let fid = ok(h, json!({"method": "create_channel", "server": sid, "name": "help", "forum": true, "tags": ["bug", "question"]}));
        let forum = channel_named(h, &sid, "help");
        assert_eq!(forum["kind"], "forum");
        assert_eq!(forum["tags"], json!(["bug", "question"]));
        let settings = ok(h, json!({"method": "channel_settings", "server": sid, "channel": fid}));
        assert_eq!((settings["forum"].as_bool(), settings["tags"].clone()), (Some(true), json!(["bug", "question"])));
        let fgroup = forum["group"].as_str().unwrap().to_string();
        assert!(wait_for(|| channel_named(h, &sid, "help")["joined"] == true));
        assert!(err(h, json!({"method": "send_text", "group": fgroup, "text": "loose message"})).len() > 0);
        let post = ok(h, json!({"method": "create_post", "group": fgroup, "title": "Build fails", "body": "on step 3", "tags": ["bug"]}));
        let post = post.as_str().unwrap().to_string();
        let posts = ok(h, json!({"method": "threads", "group": fgroup}));
        assert_eq!(posts[0]["name"], "Build fails");
        assert_eq!(posts[0]["tags"], json!(["bug"]));
        ok(h, json!({"method": "set_thread_tags", "server": sid, "id": post, "tags": ["question"]}));
        assert_eq!(ok(h, json!({"method": "threads", "group": fgroup}))[0]["tags"], json!(["question"]));
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": fid, "tags": ["bug", "question", "idea"]}));
        assert_eq!(channel_named(h, &sid, "help")["tags"], json!(["bug", "question", "idea"]));

        // Media channels: posts need an image or video, which is their cover.
        let mid = ok(h, json!({"method": "create_channel", "server": sid, "name": "art", "media": true, "tags": ["sketch"]}));
        assert_eq!(channel_named(h, &sid, "art")["kind"], "media");
        let ms = ok(h, json!({"method": "channel_settings", "server": sid, "channel": mid}));
        assert_eq!((ms["media"].as_bool(), ms["forum"].as_bool()), (Some(true), Some(true)));
        let mgroup = channel_named(h, &sid, "art")["group"].as_str().unwrap().to_string();
        assert!(wait_for(|| channel_named(h, &sid, "art")["joined"] == true));
        assert!(err(h, json!({"method": "create_post", "group": mgroup, "title": "Words only"})).contains("image or video"));
        let mdir = std::env::temp_dir().join(format!("guild-ffi-media-{}", std::process::id()));
        std::fs::create_dir_all(&mdir).unwrap();
        let owl = mdir.join("owl.png");
        std::fs::write(&owl, guild_core::png::draw_emoji(64, 0x3D5AFE, guild_core::png::Face::Star)).unwrap();
        let notes = mdir.join("notes.txt");
        std::fs::write(&notes, "not a picture").unwrap();
        assert!(err(h, json!({"method": "create_media_post", "group": mgroup, "title": "Notes", "path": notes})).len() > 0);
        assert!(err(h, json!({"method": "create_media_post", "group": mgroup, "title": "Owl", "path": "owl.png"})).contains("absolute"));
        ok(h, json!({"method": "create_media_post", "group": mgroup, "title": "Owl", "body": "first try", "tags": ["sketch"], "path": owl}));
        assert!(wait_for(|| ok(h, json!({"method": "threads", "group": mgroup}))[0]["cover"]["content_type"] == "image/png"));
        assert_eq!(ok(h, json!({"method": "threads", "group": mgroup}))[0]["tags"], json!(["sketch"]));
        let _ = std::fs::remove_dir_all(&mdir);
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": mid, "media": false}));
        assert_ne!(channel_named(h, &sid, "art")["kind"], "media");

        // Age-restricted channels: a gate until we say we're 18 or over.
        let lid = ok(h, json!({"method": "create_channel", "server": sid, "name": "late-night", "age_restricted": true}));
        assert_eq!(channel_named(h, &sid, "late-night")["age_restricted"], true);
        assert_eq!(ok(h, json!({"method": "channel_settings", "server": sid, "channel": lid}))["age_restricted"], true);
        if channel_named(h, &sid, "late-night")["age_gate"] == true {
            let lgroup = channel_named(h, &sid, "late-night")["group"].as_str().unwrap().to_string();
            assert!(ok(h, json!({"method": "messages", "group": lgroup, "limit": 10})).as_array().unwrap().is_empty());
        }
        ok(h, json!({"method": "confirm_age"}));
        assert_eq!(channel_named(h, &sid, "late-night")["age_gate"], false);
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": lid, "age_restricted": false}));
        assert_eq!(channel_named(h, &sid, "late-night")["age_restricted"], false);

        // AutoMod: blocked words, exempt roles, and the error a send gets.
        ok(h, json!({"method": "set_automod", "server": sid, "words": ["darn", "heck*"]}));
        assert_eq!(ok(h, json!({"method": "channels", "server": sid}))["automod_words"], json!(["darn", "heck*"]));
        assert_eq!(ok(h, json!({"method": "server_settings", "server": sid}))["automod_words"], json!(["darn", "heck*"]));
        let out: Value = serde_json::from_str(&call(h, &json!({"method": "send_text", "group": group, "text": "oh hecking build"}).to_string())).unwrap();
        // The owner may be exempt; when not, the error says which word.
        if out.get("err").is_some() {
            assert_eq!(out["code"], "automod", "{out}");
        }
        ok(h, json!({"method": "set_automod", "server": sid, "words": []}));

        // AutoMod's actions: mention spam, alerts, timeouts and who acts.
        assert!(err(h, json!({"method": "set_automod_actions", "server": sid, "mention_limit": 0})).contains("one mention"));
        assert!(err(h, json!({"method": "set_automod_actions", "server": sid, "timeout_secs": 0})).contains("28 days"));
        assert!(err(h, json!({"method": "set_automod_actions", "server": sid, "alert_channel": "nope"})).contains("channel"));
        ok(h, json!({"method": "set_automod_actions", "server": sid, "mention_limit": 5, "alert_channel": gid, "timeout_secs": 600}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!((st["automod_mention_limit"].as_u64(), st["automod_alert_channel"].as_str(), st["automod_timeout_secs"].as_u64()), (Some(5), Some(gid.as_str()), Some(600)));
        assert!(st["automod_responder"].is_null());
        ok(h, json!({"method": "set_automod_actions", "server": sid}));
        assert!(ok(h, json!({"method": "server_settings", "server": sid}))["automod_mention_limit"].is_null());

        // Preset lists, allowed words and the spam rule.
        let presets = ok(h, json!({"method": "automod_presets"}));
        let prof = presets.as_array().unwrap().iter().find(|p| p["id"] == "profanity").unwrap().clone();
        assert!(prof["label"] == "Profanity" && prof["words"].as_u64().unwrap() > 10, "{presets}");
        assert!(err(h, json!({"method": "set_automod_filters", "server": sid, "presets": ["slurs"]})).contains("preset"));
        ok(h, json!({"method": "set_automod_filters", "server": sid, "presets": ["profanity"], "allow": [" Dickhead "], "spam": true}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!((st["automod_presets"].clone(), st["automod_allow"].clone(), st["automod_spam"].clone()), (json!(["profanity"]), json!(["dickhead"]), json!(true)));
        ok(h, json!({"method": "set_automod_filters", "server": sid}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!((st["automod_presets"].clone(), st["automod_spam"].clone()), (json!([]), json!(false)));

        // Onboarding questions: only roles with no powers may be handed out.
        let artist = ok(h, json!({"method": "create_role", "server": sid, "name": "Artist", "color": 0xFF6B6B}));
        let helper = ok(h, json!({"method": "create_role", "server": sid, "name": "Helper", "permissions": ["kick_members"]}));
        let os = ok(h, json!({"method": "onboarding_settings", "server": sid}));
        let offered: Vec<_> = os["roles"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect();
        assert!(offered.contains(&artist) && !offered.contains(&helper), "{os}");
        assert_eq!(os["max_options"], 50);
        let q = |role: &Value| json!([{"id": "", "title": "What brings you here?", "multiple": true, "required": false,
            "options": [{"id": "", "label": "Art", "emoji": "🎨", "roles": [role]}, {"id": "", "label": "Just chatting"}]}]);
        assert!(err(h, json!({"method": "set_onboarding", "server": sid, "questions": q(&helper)})).contains("permissions"));
        ok(h, json!({"method": "set_onboarding", "server": sid, "questions": q(&artist)}));
        let os = ok(h, json!({"method": "onboarding_settings", "server": sid}));
        let qs = os["questions"].as_array().unwrap();
        assert!(!qs[0]["id"].as_str().unwrap().is_empty() && !qs[0]["options"][1]["id"].as_str().unwrap().is_empty(), "ids filled in");
        assert_eq!(ok(h, json!({"method": "channels", "server": sid}))["must_onboard"], false, "managers never have to");
        let art = qs[0]["options"][0]["id"].as_str().unwrap().to_string();
        ok(h, json!({"method": "answer_onboarding", "server": sid, "answers": {qs[0]["id"].as_str().unwrap(): [art]}}));
        let o = ok(h, json!({"method": "onboarding", "server": sid}));
        assert_eq!((o["done"].as_bool(), o["questions"][0]["options"][0]["selected"].as_bool()), (Some(true), Some(true)));
        ok(h, json!({"method": "set_onboarding", "server": sid, "questions": []}));

        // Rules screening.
        ok(h, json!({"method": "set_rules", "server": sid, "rules": ["Be kind", " ", "No spoilers without ||tags||"]}));
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!(st["rules"], json!(["Be kind", "No spoilers without ||tags||"]));
        assert_eq!(ok(h, json!({"method": "channels", "server": sid}))["rules"], st["rules"]);
        ok(h, json!({"method": "agree_to_rules", "server": sid}));
        assert_eq!(ok(h, json!({"method": "channels", "server": sid}))["must_agree"], false);

        // Channel overrides: deny sending to everyone in #general, allow it
        // back for one role. Only channel-scoped permissions stick.
        let gen_id = channel_named(h, &sid, "general")["id"].as_str().unwrap().to_string();
        assert!(ok(h, json!({"method": "channel_overrides", "server": sid, "channel": gen_id})).as_array().unwrap().is_empty());
        assert!(err(h, json!({"method": "set_channel_override", "server": sid, "channel": gen_id, "target_kind": "planet"})).contains("everyone"));
        assert!(err(h, json!({"method": "set_channel_override", "server": sid, "channel": gen_id, "target_kind": "everyone", "deny": ["fly"]})).contains("unknown permission"));
        ok(h, json!({"method": "set_channel_override", "server": sid, "channel": gen_id, "target_kind": "everyone",
                     "deny": ["send_messages", "add_reactions", "kick_members"]}));
        let role = ok(h, json!({"method": "create_role", "server": sid, "name": "Speakers"}));
        let role = role.as_str().map(String::from).unwrap_or_else(|| role["id"].as_str().unwrap().to_string());
        ok(h, json!({"method": "set_channel_override", "server": sid, "channel": gen_id, "target_kind": "role", "target_id": role,
                     "allow": ["send_messages"]}));
        let ovs = ok(h, json!({"method": "channel_overrides", "server": sid, "channel": gen_id}));
        let ovs = ovs.as_array().unwrap();
        assert_eq!(ovs.len(), 2, "{ovs:?}");
        let every = ovs.iter().find(|o| o["kind"] == "everyone").unwrap();
        assert_eq!(every["deny"], json!(["send_messages", "add_reactions"]));
        assert!(ovs.iter().any(|o| o["kind"] == "role" && o["name"] == "Speakers" && o["allow"] == json!(["send_messages"])));
        // The owner still may; can_react is there for the reaction picker.
        let g = channel_named(h, &sid, "general");
        assert!(g["can_send"].is_boolean() && g["can_react"].is_boolean(), "{g}");
        for (kind, id) in [("everyone", String::new()), ("role", role.clone())] {
            ok(h, json!({"method": "set_channel_override", "server": sid, "channel": gen_id, "target_kind": kind, "target_id": id}));
        }
        assert!(ok(h, json!({"method": "channel_overrides", "server": sid, "channel": gen_id})).as_array().unwrap().is_empty());

        // @role mentions: a mentionable role shows up for the composer.
        let crew = ok(h, json!({"method": "create_role", "server": sid, "name": "Crew", "mentionable": true}));
        let crew = crew.as_str().unwrap().to_string();
        let offered = ok(h, json!({"method": "mention_candidates", "group": g["group"], "query": "", "limit": 30}));
        let kinds: Vec<(&str, &str)> = offered.as_array().unwrap().iter().map(|c| (c["kind"].as_str().unwrap(), c["name"].as_str().unwrap())).collect();
        assert!(kinds.contains(&("role", "Crew")), "{offered}");
        assert!(kinds.contains(&("everyone", "everyone")), "the owner may @everyone: {offered}");
        let members = ok(h, json!({"method": "members", "server": sid}));
        assert!(members["roles"].as_array().unwrap().iter().any(|r| r["id"] == crew.as_str() && r["mentionable"] == true));
        ok(h, json!({"method": "edit_role", "server": sid, "role": crew, "mentionable": false}));
        let members = ok(h, json!({"method": "members", "server": sid}));
        assert!(members["roles"].as_array().unwrap().iter().any(|r| r["id"] == crew.as_str() && r["mentionable"] == false));
        let at = ok(h, json!({"method": "send_text", "group": group, "text": "@everyone build is green"}));
        assert!(wait_for(|| {
            let ms = ok(h, json!({"method": "messages", "group": group, "limit": 20}));
            ms.as_array().unwrap().iter().any(|m| m["sent_at"] == at && m["group_mentions"].as_array().is_some_and(|g| !g.is_empty()))
        }));

        // Animated emoji: an APNG is kept animated; a GIF is turned away.
        let png = guild_core::png::encode_rgba(4, 4, &[200u8; 64]);
        let mut apng = png[..33].to_vec();
        apng.extend_from_slice(&[0, 0, 0, 8]);
        apng.extend_from_slice(b"acTL");
        apng.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        apng.extend_from_slice(&png[33..]);
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        ok(h, json!({"method": "upload_emoji", "server": sid, "emoji": [{"name": "spinny", "image": b64(&apng), "fallback": "🌀"}]}));
        assert!(wait_for(|| ok(h, json!({"method": "animated_emoji", "server": sid})).as_array().unwrap().iter().any(|n| n == "spinny")));
        // Nothing bridged, so none of other servers'.
        assert_eq!(ok(h, json!({"method": "guest_emoji", "server": sid})), json!([]));
        let gif = err(h, json!({"method": "upload_emoji", "server": sid, "emoji": [{"name": "gifty", "image": b64(b"GIF89a\x01\x00\x01\x00"), "fallback": "🌀"}]}));
        assert!(gif.contains("GIF"), "{gif}");

        // Invite links. (The demo's starts on, for its directory listing.)
        ok(h, json!({"method": "set_invites", "server": sid, "mode": "off"}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["invite_link"].is_null()));
        assert!(err(h, json!({"method": "set_invites", "server": sid, "mode": "sometimes"})).contains("approval"));
        ok(h, json!({"method": "set_invites", "server": sid, "mode": "approval"}));
        assert!(wait_for(|| link_opens(h, &sid)));
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        assert_eq!(tree["invites"], "approval");
        let link = tree["invite_link"].as_str().unwrap().to_string();
        let p = ok(h, json!({"method": "preview_invite", "url": link}));
        assert_eq!((p["joined"].as_bool(), p["approval"].as_bool()), (Some(true), Some(true)), "{p}");
        // The group's id, never its master key.
        assert!(p["group"].is_string() && p.get("master_key").is_none() && !p.to_string().contains("master"), "{p}");
        assert!(err(h, json!({"method": "preview_invite", "url": "javascript:alert(1)"})).contains("https"));
        assert!(ok(h, json!({"method": "join_requests", "server": sid})).as_array().unwrap().is_empty());
        ok(h, json!({"method": "reset_invite_link", "server": sid}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["invite_link"].as_str().is_some_and(|l| l != link)));
        assert!(err(h, json!({"method": "preview_invite", "url": link})).len() > 0);

        // Its limits: a use count and an expiry, shown in the tree.
        assert!(err(h, json!({"method": "set_invite_limits", "server": sid, "max_uses": 0})).contains("one use"));
        assert!(err(h, json!({"method": "set_invite_limits", "server": sid, "expires_at": 1})).contains("passed"));
        let later = guild_core::ids::now_ms() + 3_600_000;
        ok(h, json!({"method": "set_invite_limits", "server": sid, "expires_at": later, "max_uses": 5}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["invite_max_uses"] == 5));
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        assert_eq!((tree["invite_expires_at"].as_u64(), tree["invite_uses"].as_u64()), (Some(later), Some(0)));
        assert_eq!(tree["invite_live"], true);
        assert!(tree["invite_link"].is_string());
        ok(h, json!({"method": "set_invite_limits", "server": sid, "expires_at": null, "max_uses": null}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": sid}))["invite_max_uses"].is_null()));

        // Invites: codes on the link, each with its own limits.
        let url = ok(h, json!({"method": "create_invite_code", "server": sid, "max_uses": 3})).as_str().unwrap().to_string();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let code = &tree["invite_codes"][0];
        assert_eq!((code["url"].as_str(), code["max_uses"].as_u64(), code["uses"].as_u64(), code["live"].as_bool(), code["mine"].as_bool()), (Some(url.as_str()), Some(3), Some(0), Some(true), Some(true)), "{code}");
        assert_ne!(url, tree["invite_link"].as_str().unwrap());
        let p = ok(h, json!({"method": "preview_invite", "url": url}));
        assert_eq!(p["joined"], true, "a code's link previews as the server's");
        assert!(err(h, json!({"method": "create_invite_code", "server": sid, "expires_at": 1})).contains("passed"));
        ok(h, json!({"method": "delete_invite_code", "server": sid, "code": code["code"]}));
        assert!(ok(h, json!({"method": "channels", "server": sid}))["invite_codes"].as_array().unwrap().is_empty());
        assert!(err(h, json!({"method": "delete_invite_code", "server": sid, "code": "AAAAAAAA"})).contains("no such invite"));
        ok(h, json!({"method": "set_invites", "server": sid, "mode": "off"}));
        assert!(err(h, json!({"method": "create_invite_code", "server": sid})).len() > 0, "needs the link on");

        // The audit log has all of that, newest first.
        let log = ok(h, json!({"method": "audit_log", "server": sid}));
        let kinds: Vec<_> = log.as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect();
        assert!(kinds.iter().any(|k| k == "thread_delete"), "{kinds:?}");
        assert!(kinds.iter().any(|k| k == "thread_create") && kinds.iter().any(|k| k == "event_create"), "{kinds:?}");

        // Slowmode on a channel, shown in its view and settings.
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": gid, "slowmode": 30}));
        assert_eq!(channel_named(h, &sid, "general")["slowmode"], 30);
        assert_eq!(ok(h, json!({"method": "channel_settings", "server": sid, "channel": gid}))["slowmode"], 30);

        // Timeouts: Ada, for an hour, then lifted.
        let ada = ok(h, json!({"method": "members", "server": sid}))["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|s| s["members"].as_array().unwrap().clone())
            .find(|m| m["name"] == "Ada")
            .unwrap()["aci"]
            .as_str()
            .unwrap()
            .to_string();
        let ada_until = || {
            ok(h, json!({"method": "members", "server": sid}))["sections"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|s| s["members"].as_array().unwrap().clone())
                .find(|m| m["aci"] == ada)
                .unwrap()["timed_out_until"]
                .clone()
        };
        ok(h, json!({"method": "timeout_member", "server": sid, "member": ada, "until": start}));
        assert_eq!(ada_until(), start);
        ok(h, json!({"method": "timeout_member", "server": sid, "member": ada, "until": 1})); // the past: lifted
        assert!(ada_until().is_null());

        // Voice messages are attachments marked voice.
        let dir = std::env::temp_dir().join(format!("guild-ffi-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("voice-message.m4a");
        std::fs::write(&file, b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov").unwrap();
        let at = ok(h, json!({"method": "send_voice", "group": group, "path": file.to_string_lossy()}));
        let msgs = ok(h, json!({"method": "messages", "group": group, "limit": 10}));
        let m = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap();
        assert_eq!(m["attachments"][0]["voice"], true);
        assert!(err(h, json!({"method": "send_voice", "group": group, "path": "voice.m4a"})).contains("absolute"));
        let _ = std::fs::remove_dir_all(&dir);
        stop(h);
    }

    #[test]
    fn gifs_vanity_and_discovery() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let memes = channel_named(h, &sid, "memes")["group"].as_str().unwrap().to_string();
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        let msgs = |g: &str| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().clone();

        // Favourite GIFs: Grace's owl in #memes.
        let owl = msgs(&memes).into_iter().find(|m| m["attachments"][0]["content_type"] == "image/gif").expect("the demo's GIF");
        // Which of its files may be saved is core's, for both apps.
        assert_eq!(owl["actions"]["save_gifs"], json!([0]), "{owl}");
        let r = json!({"group": memes, "author": owl["author"], "sent_at": owl["sent_at"]});
        let save = |index: usize| json!({"method": "save_gif", "group": r["group"], "author": r["author"], "sent_at": r["sent_at"], "index": index});
        assert!(err(h, save(3)).contains("no such file"));
        let gif = ok(h, save(0));
        assert!(std::path::Path::new(gif["path"].as_str().unwrap()).exists(), "{gif}");
        assert_eq!(ok(h, save(0))["id"], gif["id"], "saving again keeps one");
        assert_eq!(ok(h, json!({"method": "gifs"})).as_array().map(Vec::len), Some(1));
        let at = ok(h, json!({"method": "send_gif", "group": general, "id": gif["id"]}));
        let sent = msgs(&general).into_iter().find(|m| m["sent_at"] == at).unwrap();
        assert_eq!((sent["attachments"][0]["content_type"].as_str(), sent["attachments"][0]["gif"].as_bool()), (Some("image/gif"), Some(true)), "{sent}");
        ok(h, json!({"method": "remove_gif", "id": gif["id"]}));
        assert!(ok(h, json!({"method": "gifs"})).as_array().unwrap().is_empty());
        assert!(err(h, json!({"method": "remove_gif", "id": gif["id"]})).contains("no such GIF"));

        // The vanity name, the listing and the directory.
        let st = ok(h, json!({"method": "server_settings", "server": sid}));
        assert_eq!(st["vanity"], "nightowls.01");
        assert_eq!(st["vanity_host"]["name"], "Ada");
        assert_eq!(st["listing"]["tags"], json!(["builds", "late-night", "owls"]));
        let ann = channel_named(h, &sid, "announcements");
        assert_eq!(st["directories"], json!([ann["id"]]));
        assert_eq!(ok(h, json!({"method": "channel_settings", "server": sid, "channel": ann["id"]}))["directory"], true);
        let dirs = ok(h, json!({"method": "directories"}));
        assert_eq!((dirs[0]["channel"].as_str(), dirs[0]["group"].as_str()), (Some("announcements"), ann["group"].as_str()), "{dirs}");
        let found = ok(h, json!({"method": "discover", "query": ""}));
        let names: Vec<&str> = found.as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Night Owls") && names.contains(&""), "{found}");
        let moth = ok(h, json!({"method": "discover", "query": "moth"}));
        assert_eq!(moth.as_array().map(Vec::len), Some(1), "{moth}");
        let url = ok(h, json!({"method": "resolve_vanity", "name": "@nightowls.01"}));
        assert!(url.as_str().unwrap().starts_with("https://signal.group/"), "{url}");
        let p = ok(h, json!({"method": "preview_invite", "url": url}));
        assert_eq!((p["title"].as_str(), p["server"].as_bool(), p["joined"].as_bool()), (Some("Night Owls"), Some(true), Some(true)), "{p}");
        assert!(err(h, json!({"method": "resolve_vanity", "name": "not a name"})).contains("nightowls.01"));
        assert!(err(h, json!({"method": "set_vanity", "server": sid, "name": "nobody.99"})).len() > 0);
        ok(h, json!({"method": "set_vanity", "server": sid, "name": null}));
        assert!(ok(h, json!({"method": "server_settings", "server": sid}))["vanity"].is_null());

        assert!(err(h, json!({"method": "set_listing", "server": sid, "description": "x".repeat(301)})).contains("300"));
        ok(h, json!({"method": "set_listing", "server": sid, "description": "Owls, at night", "tags": ["Late Night", "#owls"]}));
        assert_eq!(ok(h, json!({"method": "server_settings", "server": sid}))["listing"]["tags"], json!(["late-night", "owls"]));
        ok(h, json!({"method": "post_listing", "server": sid, "group": ann["group"]}));
        let ours: Vec<Value> = ok(h, json!({"method": "discover", "query": "owls"})).as_array().unwrap().iter().filter(|l| l["name"] == "Night Owls").cloned().collect();
        assert_eq!(ours.len(), 1, "the new post replaces the old: {ours:?}");
        assert_eq!(ours[0]["description"], "Owls, at night");
        ok(h, json!({"method": "set_listing", "server": sid, "description": null}));
        assert!(ok(h, json!({"method": "server_settings", "server": sid}))["listing"].is_null());
        assert!(err(h, json!({"method": "post_listing", "server": sid, "group": ann["group"]})).contains("listing"));
        ok(h, json!({"method": "set_directory", "server": sid, "channel": ann["id"], "on": false}));
        assert!(ok(h, json!({"method": "directories"})).as_array().unwrap().is_empty());
        assert!(ok(h, json!({"method": "discover"})).as_array().unwrap().is_empty());
        stop(h);
    }

    #[test]
    fn voice_channels() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        // The demo's Lounge, under Voice.
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let voice = tree["categories"].as_array().unwrap().iter().find(|c| c["name"] == "Voice").expect("a Voice category");
        let lounge = voice["channels"].as_array().unwrap().iter().find(|c| c["name"].as_str().map(str::to_lowercase).as_deref() == Some("lounge")).expect("Lounge");
        assert_eq!(lounge["kind"], "voice");
        assert!(lounge["group"].is_string(), "a voice channel is a Signal group, chat included");
        // Created as voice; editing without a kind keeps it.
        let id = ok(h, json!({"method": "create_channel", "server": sid, "name": "hangout", "kind": "voice"}));
        assert_eq!(channel_named(h, &sid, "hangout")["kind"], "voice");
        assert_eq!(ok(h, json!({"method": "channel_settings", "server": sid, "channel": id}))["kind"], "voice");
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": id, "topic": "after hours"}));
        assert_eq!(ok(h, json!({"method": "channel_settings", "server": sid, "channel": id}))["kind"], "voice");
        ok(h, json!({"method": "edit_channel", "server": sid, "channel": id, "kind": "text"}));
        assert_eq!(channel_named(h, &sid, "hangout")["kind"], "text");
        stop(h);
    }

    /// The demo's calls through the bridge, and what the phone's RingRTC
    /// asks of core under Signal (keys, relays, a group call's auth).
    #[test]
    fn calls() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let member = |name: &str| {
            ok(h, json!({"method": "members", "server": sid}))["sections"].as_array().unwrap().iter()
                .flat_map(|s| s["members"].as_array().unwrap().clone())
                .find(|m| m["name"] == name).unwrap()["aci"].as_str().unwrap().to_string()
        };
        let (ada, linus) = (member("Ada"), member("Linus"));
        // 1:1: place it, Ada answers (the demo's 3 s), hang up.
        let call = ok(h, json!({"method": "call_place", "peer": ada}));
        let id = call.as_str().expect("call ids are strings").to_string();
        assert!(drain_until(h, |v| v["type"] == "call" && v["event"] == "phase" && v["call"] == id.as_str() && v["phase"] == "outgoing" && v["video"] == false));
        assert!(drain_until(h, |v| v["type"] == "call" && v["phase"] == "ringing"));
        ok(h, json!({"method": "demo_call_remote_muted", "muted": true}));
        assert!(drain_until(h, |v| v["event"] == "remote_audio" && v["peer"] == ada.as_str() && v["on"] == false));
        ok(h, json!({"method": "demo_call_remote_video", "on": true, "screen": true}));
        assert!(drain_until(h, |v| v["event"] == "remote_video" && v["peer"] == ada.as_str() && v["on"] == true));
        assert!(drain_until(h, |v| v["event"] == "remote_sharing_screen" && v["on"] == true));
        ok(h, json!({"method": "demo_call_remote_video", "on": false}));
        ok(h, json!({"method": "call_hangup"}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "ended" && v["reason"].is_string()));
        // Someone rings us; we answer.
        let rung = ok(h, json!({"method": "demo_call_ring", "peer": linus}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "incoming" && v["peer"] == linus.as_str()));
        ok(h, json!({"method": "call_accept", "call": rung}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "connected"));
        ok(h, json!({"method": "demo_call_remote_end", "reason": "RemoteHangup"}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "ended" && v["reason"] == "RemoteHangup"));
        // A voice channel: the demo's regulars and Ada sit in Lounge; join,
        // Linus comes, leave.
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let lounge = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone())
            .find(|c| c["kind"] == "voice").unwrap()["group"].as_str().unwrap().to_string();
        ok(h, json!({"method": "demo_call_seat", "group": lounge, "who": ada}));
        let seated = ok(h, json!({"method": "call_peek_group", "group": lounge}));
        assert!(seated.as_array().is_some_and(|p| p.len() >= 2 && p.contains(&json!(ada))), "{seated}");
        ok(h, json!({"method": "call_join_group", "group": lounge}));
        assert!(drain_until(h, |v| v["event"] == "group" && v["group"] == lounge.as_str() && v["phase"] == "joined"));
        ok(h, json!({"method": "demo_call_join_by", "who": linus, "muted": true}));
        assert!(drain_until(h, |v| v["event"] == "group_people"
            && v["people"].as_array().is_some_and(|p| p.iter().any(|x| x["aci"] == linus.as_str() && x["muted"] == true))));
        assert!(err(h, json!({"method": "call_place", "peer": ada})).contains("already"));
        // Ringing us during it: core's call state says busy; it ends.
        let rung = ok(h, json!({"method": "demo_call_ring", "peer": linus}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "incoming" && v["call"] == rung));
        ok(h, json!({"method": "call_busy", "peer": linus, "call": rung}));
        assert!(drain_until(h, |v| v["event"] == "phase" && v["phase"] == "ended" && v["call"] == rung && v["reason"] == "AppDroppedCall"));
        ok(h, json!({"method": "call_react", "value": "🎉"}));
        assert!(drain_until(h, |v| v["event"] == "reactions" && v["reactions"][0]["value"] == "🎉"));
        ok(h, json!({"method": "demo_call_react_by", "who": ada, "value": "👏"}));
        assert!(drain_until(h, |v| v["event"] == "reactions" && v["reactions"][0]["aci"] == ada.as_str()));
        // Stage tools: hands, asking someone to mute, being asked.
        ok(h, json!({"method": "demo_call_hand_by", "who": ada, "raised": true}));
        ok(h, json!({"method": "call_raise_hand", "raise": true}));
        assert!(drain_until(h, |v| v["event"] == "raised_hands" && v["hands"].as_array().is_some_and(|x| x.len() == 2 && x[0] == ada.as_str())));
        ok(h, json!({"method": "demo_call_join_by", "who": ada, "muted": false}));
        ok(h, json!({"method": "call_remote_mute", "aci": ada}));
        assert!(drain_until(h, |v| v["event"] == "group_people"
            && v["people"].as_array().is_some_and(|p| p.iter().any(|x| x["aci"] == ada.as_str() && x["muted"] == true))));
        ok(h, json!({"method": "demo_call_mute_me_by", "who": ada}));
        assert!(drain_until(h, |v| v["event"] == "muted_by" && v["by"] == ada.as_str()));
        ok(h, json!({"method": "demo_call_speaking", "who": ada, "on": true}));
        assert!(drain_until(h, |v| v["event"] == "speaking" && v["who"] == json!([ada])));
        // Video: Ada's camera, then her screen; then off.
        ok(h, json!({"method": "demo_call_video_by", "who": ada, "video": true}));
        assert!(drain_until(h, |v| v["event"] == "group_people"
            && v["people"].as_array().is_some_and(|p| p.iter().any(|x| x["aci"] == ada.as_str() && x["video"] == true && x["presenting"] == false))));
        ok(h, json!({"method": "demo_call_video_by", "who": ada, "video": true, "presenting": true}));
        assert!(drain_until(h, |v| v["event"] == "group_people"
            && v["people"].as_array().is_some_and(|p| p.iter().any(|x| x["aci"] == ada.as_str() && x["presenting"] == true))));
        ok(h, json!({"method": "demo_call_video_by", "who": ada, "video": false}));
        assert!(drain_until(h, |v| v["event"] == "group_people"
            && v["people"].as_array().is_some_and(|p| p.iter().any(|x| x["aci"] == ada.as_str() && x["video"] == false))));
        // A group call's ring: shown, declined.
        let ring = ok(h, json!({"method": "demo_call_group_ring", "group": lounge, "who": ada}));
        assert!(drain_until(h, |v| v["event"] == "group_ring" && v["ring"] == ring && v["update"] == "requested" && v["from"] == ada.as_str()));
        ok(h, json!({"method": "call_decline_ring", "group": lounge, "ring": ring}));
        assert!(drain_until(h, |v| v["event"] == "group_ring" && v["update"] == "declinedelsewhere"));
        // The soundboard: its sounds, each a WAV.
        let sounds = ok(h, json!({"method": "soundboard"}));
        let first = sounds[0]["emoji"].as_str().unwrap().to_string();
        let wav = B64.decode(ok(h, json!({"method": "sound_wav", "emoji": first})).as_str().unwrap()).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert!(err(h, json!({"method": "sound_wav", "emoji": "👍"})).contains("no such sound"));
        ok(h, json!({"method": "call_leave_group"}));
        // Call links (the demo's): made, read, joined as a group call.
        let link = ok(h, json!({"method": "call_link_create", "name": "Book club"}));
        assert_eq!(link["name"], "Book club");
        let asked = |v: Value| ok(h, json!({"method": "call_link_ask", "link": v}));
        assert_eq!(asked(link["link"].clone())["info"]["name"], "Book club");
        assert!(asked(json!("https://example.com"))["fail"]["other"].as_str().unwrap().contains("isn't"));
        // The list, and a change: may we, ask the call server, take its answer.
        let links = |ask: Value| ok(h, json!({"method": "call_links", "ask": ask}));
        let list = links(json!({"ask": "list"}));
        assert_eq!((&list[0]["title"], &list[0]["room"]), (&json!("Book club"), &link["room"]));
        assert!(list.as_array().unwrap().len() > 4, "and the demo's own, in every state");
        let job = links(json!({"ask": "start", "room": link["room"], "change": {"change": "rename", "name": "Chess"}}));
        let answer = ok(h, json!({"method": "call_link_ask", "link": job["link"], "admin": job["admin"], "change": job["change"]}));
        links(json!({"ask": "done", "room": link["room"], "change": job["change"], "answer": answer}));
        assert_eq!(links(json!({"ask": "list"}))[0]["title"], "Chess");
        assert!(err(h, json!({"method": "call_links", "ask": {"ask": "remove", "room": link["room"]}})).contains("can't be done"));
        assert_eq!(ok(h, json!({"method": "call_link_join", "link": link["link"]})), link["room"]);
        assert!(drain_until(h, |v| v["event"] == "group" && v["group"] == link["room"] && v["phase"] == "joined"));
        // Our link's call: people ask, and are let in.
        let asking = std::cell::RefCell::new(String::new());
        assert!(drain_until(h, |v| {
            let who = v["who"][0].as_str().filter(|_| v["event"] == "join_requests");
            who.is_some_and(|w| { *asking.borrow_mut() = w.into(); true })
        }));
        let asking = asking.into_inner();
        ok(h, json!({"method": "call_answer_request", "aci": asking, "let_in": true}));
        assert!(drain_until(h, |v| v["event"] == "group_people" && v["people"][0]["aci"] == asking.as_str()));
        ok(h, json!({"method": "call_remove", "aci": asking, "block": true}));
        assert!(drain_until(h, |v| v["event"] == "group_people" && v["people"] == json!([])));
        ok(h, json!({"method": "call_leave_group"}));
        assert!(drain_until(h, |v| v["event"] == "group" && v["phase"] == "left"));
        // What RingRTC asks for under Signal (the mock's answers here).
        let keys = ok(h, json!({"method": "call_keys", "peer": ada}));
        assert_eq!(B64.decode(keys["theirs"].as_str().unwrap()).unwrap().len(), 32);
        assert!(ok(h, json!({"method": "call_relays"})).is_array());
        let auth = ok(h, json!({"method": "group_call_auth", "group": lounge}));
        assert!(auth["proof"].is_string() && auth["members"].as_array().is_some_and(|m| !m.is_empty()));
        assert_eq!(auth["sfu_url"], "https://sfu.voip.signal.org");
        // Call links' credentials, for the phone's RingRTC.
        let key = B64.encode([1u8; 16]);
        let link = ok(h, json!({"method": "call_link_auth", "root_key": key}));
        assert!(link["presentation"].is_string() && link["endorsement_public_key"].is_string());
        let create = ok(h, json!({"method": "call_link_create_auth", "root_key": key, "room_id": B64.encode([2u8; 32])}));
        assert!(create["presentation"].is_string() && create["public_params"].is_string());
        // Our links' admin passkeys: kept, asked for, and an earlier build's
        // moved in (one that can't be read isn't said to be).
        let (room, admin) = (B64.encode([2u8; 32]), B64.encode([3u8; 32]));
        assert_eq!(ok(h, json!({"method": "call_link_admin", "room_id": room})), Value::Null);
        ok(h, json!({"method": "call_link_keep", "room_id": room, "admin": admin}));
        assert_eq!(ok(h, json!({"method": "call_link_admin", "room_id": room})), admin.as_str());
        let moved = B64.encode([4u8; 32]);
        let keys = json!({&moved: &admin, "not a room": &admin, B64.encode([5u8; 32]): "", B64.encode([6u8; 32]): "?"});
        assert_eq!(ok(h, json!({"method": "call_links_move_in", "keys": keys})), json!([moved]));
        assert_eq!(ok(h, json!({"method": "call_link_admin", "room_id": moved})), admin.as_str());
        // Sending a signal reaches the mock network; a malformed one doesn't.
        ok(h, json!({"method": "call_signal_send", "peer": ada, "signal": {"kind": "busy", "id": "18446744073709551615"}}));
        assert!(err(h, json!({"method": "call_signal_send", "peer": ada, "signal": {"kind": "busy", "id": 7}})).contains("id"));
        // The chat's call line.
        ok(h, json!({"method": "call_log", "peer": ada, "call": "42", "at": 1_700_000_000_000u64, "outgoing": true, "accepted": true, "reason": "LocalHangup"}));
        stop(h);
    }

    #[test]
    fn gif_search() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let memes = channel_named(h, &sid, "memes")["group"].as_str().unwrap().to_string();
        // The demo turns search on with a stand-in key; the mock answers.
        assert_eq!(ok(h, json!({"method": "gif_search_on"})), true);
        let trending = ok(h, json!({"method": "search_gifs"}));
        let found = trending.as_array().unwrap();
        assert!(!found.is_empty(), "{trending}");
        let first = found[0].clone();
        assert!(first["preview_url"].as_str().unwrap().starts_with("https://"), "{first}");
        let preview = ok(h, json!({"method": "gif_bytes", "url": first["preview_url"]}));
        assert!(B64.decode(preview.as_str().unwrap()).unwrap().starts_with(b"GIF8"));
        assert!(err(h, json!({"method": "gif_bytes", "url": "https://example.com/x.gif"})).contains("GIPHY"));
        assert!(!ok(h, json!({"method": "search_gifs", "query": "owl", "offset": 0})).as_array().unwrap().is_empty());
        let at = ok(h, json!({"method": "send_found_gif", "group": memes, "gif": first}));
        let msgs = ok(h, json!({"method": "messages", "group": memes, "limit": 50}));
        let sent = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == at).unwrap().clone();
        assert_eq!(sent["attachments"][0]["gif"], true, "{sent}");
        let saved = ok(h, json!({"method": "save_found_gif", "gif": first}));
        assert_eq!(ok(h, json!({"method": "gifs"}))[0]["id"], saved["id"]);
        // Keys: checked, and none turns search off.
        assert!(err(h, json!({"method": "set_gif_search_key", "key": "not a key!"})).contains("GIPHY API key"));
        assert_eq!(ok(h, json!({"method": "set_gif_search_key", "key": null})), false);
        assert!(err(h, json!({"method": "search_gifs", "query": "owl"})).contains("add yours in Settings"));
        assert_eq!(ok(h, json!({"method": "set_gif_search_key", "key": "abcdefghijklmnop1234"})), true);
        stop(h);
    }

    /// The demo's calls: Grace's missed voice call in our DM, and Ada's
    /// group call at the bottom of #memes.
    fn demo_calls(config: &str) -> (Value, Value) {
        let h = start_session(config).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let memes = channel_named(h, &sid, "memes")["group"].as_str().unwrap().to_string();
        let msgs = |g: &str| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().clone();
        let group_call = msgs(&memes).pop().unwrap();
        let members = ok(h, json!({"method": "members", "server": sid}));
        let grace = members["sections"].as_array().unwrap().iter().flat_map(|s| s["members"].as_array().unwrap().iter()).find(|m| m["name"] == "Grace").unwrap()["aci"].clone();
        let dm = ok(h, json!({"method": "open_dm", "member": grace})).as_str().unwrap().to_string();
        let calls: Vec<Value> = msgs(&dm).into_iter().filter(|m| !m["call"].is_null()).collect();
        assert_eq!(calls.len(), 1, "{calls:?}");
        stop(h);
        (group_call, calls[0].clone())
    }

    #[test]
    fn call_lines() {
        let (group_call, missed) = demo_calls(r#"{"mode":"demo","live":false}"#);
        assert_eq!((group_call["call"]["state"].as_str(), group_call["call"]["group"].as_bool(), group_call["body"].as_str()), (Some("started"), Some(true), Some("")), "{group_call}");
        assert_eq!(group_call["call"]["text"], "📞 Ada started a group call");
        assert_eq!((missed["call"]["state"].as_str(), missed["call"]["video"].as_bool()), (Some("missed"), Some(false)), "{missed}");
        assert_eq!(missed["call"]["text"], "📞 Missed voice call");

        // As the app starts it (with a data folder): the call's end finds
        // its line even while that waits to be written.
        let dir = std::env::temp_dir().join(format!("sg-ffi-calls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (group_call, call) = demo_calls(&json!({"mode": "demo", "live": false, "data_dir": dir}).to_string());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(group_call["call"]["state"], "started");
        assert_eq!(call["call"]["state"], "missed", "{call}");
    }

    #[test]
    fn bot_forms() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        let msgs = |g: &str| ok(h, json!({"method": "messages", "group": g, "limit": 50})).as_array().unwrap().clone();
        ok(h, json!({"method": "demo.commands"}));
        // /report: Ada's form, put away unanswered (null).
        ok(h, json!({"method": "send_text", "group": general, "text": "/report"}));
        assert!(wait_for(|| !ok(h, json!({"method": "modals"})).as_array().unwrap().is_empty()));
        let first = ok(h, json!({"method": "modals"}))[0]["id"].clone();
        ok(h, json!({"method": "submit_modal", "id": first, "values": null}));
        assert!(ok(h, json!({"method": "modals"})).as_array().unwrap().is_empty());
        // Again: it comes to us as an event too, and is answered. (Each
        // person may use commands 5 times a minute; this is the 5th.)
        ok(h, json!({"method": "send_text", "group": general, "text": "/report"}));
        let mut form = Value::Null;
        let start = std::time::Instant::now();
        while form.is_null() && start.elapsed() < crate::test_wait::WAIT {
            if let Some(e) = next_change(h, Duration::from_millis(100)) {
                let v: Value = serde_json::from_str(&e).unwrap();
                // (The first form's event is still queued.)
                if v["type"] == "modal" && v["modal"]["id"] != first {
                    form = v["modal"].clone();
                }
            }
        }
        assert_eq!((form["title"].as_str(), form["bot_name"].as_str(), form["channel"].as_str()), (Some("Report a problem"), Some("Ada"), Some("general")), "{form}");
        assert_eq!((form["fields"][0]["long"].as_bool(), form["fields"][0]["required"].as_bool(), form["fields"][1]["max"].as_u64()), (Some(true), Some(true), Some(100)));
        assert_eq!(ok(h, json!({"method": "modals"})).as_array().map(Vec::len), Some(1));
        let fid = form["id"].clone();
        assert!(err(h, json!({"method": "submit_modal", "id": fid, "values": {"where": "#general"}})).len() > 0, "what is required");
        ok(h, json!({"method": "submit_modal", "id": fid, "values": {"what": "Someone is spamming", "where": "#general"}}));
        assert!(ok(h, json!({"method": "modals"})).as_array().unwrap().is_empty());
        assert!(wait_for(|| msgs(&general).iter().any(|m| m["body"] == "Thanks, You: the mods will look at #general.")), "{:?}", msgs(&general).last());

        stop(h);
    }

    #[test]
    fn attachments() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        let sid = night_owls(h);
        let general = channel_named(h, &sid, "general")["group"].as_str().unwrap().to_string();
        let dir = std::env::temp_dir().join(format!("guild-ffi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // Sending: a real file goes; relative paths, directories and devices don't.
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").unwrap();
        let at = ok(h, json!({"method": "send_attachment", "group": general, "path": file.to_string_lossy(), "caption": "notes"}));
        assert!(at.as_u64().unwrap() > 0);
        assert!(err(h, json!({"method": "send_attachment", "group": general, "path": "notes.txt"})).contains("absolute"));
        assert!(err(h, json!({"method": "send_attachment", "group": general, "path": dir.to_string_lossy()})).contains("regular file"));
        #[cfg(unix)]
        assert!(err(h, json!({"method": "send_attachment", "group": general, "path": "/dev/zero"})).contains("regular file"));
        assert!(err(h, json!({"method": "send_attachment", "group": general, "path": dir.join("missing").to_string_lossy()})).contains("can't read"));
        // It's queued, then sent (the demo's network is instant unless live):
        // there's nothing left to cancel, retry or drop.
        let sent = || ok(h, json!({"method": "messages", "group": general, "limit": 20})).as_array().unwrap().iter().any(|m| m["sent_at"] == at && m.get("sending").is_none());
        let start = std::time::Instant::now();
        while !sent() {
            assert!(start.elapsed() < std::time::Duration::from_secs(30), "it goes");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for method in ["cancel_send", "retry_send", "discard_send"] {
            assert!(err(h, json!({"method": method, "group": general, "sent_at": at})).contains("isn't sending"), "{method}");
        }

        // View-once: photos and videos only, and we keep no copy either.
        assert!(err(h, json!({"method": "send_view_once", "group": general, "path": file.to_string_lossy()})).contains("photos and videos"));
        let photo = dir.join("once.jpg");
        std::fs::write(&photo, b"\xff\xd8\xff\xda\0\x02 not really a jpeg\xff\xd9").unwrap();
        let vo = ok(h, json!({"method": "send_view_once", "group": general, "path": photo.to_string_lossy()}));
        let msgs = ok(h, json!({"method": "messages", "group": general, "limit": 20}));
        let mine = msgs.as_array().unwrap().iter().find(|m| m["sent_at"] == vo).unwrap().clone();
        assert_eq!((mine["view_once"].as_bool(), mine["attachments"].as_array().map(Vec::len)), (Some(true), Some(0)), "{mine}");

        // Receiving: the demo bots post an image and a log, fetched by id.
        assert!(err(h, json!({"method": "demo.attachments", "dir": "relative"})).contains("absolute"));
        ok(h, json!({"method": "demo.attachments", "dir": dir.to_string_lossy()}));
        ok(h, json!({"method": "demo.attachments", "dir": dir.to_string_lossy()})); // a no-op the second time
        let with_files = || {
            let msgs = ok(h, json!({"method": "messages", "group": general, "limit": 20}));
            msgs.as_array().unwrap().iter().flat_map(|m| m["attachments"].as_array().unwrap().clone()).collect::<Vec<_>>()
        };
        assert!(with_files().iter().any(|a| a["file_name"] == "notes.txt"), "our copy keeps the file we sent");
        let theirs = || with_files().into_iter().filter(|a| a["file_name"] != "notes.txt").collect::<Vec<_>>();
        assert!(wait_for(|| theirs().len() >= 2), "{:?}", with_files());
        let files = theirs();
        assert_eq!(files.len(), 2, "posted once");
        let png = files.iter().find(|a| a["content_type"] == "image/png").unwrap();
        assert_eq!(png["file_name"], Value::Null, "photos go without a name");
        let bytes = B64.decode(ok(h, json!({"method": "attachment", "id": png["id"]})).as_str().unwrap()).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        assert_eq!(bytes.len() as u64, png["size"].as_u64().unwrap());
        assert!(files.iter().any(|a| a["file_name"] == "build-2am.log"));
        let _ = std::fs::remove_dir_all(&dir);
        stop(h);
    }

    /// Told where the app copies picked files, core takes one with its
    /// message; one it refuses stays, to wait again.
    #[test]
    fn a_picked_file_goes_with_its_message() {
        assert!(start_session(r#"{"mode":"demo","live":false,"picked_dir":"outgoing"}"#).unwrap_err().to_string().contains("absolute"));
        let dir = std::env::temp_dir().join(format!("guild-ffi-picked-{}", guild_core::ids::now_ms()));
        let photo = dir.join("outgoing").join("1").join("owl.png");
        std::fs::create_dir_all(photo.parent().unwrap()).unwrap();
        std::fs::write(&photo, guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
        // What an iPhone's own picker left some time ago.
        let picker = dir.join("app.sigcord-Inbox");
        std::fs::create_dir_all(&picker).unwrap();
        std::fs::write(picker.join("owl.heic"), b"x").unwrap();
        #[cfg(unix)]
        for p in [picker.join("owl.heic"), picker.clone()] {
            std::fs::File::open(p).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(7200)).unwrap();
        }
        let h = start_session(&json!({"mode": "demo", "live": false, "data_dir": dir, "picked_dir": dir.join("outgoing"), "picker_dir": picker}).to_string()).unwrap();
        assert!(drain_until(h, |v| v["type"] == "ready"));
        #[cfg(unix)]
        assert!(wait_for(|| !picker.join("owl.heic").exists()), "cleared at the start");
        let general = channel_named(h, &night_owls(h), "general")["group"].as_str().unwrap().to_string();
        assert!(err(h, json!({"method": "send_attachments", "group": general, "paths": [photo, dir.join("missing")]})).contains("can't read"));
        assert!(photo.exists(), "refused, it's still there");
        ok(h, json!({"method": "send_attachment", "group": general, "path": photo}));
        assert!(wait_for(|| !photo.parent().unwrap().exists()), "its folder too");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn presage_mode_reports_missing_feature_or_starts() {
        let r = start_session(r#"{"mode":"presage","db_path":"/nonexistent/x.db"}"#);
        if cfg!(feature = "presage") {
            // With the feature on, a missing directory is either created or reported.
            let _ = r;
        } else {
            assert!(r.unwrap_err().to_string().contains("presage"));
        }
    }
}

/// Android: lets HTTPS made in Rust check certificates with Android's own
/// trust store. presage fetches link previews with reqwest, whose verifier
/// (rustls-platform-verifier) asks the JVM, through our CertificateVerifier.kt,
/// and panics if it was never given the app's context: every message with a
/// link failed to send. Tls.kt calls this once per process, before Dart runs.
#[cfg(all(target_os = "android", feature = "presage"))]
#[no_mangle]
pub extern "system" fn Java_org_signalguilds_signal_1guilds_Tls_initVerifier<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    context: jni::objects::JObject<'l>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}

/// Checks HTTPS from Rust on this device (see `guild_presage::tls_selftest`):
/// one line per page. Blocks for up to about 30 s. Free with `sg_free`.
#[no_mangle]
// Not translated: ours.
pub extern "C" fn sg_tls_selftest() -> *mut c_char {
    #[cfg(feature = "presage")]
    let out = catch_unwind(guild_presage::tls_selftest).unwrap_or_else(|_| "panicked".to_string());
    #[cfg(not(feature = "presage"))]
    let out = "not a Signal build".to_string();
    into_c(out)
}
