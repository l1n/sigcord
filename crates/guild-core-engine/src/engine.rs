//! The state engine: folds Signal events and control messages into
//! Discord-shaped state, and answers the queries the UIs need.
//!
//! The engine is synchronous and does no I/O. Whatever it wants done on the
//! network comes back as [`Command`]s that the async [`crate::client::Client`]
//! runs against a backend.

use crate::backend::*;
use crate::control::{self, ControlEvent, ReactionEmoji, Reassembler};
use crate::rich;
use crate::emoji::{self, Segment};
use crate::{tr, tr_n};
use crate::ids::*;
use crate::manifest::*;
use crate::reactions::{fallback_for, ReactionState};
use crate::store::{Activity, MessageSource, Patch, StoreOp};
use std::sync::Arc;
use crate::views::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use thread_counts::Started;

pub mod acted;
mod app_groups;
pub mod app_badge;
mod chat_media;
pub mod bridge;
mod chat_style;
mod closeness;
pub mod in_common;
pub mod inbox;
mod code_came;
mod linked;
mod new_group;
mod opened;
mod person_menu;
mod private_reply;
pub mod mark_unread;
pub mod unread;
mod special_view;
pub mod view_once;
pub mod viewed;
pub mod stories;
pub mod report_spam;
mod message_actions;
pub mod copy_ids;
mod card_video;
pub mod data_settings;
mod discord;
pub mod enter_key;
pub mod reaction_notes;
pub mod read_at_newest;
pub mod arrive;
mod deleted;
mod announce_only;
mod ended;
mod erased;
pub mod above;
pub mod files_again;
mod history_again;
mod early_asks;
mod from_phone;
mod read_notes;
mod late_history;
mod leaving;
mod backup_import;
mod elsewhere;
pub mod forward;
mod names;
mod pending;
mod pieces;
mod removals;
mod saving;
mod thread_counts;
pub mod notify_profiles;
pub mod server_folders;
pub mod told;
mod unsent;
mod waiting;
pub mod waiting_replies;
mod who_runs;

/// Keep at most this many messages per group in memory and on disk.
pub const MAX_MESSAGES: usize = 5000;
pub const CLIENT_NAME: &str = concat!("signal-guilds/", env!("CARGO_PKG_VERSION"));
pub use crate::stored::{Poll, StoredMessage, Vote, HOME};

/// A text and its styles.
pub type Styled = (String, Vec<rich::BodyRange>);

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SendControl { group: GroupId, event: ControlEvent },
    /// Send our edits of the server that aren't out yet, oldest first
    /// (client/unfinished.rs).
    SendChanges { server: ServerId },
    /// Send a full snapshot: inline when small, as an attachment when not.
    SendSnapshot { group: GroupId, manifest: Manifest },
    /// Download a snapshot attachment, check it, and hand it to
    /// [`Engine::snapshot_arrived`]: tried again while it fails, until
    /// [`Engine::snapshot_wanted`] says a newer one came.
    FetchSnapshot { group: GroupId, sender: Aci, attachment: Attachment, sha256: String, server: ServerId, version: u64, id: String },
    /// Answer a history request (after a pause unless we own the server,
    /// and only if nobody has meanwhile).
    AnswerHistory { control: GroupId, groups: Vec<GroupId>, id: String, key: String, before: u64, now: bool },
    /// Someone in `server` asks for files Signal has deleted (`first`: we
    /// answer at once; `members`: how many might): look which we have
    /// (engine/files_again.rs).
    AnswerFiles { server: ServerId, control: GroupId, who: Aci, id: String, key: String, files: Vec<String>, first: bool, members: usize },
    /// `from` answers our request `id`: `data` says where `files` are (by
    /// their number in it, and as the store names them).
    TakeFiles { server: ServerId, from: Aci, id: String, key: String, secret: [u8; 32], data: String, files: Vec<(u32, String)> },
    /// Our phone uploaded these again: (their id, their id there).
    TakePhoneFiles { files: Vec<(String, String)> },
    /// Let someone in with one of our invite codes, counting a use.
    AdmitByCode { server: ServerId, who: Aci, code: String },
    /// Someone used one of our bot's slash commands.
    Interaction(crate::views::Interaction),
    /// Someone asks our app (a bot's) to join their server: Discord's "Add
    /// App". Kept as an ordinary 1:1 message too.
    AppInvite(crate::views::AppInviteView),
    /// An installed app answered our use of it: post its answer where we
    /// used it, under our name.
    PostAppAnswer { target: GroupId, text: String },
    /// A bot's form for us to fill in.
    ShowModal(crate::views::ModalView),
    /// AutoMod's responder acting on a flagged message: alert, time out.
    AutoModAct { server: ServerId, author: Aci, channel: String, why: String, excerpt: String },
    /// Pass a post on from a followed announcement channel: `header` then
    /// the text, with its attachments (downloaded and sent again).
    Crosspost { target: GroupId, header: String, body: Styled, attachments: Vec<Attachment>, wait: CrosspostWait, source: MessageRef },
    /// A followed post was edited (`edit`: its new text) or deleted
    /// (`None`): do the same to our copy of it in `target`, unless another
    /// of our devices already has. `at`: when the change was made.
    CrosspostChange { target: GroupId, copy_sent_at: u64, header: String, edit: Option<Styled>, wait: CrosspostWait, at: u64 },
    /// Download, check and open a history answer meant for us, keeping
    /// only the channels `sender` may vouch for.
    /// It's `page` of each; `all`: those whose beginning is in it.
    FetchHistory { groups: Vec<GroupId>, sender: Aci, attachment: Attachment, sha256: String, id: String, key: String, secret: [u8; 32], page: above::Page, all: Vec<GroupId> },
    Send { group: GroupId, msg: OutgoingMessage },
    React { group: GroupId, target: MessageRef, emoji: String, remove: bool },
    /// Re-run membership reconciliation for this server if we can.
    Reconcile { server: ServerId },
    /// Carry on emptying and leaving the groups of a server we deleted
    /// (client/delete_server.rs).
    FinishDeleting { server: ServerId },
    /// The server's invite link changed: re-post our listings of it.
    RefreshListings { server: ServerId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum Change {
    Servers,
    Channels { server: String },
    /// Its people changed, or what they're called, which its open chat
    /// shows too. Home's ([`HOME`]) are everyone in plain chats.
    Members { server: String },
    Messages { group: GroupId },
    Typing { group: GroupId },
    Connection { connected: bool },
    Notice { text: String },
    /// Someone's Signal profile (name, About, photo) changed: drop any copy
    /// of it, their photo included.
    Profile { who: Aci },
    /// A message of ours with files moved on (a stage, more bytes up):
    /// redraw its row alone, from `sending`. It appearing, failing and
    /// leaving come as [`Change::Messages`].
    Upload { group: GroupId, sent_at: u64, sending: crate::outbox::SendingView },
    /// Stories came, went, or were viewed (see DESIGN.md, Stories).
    Stories,
    /// A server's reports for its moderators came or were dealt with (see
    /// DESIGN.md, Reporting).
    Reports { server: String },
    /// The call links we made changed (client/call_links.rs).
    CallLinks,
    /// A message being forwarded has files to fetch first: `done` of
    /// `total` are here, in words (client/forward.rs).
    Forwarding { done: usize, total: usize, text: String },
    /// The card about older messages coming in changed
    /// (`Client::history_card`, history_progress.rs).
    HistoryCard,
    /// Scheduled messages came, went, changed or weren't sent
    /// (`Client::scheduled`; the chat list too, for Home's line).
    Scheduled,
    /// Files that waited to be asked for may come by themselves now, or
    /// the other way about: the connection or the setting changed
    /// (`Client::set_connection`).
    Downloads,
    /// A file that Signal had deleted came again, or how it stands is
    /// another now (`Client::file_again`): draw it anew.
    File { id: String },
    /// Notification profiles changed, or another is on, or none
    /// (engine/notify_profiles.rs).
    NotifyProfiles,
    /// A chat's colour or wallpaper changed (engine/chat_style.rs): any
    /// chat's, as one place's choice holds in others.
    ChatStyle,
    /// A link code came, from our own phone to Note to Self, and it still
    /// works until `until`: a computer shows it large over everything
    /// (engine/code_came.rs; docs/design/linking.md).
    LinkCode { url: String, until: u64 },
}

/// Which of the follower's devices this is, for a followed post: how long
/// it waits before passing the post on, and whether it then checks that
/// none of the others did first (see `ClientOptions::crosspost_wait`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrosspostWait {
    /// The follow's own device: at once if the post is fresh, else (it's
    /// catching up) a few seconds, then check.
    Own,
    /// Another device of the follower: long enough for the follow's own
    /// device to have done it, then check.
    Backup,
    /// A follow that names no device: a random moment, then check.
    Jitter,
}

/// Why we can't post (or react) somewhere just now: the parts of the one
/// rule behind the channel list's `can_send` and `can_react` (see
/// engine/message_actions.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    TimedOut { until: u64 },
    /// The channel's permissions don't let us post.
    NoSend,
    /// The server's rules are waiting for our agreement.
    Rules,
    /// Onboarding's required questions are waiting for our answers.
    Onboarding,
    /// Slowmode: seconds to wait.
    Slowmode { wait: u32 },
    /// Not in the chat's Signal group: not yet (a server channel), or no
    /// longer (a plain group).
    NotJoined { server: bool },
    /// Only its Signal admins post: an announcement channel, or a group
    /// set so (Signal's "Send messages: Only admins").
    AdminsOnly { server: bool },
    /// An admin ended its Signal group (engine/ended.rs).
    Ended { server: bool },
    /// A 1:1 chat with somebody we blocked (engine/opened.rs).
    Blocked,
    /// Age-restricted, and we haven't said we're old enough.
    AgeGate,
    /// The channel's permissions don't let us react.
    NoReact,
}

/// A pinned message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub target: MessageRef,
    pub by: Aci,
    pub at: u64,
    /// Unpins itself then (ms); `None`: until unpinned.
    #[serde(default)]
    pub until: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerState {
    pub manifest: Manifest,
    /// Who we've seen run sigcord here: said hello, or anything else only
    /// sigcord says (engine/who_runs.rs). Us, once this device said hello.
    #[serde(default)]
    pub clients: BTreeSet<Aci>,
    /// When this device got the server (ms): it never heard the hellos of
    /// whoever joined before (engine/who_runs.rs). 0 in an older save.
    #[serde(default)]
    since: u64,
    /// Snapshots we couldn't accept, newest first (for the admin UI).
    #[serde(default)]
    pub rejected: Vec<(Aci, u64, String)>,
    /// Recent valid snapshots, including ones that lost a conflict: a later
    /// snapshot may name any of them as its parent. They share structure in
    /// memory, but would be stored whole, so they aren't persisted: after a
    /// restart only the current snapshot can be a parent, and anything built
    /// on an older one arrives as a catch-up snapshot.
    #[serde(skip)]
    pub history: Vec<Manifest>,
    /// Snapshots whose parent we haven't seen yet, with their sender.
    #[serde(default)]
    pub orphans: Vec<(Aci, Incoming)>,
    /// When we last asked for a full snapshot (to rate-limit asking).
    #[serde(default)]
    pub last_sync_request: u64,
    /// What changed, newest last (at most [`crate::audit::KEEP`]).
    #[serde(default)]
    pub audit: std::collections::VecDeque<crate::audit::AuditRecord>,
    /// Our edits nobody has built on, sent or not (engine/unsent.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edits: Option<unsent::Edits>,
    /// How many times they've been redone after losing a race.
    #[serde(skip)]
    tries: u8,
    /// Some lost: redo them on the winner.
    #[serde(skip)]
    redo: bool,
}

/// A snapshot as it arrives: whole, or as a change against a parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "t")]
pub enum Incoming {
    Full(Manifest),
    Delta(crate::delta::ManifestDelta),
}

impl Incoming {
    fn parent(&self) -> Option<&ParentRef> {
        match self {
            Incoming::Full(m) => m.parent.as_ref(),
            Incoming::Delta(d) => Some(&d.parent),
        }
    }
    fn id(&self) -> &str {
        match self {
            Incoming::Full(m) => &m.id,
            Incoming::Delta(d) => &d.id,
        }
    }
    fn version(&self) -> u64 {
        match self {
            Incoming::Full(m) => m.version,
            Incoming::Delta(d) => d.version,
        }
    }
    /// What it is, for a log line: kind, server, version, ids. Never its
    /// contents.
    // Not translated: for the log.
    fn describe(&self) -> String {
        let short = |id: &str| id.chars().take(8).collect::<String>();
        match self {
            Incoming::Full(m) => format!("snapshot v{} ({}) of server {}", m.version, short(&m.id), m.server_id.0),
            Incoming::Delta(d) => {
                format!("delta v{} ({}) on v{} ({}) of server {}", d.version, short(&d.id), d.parent.version, short(&d.parent.id), d.server_id.0)
            }
        }
    }
}

impl ServerState {
    fn new(mut m: Manifest) -> ServerState {
        if m.id.is_empty() {
            m.id = crate::delta::genesis_id(&m);
        }
        ServerState {
            history: vec![m.clone()],
            manifest: m,
            clients: BTreeSet::new(),
            since: now_ms(),
            rejected: vec![],
            orphans: vec![],
            last_sync_request: 0,
            audit: Default::default(),
            edits: None,
            tries: 0,
            redo: false,
        }
    }

    fn find(&self, p: &ParentRef) -> Option<&Manifest> {
        if self.history.is_empty() && self.manifest.version == p.version && self.manifest.updated_by == p.author && self.manifest.id == p.id {
            return Some(&self.manifest);
        }
        self.history.iter().find(|h| h.version == p.version && h.updated_by == p.author && h.id == p.id)
    }

    fn knows(&self, id: &str) -> bool {
        self.manifest.id == id || self.history.iter().any(|h| h.id == id)
    }

    fn remember(&mut self, m: Manifest) {
        debug_assert!(!m.id.is_empty());
        if !self.knows(&m.id) {
            self.note_beaten(&m);
            self.history.push(m);
        }
        let newest = self.history.iter().map(|h| h.version).max().unwrap_or(0);
        self.history.retain(|h| h.version + 64 >= newest);
        if self.history.len() > 256 {
            self.history.sort_by_key(|h| h.version);
            let extra = self.history.len() - 256;
            self.history.drain(..extra);
        }
    }
}

/// What the client saves. With a message store attached, messages,
/// reactions and activity live there instead and these fields stay empty.
#[derive(Default, Serialize, Deserialize)]
pub struct EngineSnapshot {
    /// Whose this is; linking another account sets it aside (linking.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me: Option<Aci>,
    pub servers: BTreeMap<ServerId, ServerState>,
    pub groups: HashMap<GroupId, GroupInfo>,
    pub contacts: HashMap<Aci, Contact>,
    #[serde(default)]
    pub messages: HashMap<GroupId, Vec<StoredMessage>>,
    /// Disappearing messages erased, so a copy stays gone
    /// (engine/erased.rs).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub erased: BTreeSet<MessageRef>,
    #[serde(default)]
    pub reactions: Vec<(MessageRef, ReactionState)>,
    /// Older saves only; now part of `activity`.
    #[serde(default)]
    pub read_up_to: HashMap<GroupId, u64>,
    #[serde(default)]
    pub activity: HashMap<GroupId, Activity>,
    #[serde(default)]
    pub pins: HashMap<GroupId, Vec<Pin>>,
    /// Notification settings by server id or group (base64).
    #[serde(default)]
    pub notify: HashMap<String, NotifySetting>,
    /// People whose message requests we accepted (or wrote to).
    #[serde(default)]
    pub accepted: BTreeSet<Aci>,
    #[serde(default)]
    pub blocked: BTreeSet<Aci>,
    /// Saved after message requests existed. Before, every 1:1 chat here
    /// was taken as accepted, and still is: we can't tell which the phone
    /// accepted (presage doesn't keep Signal's flag for it).
    #[serde(default)]
    pub requests: bool,
    /// Identity keys as last seen, and people whose key changed since.
    #[serde(default)]
    pub identities: HashMap<Aci, String>,
    #[serde(default)]
    pub safety_changed: BTreeSet<Aci>,
    /// Events we've already said are starting.
    #[serde(default)]
    pub reminded: BTreeSet<String>,
    #[serde(default)]
    pub presence: HashMap<Aci, crate::presence::Presence>,
    #[serde(default)]
    pub my_presence: crate::presence::MyPresence,
    #[serde(default)]
    pub adult: bool,
    /// Developer Mode: "Copy … ID" in every menu (engine/copy_ids.rs).
    /// On this device only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub developer_mode: bool,
    /// "Enter key sends" on the phone (engine/enter_key.rs). On this
    /// device only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enter_sends: bool,
    /// Replies that wait for App lock (engine/waiting_replies.rs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_replies: Vec<(GroupId, String)>,
    /// "Mark as read only at the newest message" (engine/read_at_newest.rs).
    /// On this device only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_at_newest: bool,
    /// Data and storage's settings ([`crate::data_settings`]). On this
    /// device only.
    #[serde(default)]
    pub data: crate::data_settings::DataSettings,
    #[serde(default)]
    pub webhook_hosts: BTreeMap<ServerId, BTreeMap<Aci, String>>,
    #[serde(default)]
    pub buttons: Vec<(MessageRef, Vec<crate::control::Button>)>,
    /// Signal's organisation of plain chats as last read, and our own
    /// "Hide and mute plain Signal chats".
    #[serde(default)]
    pub chats: crate::chats::ChatsState,
    /// Our Signal profile name, as we last set or fetched it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub my_name: Option<String>,
    /// The app's own groups (engine/app_groups.rs), hidden from the first
    /// view after a restart.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub app_groups: BTreeSet<GroupId>,
    /// Bridges' held-back history and pictures (see `engine/bridge.rs`).
    #[serde(default)]
    pub bridge: bridge::BridgeState,
    /// Where channels begin, and what of theirs never came (see
    /// `engine/above.rs`).
    #[serde(default)]
    pub above: above::AboveState,
    /// Unopened view-once media, to expire (see `engine/view_once.rs`).
    #[serde(default)]
    pub view_once: view_once::OnceIndex,
    /// Unexpired stories and our story settings (see `engine/stories.rs`).
    #[serde(default)]
    pub stories: stories::StoryState,
    /// Servers deleted while we were in them (see `engine/deleted.rs`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deleted: BTreeMap<ServerId, crate::delete_server::DeletedServer>,
    /// People still to be taken out of Signal groups (engine/removals.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub removals: BTreeMap<ServerId, crate::removals::Owed>,
    /// Signal groups still to be left (engine/leaving.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub leaving: BTreeMap<ServerId, crate::unfinished::Leaving>,
    /// Reads waiting for their message, and edits' times (see
    /// `engine/read_notes.rs`).
    #[serde(default, skip_serializing_if = "read_notes::ReadSyncs::is_empty")]
    pub read_syncs: read_notes::ReadSyncs,
    /// Reactions to our messages nobody has looked at, and where they
    /// notify (`engine/reaction_notes.rs`).
    #[serde(default, skip_serializing_if = "reaction_notes::ReactionNotes::is_empty")]
    pub reaction_notes: reaction_notes::ReactionNotes,
    /// What a phone's history still on its way mustn't undo (see
    /// `engine/late_history.rs`).
    #[serde(default)]
    pub late: late_history::Late,
    /// The last of what the backend gave us that's in this save
    /// (engine/saving.rs).
    #[serde(default)]
    pub saved: u64,
    /// How a history ended, until dismissed (history_progress.rs).
    #[serde(default, skip_serializing_if = "crate::history_progress::Progress::is_empty")]
    pub progress: crate::history_progress::Progress,
    /// Who runs sigcord in servers we don't know yet (engine/who_runs.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub heard: BTreeMap<GroupId, BTreeSet<Aci>>,
    /// Our servers' order and folders (engine/server_folders.rs).
    #[serde(default, skip_serializing_if = "server_folders::Arranged::is_empty")]
    pub arranged: server_folders::Arranged,
    /// Notification profiles, Signal's and ours (engine/notify_profiles.rs).
    #[serde(default, skip_serializing_if = "notify_profiles::Profiles::is_empty")]
    pub profiles: notify_profiles::Profiles,
    /// Files asked of others and given to them (engine/files_again.rs).
    #[serde(default, skip_serializing_if = "files_again::Kept::is_empty")]
    pub files: files_again::Kept,
    /// Chat colours and wallpapers (engine/chat_style.rs). On this device
    /// only.
    #[serde(default, skip_serializing_if = "crate::chat_style::Styles::is_empty")]
    pub styles: crate::chat_style::Styles,
    /// Signal groups that were ended, and when (engine/ended.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ended: BTreeMap<GroupId, ended::Ended>,
}

/// How much message history to keep in memory.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Newest messages kept per open channel.
    pub window: usize,
    /// Messages kept across all channels; least recently viewed channels
    /// are dropped from memory past this (they stay on disk).
    pub budget: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { window: 300, budget: 30_000 }
    }
}

pub struct Engine {
    me: Aci,
    /// This install's id (see [`ChannelFollow::device`]).
    device: Option<String>,
    servers: BTreeMap<ServerId, ServerState>,
    /// Servers deleted while we were in them (engine/deleted.rs).
    deleted: BTreeMap<ServerId, crate::delete_server::DeletedServer>,
    removals: BTreeMap<ServerId, crate::removals::Owed>,
    leaving: BTreeMap<ServerId, crate::unfinished::Leaving>,
    groups: HashMap<GroupId, GroupInfo>,
    contacts: HashMap<Aci, Contact>,
    /// Without a store: all messages (capped at MAX_MESSAGES per group).
    /// With one: the recent window of each loaded group, a contiguous
    /// newest-first suffix of what's on disk.
    messages: HashMap<GroupId, Vec<StoredMessage>>,
    reactions: HashMap<MessageRef, ReactionState>,
    activity: HashMap<GroupId, Activity>,
    /// Pinned messages per group, oldest pin first.
    pins: HashMap<GroupId, Vec<Pin>>,
    notify: HashMap<String, NotifySetting>,
    accepted: BTreeSet<Aci>,
    blocked: BTreeSet<Aci>,
    /// When we last posted in each chat (from any of our devices), for
    /// slowmode.
    last_post: HashMap<GroupId, u64>,
    identities: HashMap<Aci, String>,
    safety_changed: BTreeSet<Aci>,
    reminded: BTreeSet<String>,
    /// History we asked for (by id), when we last asked per channel, and
    /// which channels of which requests someone has answered: whether only
    /// the bridge that carries it has.
    history_asked: HashMap<String, above::Request>,
    history_last_ask: HashMap<GroupId, u64>,
    /// Channels whose history hasn't come, how often we've asked for it
    /// again, and the first wait, ms (engine/history_again.rs).
    history_awaited: HashMap<GroupId, u32>,
    history_retry: u64,
    /// What we were told there's history in, and when we'll ask; within how
    /// long that is, ms; and the chat opened last.
    history_soon: Vec<(u64, Vec<GroupId>)>,
    /// Channels we were just let into, whose past we haven't asked for yet.
    history_let_in: Vec<history_again::LetIn>,
    history_spread: u64,
    history_opened: Option<GroupId>,
    history_answered: BTreeMap<(String, GroupId), bool>,
    early_asks: Vec<early_asks::Early>,
    /// What others share, and our own choices.
    presence: HashMap<Aci, crate::presence::Presence>,
    my_presence: crate::presence::MyPresence,
    /// We said we're 18 or over (for age-restricted channels).
    adult: bool,
    /// Developer Mode (engine/copy_ids.rs).
    developer_mode: bool,
    /// "Enter key sends" (engine/enter_key.rs).
    enter_sends: bool,
    /// Replies that wait for App lock (engine/waiting_replies.rs).
    waiting_replies: Vec<(GroupId, String)>,
    /// Reading waits for the newest message (engine/read_at_newest.rs).
    read_at_newest: bool,
    /// engine/data_settings.rs
    data: crate::data_settings::DataSettings,
    /// engine/chat_style.rs
    styles: crate::chat_style::Styles,
    photos: chat_style::Photos,
    /// Signal's chat folders, pins, archive and mutes (read only), and our
    /// own setting for plain chats.
    chats: crate::chats::ChatsState,
    /// Groups the app keeps for itself (the update group): in no list,
    /// never notifying (engine/app_groups.rs).
    app_groups: HashSet<GroupId>,
    /// Our Signal profile name: what everyone sees, so what we're called
    /// here too, over whatever the phone's contacts call us.
    my_name: Option<String>,
    /// When we last looked for expired invite links.
    invites_checked: u64,
    /// Control groups we're in whose server we don't have: when we last
    /// asked for it, and how many times.
    asked_unknown: HashMap<GroupId, (u64, u32)>,
    /// Who runs sigcord, by control group, until we know the server or
    /// that they're in it (engine/who_runs.rs).
    heard: BTreeMap<GroupId, BTreeSet<Aci>>,
    /// Our servers' order and folders (engine/server_folders.rs).
    arranged: server_folders::Arranged,
    /// Notification profiles, and the clock where this device is, for their
    /// schedules (engine/notify_profiles.rs).
    profiles: notify_profiles::Profiles,
    files: files_again::Files,
    zone: crate::local_clock::Zone,
    /// Commands from recording our own sends (see `take_deferred`).
    deferred: Vec<Command>,
    /// Our own actions in each chat, which read it (engine/acted.rs).
    acting: acted::Acting,
    /// Calls' lines: (chat, call id) → the line.
    call_lines: HashMap<(GroupId, u64), MessageRef>,
    /// "join" asks we answered as a vanity name's host: by whom, when; and
    /// all recent answers (for the rate limit).
    vanity_asks: HashMap<Aci, u64>,
    vanity_recent: std::collections::VecDeque<u64>,
    /// People who said which of our invite codes brought them, before
    /// their request to join reached us: who → (server, code, when).
    invite_claims: HashMap<Aci, (ServerId, String, u64)>,
    /// AutoMod's spam rule: what each author sent lately, and what it
    /// flagged (in memory only).
    spam: crate::spam::SpamTracker,
    spam_flagged: HashSet<MessageRef>,
    /// Who hosts webhooks for each server, and where; and where we do.
    webhook_hosts: BTreeMap<ServerId, BTreeMap<Aci, String>>,
    bridge: bridge::BridgeState,
    above: above::AboveState,
    view_once: view_once::OnceIndex,
    early_views: viewed::EarlyViews,
    early_unpins: from_phone::EarlyUnpins,
    /// What read syncs name that isn't a message here (engine/read_notes.rs).
    read_syncs: read_notes::ReadSyncs,
    /// Reactions to our messages, to tell of (engine/reaction_notes.rs).
    reaction_notes: reaction_notes::ReactionNotes,
    /// Our other devices in use, and what waits for them (engine/elsewhere.rs).
    elsewhere: elsewhere::Elsewhere,
    stories: stories::StoryState,
    /// Bots' buttons under their messages.
    buttons: HashMap<MessageRef, Vec<crate::control::Button>>,
    /// Forms our bot opened: id → (secret, for whom, channel, when).
    modals_open: HashMap<String, ([u8; 32], Aci, GroupId, u64)>,
    /// Forms bots opened for us, waiting (with their keys).
    modals_for_me: Vec<(crate::views::ModalView, String, u64)>,
    /// Bots' answers for us alone, by channel (not kept).
    ephemeral: Vec<(GroupId, StoredMessage)>,
    /// Commands we (a bot) answer in 1:1 chats: Discord's DM and
    /// user-installed contexts. Set by the bot's app.
    pub dm_commands: Vec<crate::manifest::SlashCommand>,
    /// Our activities (we're a bot): see [`crate::activity`].
    pub activities: Vec<crate::activity::ActivityDef>,
    /// Our uses of installed apps, waiting for answers: (app, the use's
    /// sent_at in our 1:1 with it, the chat it was typed in, the use as
    /// typed, when noted).
    app_uses: Vec<(Aci, u64, GroupId, String, u64)>,
    /// Answers quoting a message of ours that came before we'd noted the
    /// use (a quick bot): (app, quoted sent_at, its sent_at, body, when).
    early_answers: Vec<(Aci, u64, u64, String, u64)>,
    webhook_base: Option<String>,
    /// Notifications not yet handed to the app.
    notes: Vec<Notification>,
    typing: HashMap<GroupId, BTreeMap<Aci, u64>>,
    store: Option<Arc<dyn MessageSource>>,
    limits: Limits,
    /// Groups whose window is in memory.
    loaded: HashSet<GroupId>,
    /// Loaded groups whose whole history is in memory.
    complete: HashSet<GroupId>,
    /// While scrolled back, keep messages from here on.
    floor: HashMap<GroupId, u64>,
    touched: HashMap<GroupId, u64>,
    tick: u64,
    /// Messages for groups that aren't loaded, waiting for the next flush.
    pending: HashMap<GroupId, Vec<StoredMessage>>,
    dirty_msgs: BTreeSet<MessageRef>,
    dirty_reactions: BTreeSet<MessageRef>,
    dirty_activity: HashSet<GroupId>,
    /// Disappearing messages to erase from disk at the next flush.
    removed: BTreeSet<MessageRef>,
    /// Disappearing messages erased, with no store (with one, the store
    /// keeps them): a copy that comes again stays gone (engine/erased.rs).
    erased: BTreeSet<MessageRef>,
    /// Deletes and edits of messages we don't have (engine/late_history.rs):
    /// a phone's history, or a backup, brings its copy of a message after
    /// the live delete or edit of it.
    early_patches: HashMap<MessageRef, Patch>,
    late: late_history::Late,
    saving: saving::Saving,
    pub progress: crate::history_progress::Progress,
    /// Something other than messages changed since the last save.
    /// Signal groups that were ended (engine/ended.rs).
    ended: ended::Ends,
    state_dirty: bool,
    reassembler: Reassembler,
    /// Files that came with a piece of a control message, by its sender and
    /// id, until the rest comes (engine/pieces.rs).
    piece_files: HashMap<(Aci, String), Vec<Attachment>>,
    /// Connected to Signal, as the backend last said (the apps take it as
    /// connected until told otherwise, so this does too).
    connected: bool,
    /// Our backend is the demo's made-up network ([`crate::backend::Backend::made_up`]).
    made_up: bool,
    clock: u64,
}

/// A custom emoji that isn't there, or not any more: a reaction can outlast
/// its emoji.
fn not_of_server(name: &str) -> String {
    tr!(":{name}: is not an emoji of this server", in "why a reaction wasn't given; {name} is one of a server's own emoji, as it's typed")
}

fn not_signals(emoji: &str) -> String {
    tr!("{emoji} is not an emoji Signal accepts", in "why a reaction wasn't given")
}

impl Engine {
    pub fn new(me: Aci) -> Engine {
        Engine {
            me,
            device: None,
            servers: BTreeMap::new(),
            deleted: BTreeMap::new(),
            removals: BTreeMap::new(),
            leaving: BTreeMap::new(),
            groups: HashMap::new(),
            contacts: HashMap::new(),
            messages: HashMap::new(),
            reactions: HashMap::new(),
            activity: HashMap::new(),
            pins: HashMap::new(),
            notify: HashMap::new(),
            accepted: BTreeSet::new(),
            blocked: BTreeSet::new(),
            last_post: HashMap::new(),
            identities: HashMap::new(),
            safety_changed: BTreeSet::new(),
            reminded: BTreeSet::new(),
            history_asked: HashMap::new(),
            history_last_ask: HashMap::new(),
            history_awaited: HashMap::new(),
            history_retry: 600_000,
            history_soon: vec![],
            history_let_in: vec![],
            history_spread: 60_000,
            history_opened: None,
            history_answered: BTreeMap::new(),
            early_asks: vec![],
            presence: HashMap::new(),
            my_presence: Default::default(),
            adult: false,
            developer_mode: false,
            enter_sends: false,
            waiting_replies: vec![],
            read_at_newest: false,
            data: Default::default(),
            styles: Default::default(),
            photos: Default::default(),
            chats: Default::default(),
            app_groups: HashSet::new(),
            my_name: None,
            invites_checked: 0,
            asked_unknown: HashMap::new(),
            heard: BTreeMap::new(),
            arranged: Default::default(),
            profiles: Default::default(),
            files: Default::default(),
            zone: Default::default(),
            deferred: vec![],
            acting: Default::default(),
            call_lines: HashMap::new(),
            vanity_asks: HashMap::new(),
            vanity_recent: std::collections::VecDeque::new(),
            invite_claims: HashMap::new(),
            spam: Default::default(),
            spam_flagged: HashSet::new(),
            webhook_hosts: BTreeMap::new(),
            bridge: Default::default(),
            above: Default::default(),
            view_once: Default::default(),
            early_views: Default::default(),
            early_unpins: Default::default(),
            read_syncs: Default::default(),
            reaction_notes: Default::default(),
            elsewhere: Default::default(),
            stories: Default::default(),
            buttons: HashMap::new(),
            modals_open: HashMap::new(),
            modals_for_me: vec![],
            ephemeral: vec![],
            dm_commands: vec![],
            activities: vec![],
            app_uses: vec![],
            early_answers: vec![],
            webhook_base: None,
            notes: vec![],
            typing: HashMap::new(),
            store: None,
            limits: Limits::default(),
            loaded: HashSet::new(),
            complete: HashSet::new(),
            floor: HashMap::new(),
            touched: HashMap::new(),
            tick: 0,
            pending: HashMap::new(),
            dirty_msgs: BTreeSet::new(),
            dirty_reactions: BTreeSet::new(),
            dirty_activity: HashSet::new(),
            removed: BTreeSet::new(),
            erased: BTreeSet::new(),
            early_patches: HashMap::new(),
            late: Default::default(),
            saving: Default::default(),
            progress: Default::default(),
            ended: Default::default(),
            state_dirty: false,
            reassembler: Reassembler::default(),
            piece_files: HashMap::new(),
            connected: true,
            made_up: false,
            clock: 0,
        }
    }

    pub fn me(&self) -> &Aci {
        &self.me
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let stored = self.store.is_some();
        EngineSnapshot {
            me: Some(self.me.clone()),
            servers: self.servers.clone(),
            groups: self.groups.clone(),
            contacts: self.contacts.clone(),
            messages: if stored { HashMap::new() } else { self.messages.clone() },
            erased: if stored { BTreeSet::new() } else { self.erased.clone() },
            reactions: if stored { vec![] } else { self.reactions.iter().map(|(k, v)| (k.clone(), v.clone())).collect() },
            read_up_to: HashMap::new(),
            activity: if stored { HashMap::new() } else { self.activity.clone() },
            pins: self.pins.clone(),
            notify: self.notify.clone(),
            accepted: self.accepted.clone(),
            blocked: self.blocked.clone(),
            requests: true,
            identities: self.identities.clone(),
            safety_changed: self.safety_changed.clone(),
            reminded: self.reminded.clone(),
            presence: self.presence.clone(),
            my_presence: self.my_presence.clone(),
            adult: self.adult,
            developer_mode: self.developer_mode,
            enter_sends: self.enter_sends,
            waiting_replies: self.waiting_replies.clone(),
            read_at_newest: self.read_at_newest,
            data: self.data.clone(),
            styles: self.styles.clone(),
            webhook_hosts: self.webhook_hosts.clone(),
            buttons: self.buttons.iter().map(|(r, b)| (r.clone(), b.clone())).collect(),
            chats: self.chats.clone(),
            my_name: self.my_name.clone(),
            app_groups: self.app_groups.iter().copied().collect(),
            bridge: self.bridge.clone(),
            above: self.above.clone(),
            view_once: self.view_once.clone(),
            stories: self.stories.clone(),
            deleted: self.deleted.clone(),
            removals: self.removals.clone(),
            leaving: self.leaving.clone(),
            read_syncs: self.read_syncs.clone(),
            reaction_notes: self.reaction_notes.clone(),
            late: self.save_late(),
            saved: self.taken_so_far(),
            progress: self.progress.saved(),
            heard: self.heard.clone(),
            arranged: self.arranged.clone(),
            profiles: self.profiles.clone(),
            files: self.files.kept.clone(),
            ended: self.ended.groups.clone(),
        }
    }

    pub fn restore(&mut self, s: EngineSnapshot) {
        self.servers = s.servers;
        self.groups = s.groups;
        self.contacts = s.contacts;
        self.messages = s.messages;
        self.erased = s.erased;
        self.reactions = s.reactions.into_iter().collect();
        self.activity = s.activity;
        self.pins = s.pins;
        self.notify = s.notify;
        self.accepted = s.accepted;
        self.blocked = s.blocked;
        self.identities = s.identities;
        self.safety_changed = s.safety_changed;
        self.reminded = s.reminded;
        self.presence = s.presence;
        self.my_presence = s.my_presence;
        self.adult = s.adult;
        self.developer_mode = s.developer_mode;
        self.enter_sends = s.enter_sends;
        self.waiting_replies = s.waiting_replies;
        self.read_at_newest = s.read_at_newest;
        self.data = s.data;
        self.styles = s.styles;
        self.webhook_hosts = s.webhook_hosts;
        self.buttons = s.buttons.into_iter().collect();
        self.chats = s.chats;
        self.my_name = s.my_name;
        self.app_groups = s.app_groups.into_iter().collect();
        self.bridge = s.bridge;
        self.above = s.above;
        self.above_restored();
        self.view_once = s.view_once;
        self.stories = s.stories;
        self.deleted = s.deleted;
        self.removals = s.removals;
        self.leaving = s.leaving;
        self.read_syncs = s.read_syncs;
        self.reaction_notes = s.reaction_notes.restored();
        self.restore_late(s.late);
        self.saved_before(s.saved);
        self.progress = s.progress;
        self.import_cut_short();
        self.heard = s.heard;
        self.arranged = s.arranged;
        self.profiles = s.profiles;
        self.files.kept = s.files;
        self.ended.groups = s.ended;
        self.servers.retain(|sid, _| !self.deleted.contains_key(sid));
        self.edits_from_save();
        self.clients_from_save();
        self.since_from_save();
        if !s.requests {
            let peers: Vec<Aci> = self.groups.keys().filter_map(dm_peer).collect();
            self.accepted.extend(peers);
            self.state_dirty = true;
        }
        // Saves from before `activity` existed: work it out.
        for (g, list) in &self.messages {
            if self.activity.contains_key(g) {
                continue;
            }
            let read = s.read_up_to.get(g).copied().unwrap_or(0);
            let unread = list.iter().filter(|m| m.sent_at > read && m.author != self.me).count() as u32;
            let last = list.last().map(|m| m.sent_at).unwrap_or(0);
            self.activity.insert(*g, Activity { last, unread, read_up_to: read, ..Default::default() });
        }
        self.load_owed();
    }

    /// Keep messages on disk from now on, with only recent ones in memory.
    /// Messages restored from an older save move into the store at the next
    /// flush.
    pub fn attach_store(&mut self, store: Arc<dyn MessageSource>, limits: Limits) {
        for (g, a) in store.activity() {
            self.activity.insert(g, a);
        }
        self.load_owed();
        self.saved_before(store.saved_up_to());
        if let Some(have) = store.wallpapers() {
            self.settle_wallpapers(have, |id| store.blurred_wallpaper(id));
        }
        for (g, list) in std::mem::take(&mut self.messages) {
            self.pending.entry(g).or_default().extend(list);
            self.dirty_activity.insert(g);
        }
        // Their erasures too: written as the store's own.
        self.removed.extend(std::mem::take(&mut self.erased));
        self.dirty_reactions.extend(self.reactions.keys().cloned());
        self.store = Some(store);
        self.limits = limits;
        self.state_dirty = true;
    }

    /// Stop using the store (at shutdown, after a final flush).
    pub fn detach_store(&mut self) {
        self.store = None;
    }

    /// Changes to write to the store since the last call, coalesced: a
    /// message edited five times, or reacted to a thousand times, is one
    /// write.
    pub fn take_outbox(&mut self) -> Vec<StoreOp> {
        let ops = self.outbox();
        self.written(&ops);
        ops
    }

    /// [`Self::take_outbox`] for a write that happens while the engine
    /// goes on: messages not in memory, and erasures, stay where loading
    /// sees them (`pending`, `removed`) until [`Self::written`]. Taken
    /// at once, a channel opened before the write landed came up without
    /// them, and stayed that way.
    pub fn outbox(&mut self) -> Vec<StoreOp> {
        if self.store.is_none() {
            return vec![];
        }
        let mut ops = vec![];
        // Erasures first: nothing below may write a removed message back.
        for r in &self.removed {
            ops.push(StoreOp::Remove { target: r.clone() });
        }
        // (Expiry already dropped erased messages from `pending` and
        // `dirty_msgs`, and nothing loads, patches or takes a copy of them
        // back (engine/erased.rs), so nothing below writes one again.)
        for (group, list) in &self.pending {
            ops.extend(list.iter().map(|msg| StoreOp::Message { group: *group, msg: msg.clone() }));
        }
        for r in std::mem::take(&mut self.dirty_msgs) {
            if let Some(m) = self.held_message(&r) {
                ops.push(StoreOp::Message { group: r.group, msg: m.clone() });
            }
        }
        for r in std::mem::take(&mut self.dirty_reactions) {
            if let Some(state) = self.reactions.get(&r) {
                ops.push(StoreOp::Reaction { target: r, state: state.clone() });
            }
        }
        for g in std::mem::take(&mut self.dirty_activity) {
            if let Some(a) = self.activity.get(&g) {
                ops.push(StoreOp::Activity { group: g, activity: *a });
            }
        }
        ops.extend(std::mem::take(&mut self.stories.over).into_iter().map(|file| StoreOp::DoneWith { file }));
        ops.extend(self.photos.ops());
        ops.extend(self.our_mark());
        ops
    }

    /// `ops` from [`Self::outbox`] are on disk (or failed, and are given
    /// up as before): what they carried stops waiting, unless it changed
    /// meanwhile.
    pub fn written(&mut self, ops: &[StoreOp]) {
        let mut sent: HashMap<GroupId, HashMap<(u64, &Aci), &StoredMessage>> = HashMap::new();
        for op in ops {
            match op {
                // The store keeps its key from now on (engine/erased.rs).
                StoreOp::Remove { target } => {
                    self.removed.remove(target);
                }
                StoreOp::Message { group, msg } => {
                    sent.entry(*group).or_default().insert((msg.sent_at, &msg.author), msg);
                }
                _ => {}
            }
        }
        for (g, sent) in sent {
            if let Some(list) = self.pending.get_mut(&g) {
                list.retain(|m| sent.get(&(m.sent_at, &m.author)) != Some(&m));
                if list.is_empty() {
                    self.pending.remove(&g);
                }
            }
        }
    }

    /// True once, after anything the snapshot holds changed.
    pub fn touch_state(&mut self) {
        self.state_dirty = true;
    }

    pub fn take_state_dirty(&mut self) -> bool {
        std::mem::take(&mut self.state_dirty)
    }

    /// After a flush: shrink windows and drop least recently viewed groups
    /// to stay within [`Limits`]. Everything dropped is already on disk.
    pub fn trim(&mut self) {
        if self.store.is_none() || !self.dirty_msgs.is_empty() || !self.dirty_reactions.is_empty() || !self.pending.is_empty() {
            return;
        }
        let window = self.limits.window;
        for (g, list) in self.messages.iter_mut() {
            let mut cut = list.len().saturating_sub(window);
            if let Some(f) = self.floor.get(g) {
                cut = cut.min(list.partition_point(|m| m.sent_at < *f));
            }
            if cut > 0 {
                list.drain(..cut);
                self.complete.remove(g);
            }
        }
        let mut total: usize = self.messages.values().map(|l| l.len()).sum();
        if total > self.limits.budget {
            let mut order: Vec<(u64, GroupId)> =
                self.messages.keys().map(|g| (self.touched.get(g).copied().unwrap_or(0), *g)).collect();
            order.sort();
            for (_, g) in order {
                if total <= self.limits.budget * 3 / 4 {
                    break;
                }
                if self.floor.contains_key(&g) {
                    continue;
                }
                if let Some(list) = self.messages.remove(&g) {
                    total -= list.len();
                }
                self.loaded.remove(&g);
                self.complete.remove(&g);
                self.touched.remove(&g);
            }
        }
        // Reactions only for messages still in memory (or newer: they may
        // arrive before their message).
        let (messages, complete) = (&self.messages, &self.complete);
        self.reactions.retain(|r, _| match messages.get(&r.group) {
            None => false,
            Some(_) if complete.contains(&r.group) => true,
            Some(list) => list.first().map(|f| (r.sent_at, &r.author) >= (f.sent_at, &f.author)).unwrap_or(false),
        });
    }

    /// Load a group's recent window from the store.
    fn ensure_loaded(&mut self, g: &GroupId) {
        self.tick += 1;
        let Some(store) = self.store.clone() else { return };
        self.touched.insert(*g, self.tick);
        if self.loaded.contains(g) {
            return;
        }
        let (list, exhausted) = self.load_older(g, None, self.limits.window);
        if exhausted {
            self.complete.insert(*g);
        }
        let refs: Vec<MessageRef> = list.iter().map(|m| MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at }).collect();
        for (r, st) in store.reactions(&refs).into_iter().filter(|(r, _)| !self.removed.contains(r)) {
            self.reactions.entry(r).or_insert(st);
        }
        self.messages.insert(*g, list);
        self.loaded.insert(*g);
    }

    /// The newest `want` messages before `cursor` (exclusive; `None` =
    /// newest overall), oldest first, from disk plus any not yet written.
    /// True when there is nothing older.
    fn load_older(&mut self, g: &GroupId, cursor: Option<(u64, Aci)>, want: usize) -> (Vec<StoredMessage>, bool) {
        let Some(store) = self.store.clone() else { return (vec![], true) };
        // Expired but not yet erased from disk: already gone. Ask for that
        // many more so the window still fills.
        let skip = self.removed.iter().filter(|r| r.group == *g).count();
        let mut v = store.recent(g, cursor.as_ref().map(|(t, a)| (*t, a)), want + skip);
        let mut exhausted = v.len() < want + skip;
        if skip > 0 {
            v.retain(|m| !self.removed.contains(&MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at }));
            if v.len() > want {
                let extra = v.len() - want;
                v.drain(..extra); // still on disk; loaded when scrolled to
                exhausted = false;
            }
        }
        let below = |m: &StoredMessage| cursor.as_ref().map(|(t, a)| (m.sent_at, &m.author) < (*t, a)).unwrap_or(true);
        let (mine, mut rest): (Vec<_>, Vec<_>) = self.pending.remove(g).unwrap_or_default().into_iter().partition(|m| below(m));
        let mut merged = vec![];
        for m in mine {
            merged.push(MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
            if let Some(x) = v.iter_mut().find(|x| x.author == m.author && x.sent_at == m.sent_at) {
                *x = m; // a newer copy (edited or deleted since)
            } else {
                v.push(m);
            }
        }
        v.sort_by(|a, b| (a.sent_at, &a.author).cmp(&(b.sent_at, &b.author)));
        if v.len() > want {
            // The oldest go back to wait for the disk.
            let extra = v.len() - want;
            rest.extend(v.drain(..extra));
            exhausted = false;
        }
        for r in merged {
            if v.binary_search_by(|m| (m.sent_at, &m.author).cmp(&(r.sent_at, &r.author))).is_ok() {
                self.dirty_msgs.insert(r);
            }
        }
        if !rest.is_empty() {
            self.pending.insert(*g, rest);
        }
        self.note_carried(g, &v);
        (v, exhausted)
    }

    /// Is this message (if it exists) in memory, as opposed to only on disk?
    fn held(&self, r: &MessageRef) -> bool {
        if self.store.is_none() || self.complete.contains(&r.group) {
            return true;
        }
        if !self.loaded.contains(&r.group) {
            return false;
        }
        match self.messages.get(&r.group).and_then(|l| l.first()) {
            Some(f) => (r.sent_at, &r.author) >= (f.sent_at, &f.author),
            None => true,
        }
    }

    fn held_message(&self, r: &MessageRef) -> Option<&StoredMessage> {
        let list = self.messages.get(&r.group)?;
        let i = list.binary_search_by(|m| (m.sent_at, &m.author).cmp(&(r.sent_at, &r.author))).ok()?;
        list.get(i)
    }

    fn held_message_mut(&mut self, r: &MessageRef) -> Option<&mut StoredMessage> {
        let list = self.messages.get_mut(&r.group)?;
        let i = list.binary_search_by(|m| (m.sent_at, &m.author).cmp(&(r.sent_at, &r.author))).ok()?;
        list.get_mut(i)
    }

    /// Edit or delete a message wherever it is.
    fn patch_message(&mut self, r: &MessageRef, patch: Patch) -> bool {
        if matches!(patch, Patch::Delete) && r.author == self.me {
            self.reactions_seen(|g, t| (g, t) == (&r.group, r.sent_at));
        }
        // What may put a card's video in it, or take it out.
        let was = matches!(patch, Patch::Edit(..) | Patch::Delete | Patch::StartTimer(_)).then(|| self.cards_near(r));
        let in_card = matches!(patch, Patch::Delete) && self.lookup(r).is_some_and(|m| self.in_card(&r.group, &m));
        let found = self.change_message(r, |m| {
            patch.apply(m);
            m.was_in_card |= in_card;
        });
        if let Some(was) = was.filter(|_| found) {
            self.cards_changed(r, was);
        }
        found
    }

    /// Change a message wherever it is. False if it's nowhere.
    fn change_message(&mut self, r: &MessageRef, change: impl FnOnce(&mut StoredMessage)) -> bool {
        if let Some(m) = self.held_message_mut(r) {
            change(m);
            if self.store.is_some() {
                self.dirty_msgs.insert(r.clone());
            }
            return true;
        }
        if let Some(m) = self.pending.get_mut(&r.group).and_then(|l| l.iter_mut().find(|m| m.author == r.author && m.sent_at == r.sent_at)) {
            change(m);
            return true;
        }
        if self.held(r) || self.removed.contains(r) {
            return false;
        }
        let Some(mut m) = self.store.as_ref().and_then(|s| s.get(r)) else { return false };
        change(&mut m);
        self.pending.entry(r.group).or_default().push(m);
        true
    }

    /// The reaction state of a message, wherever the message is. Marks it
    /// for writing.
    fn reaction_mut(&mut self, t: &MessageRef) -> &mut ReactionState {
        if let Some(store) = &self.store {
            // Not in memory doesn't mean none: it may be on disk, even for
            // a message that hasn't arrived yet.
            if !self.reactions.contains_key(t) {
                if let Some((_, st)) = store.reactions(std::slice::from_ref(t)).pop().filter(|(r, _)| !self.removed.contains(r)) {
                    self.reactions.insert(t.clone(), st);
                }
            }
            self.dirty_reactions.insert(t.clone());
        }
        self.reactions.entry(t.clone()).or_default()
    }

    /// Get a group's messages ready for [`Engine::messages_view`]: load its
    /// window, and older messages from disk when scrolling back.
    pub fn prepare_view(&mut self, group: &GroupId, limit: usize, before: Option<u64>) {
        self.ensure_loaded(group);
        let Some(store) = self.store.clone() else { return };
        if before.is_none() && limit <= self.limits.window {
            self.floor.remove(group);
            return;
        }
        let b = before.unwrap_or(u64::MAX);
        // Messages at or after `b` may sit between it and what's in memory
        // (equal timestamps), so load until there are enough before it.
        loop {
            let list = self.messages.entry(*group).or_default();
            let have = list.partition_point(|m| m.sent_at < b);
            if have >= limit || self.complete.contains(group) {
                break;
            }
            let cursor = list.first().map(|m| (m.sent_at, m.author.clone()));
            let want = limit - have;
            let (older, exhausted) = self.load_older(group, cursor, want);
            if exhausted {
                self.complete.insert(*group);
            }
            let list = self.messages.entry(*group).or_default();
            let refs: Vec<MessageRef> =
                older.iter().map(|m| MessageRef { group: *group, author: m.author.clone(), sent_at: m.sent_at }).collect();
            let mut merged = older;
            merged.append(list);
            *list = merged;
            for (r, st) in store.reactions(&refs).into_iter().filter(|(r, _)| !self.removed.contains(r)) {
                self.reactions.entry(r).or_insert(st);
            }
            if refs.is_empty() {
                break;
            }
        }
        let list = &self.messages[group];
        let floor = list[list.partition_point(|m| m.sent_at < b).saturating_sub(limit)..].first().map(|m| m.sent_at).unwrap_or(b);
        self.floor.insert(*group, floor);
    }

    fn bump_activity(&mut self, group: GroupId, author: &Aci, sent_at: u64, mentioned: bool) {
        let me = &self.me;
        let a = self.activity.entry(group).or_default();
        a.last = a.last.max(sent_at);
        if author != me && sent_at > a.read_up_to {
            a.unread += 1;
            a.mentions += u32::from(mentioned);
        }
        if self.store.is_some() {
            self.dirty_activity.insert(group);
        }
    }

    /// Strictly increasing local time, so events handled in the same
    /// millisecond still keep their order.
    fn now(&mut self) -> u64 {
        self.clock = (self.clock + 1).max(now_ms());
        self.clock
    }

    /// The time, for reading (doesn't advance the clock).
    fn wall(&self) -> u64 {
        self.clock.max(now_ms())
    }

    // ---------------------------------------------------------------- lookup

    pub fn manifest(&self, id: &ServerId) -> Option<&Manifest> {
        self.servers.get(id).map(|s| &s.manifest)
    }

    pub fn server_state(&self, id: &ServerId) -> Option<&ServerState> {
        self.servers.get(id)
    }

    pub fn server_ids(&self) -> Vec<ServerId> {
        self.servers.keys().cloned().collect()
    }

    pub fn groups(&self) -> &HashMap<GroupId, GroupInfo> {
        &self.groups
    }

    pub fn group(&self, g: &GroupId) -> Option<&GroupInfo> {
        self.groups.get(g)
    }

    /// Make sure a 1:1 chat is listed. True if it's new.
    pub fn ensure_dm(&mut self, g: &GroupId) -> bool {
        let Some(peer) = dm_peer(g) else { return false };
        if self.groups.contains_key(g) {
            return false;
        }
        let members: BTreeSet<Aci> = [self.me.clone(), peer].into();
        self.groups.insert(
            *g,
            GroupInfo {
                group: GroupRef { id: *g, master_key: None },
                title: String::new(),
                description: String::new(),
                members,
                admins: BTreeSet::new(),
                announcement_only: false,
                pending: BTreeSet::new(),
                requesting: BTreeSet::new(),
                invite_link: None,
                disappearing_timer: None,
                access: Default::default(),
                avatar: String::new(),
                ended: false,
            },
        );
        self.state_dirty = true;
        true
    }

    /// A server's events, soonest first. Ended ones stay a day (unless
    /// it ended without an end time: then three hours after the start).
    pub fn events_view(&self, server: &str) -> Vec<EventView> {
        let Some(s) = self.servers.get(&ServerId(server.into())) else { return vec![] };
        let m = &s.manifest;
        let now = self.wall();
        let can_manage = m.permissions_of(&self.me).contains(Permissions::MANAGE_EVENTS);
        const HOUR: u64 = 3_600_000;
        let mut out: Vec<EventView> = m
            .events
            .iter()
            .filter_map(|e| {
                let end = e.end.unwrap_or(e.start + 3 * HOUR);
                let status = match () {
                    _ if e.cancelled => "cancelled",
                    _ if now < e.start => "scheduled",
                    _ if now < end => "live",
                    _ => "ended",
                };
                if status == "ended" && now > end + 24 * HOUR {
                    return None;
                }
                let interested = m.members.values().filter(|x| x.interested.contains(&e.id)).count() as u32;
                Some(EventView {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    description: e.description.clone(),
                    start: e.start,
                    end: e.end,
                    channel: e.channel.as_ref().map(|c| c.0.clone()),
                    channel_name: e.channel.as_ref().and_then(|c| m.channel(c)).map(|c| c.name.clone()),
                    channel_kind: e.channel.as_ref().and_then(|c| m.channel(c)).map(crate::channel_editor::key_of),
                    location: e.location.clone(),
                    creator: e.created_by.0.clone(),
                    creator_name: self.display_name(&e.created_by, Some(m)),
                    interested,
                    me_interested: m.members.get(&self.me).is_some_and(|x| x.interested.contains(&e.id)),
                    status: status.into(),
                    can_manage,
                })
            })
            .collect();
        out.sort_by_key(|e| (e.status == "ended" || e.status == "cancelled", e.start));
        out
    }

    /// Why we can't post in this chat right now, if we can't: what the
    /// chat's `can_send` says no to ([`Self::send_hold`]), its age gate,
    /// or slowmode (seconds left).
    pub fn posting_hold(&self, g: &GroupId) -> Option<Hold> {
        if let Some(h) = self.send_hold(g) {
            return Some(h);
        }
        if self.age_gated(g) {
            return Some(Hold::AgeGate);
        }
        let (s, ch) = self.locate(g)?;
        let wait = self.slowmode_wait(&s.manifest, ch?, self.wall());
        (wait > 0).then_some(Hold::Slowmode { wait })
    }

    /// Slowmode's wait here (seconds) had we posted at `at`: a message of
    /// ours still on its way counts (see DESIGN.md, Sending files).
    pub fn slowmode_after(&self, g: &GroupId, at: u64) -> u32 {
        let Some((s, Some(ch))) = self.locate(g) else { return 0 };
        if ch.slowmode == 0 || self.slowmode_exempt(&s.manifest) {
            return 0;
        }
        (at + ch.slowmode as u64 * 1000).saturating_sub(self.wall()).div_ceil(1000) as u32
    }

    /// Slowmode doesn't hold people who manage channels: one rule for the
    /// wait, the refusal and the view's `slowmode_exempt`.
    fn slowmode_exempt(&self, m: &Manifest) -> bool {
        m.permissions_of(&self.me).contains(Permissions::MANAGE_CHANNELS)
    }

    fn slowmode_wait(&self, m: &Manifest, ch: &Channel, now: u64) -> u32 {
        if ch.slowmode == 0 || self.slowmode_exempt(m) {
            return 0;
        }
        let Some(last) = self.last_post.get(&ch.group.id) else { return 0 };
        let free_at = last + ch.slowmode as u64 * 1000;
        (free_at.saturating_sub(now)).div_ceil(1000) as u32
    }

    /// A 1:1 chat with someone we haven't accepted. Signal's rule: not
    /// from our phone's address book (contacts with a number), never
    /// written to, never accepted.
    pub fn is_request(&self, g: &GroupId) -> bool {
        let Some(peer) = dm_peer(g) else { return false };
        peer != self.me
            && !self.accepted.contains(&peer)
            && !self.contacts.get(&peer).is_some_and(|c| c.number.is_some())
    }

    /// We've seen the new safety number; stop warning.
    pub fn ack_safety(&mut self, who: &Aci) -> Vec<Change> {
        if !self.safety_changed.remove(who) {
            return vec![];
        }
        self.state_dirty = true;
        vec![Change::Channels { server: HOME.into() }]
    }

    pub fn safety_changed(&self, who: &Aci) -> bool {
        self.safety_changed.contains(who)
    }

    pub fn is_blocked(&self, who: &Aci) -> bool {
        self.blocked.contains(who)
    }

    pub fn blocked_list(&self) -> Vec<Aci> {
        self.blocked.iter().cloned().collect()
    }

    pub fn set_blocked(&mut self, who: &Aci, blocked: bool) -> Vec<Change> {
        let changed = if blocked { self.blocked.insert(who.clone()) } else { self.blocked.remove(who) };
        if !changed {
            return vec![];
        }
        self.state_dirty = true;
        vec![Change::Servers, Change::Channels { server: HOME.into() }]
    }

    /// Act on an answer to a message request (ours, here or elsewhere).
    pub fn answer_request(&mut self, peer: &Aci, answer: RequestAnswer) -> Vec<Change> {
        let mut ch = vec![];
        match answer {
            // Accepting also unblocks (Signal's apps unblock this way).
            RequestAnswer::Accept => {
                self.accepted.insert(peer.clone());
                self.state_dirty = true;
                ch.extend(self.set_blocked(peer, false));
                ch.push(Change::Channels { server: HOME.into() });
            }
            RequestAnswer::Block => ch.extend(self.set_blocked(peer, true)),
            RequestAnswer::Delete => {}
            RequestAnswer::BlockAndDelete => ch.extend(self.set_blocked(peer, true)),
        }
        if matches!(answer, RequestAnswer::Delete | RequestAnswer::BlockAndDelete) {
            if let Some(g) = dm_group(peer) {
                ch.extend(self.delete_chat(&g));
            }
        }
        ch
    }

    /// Forget a 1:1 chat and everything in it (on disk at the next flush).
    pub fn delete_chat(&mut self, g: &GroupId) -> Vec<Change> {
        if dm_peer(g).is_none() {
            return vec![];
        }
        self.note_cleared(g);
        self.erase_group(g);
        self.groups.remove(g);
        self.state_dirty = true;
        vec![Change::Messages { group: *g }, Change::Servers, Change::Channels { server: HOME.into() }]
    }

    /// A 1:1 chat's name: the other person's, or Note to Self.
    fn dm_name(&self, peer: &Aci) -> String {
        if peer == &self.me {
            crate::new_message::NOTE_TO_SELF.text().into()
        } else {
            self.display_name(peer, None)
        }
    }

    /// (server, channel) a group belongs to, if any.
    pub fn locate(&self, g: &GroupId) -> Option<(&ServerState, Option<&Channel>)> {
        self.servers.values().find_map(|s| {
            if &s.manifest.control_group.id == g {
                Some((s, None))
            } else {
                s.manifest.channel_by_group(g).map(|c| (s, Some(c)))
            }
        })
    }

    fn server_of_group(&self, g: &GroupId) -> Option<&Manifest> {
        self.locate(g).map(|(s, _)| &s.manifest)
    }

    fn is_control_group(&self, g: &GroupId) -> bool {
        matches!(self.locate(g), Some((_, None)))
    }

    /// What our contacts (or Signal's profiles) call them, if we know.
    pub fn contact_name(&self, who: &Aci) -> Option<&str> {
        self.contacts.get(who).map(|c| c.name.as_str())
    }

    /// Our Signal profile name changed (we set it, or fetched it): every
    /// list that shows us, and our photo, may be out of date.
    pub fn set_my_name(&mut self, name: Option<String>) -> Vec<Change> {
        let name = name.filter(|n| !n.trim().is_empty());
        let mut changes = vec![Change::Profile { who: self.me.clone() }];
        if name.is_some() && name != self.my_name {
            self.my_name = name;
            self.state_dirty = true;
            changes.push(Change::Servers);
            changes.extend(self.servers.keys().map(|s| Change::Members { server: s.0.clone() }));
        }
        changes
    }

    /// Our Signal contacts, as last synced.
    pub fn contact_list(&self) -> impl Iterator<Item = &Contact> {
        self.contacts.values()
    }

    pub fn display_name(&self, who: &Aci, server: Option<&Manifest>) -> String {
        if let Some(nick) = server.and_then(|m| m.members.get(who)).and_then(|m| m.nickname.clone()) {
            return nick;
        }
        if who == &self.me {
            if let Some(n) = self.my_name.as_ref().filter(|n| !n.is_empty()) {
                return n.clone();
            }
            if let Some(c) = self.contacts.get(who) {
                if !c.name.is_empty() {
                    return c.name.clone();
                }
            }
            // Not translated: this name goes into sticker packs and the audit
            // log too (docs/design/languages-lists.md), as the next does.
            return "You".into();
        }
        self.contacts
            .get(who)
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty())
            // Not translated: as above.
            .unwrap_or_else(|| format!("User {}", &who.0[..who.0.len().min(6)]))
    }

    /// Someone for a list of people: whose photo and card, and their name.
    pub(crate) fn person_ref(&self, who: &Aci, server: Option<&Manifest>) -> crate::views::PersonRef {
        crate::views::PersonRef::new(who, self.display_name(who, server), who == &self.me)
    }

    // ---------------------------------------------------------------- events

    /// Fold one backend event in. Returns what changed and anything to send.
    pub fn handle(&mut self, ev: BackendEvent) -> (Vec<Change>, Vec<Command>) {
        let mut changes = vec![];
        let mut cmds = vec![];
        // Messages and reactions go to the store; anything else is saved
        // with the snapshot.
        let message_only = match &ev {
            BackendEvent::Message { body, .. } => !control::is_control_body(body),
            BackendEvent::Reaction { .. }
            | BackendEvent::Typing { .. }
            | BackendEvent::Delete { .. }
            | BackendEvent::Connection { .. }
            | BackendEvent::ReadSync { .. }
            | BackendEvent::Viewed { .. }
            | BackendEvent::ViewedSync { .. }
            | BackendEvent::PollVote { .. }
            | BackendEvent::PollEnd { .. }
            | BackendEvent::AdminDelete { .. }
            | BackendEvent::StorageChanged
            | BackendEvent::ProfileChanged { .. } => true,
            _ => false,
        };
        if !message_only || self.store.is_none() {
            self.state_dirty = true;
        }
        // Nothing from people we've blocked (as Signal), except server
        // control traffic, which keeps everyone's view of a server in step.
        let from_blocked = match &ev {
            BackendEvent::Message { author, body, .. } => self.blocked.contains(author) && !control::is_control_body(body),
            BackendEvent::Reaction { author, .. }
            | BackendEvent::Typing { author, .. }
            | BackendEvent::PollVote { author, .. }
            | BackendEvent::Pin { author, .. }
            | BackendEvent::DmTimer { author, .. }
            | BackendEvent::Story { author, .. } => self.blocked.contains(author),
            _ => false,
        };
        // A non-admin's post in an announcement-only group, which Signal's
        // apps drop (engine/announce_only.rs).
        if from_blocked || self.not_for_announcements(&ev) || self.after_the_end(&ev) {
            return (changes, cmds);
        }
        if let Some(cmds) = self.from_deleted(&ev) {
            return (changes, cmds);
        }
        self.notice_device(&ev);
        match ev {
            BackendEvent::Connection { connected } => {
                self.connected = connected;
                changes.push(Change::Connection { connected });
                if connected && std::mem::take(&mut self.progress.unlinked) {
                    changes.extend(self.progress_news());
                }
            }
            BackendEvent::ReadSync { reads } => {
                changes.extend(self.read_sync(&reads));
            }
            BackendEvent::ViewOnceOpened { author, sent_at } => {
                changes.extend(self.once_opened_elsewhere(&author, sent_at));
            }
            BackendEvent::Viewed { by, sent_at } => {
                changes.extend(self.viewed_receipt(&by, &sent_at));
            }
            BackendEvent::ViewedSync { viewed } => {
                changes.extend(self.viewed_sync(&viewed));
            }
            BackendEvent::Story { author, sent_at, group, story } => {
                changes.extend(self.story_arrived(author, sent_at, group, story));
            }
            BackendEvent::StorySent { sent_at, group, story, recipients } => {
                changes.extend(self.story_sent(sent_at, group, story, recipients));
            }
            BackendEvent::StoryRecipients { sent_at, recipients } => {
                changes.extend(self.story_recipients(sent_at, recipients));
            }
            BackendEvent::DmTimer { group, author: _, timer } => {
                if dm_peer(&group).is_some() {
                    self.ensure_dm(&group);
                    if let Some(g) = self.groups.get_mut(&group) {
                        g.disappearing_timer = timer.filter(|t| *t > 0);
                    }
                    changes.push(Change::Channels { server: HOME.into() });
                }
            }
            BackendEvent::ChatStyles { styles } => changes.extend(self.signals_styles(styles)),
            BackendEvent::TimerBefore { peer, timer } => {
                changes.extend(self.timer_before(&peer, timer));
            }
            BackendEvent::RequestAnswered { peer, answer } => {
                changes.extend(self.answer_request(&peer, answer));
            }
            BackendEvent::AcceptedBefore { peer } => {
                changes.extend(self.accepted_before(&peer));
            }
            BackendEvent::History { group, items } => {
                changes.extend(self.transferred(group, items));
            }
            BackendEvent::HistoryTransfer { status } => {
                // Saved: that one is under way, and how it ended.
                self.state_dirty |= self.late.running == status.ended() || status.ended();
                self.late.running = !status.ended();
                self.progress.stage = Some((&status).into());
                changes.extend(self.progress_news());
            }
            BackendEvent::SettingUp { on } => {
                self.progress.setting_up = on;
                changes.extend(self.progress_news());
            }
            BackendEvent::Unlinked => {
                self.progress.unlinked = true;
                changes.extend(self.progress_news());
            }
            BackendEvent::PhoneFiles { target, answer } => cmds.extend(self.phone_said(target, answer)),
            // The client reads the new organisation itself.
            BackendEvent::StorageChanged => {}
            // The client takes it apart (client/saving.rs).
            BackendEvent::Kept { .. } => {}
            // The client fetches the profile again itself.
            BackendEvent::ProfileChanged { .. } => {}
            // The client keeps it (client/call_links.rs).
            BackendEvent::CallLinkSynced { .. } => {}
            BackendEvent::Identity { peer, key } => {
                if peer != self.me {
                    match self.identities.insert(peer.clone(), key.clone()) {
                        Some(old) if old != key => {
                            self.safety_changed.insert(peer);
                            changes.push(Change::Channels { server: HOME.into() });
                        }
                        Some(_) => {}
                        None => {}
                    }
                }
            }
            BackendEvent::BlockedList { acis } => {
                let acis: BTreeSet<Aci> = acis.into_iter().collect();
                if acis != self.blocked {
                    self.blocked = acis;
                    changes.push(Change::Servers);
                    changes.push(Change::Channels { server: HOME.into() });
                }
            }
            BackendEvent::PollVote { group, author, target, options, count } => {
                if target.group == group && self.patch_message(&target, Patch::Vote { voter: author, count, options }) {
                    changes.push(Change::Messages { group });
                }
            }
            BackendEvent::PollEnd { group, author, target_sent_at } => {
                let r = MessageRef { group, author, sent_at: target_sent_at };
                if self.patch_message(&r, Patch::EndPoll) {
                    changes.push(Change::Messages { group });
                }
            }
            BackendEvent::AdminDelete { group, author, target } => {
                // Signal's rule: only the group's admins may.
                let admin = self.groups.get(&group).map(|g| g.admins.contains(&author)).unwrap_or(false);
                if !admin {
                    tracing::debug!("ignoring a delete-for-everyone from a non-admin");
                } else if target.group == group {
                    let copies = self.lookup(&target).map(|m| self.crosspost_copies(group, &m)).unwrap_or_default();
                    if self.patch_message(&target, Patch::Delete) {
                        changes.push(Change::Messages { group });
                        cmds.extend(self.crosspost_deletes(copies));
                    } else {
                        self.patch_early(target, Patch::Delete);
                    }
                }
            }
            BackendEvent::Pin { group, author, target, pinned, until } => {
                let member = self.groups.get(&group).map(|g| g.members.contains(&author)).unwrap_or(false);
                if target.group != group || !member {
                    return (changes, cmds);
                }
                let at = self.now();
                self.note_unpin(&target, pinned);
                let list = self.pins.entry(group).or_default();
                list.retain(|p| p.target != target);
                if pinned {
                    list.push(Pin { target, by: author, at, until });
                }
                changes.push(Change::Messages { group });
            }
            BackendEvent::Contact { contact } => {
                changes.extend(self.contact_told(contact));
            }
            BackendEvent::GroupUpdated { info } => {
                let gid = info.group.id;
                let was_member = self.groups.get(&gid).map(|g| g.members.contains(&self.me)).unwrap_or(false);
                // Keep a master key we already know if the backend doesn't report it.
                let mut info = info;
                if info.group.master_key.is_none() {
                    if let Some(old) = self.groups.get(&gid) {
                        info.group.master_key = old.group.master_key;
                    }
                }
                let now_member = info.members.contains(&self.me);
                let old_link = self.groups.get(&gid).and_then(|g| g.invite_link.as_ref()).map(|l| l.url.clone());
                let new_link = info.invite_link.as_ref().map(|l| l.url.clone());
                self.groups.insert(gid, info);
                self.settle_heard(&gid);
                if let Some((s, _)) = self.locate(&gid) {
                    let sid = s.manifest.server_id.clone();
                    // A new link: listings we posted of this server now
                    // point at a dead one.
                    if self.is_control_group(&gid) && new_link.is_some() && old_link.is_some() && new_link != old_link && s.manifest.listing.is_some() {
                        cmds.push(Command::RefreshListings { server: sid.clone() });
                    }
                    changes.push(Change::Channels { server: sid.0.clone() });
                    changes.push(Change::Members { server: sid.0.clone() });
                    if self.can_manage_signal(&sid) {
                        cmds.push(Command::Reconcile { server: sid });
                    }
                    // Newly in a control group: introduce ourselves and ask for the manifest.
                    if self.is_control_group(&gid) && now_member && !was_member {
                        // Not translated: for the log.
                        cmds.extend(self.hello_and_sync(&gid, "newly in its control group"));
                    }
                    // Someone who named one of our invite codes is now asking.
                    if self.is_control_group(&gid) {
                        cmds.extend(self.claims_now_asking(&gid));
                    }
                    // Newly in a channel: ask for what came before.
                    if !self.is_control_group(&gid) && now_member && !was_member {
                        cmds.extend(self.let_into(gid));
                    }
                } else if now_member && !was_member && self.looks_like_control(&gid) {
                    // A control group of a server we don't know yet.
                    tracing::info!("in the control group {gid:?} of a server we don't know: asking for it");
                    let now = self.wall();
                    self.asked_unknown.insert(gid, (now, 1));
                    cmds.push(Command::SendControl {
                        group: gid,
                        event: ControlEvent::SyncRequest { server_id: ServerId(String::new()), have_version: 0 },
                    });
                }
                changes.push(Change::Servers);
            }
            BackendEvent::GroupLeft { group } => {
                if let Some(g) = self.groups.get_mut(&group) {
                    g.members.remove(&self.me);
                    g.admins.remove(&self.me);
                }
                self.forget_styles(&[crate::chat_style::Place::Chat(group)]);
                changes.push(Change::Servers);
            }
            BackendEvent::GroupEnded { group, at } => changes.extend(self.group_ended(group, at)),
            BackendEvent::Typing { group, author, started } => {
                let now = self.now();
                let t = self.typing.entry(group).or_default();
                if started {
                    t.insert(author, now);
                } else {
                    t.remove(&author);
                }
                changes.push(Change::Typing { group });
            }
            // For the calling engine; the client passes these on.
            BackendEvent::CallSignal { .. } => {}
            // The client hands these to the friend map before they get here.
            BackendEvent::AppPayload { .. } => {}
            BackendEvent::Call { group, peer, at, id, update } => {
                use crate::backend::{CallInfo, CallUpdate};
                // Signal's rule: someone whose message request we haven't
                // accepted can't ring us (the phone answers "needs
                // permission"). Our phone's own log is another matter.
                if !matches!(update, CallUpdate::Logged { .. }) && self.is_request(&group) {
                    return (changes, cmds);
                }
                if let Some(r) = self.call_lines.get(&(group, id)).cloned() {
                    let Some(old) = self.message_copy(&r).and_then(|m| m.call) else {
                        return (changes, cmds);
                    };
                    let state = match &update {
                        CallUpdate::Ended { accepted: true } if old.state == "ringing" => "answered",
                        CallUpdate::Ended { .. } if old.state == "ringing" => "missed",
                        CallUpdate::Logged { outgoing, accepted, .. } => match (outgoing, accepted) {
                            (_, true) => "answered",
                            (true, false) => "unanswered",
                            (false, false) => "missed",
                        },
                        _ => return (changes, cmds),
                    };
                    if self.patch_message(&r, Patch::Call(CallInfo { state: state.into(), ..old })) {
                        changes.push(Change::Messages { group });
                    }
                    return (changes, cmds);
                }
                let (author, info) = match update {
                    CallUpdate::Ringing { video } => {
                        // As its offer was (`Client::call_signal`), if that
                        // was now: an old one rang while we weren't there.
                        let held = now_ms().saturating_sub(at) < 60_000 && !self.profile_lets(&group, crate::notify_profiles::Kind::Call);
                        (peer, CallInfo { id, video, state: "ringing".into(), held, ..Default::default() })
                    }
                    // An end without its start tells us little.
                    CallUpdate::Ended { .. } => return (changes, cmds),
                    CallUpdate::Logged { video, outgoing, accepted } => {
                        let state = match (outgoing, accepted) {
                            (_, true) => "answered",
                            (true, false) => "unanswered",
                            (false, false) => "missed",
                        };
                        (if outgoing { self.me.clone() } else { peer }, CallInfo { id, video, outgoing, state: state.into(), ..Default::default() })
                    }
                    CallUpdate::GroupCall => (peer, CallInfo { id, group: true, state: "started".into(), ..Default::default() }),
                };
                if self.call_lines.len() >= 2000 {
                    self.call_lines.clear();
                }
                self.call_lines.insert((group, id), MessageRef { group, author: author.clone(), sent_at: at });
                let ev = BackendEvent::Message {
                    group,
                    author,
                    sent_at: at,
                    body: String::new(),
                    quote: None,
                    sticker: None,
                    attachments: vec![],
                    edit_of: None,
                    meta: crate::backend::MessageMeta { call: Some(info), ..Default::default() },
                };
                return self.handle(ev);
            }
            BackendEvent::Delete { group, author, target_sent_at } => {
                // A story deleted for everyone comes as a delete naming it.
                if self.story_deleted(&author, target_sent_at) {
                    changes.push(Change::Stories);
                    return (changes, cmds);
                }
                let r = MessageRef { group, author, sent_at: target_sent_at };
                let copies = self.lookup(&r).map(|m| self.crosspost_copies(group, &m)).unwrap_or_default();
                if self.patch_message(&r, Patch::Delete) {
                    changes.push(Change::Messages { group });
                    cmds.extend(self.crosspost_deletes(copies));
                } else {
                    self.patch_early(r, Patch::Delete);
                }
            }
            BackendEvent::Reaction { group, author, target, emoji, remove, at: made } => {
                if !emoji::is_signal_reaction_emoji(&emoji) {
                    // Same rule as Signal-Android: not a real emoji, ignore.
                    return (changes, cmds);
                }
                if target.group != group {
                    return (changes, cmds);
                }
                // Order by when we saw it, on the same clock as overlay events.
                let at = self.now();
                let before = self.reactions_before(&target, &author);
                self.reaction_mut(&target).apply_signal(&author, &emoji, remove, at);
                if let Some(before) = before {
                    self.reacted(&target, &author, &before, made);
                }
                changes.push(Change::Messages { group });
            }
            BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, meta } => {
                if control::is_control_body(&body) {
                    if let Some((ev, files)) = self.control_piece(&author, &body, attachments) {
                        let before = self.reactions_before_control(&ev, &author);
                        let (c, k) = self.handle_control(group, &author, ev, &files);
                        if let Some((target, before)) = before {
                            self.reacted(&target, &author, &before, sent_at);
                        }
                        changes.extend(c);
                        cmds.extend(k);
                    }
                    return (changes, cmds);
                }
                let quote = quote.and_then(|q| self.allowed_quote(&group, &author, q));
                // Someone came through one of our invite codes.
                if edit_of.is_none() && author != self.me && dm_peer(&group).is_some() {
                    if let Some(code) = crate::invite_code::claimed_code(&body) {
                        cmds.extend(self.invite_claim(&author, &code));
                        return (changes, cmds);
                    }
                }
                // "🤖 Add to Server: link": for a bot's app to act on.
                if edit_of.is_none() && author != self.me && dm_peer(&group).is_some() {
                    if let Some((server_name, url)) = crate::app_invite::parse_app_invite(&body) {
                        cmds.push(Command::AppInvite(crate::views::AppInviteView { from: author.0.clone(), from_name: self.display_name(&author, None), server_name, url }));
                    }
                }
                // An installed app's answer to our use of it (it quotes the
                // use): posted where we used it, or shown there to us alone.
                // The 1:1 keeps its copy too, read and without a notification.
                let mut quiet = false;
                if edit_of.is_none() && author != self.me && dm_peer(&group).as_ref() == Some(&author) {
                    if let Some(q) = quote.as_ref().filter(|q| q.author == self.me && q.sent_at != 0 && q.group.is_none()) {
                        match self.app_answer(&author, q.sent_at, sent_at, &body) {
                            Some((ch, c)) => {
                                changes.extend(ch);
                                cmds.extend(c);
                                quiet = true;
                            }
                            None => {
                                let now = crate::now_ms();
                                self.early_answers.retain(|a| now.saturating_sub(a.4) < 60_000);
                                self.early_answers.push((author.clone(), q.sent_at, sent_at, body.clone(), now));
                                if self.early_answers.len() > 20 {
                                    self.early_answers.remove(0);
                                }
                            }
                        }
                    }
                }
                // A bot's answer for us alone (Discord's ephemeral reply),
                // sent 1:1: shown in its channel, and not kept.
                if edit_of.is_none() && author != self.me && dm_peer(&group).is_some() {
                    if let Some((channel, text)) = self.ephemeral_target(&author, &body) {
                        changes.push(self.add_ephemeral(channel, &author, sent_at, text));
                        return (changes, cmds);
                    }
                }
                // Someone asks the account hosting a vanity name to join.
                if edit_of.is_none() && author != self.me && dm_peer(&group).is_some() && matches!(body.trim().to_ascii_lowercase().as_str(), "join" | "/join") {
                    if let Some(reply) = self.vanity_answer(&author) {
                        cmds.push(Command::Send { group, msg: OutgoingMessage { body: reply, ..Default::default() } });
                    }
                }
                if let Some(t) = self.typing.get_mut(&group) {
                    t.remove(&author);
                }
                if self.ensure_dm(&group) || self.becomes_request(&group, &author) {
                    changes.push(Change::Channels { server: HOME.into() });
                }
                // Writing to someone accepts their requests, as in Signal.
                if author == self.me {
                    if let Some(peer) = dm_peer(&group) {
                        if self.accepted.insert(peer) {
                            self.state_dirty = true;
                            changes.push(Change::Channels { server: HOME.into() });
                        }
                    }
                }
                // A 1:1 chat's timer is whatever its latest message says (as
                // Signal's apps do); a group's comes with the group.
                if edit_of.is_none() && dm_peer(&group).is_some() {
                    if let Some(g) = self.groups.get_mut(&group) {
                        if g.disappearing_timer != meta.timer() {
                            g.disappearing_timer = meta.timer();
                            self.state_dirty = true;
                            changes.push(Change::Channels { server: HOME.into() });
                        }
                    }
                }
                if author == self.me && edit_of.is_none() {
                    let t = self.last_post.entry(group).or_default();
                    *t = (*t).max(sent_at);
                }
                let received_at = self.now();
                if let Some(orig) = edit_of {
                    let r = MessageRef { group, author, sent_at: orig };
                    if self.lookup(&r).is_some_and(|m| self.written_elsewhere(&group, &m)) {
                        self.device_used();
                    }
                    // Our copies of it, if it's a followed post, found by
                    // its text before the edit.
                    let copies = self.lookup(&r).filter(|m| m.attachments.is_empty()).map(|m| self.crosspost_copies(group, &m)).unwrap_or_default();
                    let text = (!copies.is_empty()).then(|| self.passed_on_text(&group, &r.author, &body, &meta.ranges)).unwrap_or_default();
                    let edit = Patch::Edit(body, meta.ranges, meta.previews);
                    if self.patch_message(&r, edit.clone()) {
                        changes.push(Change::Messages { group });
                        for (target, copy_sent_at, header, wait) in copies {
                            cmds.push(Command::CrosspostChange { target, copy_sent_at, header, edit: Some(text.clone()), wait, at: sent_at });
                        }
                    } else {
                        self.patch_early(r.clone(), edit);
                    }
                    changes.extend(self.edit_arrived(r, sent_at));
                    return (changes, cmds);
                }
                let r = MessageRef { group, author: author.clone(), sent_at };
                let duplicate = self.held_message(&r).is_some()
                    || self.pending.get(&group).map(|l| l.iter().any(|m| m.author == author && m.sent_at == sent_at)).unwrap_or(false)
                    || (!self.held(&r) && !self.removed.contains(&r) && self.store.as_ref().and_then(|s| s.get(&r)).is_some());
                if duplicate {
                    return (changes, cmds); // e.g. our own optimistic copy
                }
                // A copy of one that disappeared here (a Retry under the
                // same timestamp, Signal delivering it again) stays gone.
                if self.is_erased(&r) {
                    return (changes, cmds);
                }
                // A card's video goes with its card (engine/card_video.rs):
                // no news of its own.
                let in_card = self.comes_into_card(&r, &body, quote.as_ref(), sticker.as_ref(), &attachments, &meta);
                quiet |= in_card;
                if !in_card && !meta.view_once && meta.timer().is_none() && meta.special.is_none() {
                    cmds.extend(self.crossposts(group, &author, sent_at, (&body, &meta.ranges), &attachments));
                }
                // One of our bot's slash commands.
                if author != self.me && edit_of.is_none() {
                    if let Some(i) = self.interaction(group, &author, sent_at, &body, &meta.ranges, quote.as_ref()) {
                        cmds.push(Command::Interaction(i));
                    }
                }
                // AutoMod's spam rule, which every app runs.
                let spam = if edit_of.is_none() && !in_card { self.note_for_spam(group, &author, sent_at, &body) } else { None };
                if spam.is_some() {
                    if self.spam_flagged.len() > 10_000 {
                        self.spam_flagged.clear();
                    }
                    self.spam_flagged.insert(MessageRef { group, author: author.clone(), sent_at });
                }
                // Sent from an app that doesn't filter: if we're AutoMod's
                // responder, alert and time out.
                if let Some((m, Some(ch))) = self.locate(&group).map(|(s, c)| (&s.manifest, c)) {
                    if author != self.me && m.automod_responder() == &self.me {
                        if let Some(why) = m.automod_violation(&author, &body, &meta.ranges).or(spam) {
                            let excerpt: String = body.chars().take(100).collect();
                            cmds.push(Command::AutoModAct { server: m.server_id.clone(), author: author.clone(), channel: ch.name.clone(), why, excerpt });
                        }
                    }
                }
                // The inbox's rule (engine/inbox.rs), so the mention badges
                // count what it lists. A reply to us counts there, but only a
                // real mention gets through a mute.
                let mention = self.mention_in(&group, &author, sent_at, &body, &meta.ranges, quote.as_ref());
                let mentioned = mention.is_some_and(|k| k != inbox::MentionKind::Reply);
                // An app's answer we've posted elsewhere doesn't count as
                // unread, nor does a card's video.
                let counted = if quiet { self.me.clone() } else { author.clone() };
                self.bump_activity(group, &counted, sent_at, mention.is_some());
                let expires_in = meta.timer();
                // Our own messages start their timer when sent (Signal's
                // rule); others' when we first see them.
                let expire_start = (expires_in.is_some() && author == self.me).then_some(sent_at);
                // View-once media is a photo or video alone: its pointer
                // is kept to open once, and nothing else it carries
                // (engine/view_once.rs).
                let once = meta.view_once.then(|| view_once::once_of(&attachments, author == self.me));
                let (body, quote, sticker, ranges) = if meta.view_once { (String::new(), None, None, vec![]) } else { (body, quote, sticker, meta.ranges) };
                let mut msg = StoredMessage {
                    author,
                    sent_at,
                    received_at,
                    body,
                    quote,
                    sticker,
                    attachments: if meta.view_once { vec![] } else { attachments },
                    edited: false,
                    deleted: false,
                    expires_in,
                    expire_start,
                    view_once: meta.view_once,
                    once,
                    ranges,
                    poll: meta.poll.map(|p| Poll {
                        question: p.question,
                        options: p.options,
                        allow_multiple: p.allow_multiple,
                        ..Default::default()
                    }),
                    previews: if meta.view_once { vec![] } else { meta.previews },
                    imported: None,
                    call: meta.call,
                    special: meta.special,
                    viewed_by: vec![],
                    server_guid: meta.server_guid,
                    was_in_card: false,
                };
                self.once_arrived(&r, &mut msg);
                self.viewed_arrived(&r, &mut msg);
                self.files_arrived(&r, &msg);
                self.note_carried(&group, [&msg]);
                changes.extend(self.bridge_news());
                // Ours, from another device: read up to it (engine/acted.rs).
                self.sent_elsewhere(group, &msg);
                changes.extend(self.code_came(&group, &msg));
                // Read on another device before it came here.
                let read = self.read_arrived(&r, &mut msg);
                if !quiet && !read {
                    self.maybe_notify(group, &msg, mentioned);
                }
                let here = r.clone();
                if self.held(&r) && (self.store.is_none() || self.loaded.contains(&group)) {
                    let list = self.messages.entry(group).or_default();
                    let pos = list.partition_point(|m| (m.sent_at, &m.author) <= (sent_at, &msg.author));
                    list.insert(pos, msg);
                    if let Some(store) = &self.store {
                        // Reactions can arrive first and may already be on disk.
                        if !self.reactions.contains_key(&r) {
                            if let Some((_, st)) = store.reactions(std::slice::from_ref(&r)).pop().filter(|(r, _)| !self.removed.contains(r)) {
                                self.reactions.insert(r.clone(), st);
                            }
                        }
                        self.dirty_msgs.insert(r);
                    } else if list.len() > MAX_MESSAGES {
                        let extra = list.len() - MAX_MESSAGES;
                        let gone: Vec<MessageRef> =
                            list.drain(..extra).map(|m| MessageRef { group, author: m.author, sent_at: m.sent_at }).collect();
                        for g in gone {
                            self.reactions.remove(&g);
                        }
                    }
                } else {
                    // Not open, or older than what's open: straight to disk.
                    self.pending.entry(group).or_default().push(msg);
                }
                // One in its card already wasn't counted.
                self.cards_changed(&here, [false, in_card]);
                changes.push(Change::Messages { group });
                changes.push(Change::Servers);
            }
        }
        (changes, cmds)
    }

    fn looks_like_control(&self, g: &GroupId) -> bool {
        self.groups
            .get(g)
            .map(|i| i.description.contains(crate::planner::CONTROL_MARKER))
            .unwrap_or(false)
    }

    /// Say hello in a server's control group and ask for anything newer
    /// than our copy. Noted as said, so [`Engine::greet_servers`] doesn't
    /// say it again; joining the group again still does.
    fn hello_and_sync(&mut self, control: &GroupId, why: &str) -> Vec<Command> {
        let Some((s, None)) = self.locate(control) else { return vec![] };
        let (sid, version) = (s.manifest.server_id.clone(), s.manifest.version);
        tracing::info!("server {} (v{version}): {why}; saying hello and asking for anything newer", sid.0);
        let me = self.me.clone();
        if let Some(s) = self.servers.get_mut(&sid) {
            s.clients.insert(me);
        }
        self.state_dirty = true;
        vec![
            Command::SendControl { group: *control, event: ControlEvent::Hello { server_id: sid.clone(), client: CLIENT_NAME.into() } },
            Command::SendControl { group: *control, event: ControlEvent::SyncRequest { server_id: sid, have_version: version } },
        ]
    }

    /// Servers that name us and whose control group Signal lists us in,
    /// but that never had our hello: say it, ask for anything newer, and
    /// ask for the history of their channels we're in, as taking in the
    /// server would have. Once each, as it's noted. Joining does this as
    /// it happens; this catches what a start finds missed, such as a saved
    /// state from a run that had our own ACI wrong and never saw us join.
    pub fn greet_servers(&mut self) -> Vec<Command> {
        let me = self.me.clone();
        let in_group = |e: &Engine, g: &GroupId| e.groups.get(g).is_some_and(|i| i.members.contains(&me));
        let due: Vec<(GroupId, Vec<GroupId>)> = self
            .servers
            .values()
            .filter(|s| s.manifest.is_member(&me) && !s.clients.contains(&me) && in_group(self, &s.manifest.control_group.id))
            .map(|s| (s.manifest.control_group.id, s.manifest.channels.iter().map(|c| c.group.id).filter(|g| in_group(self, g)).collect()))
            .collect();
        let mut cmds = vec![];
        for (control, chans) in due {
            // Not translated: for the log.
            cmds.extend(self.hello_and_sync(&control, "in its control group, and it never had our hello"));
            cmds.extend(self.ask_history(chans));
        }
        cmds
    }

    /// One line on what a start found, for the log: no names or contents.
    pub fn log_standing(&self) {
        let me = &self.me;
        let controls: Vec<&GroupId> = self
            .groups
            .iter()
            .filter(|(_, i)| i.members.contains(me) && i.description.contains(crate::planner::CONTROL_MARKER))
            .map(|(g, _)| g)
            .collect();
        let unknown = controls.iter().filter(|g| self.locate(g).is_none()).count();
        let ours = self.servers.values().filter(|s| s.manifest.is_member(me)).count();
        let greeted = self.servers.values().filter(|s| s.manifest.is_member(me) && s.clients.contains(me)).count();
        tracing::info!(
            "{} groups; in {} control groups, {unknown} of servers we don't know; {} servers known, {ours} naming us, {greeted} of those with our hello",
            self.groups.len(),
            controls.len(),
            self.servers.len()
        );
    }

    /// Are we a Signal admin of the control group? That's the trust anchor.
    fn is_signal_admin(&self, who: &Aci, g: &GroupId) -> bool {
        self.groups.get(g).map(|i| i.admins.contains(who)).unwrap_or(false)
    }

    /// How we see a group, for a log line about whom we trusted in it.
    // Not translated: for the log.
    fn group_seen(&self, g: &GroupId) -> String {
        match self.groups.get(g) {
            None => "we don't know that group".into(),
            Some(i) => {
                let us = if i.members.contains(&self.me) { "us among them" } else { "us not among them" };
                format!("{} admins, {} members, {us}", i.admins.len(), i.members.len())
            }
        }
    }

    fn can_manage_signal(&self, sid: &ServerId) -> bool {
        self.servers
            .get(sid)
            .map(|s| s.manifest.wants_signal_admin(&self.me))
            .unwrap_or(false)
    }

    /// What a control event does. Through [`Engine::handle_control`], which
    /// also notes that its sender runs sigcord (engine/who_runs.rs).
    fn act_on_control(&mut self, group: GroupId, sender: &Aci, ev: ControlEvent, attachments: &[Attachment]) -> (Vec<Change>, Vec<Command>) {
        let mut changes = vec![];
        let mut cmds = vec![];
        if self.of_deleted(&group) {
            return (changes, cmds);
        }
        match ev {
            ControlEvent::SnapshotRef { server_id, version, id, size, sha256 } => {
                // Only worth downloading if it's newer than what we have, and
                // only from someone whose full snapshot we could accept.
                let wanted = self.snapshot_wanted(&server_id, version, &id);
                let trusted = self.is_signal_admin(sender, &group);
                let att = attachments.first().cloned();
                // Not translated: for the log.
                let what = || format!("snapshot file v{version} ({}) of server {}", id.chars().take(8).collect::<String>(), server_id.0);
                if !wanted {
                    // We have it, or newer.
                } else if !trusted {
                    tracing::info!("ignored {} from {sender:?}: not a Signal admin of its control group as we see it ({})", what(), self.group_seen(&group));
                } else if size > control::SNAPSHOT_MAX_JSON {
                    tracing::info!("ignored {} from {sender:?}: {size} bytes is over the limit", what());
                } else if let Some(attachment) = att {
                    cmds.push(Command::FetchSnapshot { group, sender: sender.clone(), attachment, sha256, server: server_id, version, id });
                } else {
                    tracing::info!("ignored {} from {sender:?}: no file came with it", what());
                }
            }
            ControlEvent::Delta { delta } => {
                if delta.header.control_group.id != group {
                    tracing::warn!("manifest delta sent outside its control group; ignored");
                    return (changes, cmds);
                }
                let sid = delta.server_id.clone();
                let inc = Incoming::Delta(delta);
                let what = inc.describe();
                let r = self.accept(sender, inc);
                self.after_accept(group, sender, &what, r, &mut changes, &mut cmds);
                // Missing a parent for a while, or don't know the server at
                // all: ask for a full snapshot (at most once a minute).
                let now = self.now();
                let need_sync = match self.servers.get_mut(&sid) {
                    None => !self.deleted.contains_key(&sid),
                    Some(s) => s.missing().is_some() && now.saturating_sub(s.last_sync_request) > 60_000 && {
                        s.last_sync_request = now;
                        true
                    },
                };
                if need_sync {
                    let have = self.servers.get(&sid).and_then(ServerState::missing).unwrap_or(0);
                    cmds.push(Command::SendControl { group, event: ControlEvent::SyncRequest { server_id: sid, have_version: have } });
                }
            }
            ControlEvent::Manifest { manifest } => {
                if manifest.control_group.id != group {
                    tracing::warn!("manifest sent outside its control group; ignored");
                    return (changes, cmds);
                }
                let inc = Incoming::Full(manifest);
                let what = inc.describe();
                let r = self.accept(sender, inc);
                self.after_accept(group, sender, &what, r, &mut changes, &mut cmds);
            }
            ControlEvent::SyncRequest { server_id, have_version } => {
                let found = self.servers.values().find(|s| {
                    s.manifest.control_group.id == group && (server_id.0.is_empty() || s.manifest.server_id == server_id)
                });
                if let Some(s) = found {
                    let m = &s.manifest;
                    // Managers answer; the owner always does. Ordinary
                    // members stay quiet so a request doesn't cause a flood.
                    // Our own other devices are answered too: a device newly
                    // linked to a server's only admin has nobody else to
                    // ask. (The asker never answers itself: it has no newer
                    // version than the one it asked with.)
                    let answer = m.version > have_version && (m.owner == self.me || m.wants_signal_admin(&self.me));
                    if answer {
                        cmds.push(Command::SendSnapshot { group, manifest: m.clone() });
                    }
                }
            }
            ControlEvent::Presence { presence } => {
                let Some((s, None)) = self.locate(&group) else { return (changes, cmds) };
                if !s.manifest.is_member(sender) {
                    return (changes, cmds);
                }
                let sid = s.manifest.server_id.0.clone();
                if sender == &self.me {
                    // Another of our devices: take its choices, don't resend.
                    let mine = &mut self.my_presence;
                    if mine.sent.as_ref().is_none_or(|x| x.at < presence.at) {
                        if let Some(st) = presence.state {
                            mine.share = true;
                            if st != crate::presence::PresenceState::Offline {
                                mine.state = st;
                            }
                        } else {
                            mine.share = false;
                        }
                        (mine.text, mine.emoji, mine.until) = (presence.text.clone(), presence.emoji.clone(), presence.until);
                        mine.sent = Some(presence);
                        self.state_dirty = true;
                    }
                } else if self.presence.get(sender).is_none_or(|x| x.at < presence.at) {
                    self.presence.insert(sender.clone(), presence);
                    self.state_dirty = true;
                }
                changes.push(Change::Members { server: sid });
            }
            ControlEvent::WebhookHost { server_id, base_url } => {
                let Some((s, None)) = self.locate(&group) else { return (changes, cmds) };
                let ok = s.manifest.server_id == server_id
                    && s.manifest.is_member(sender)
                    && base_url.len() <= 300
                    && (base_url.starts_with("https://") || base_url.starts_with("http://"))
                    && !base_url.chars().any(|c| c.is_whitespace() || c.is_control());
                if ok {
                    let url = base_url.trim_end_matches('/').to_string();
                    let hosts = self.webhook_hosts.entry(server_id.clone()).or_default();
                    if hosts.get(sender) != Some(&url) {
                        hosts.insert(sender.clone(), url);
                        self.state_dirty = true;
                        changes.push(Change::Channels { server: server_id.0 });
                    }
                }
            }
            ControlEvent::HistoryRequest { groups, id, key, before } => {
                cmds.extend(self.history_request(group, sender, groups, id, key, before));
            }
            ControlEvent::HistoryRef { groups, id, key, count: _, sha256, all } => {
                if self.history_answered.len() > 4096 {
                    self.history_answered.clear();
                }
                for g in &groups {
                    // But what we carry from elsewhere they haven't got.
                    if !self.carries(&self.me, g) {
                        *self.history_answered.entry((id.clone(), *g)).or_insert(true) &= self.carries(sender, g);
                    }
                }
                let Some((s, None)) = self.locate(&group) else { return (changes, cmds) };
                let owner = s.manifest.owner == *sender;
                let all: Vec<GroupId> = all.into_iter().filter(|g| self.carries(sender, g)).collect();
                let Some(above::Request { left, .. }) = self.history_asked.get_mut(&id) else { return (changes, cmds) };
                // Nothing of these comes with it: we have it all already.
                let none: Vec<GroupId> = all.iter().filter(|g| !groups.contains(g) && left.remove(g)).copied().collect();
                if left.is_empty() {
                    self.history_asked.remove(&id);
                }
                changes.extend(none.into_iter().flat_map(|g| self.starts_here(g)).collect::<Vec<_>>());
                let heard: Vec<GroupId> = groups.iter().filter(|g| self.heard_all(sender, g)).copied().collect();
                let Some(above::Request { left, secret, page, .. }) = self.history_asked.get_mut(&id) else { return (changes, cmds) };
                let Some(attachment) = attachments.first().cloned() else {
                    // Not translated: for the log.
                    tracing::warn!("an answer with the history of {} channels came without its file", groups.len());
                    return (changes, cmds);
                };
                // Only channels it may vouch for: its owner, the channel's
                // Signal admins, or another device of ours.
                let vouched: Vec<GroupId> = groups
                    .into_iter()
                    .filter(|g| {
                        left.contains(g) && (owner || sender == &self.me || self.groups.get(g).is_some_and(|i| i.admins.contains(sender)))
                    })
                    .collect();
                if vouched.is_empty() {
                    return (changes, cmds);
                }
                let (secret, page) = (*secret, *page);
                for g in &heard {
                    left.remove(g);
                }
                if left.is_empty() {
                    self.history_asked.remove(&id);
                }
                cmds.push(Command::FetchHistory { groups: vouched, sender: sender.clone(), attachment, sha256, id, key, secret, page, all });
            }
            ControlEvent::FilesWanted { id, key, at, files, except } => cmds.extend(self.files_wanted(group, sender, id, key, at, files, except)),
            ControlEvent::FilesAgain { id, key, files, coming, data } => cmds.extend(self.files_said(group, sender, id, key, files, coming, data)),
            ControlEvent::HistoryReady { groups } => {
                cmds.extend(self.history_ready(group, sender, groups));
            }
            ControlEvent::Persona { server_id, name, sha256: _ } => {
                changes.extend(self.persona_arrived(group, sender, server_id, name, attachments));
            }
            // Says only that its sender runs sigcord, as every event does.
            ControlEvent::Hello { .. } => {}
            ControlEvent::Buttons { target, buttons } => {
                let Some(m) = self.server_of_group(&target.group) else { return (changes, cmds) };
                // A bot's own message, and only a bot's.
                if m.control_group.id != group || &target.author != sender || !m.commands.iter().any(|c| &c.bot == sender) {
                    return (changes, cmds);
                }
                if !crate::control::valid_buttons(&buttons) {
                    return (changes, cmds);
                }
                let g = target.group;
                self.put_buttons(target, buttons);
                changes.push(Change::Messages { group: g });
            }
            ControlEvent::Modal { id, to, group: g, title, fields, key } => {
                if to != self.me {
                    return (changes, cmds);
                }
                let Some((s, Some(ch))) = self.locate(&g) else { return (changes, cmds) };
                let m = &s.manifest;
                if m.control_group.id != group || !m.commands.iter().any(|c| &c.bot == sender) || !crate::modal::valid_form(&title, &fields) {
                    return (changes, cmds);
                }
                let view = crate::views::ModalView {
                    id: id.clone(),
                    server: m.server_id.0.clone(),
                    server_name: m.name.clone(),
                    group: g.to_base64(),
                    channel: ch.name.clone(),
                    bot: sender.0.clone(),
                    bot_name: self.display_name(sender, Some(m)),
                    title,
                    fields,
                    expires_at: self.wall() + crate::modal::LIFETIME_MS,
                };
                let now = self.wall();
                self.modals_for_me.retain(|(v, _, at)| v.id != id && now < at + crate::modal::LIFETIME_MS);
                if self.modals_for_me.len() >= 20 {
                    self.modals_for_me.remove(0);
                }
                self.modals_for_me.push((view.clone(), key, now));
                cmds.push(Command::ShowModal(view));
            }
            ControlEvent::ModalSubmit { id, key, data } => {
                let now = self.wall();
                self.modals_open.retain(|_, (_, _, _, at)| now < *at + crate::modal::LIFETIME_MS);
                let Some((secret, to, g, _)) = self.modals_open.get(&id).cloned() else { return (changes, cmds) };
                if &to != sender {
                    return (changes, cmds);
                }
                let Some((s, Some(ch))) = self.locate(&g) else { return (changes, cmds) };
                let m = &s.manifest;
                if m.control_group.id != group {
                    return (changes, cmds);
                }
                use base64::Engine as _;
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&data) else { return (changes, cmds) };
                let Ok(values) = crate::modal::open(&secret, &key, &id, &bytes) else { return (changes, cmds) };
                let i = crate::views::Interaction {
                    server: m.server_id.0.clone(),
                    server_name: m.name.clone(),
                    group: g.to_base64(),
                    channel: ch.name.clone(),
                    author: sender.0.clone(),
                    author_name: self.display_name(sender, Some(m)),
                    modal: id.clone(),
                    values,
                    ..Default::default()
                };
                self.modals_open.remove(&id);
                cmds.push(Command::Interaction(i));
            }
            ControlEvent::ButtonPress { target, id, values } => {
                if target.author != self.me || sender == &self.me {
                    return (changes, cmds);
                }
                let Some((s, Some(ch))) = self.locate(&target.group) else { return (changes, cmds) };
                let m = &s.manifest;
                if m.control_group.id != group || !m.is_member(sender) || !m.can_view(sender, ch) {
                    return (changes, cmds);
                }
                if !self.buttons.get(&target).is_some_and(|b| b.iter().any(|x| x.id == id && x.accepts(&values))) {
                    return (changes, cmds);
                }
                cmds.push(Command::Interaction(crate::views::Interaction {
                    selected: values,
                    server: m.server_id.0.clone(),
                    server_name: m.name.clone(),
                    group: target.group.to_base64(),
                    channel: ch.name.clone(),
                    command: String::new(),
                    args: String::new(),
                    button: id,
                    message_author: self.me.0.clone(),
                    author: sender.0.clone(),
                    author_name: self.display_name(sender, Some(m)),
                    sent_at: target.sent_at,
                    ..Default::default()
                }));
            }
            ControlEvent::SuperReaction { target, emoji, add } => {
                let Some(m) = self.server_of_group(&target.group) else { return (changes, cmds) };
                if m.control_group.id != group || !m.is_member(sender) {
                    return (changes, cmds);
                }
                let may = m.channel_by_group(&target.group).map(|ch| m.permissions_in(sender, ch)).unwrap_or(Permissions::NONE);
                if add && !may.contains(Permissions::ADD_REACTIONS) {
                    return (changes, cmds);
                }
                let at = self.now();
                let tg = target.group;
                self.reaction_mut(&target).apply_burst(sender, emoji, add, at);
                changes.push(Change::Messages { group: tg });
            }
            ControlEvent::Reaction { target, emoji, add } => {
                let Some(m) = self.server_of_group(&target.group) else { return (changes, cmds) };
                if m.control_group.id != group || !m.is_member(sender) {
                    return (changes, cmds);
                }
                let may = match m.channel_by_group(&target.group) {
                    Some(ch) => m.permissions_in(sender, ch),
                    None => m.permissions_of(sender),
                };
                if !may.contains(Permissions::ADD_REACTIONS) && add {
                    return (changes, cmds);
                }
                let at = self.now();
                let tg = target.group;
                self.reaction_mut(&target).apply_overlay(sender, emoji, add, at);
                changes.push(Change::Messages { group: tg });
            }
        }
        (changes, cmds)
    }

    /// Judge a snapshot and adopt it if it's valid and newer. Returns the
    /// server id when our current manifest changed.
    ///
    /// Validity is decided against the snapshot's named parent, which every
    /// client judges identically. Valid snapshots are remembered even when
    /// they lose a conflict, since later edits may build on them. One whose
    /// parent we haven't seen waits as an orphan until the parent arrives. A
    /// *full* snapshot with an unknown parent is still accepted from a
    /// Signal admin of the control group (catch-up): they could already
    /// remove anyone at the Signal level, so this grants them nothing new.
    fn accept(&mut self, sender: &Aci, inc: Incoming) -> Result<Option<ServerId>, (Option<ServerId>, Rejection)> {
        let (sid, author) = match &inc {
            Incoming::Full(m) => (m.server_id.clone(), &m.updated_by),
            Incoming::Delta(d) => (d.server_id.clone(), &d.updated_by),
        };
        // Deleted: nothing more about it counts.
        if self.deleted.contains_key(&sid) {
            return Ok(None);
        }
        let known = self.servers.contains_key(&sid);
        if author != sender {
            return Err((known.then(|| sid.clone()), Rejection::Forged));
        }
        let inc = match inc {
            Incoming::Full(mut m) => {
                if m.id.is_empty() {
                    m.id = crate::delta::genesis_id(&m);
                }
                Incoming::Full(m)
            }
            Incoming::Delta(d) => {
                if d.id != d.chain_id() {
                    // Not translated: for the log, as are the refusals below.
                    return Err((known.then(|| sid.clone()), Rejection::Invalid("delta id doesn't match its content".into())));
                }
                Incoming::Delta(d)
            }
        };
        let Some(state) = self.servers.get(&sid) else {
            // First snapshot of a server: trust it if a Signal admin of the
            // control group sent it. Signal's own group system enforces
            // who is admin, so a plain member can't forge one.
            let Incoming::Full(m) = inc else {
                // Not translated: for the log.
                return Err((None, Rejection::MissingPermission("a full snapshot first")));
            };
            if !self.catch_up_ok(sender, &m, None) {
                // Not translated: for the log.
                return Err((None, Rejection::MissingPermission("signal admin of control group")));
            }
            if m.deleted {
                self.deleted_unseen(&m);
                return Ok(None);
            }
            self.servers.insert(sid.clone(), ServerState::new(m));
            return Ok(Some(sid));
        };
        if state.knows(inc.id()) {
            return Ok(None);
        }
        let parent = inc.parent().and_then(|p| state.find(p));
        // A deletion counts from whoever owns the server now, as far as we
        // know: an owner who has since handed it over can't delete it from
        // an older snapshot. It changes nothing else, so it needs no parent
        // (see DESIGN.md, Deleting a server, Making it stick).
        let deletion = match &inc {
            Incoming::Full(m) => m.deleted,
            Incoming::Delta(d) => d.header.deleted,
        };
        if deletion && sender != &state.manifest.owner {
            return Err((Some(sid), Rejection::OwnerOnly));
        }
        let next = match (parent, &inc) {
            (Some(parent), _) => {
                let next = match &inc {
                    Incoming::Full(m) => m.clone(),
                    Incoming::Delta(d) => crate::delta::apply(parent, d),
                };
                if let Err(e) = parent.validate_update(&next, sender) {
                    return Err((Some(sid), e));
                }
                next
            }
            (None, Incoming::Delta(d)) if deletion => {
                let mut m = state.manifest.clone();
                (m.deleted, m.version, m.updated_by, m.updated_at, m.id, m.parent) =
                    (true, d.version, d.updated_by.clone(), d.updated_at, d.id.clone(), Some(d.parent.clone()));
                m
            }
            (None, Incoming::Full(m)) if self.catch_up_ok(sender, m, Some(&state.manifest)) => m.clone(),
            (None, _) => {
                let cur = state.manifest.version;
                if inc.version() + 64 < cur {
                    return Err((Some(sid), Rejection::Stale { have: cur, got: inc.version() }));
                }
                let state = self.servers.get_mut(&sid).expect("present");
                if !state.orphans.iter().any(|(_, o)| o.id() == inc.id()) {
                    state.orphans.push((sender.clone(), inc));
                    if state.orphans.len() > 64 {
                        state.orphans.remove(0);
                    }
                }
                return Ok(None);
            }
        };
        Ok(self.adopt(&sid, next).then_some(sid))
    }

    fn after_accept(
        &mut self,
        group: GroupId,
        sender: &Aci,
        what: &str,
        r: Result<Option<ServerId>, (Option<ServerId>, Rejection)>,
        changes: &mut Vec<Change>,
        cmds: &mut Vec<Command>,
    ) {
        match r {
            Ok(Some(sid)) if self.servers.get(&sid).is_some_and(|s| s.manifest.deleted) => {
                changes.extend(self.forget_deleted(&sid, None));
            }
                    Ok(Some(sid)) => {
                cmds.extend(self.redo_lost_edits(&sid));
                // First time we see this server as a member: say hello so
                // others know we run signal-guilds.
                let me = self.me.clone();
                if let Some(s) = self.servers.get_mut(&sid) {
                    if s.manifest.is_member(&me) && s.clients.insert(me.clone()) {
                        cmds.push(Command::SendControl {
                            group,
                            event: ControlEvent::Hello { server_id: sid.clone(), client: CLIENT_NAME.into() },
                        });
                        if let Some(base_url) = self.webhook_base.clone() {
                            cmds.push(Command::SendControl { group, event: ControlEvent::WebhookHost { server_id: sid.clone(), base_url } });
                        }
                        // Channels we were added to before we knew the server.
                        // (On a newly linked device, that's all of them.)
                        let chans: Vec<GroupId> = s
                            .manifest
                            .channels
                            .iter()
                            .map(|c| c.group.id)
                            .filter(|g| self.groups.get(g).is_some_and(|i| i.members.contains(&me)))
                            .collect();
                        cmds.extend(self.ask_history(chans));
                    }
                }
                changes.push(Change::Servers);
                changes.push(Change::Channels { server: sid.0.clone() });
                changes.push(Change::Members { server: sid.0.clone() });
                if self.can_manage_signal(&sid) {
                    cmds.push(Command::Reconcile { server: sid });
                }
            }
            Ok(None) => {}
            Err((sid, why)) => {
                tracing::info!("rejected manifest {what} from {sender:?}: {why} (its control group as we see it: {})", self.group_seen(&group));
                if let Some(s) = sid.and_then(|sid| self.servers.get_mut(&sid)) {
                    s.rejected.insert(0, (sender.clone(), now_ms(), why.to_string()));
                    s.rejected.truncate(20);
                }
            }
        }
    }

    /// Would we take this full snapshot without being able to check its
    /// edit? Only from a Signal admin of the control group (or the owner)
    /// who is a manager in it, with ownership intact.
    fn catch_up_ok(&self, sender: &Aci, next: &Manifest, cur: Option<&Manifest>) -> bool {
        let anchor = next.control_group.id;
        (self.is_signal_admin(sender, &anchor) || cur.map(|c| &c.owner == sender).unwrap_or(sender == &next.owner))
            && (next.wants_signal_admin(sender) || sender == &next.owner)
            && cur.map(|c| (next.owner == c.owner || sender == &c.owner) && next.control_group == c.control_group).unwrap_or(true)
            && (!next.deleted || cur.map_or(sender == &next.owner, |c| sender == &c.owner))
            && next.check_well_formed().is_ok()
    }

    /// Remember a valid snapshot, make it current if it wins, and run any
    /// orphans that were waiting for it. True if the current one changed.
    fn adopt(&mut self, sid: &ServerId, next: Manifest) -> bool {
        let state = self.servers.get_mut(sid).expect("present");
        state.remember(next.clone());
        let mut changed = false;
        let mut old = None;
        // What others know: nobody has our unsent edits, so an edit needn't
        // beat them. They're redone on it.
        let known = state.sent_manifest();
        if known.supersedes(&next) {
            state.manifest = next.clone();
            old = Some(known);
            changed = true;
        }
        let me = next.as_parent();
        let (ready, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut state.orphans).into_iter().partition(|(_, o)| o.parent() == Some(&me));
        state.orphans = rest;
        if old.is_some() {
            let state = self.servers.get_mut(sid).expect("present");
            state.edits_after(&next);
        }
        if let Some(old) = old {
            self.log_changes(sid, &old);
            self.note_removals(sid, &old);
            self.forget_place_if_out(sid);
            self.styles_after(sid, &old);
        }
        for (from, o) in ready {
            if let Ok(Some(_)) = self.accept(&from, o) {
                changed = true;
            }
        }
        changed
    }

    /// Add what changed from `old` to the server's current manifest to its
    /// audit log.
    fn log_changes(&mut self, sid: &ServerId, old: &Manifest) {
        let Some(state) = self.servers.get(sid) else { return };
        let new = &state.manifest;
        let names = |m: &Manifest, a: &Aci| self.display_name(a, Some(m));
        let records = crate::audit::describe(old, new, &|a| if new.is_member(a) { names(new, a) } else { names(old, a) });
        if records.is_empty() {
            return;
        }
        let state = self.servers.get_mut(sid).expect("present");
        state.audit.extend(records);
        while state.audit.len() > crate::audit::KEEP {
            state.audit.pop_front();
        }
    }

    /// A server's audit log, newest first.
    pub fn audit_view(&self, server: &str) -> Vec<AuditView> {
        let Some(s) = self.servers.get(&ServerId(server.into())) else { return vec![] };
        s.audit
            .iter()
            .rev()
            .map(|r| {
                let channel = |id: &str| s.manifest.channel(&ChannelId(id.into())).map(|c| format!("#{}", c.name));
                let by_name = self.display_name(&r.by, Some(&s.manifest));
                let w = crate::admin_view::audit_words(&r.kind, &by_name, &r.target, &r.detail, &r.reason, &channel);
                AuditView {
                    at: r.at,
                    by: r.by.0.clone(),
                    by_name,
                    kind: r.kind.clone(),
                    target: r.target.clone(),
                    detail: r.detail.clone(),
                    line: w.line,
                    detail_label: w.detail,
                    until: w.until,
                    group: crate::admin_view::audit_group(&r.kind).into(),
                    reason: r.reason.clone(),
                }
            })
            .collect()
    }

    // --------------------------------------------------------------- actions

    /// Install a manifest we produced ourselves (after validating it).
    ///
    /// An edit goes out as a delta against our current snapshot (small, no
    /// matter how big the server is); a new server as a full snapshot.
    pub fn publish(&mut self, mut next: Manifest) -> Result<Vec<Command>, Rejection> {
        self.state_dirty = true;
        let sid = next.server_id.clone();
        let control = next.control_group.id;
        let send = if let Some(cur) = self.servers.get(&sid) {
            cur.manifest.validate_update(&next, &self.me)?;
            let delta = crate::delta::diff(&cur.manifest, &next);
            next.id = delta.id.clone();
            next.parent = Some(delta.parent.clone());
            let entry = self.servers.get_mut(&sid).expect("present");
            // Starts with no lost races; `redo_lost_edits` counts its own
            // tries after publishing.
            entry.note_edit(entry.manifest.clone(), delta);
            entry.remember(next.clone());
            let old = std::mem::replace(&mut entry.manifest, next);
            self.log_changes(&sid, &old);
            self.note_removals(&sid, &old);
            self.forget_place_if_out(&sid);
            self.styles_after(&sid, &old);
            Command::SendChanges { server: sid.clone() }
        } else {
            next.check_well_formed()?;
            let state = ServerState::new(next);
            let m = state.manifest.clone();
            self.servers.insert(sid.clone(), state);
            Command::SendSnapshot { group: control, manifest: m }
        };
        self.servers.get_mut(&sid).expect("present").clients.insert(self.me.clone());
        Ok(vec![send, Command::Reconcile { server: sid }])
    }

    /// Whether a snapshot of this version is newer than what we have.
    pub fn snapshot_wanted(&self, server_id: &ServerId, version: u64, id: &str) -> bool {
        match self.servers.get(server_id).map(|s| (s.manifest.version, s.knows(id))) {
            None => true,
            Some((v, known)) => !known && version > v,
        }
    }

    /// A snapshot attachment we fetched (after [`Command::FetchSnapshot`])
    /// and checked: judge it like any full snapshot from its sender.
    pub fn snapshot_arrived(&mut self, group: GroupId, sender: &Aci, manifest: Manifest) -> (Vec<Change>, Vec<Command>) {
        self.state_dirty = true;
        self.handle_control(group, sender, ControlEvent::Manifest { manifest }, &[])
    }

    /// Prepare an edit of a server's manifest.
    pub fn begin_edit(&self, sid: &ServerId) -> Option<Manifest> {
        self.servers.get(sid).map(|s| s.manifest.next_version(&self.me))
    }

    /// Record a message we sent so it shows immediately.
    pub fn record_sent(&mut self, group: GroupId, sent_at: u64, msg: &OutgoingMessage) -> Vec<Change> {
        self.record_sent_with(group, msg, Sent { sent_at, ..Default::default() })
    }

    /// [`Engine::record_sent`] with what the backend added: files as
    /// uploaded, link previews.
    pub fn record_sent_with(&mut self, group: GroupId, msg: &OutgoingMessage, sent: Sent) -> Vec<Change> {
        let Sent { sent_at, attachments, previews, contacts } = sent;
        if control::is_control_body(&msg.body) {
            return vec![];
        }
        let me = self.me.clone();
        let ev = BackendEvent::Message {
            group,
            author: me,
            sent_at,
            body: msg.body.clone(),
            quote: msg.quote.clone(),
            sticker: msg.sticker.clone(),
            attachments,
            edit_of: msg.edit_of,
            meta: MessageMeta {
                expire_timer: msg.expire_timer,
                view_once: msg.view_once,
                ranges: msg.ranges.clone(),
                poll: msg.poll.clone(),
                previews,
                special: match contacts.is_empty() {
                    true => msg.special(),
                    false => Some(crate::special::Special::Contact { cards: contacts }),
                },
                ..Default::default()
            },
        };
        self.acting.recording = true;
        let (changes, cmds) = self.handle(ev);
        self.acting.recording = false;
        self.went(group, sent_at);
        // e.g. passing our own announcement on to servers that follow it
        self.deferred.extend(cmds);
        changes
    }

    /// Commands our own sends produced, to run now.
    pub fn take_deferred(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.deferred)
    }

    /// Super-react (or take it back): server channels only, where our apps
    /// show it apart; official Signal clients don't see it.
    pub fn super_react(&mut self, target: &MessageRef, emoji: ReactionEmoji, add: bool) -> Result<(Vec<Change>, Vec<Command>), String> {
        let me = self.me.clone();
        // Not translated: the apps offer it nowhere else.
        let Some(m) = self.server_of_group(&target.group).cloned() else { return Err("super reactions are for server channels".into()) };
        // Not translated: as above.
        let Some(ch) = m.channel_by_group(&target.group) else { return Err("super reactions are for server channels".into()) };
        if add && !m.permissions_in(&me, ch).contains(Permissions::ADD_REACTIONS) {
            // Not translated: the client says so first (`may_react`).
            return Err("you can't react in this channel".into());
        }
        match &emoji {
            ReactionEmoji::Custom(name) if m.emoji_named(name).is_none() => return Err(not_of_server(name)),
            ReactionEmoji::Unicode(emoji) if !emoji::is_signal_reaction_emoji(emoji) => return Err(tr!("{emoji} is not an emoji")),
            _ => {}
        }
        let at = self.now();
        if self.store.is_none() {
            self.state_dirty = true;
        }
        self.reaction_mut(target).apply_burst(&me, emoji.clone(), add, at);
        Ok((
            vec![Change::Messages { group: target.group }],
            vec![Command::SendControl { group: m.control_group.id, event: ControlEvent::SuperReaction { target: target.clone(), emoji, add } }],
        ))
    }

    /// React (or un-react). In a server channel this sends an overlay event
    /// plus a real-emoji Signal reaction; in a plain group only real emoji
    /// are possible and the new one replaces the old.
    pub fn react(&mut self, target: &MessageRef, emoji: ReactionEmoji, add: bool) -> Result<(Vec<Change>, Vec<Command>), String> {
        let me = self.me.clone();
        let manifest = self.server_of_group(&target.group).cloned();
        let target = &if add { target.clone() } else { self.reacted_on(target, &emoji) };
        let at = self.now();
        if self.store.is_none() {
            self.state_dirty = true;
        }
        if add {
            if let Some(ch) = manifest.as_ref().and_then(|m| m.channel_by_group(&target.group).map(|c| (m, c))) {
                if !ch.0.permissions_in(&me, ch.1).contains(Permissions::ADD_REACTIONS) {
                    // Not translated: the client says so first (`may_react`).
                    return Err("you can't react in this channel".into());
                }
            }
        }
        let Some(m) = manifest else {
            let ReactionEmoji::Unicode(e) = emoji else {
                return Err(tr!("custom emoji only work in server channels").into());
            };
            if !emoji::is_signal_reaction_emoji(&e) {
                return Err(not_signals(&e));
            }
            self.reaction_mut(target).apply_signal(&me, &e, !add, at);
            return Ok((
                vec![Change::Messages { group: target.group }],
                vec![Command::React { group: target.group, target: target.clone(), emoji: e, remove: !add }],
            ));
        };
        // One the server has no more can still be taken back by who has it
        // there. Its usual emoji went with it: what's on Signal says which
        // that was.
        let gone = matches!(&emoji, ReactionEmoji::Custom(name) if m.emoji_named(name).is_none());
        if let (ReactionEmoji::Custom(name), true) = (&emoji, gone) {
            if add || !self.reaction_mut(target).overlay_of(&me).contains(&emoji) {
                return Err(not_of_server(name));
            }
        }
        if let ReactionEmoji::Unicode(e) = &emoji {
            if !emoji::is_signal_reaction_emoji(e) {
                return Err(not_signals(e));
            }
        }
        let state = self.reaction_mut(target);
        let on_signal = state.signal_of(&me).map(String::from);
        // It can also be that of an older one of ours (`swap_reaction`).
        let stands = |s: &String| state.overlay_of(&me).iter().any(|e| &fallback_for(e, Some(&m)) == s);
        let before = match on_signal {
            s if gone => s,
            Some(s) if stands(&s) => Some(s),
            s => state.signal_projection(&me, Some(&m)).or(s),
        };
        state.apply_overlay(&me, emoji.clone(), add, at);
        let after = state.signal_projection(&me, Some(&m));
        let mut cmds = vec![Command::SendControl {
            group: m.control_group.id,
            event: ControlEvent::Reaction { target: target.clone(), emoji, add },
        }];
        match (&before, &after) {
            (_, Some(new)) if before.as_deref() != Some(new.as_str()) => {
                state.apply_signal(&me, new, false, at);
                cmds.push(Command::React { group: target.group, target: target.clone(), emoji: new.clone(), remove: false });
            }
            (Some(old), None) => {
                state.apply_signal(&me, old, true, at);
                cmds.push(Command::React { group: target.group, target: target.clone(), emoji: old.clone(), remove: true });
            }
            _ => {}
        }
        Ok((vec![Change::Messages { group: target.group }], cmds))
    }

    /// A bridge's reaction to a message in a server takes another's place
    /// there: `new` is added, then `old` goes. Signal hears of it only if what
    /// it has from us stands for nothing any more: each change there is news
    /// to the message's author.
    pub fn swap_reaction(&mut self, target: &MessageRef, new: Option<ReactionEmoji>, old: Option<ReactionEmoji>) -> Result<(Vec<Change>, Vec<Command>), String> {
        let (me, at) = (self.me.clone(), self.now());
        // Not translated: only a bridge does this, and its log has it.
        let m = self.server_of_group(&target.group).cloned().ok_or("not a server channel")?;
        if self.store.is_none() {
            self.state_dirty = true;
        }
        let state = self.reaction_mut(target);
        let mut cmds = vec![];
        for (emoji, add) in new.map(|e| (e, true)).into_iter().chain(old.map(|e| (e, false))) {
            state.apply_overlay(&me, emoji.clone(), add, at);
            cmds.push(Command::SendControl { group: m.control_group.id, event: ControlEvent::Reaction { target: target.clone(), emoji, add } });
        }
        let on_signal = state.signal_of(&me).map(String::from);
        let stands = on_signal.as_ref().is_some_and(|s| state.overlay_of(&me).iter().any(|e| &fallback_for(e, Some(&m)) == s));
        let to = state.signal_projection(&me, Some(&m));
        if let Some((emoji, remove)) = to.map(|e| (e, false)).or(on_signal.map(|e| (e, true))).filter(|_| !stands) {
            state.apply_signal(&me, &emoji, remove, at);
            cmds.push(Command::React { group: target.group, target: target.clone(), emoji, remove });
        }
        Ok((vec![Change::Messages { group: target.group }], cmds))
    }

    /// The channel has been seen here. Returns the messages from others
    /// that are newly read, to tell our other devices (and senders).
    pub fn mark_read(&mut self, group: &GroupId) -> Vec<MessageRef> {
        self.start_timers(group, u64::MAX);
        if self.chats.read_here(group) {
            self.state_dirty = true;
        }
        // Marked unread here: read now, and what Signal heard read before
        // the mark isn't reported again (engine/mark_unread.rs).
        let told = self.end_mark(group);
        // Reactions to ours come without moving any marker.
        let mut newly = self.chat_reactions_seen(group);
        let a = self.activity.get(group).copied().unwrap_or_default();
        if a.unread == 0 && a.read_up_to >= a.last {
            return newly;
        }
        newly.extend(self.others_after(group, a.read_up_to.max(told)));
        let a = self.activity.entry(*group).or_default();
        a.read_up_to = a.last;
        a.unread = 0;
        a.mentions = 0;
        if self.store.is_some() {
            self.dirty_activity.insert(*group);
        } else {
            self.state_dirty = true;
        }
        self.tell_read(group);
        newly
    }

    /// A group's messages after `after` not written by us, wherever they are.
    fn others_after(&self, group: &GroupId, after: u64) -> Vec<MessageRef> {
        let mut refs: BTreeSet<MessageRef> = BTreeSet::new();
        let mut take = |m: &StoredMessage| {
            if m.sent_at > after && m.author != self.me {
                refs.insert(MessageRef { group: *group, author: m.author.clone(), sent_at: m.sent_at });
            }
        };
        self.messages.get(group).into_iter().flatten().for_each(&mut take);
        self.pending.get(group).into_iter().flatten().for_each(&mut take);
        if let Some(store) = &self.store {
            refs.extend(store.others_after(group, after, &self.me));
        }
        refs.retain(|r| !self.removed.contains(r));
        refs.into_iter().collect()
    }

    /// Which group holds a message, by author and timestamp.
    fn group_of(&self, author: &Aci, sent_at: u64) -> Option<GroupId> {
        let hit = |l: &Vec<StoredMessage>| l.iter().any(|m| m.sent_at == sent_at && &m.author == author);
        if let Some((g, _)) = self.messages.iter().find(|(_, l)| hit(l)) {
            return Some(*g);
        }
        if let Some((g, _)) = self.pending.iter().find(|(_, l)| hit(l)) {
            return Some(*g);
        }
        let r = self.store.as_ref()?.group_of(author, sent_at)?;
        (!self.removed.contains(&MessageRef { group: r, author: author.clone(), sent_at })).then_some(r)
    }

    /// Another of our devices read these: start their timers, and move the
    /// read marker so unread counts agree across devices.
    pub fn read_sync(&mut self, reads: &[(Aci, u64)]) -> Vec<Change> {
        let now = self.now();
        let mut groups: BTreeMap<GroupId, u64> = BTreeMap::new();
        for (author, sent_at) in reads {
            // One of ours: the reactions to it were read.
            if author == &self.me {
                self.reactions_seen(|_, t| t == *sent_at);
            }
            // Held if it hasn't come (engine/read_notes.rs).
            let Some(r) = self.read_named(author, *sent_at) else { continue };
            let up = groups.entry(r.group).or_default();
            *up = (*up).max(r.sent_at);
            self.patch_message(&r, Patch::StartTimer(now));
        }
        if groups.is_empty() {
            return vec![];
        }
        for (g, up_to) in &groups {
            self.read_to(g, *up_to);
            // Also where the marker was there already: a message that came
            // late, sent before it, notified all the same.
            self.tell_read(g);
        }
        if self.store.is_none() {
            self.state_dirty = true;
        }
        let mut ch: Vec<Change> = groups.keys().map(|g| Change::Messages { group: *g }).collect();
        ch.push(Change::Servers);
        ch
    }

    /// Another of our devices read this chat up to `up_to`: its marker goes
    /// there, never back, and its counts are what's after.
    fn read_to(&mut self, g: &GroupId, up_to: u64) {
        let a = self.activity.get(g).copied().unwrap_or_default();
        if up_to <= a.read_up_to {
            return;
        }
        // Read there after we marked it unread here: the newer read wins.
        self.end_mark(g);
        let unread = self.unread_after(g, up_to).len() as u32;
        let a = self.activity.entry(*g).or_default();
        a.read_up_to = up_to;
        // Which of the rest mention us isn't known without loading
        // them; never more than are unread.
        a.mentions = a.mentions.min(unread);
        a.unread = unread;
        if self.store.is_some() {
            self.dirty_activity.insert(*g);
        }
    }

    /// The channel has been seen (up to `up_to`): start every disappearing
    /// message's timer in it, wherever the message is (memory, pending, disk).
    fn start_timers(&mut self, group: &GroupId, up_to: u64) {
        let now = self.now();
        let mut refs: Vec<MessageRef> = vec![];
        let unstarted = |m: &StoredMessage| m.expires_in.is_some() && m.expire_start.is_none() && m.sent_at <= up_to;
        if let Some(list) = self.messages.get(group) {
            refs.extend(list.iter().filter(|m| unstarted(m)).map(|m| MessageRef { group: *group, author: m.author.clone(), sent_at: m.sent_at }));
        }
        if let Some(list) = self.pending.get(group) {
            refs.extend(list.iter().filter(|m| unstarted(m)).map(|m| MessageRef { group: *group, author: m.author.clone(), sent_at: m.sent_at }));
        }
        if let Some(store) = &self.store {
            refs.extend(store.unstarted(group).into_iter().filter(|r| r.sent_at <= up_to));
        }
        refs.sort();
        refs.dedup();
        let started = !refs.is_empty();
        for r in refs {
            self.patch_message(&r, Patch::StartTimer(now));
        }
        if started && self.store.is_none() {
            self.state_dirty = true;
        }
    }

    /// Erase disappearing messages whose time is up, from memory now and
    /// from disk at the next flush. Returns the groups that changed.
    pub fn expire(&mut self, now: u64) -> Vec<Change> {
        let mut gone: BTreeSet<MessageRef> = BTreeSet::new();
        let due = |m: &StoredMessage| m.expire_at().map(|t| t <= now).unwrap_or(false);
        for (g, list) in self.messages.iter_mut() {
            list.retain(|m| {
                let d = due(m);
                if d {
                    gone.insert(MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
                }
                !d
            });
        }
        for (g, list) in self.pending.iter_mut() {
            list.retain(|m| {
                let d = due(m);
                if d {
                    gone.insert(MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
                }
                !d
            });
        }
        if let Some(store) = &self.store {
            // Not those already queued for erasure, still on disk until
            // the save.
            gone.extend(store.expired(now).into_iter().filter(|r| !self.removed.contains(r)));
        }
        let once = self.expire_once(now);
        if gone.is_empty() {
            return once;
        }
        let mut out = self.erased_now(gone);
        for c in once {
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out
    }

    /// These are gone from what's in memory: what hangs on them goes too,
    /// they leave the disk at the next flush, and no copy brings them back.
    fn erased_now(&mut self, gone: BTreeSet<MessageRef>) -> Vec<Change> {
        let mut groups: BTreeSet<GroupId> = BTreeSet::new();
        self.reactions_gone_with(&gone);
        for r in &gone {
            self.reactions.remove(r);
            self.dirty_msgs.remove(r);
            self.dirty_reactions.remove(r);
            groups.insert(r.group);
        }
        if self.store.is_some() {
            self.removed.extend(gone);
            // An open window that lost messages may now be shorter than it
            // should be while older ones wait on disk: top it up, keeping
            // it a contiguous suffix of the history.
            for g in &groups {
                self.top_up(g);
            }
        } else {
            self.erased.extend(gone);
            self.state_dirty = true;
        }
        groups.into_iter().map(|group| Change::Messages { group }).collect()
    }

    fn top_up(&mut self, g: &GroupId) {
        if !self.loaded.contains(g) || self.complete.contains(g) {
            return;
        }
        let have = self.messages.get(g).map(|l| l.len()).unwrap_or(0);
        let want = self.limits.window.saturating_sub(have);
        if want == 0 {
            return;
        }
        let cursor = self.messages.get(g).and_then(|l| l.first()).map(|m| (m.sent_at, m.author.clone()));
        let (older, exhausted) = self.load_older(g, cursor, want);
        if exhausted {
            self.complete.insert(*g);
        }
        if let Some(store) = self.store.clone() {
            let refs: Vec<MessageRef> =
                older.iter().map(|m| MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at }).collect();
            for (r, st) in store.reactions(&refs).into_iter().filter(|(r, _)| !self.removed.contains(r)) {
                self.reactions.entry(r).or_insert(st);
            }
        }
        let list = self.messages.entry(*g).or_default();
        let mut merged = older;
        merged.append(list);
        *list = merged;
    }

    fn unread(&self, group: &GroupId) -> u32 {
        self.activity.get(group).map(|a| a.unread).unwrap_or(0)
    }

    fn mentions(&self, group: &GroupId) -> u32 {
        self.activity.get(group).map(|a| a.mentions).unwrap_or(0)
    }

    // --------------------------------------------------------- notifications

    pub fn notify_setting(&self, key: &str) -> NotifySetting {
        self.notify.get(key).copied().unwrap_or_default()
    }

    /// Set the notification level and mute of a server (by id), a
    /// category (`notify_menu::category_target`) or a channel or plain
    /// group (by its group id in base64).
    pub fn set_notify(&mut self, key: &str, setting: NotifySetting) -> Vec<Change> {
        if setting == NotifySetting::default() {
            self.notify.remove(key);
        } else {
            self.notify.insert(key.to_string(), setting);
        }
        self.state_dirty = true;
        let server = match GroupId::from_base64(key).ok().and_then(|g| self.locate(&g).map(|(s, _)| s.manifest.server_id.0.clone())) {
            Some(s) => s,
            None if self.servers.contains_key(&ServerId(key.to_string())) => key.to_string(),
            None => match crate::notify_menu::parse_category_target(key) {
                Some((server, _)) => server.to_string(),
                None => HOME.to_string(),
            },
        };
        vec![Change::Servers, Change::Channels { server }]
    }

    /// The settings that apply to a group: its own, its category's (as
    /// Discord's: muting a category mutes what's in it), then its server's.
    fn notify_chain(&self, g: &GroupId) -> [NotifySetting; 3] {
        let own = self.notify_setting(&g.to_base64());
        let Some((s, ch)) = self.locate(g) else { return [own, NotifySetting::default(), NotifySetting::default()] };
        let server = &s.manifest.server_id.0;
        let category = ch.and_then(|c| c.category.as_ref()).map(|c| self.notify_setting(&crate::notify_menu::category_target(server, &c.0))).unwrap_or_default();
        [own, category, self.notify_setting(server)]
    }

    fn is_muted(&self, g: &GroupId) -> bool {
        self.chat_muted(g) || self.plain_hidden(g)
    }

    /// Muted here (the chat or its server), or for a plain chat, in Signal.
    /// Leaves out "Hide and mute plain Signal chats", which folders' rules
    /// don't count.
    fn chat_muted(&self, g: &GroupId) -> bool {
        let now = now_ms();
        self.notify_chain(g).iter().any(|s| s.muted_until.is_some_and(|u| u > now)) || self.signal_muted(g, now)
    }

    /// Muted in Signal (read from the phone's storage). Only plain chats:
    /// server channels have our own settings.
    fn signal_muted(&self, g: &GroupId, now: u64) -> bool {
        self.chats.org.muted(g, now) && self.is_plain(g)
    }

    /// A 1:1 chat or a group outside any server.
    fn is_plain(&self, g: &GroupId) -> bool {
        self.locate(g).is_none() && !self.looks_like_control(g)
    }

    /// "Hide and mute plain Signal chats" covers this chat.
    fn plain_hidden(&self, g: &GroupId) -> bool {
        self.chats.hide_plain && self.is_plain(g)
    }

    // ------------------------------------------- Signal's chat organisation

    /// A new reading of Signal's folders, pins, archive and mutes.
    pub fn set_chat_organisation(&mut self, mut org: crate::chats::ChatOrganisation) -> Vec<Change> {
        let mut changes = self.signals_profiles(std::mem::take(&mut org.profiles));
        // Pinned 1:1 chats and accepted people (engine/linked.rs).
        let adopted = self.adopt_signal_chats(&org);
        if !self.chats.set_org(org) && !adopted {
            return changes;
        }
        self.state_dirty = true;
        // Stories off, hidden people, view receipts (engine/stories.rs).
        changes.extend([Change::Servers, Change::Channels { server: HOME.into() }, Change::Stories]);
        changes
    }

    pub fn chat_organisation(&self) -> &crate::chats::ChatOrganisation {
        &self.chats.org
    }

    pub fn hide_plain(&self) -> bool {
        self.chats.hide_plain
    }

    /// "Hide and mute plain Signal chats": on this device only.
    pub fn set_hide_plain(&mut self, on: bool) -> Vec<Change> {
        if self.chats.hide_plain == on {
            return vec![];
        }
        self.chats.hide_plain = on;
        self.state_dirty = true;
        vec![Change::Servers, Change::Channels { server: HOME.into() }]
    }

    /// Home's list of plain chats in a folder (see [`crate::chats::home_view`]).
    pub fn home_view(&self, folder: &str, reveal: bool, open: Option<&GroupId>) -> crate::views::HomeView {
        let chats = self.channels_view(HOME).categories.into_iter().flat_map(|c| c.channels).collect();
        crate::chats::home_view(&self.chats, chats, folder, reveal, open, |g| self.chat_muted(g))
    }

    fn server_muted(&self, id: &str) -> bool {
        self.notify_setting(id).muted_until.is_some_and(|u| u > now_ms())
    }

    /// Queue a notification for a new message if the settings let it
    /// through. As in Discord and Signal, a mention gets through a mute,
    /// but not a level of Nothing, nor Do Not Disturb.
    fn maybe_notify(&mut self, group: GroupId, msg: &StoredMessage, mentioned: bool) {
        // The last run may have (engine/saving.rs).
        if self.is_quiet() {
            return;
        }
        let Some(mut note) = self.notification_of(group, msg, mentioned) else { return };
        let now = now_ms();
        // Someone's calling now; anything else may be read there first.
        note.wait = msg.call.is_none() && self.used_elsewhere(now);
        if note.wait {
            self.owe(group, msg.sent_at, now);
        }
        self.notes.push(note);
    }

    /// Where nothing notifies, not even a mention: a server's control
    /// group, plain chats hidden here, and the app's own groups.
    fn never_notifies(&self, group: &GroupId) -> bool {
        self.looks_like_control(group) || matches!(self.locate(group), Some((_, None))) || self.plain_hidden(group) || self.app_group(group)
    }

    /// The nearest level set for a group, else every message.
    fn level_of(&self, group: &GroupId) -> NotifyLevel {
        self.notify_chain(group).iter().map(|s| s.level).find(|l| *l != NotifyLevel::Default).unwrap_or(NotifyLevel::All)
    }

    /// The notification for a message, if the settings let it through.
    fn notification_of(&self, group: GroupId, msg: &StoredMessage, mentioned: bool) -> Option<Notification> {
        if msg.author == self.me || self.never_notifies(&group) {
            return None;
        }
        // Signal lets a group's mentions through its mute unless told not to.
        let marks = self.chats.org.marks(&group);
        let heard = mentioned && !(marks.mentions_muted && self.signal_muted(&group, now_ms()));
        let level = self.level_of(&group);
        let wanted = match level {
            NotifyLevel::Nothing => false,
            NotifyLevel::Mentions => heard,
            NotifyLevel::All | NotifyLevel::Default => heard || !self.is_muted(&group),
        };
        // Do Not Disturb: unread counts still change, nothing pops up. Nor
        // for what the notification profile that's on doesn't let through.
        if !wanted || self.my_presence.do_not_disturb() || !self.profile_lets_message(&group, msg) {
            return None;
        }
        let manifest = self.server_of_group(&group);
        let title = self.place_title(&group);
        let mut note = Notification {
            group: group.to_base64(),
            server: self.locate(&group).map(|(s, _)| s.manifest.server_id.0.clone()),
            title,
            author: msg.author.0.clone(),
            author_name: self.display_name(&msg.author, manifest),
            // Not onto a lock screen: what AutoMod flagged stays hidden.
            body: if self.flagged_for_notice(&group, msg, manifest) { crate::notify_fold::FLAGGED.text().into() } else { self.preview(msg, manifest) },
            read_up_to: self.activity.get(&group).map_or(0, |a| a.read_up_to),
            sent_at: msg.sent_at,
            mention: mentioned,
            request: self.is_request(&group),
            event: None,
            direct: dm_peer(&group).is_some(),
            // Reply where the chat itself would let us post (one rule:
            // DESIGN.md, The message view); a group not heard of yet, as before.
            can_send: self.groups.get(&group).is_none() || self.chat_powers(&group).send,
            ..Default::default()
        };
        self.webhook_note(&mut note, manifest, &group, msg);
        Some(note)
    }

    /// AutoMod flagged it (its words, or its spam rule), as the message's
    /// own view marks it.
    fn flagged_for_notice(&self, group: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>) -> bool {
        manifest.and_then(|m| m.automod_violation(&msg.author, &msg.body, &msg.ranges)).is_some()
            || self.spam_flagged.contains(&MessageRef { group: *group, author: msg.author.clone(), sent_at: msg.sent_at })
    }

    /// A short plain-text line for a message (notifications, lists).
    fn preview(&self, msg: &StoredMessage, manifest: Option<&Manifest>) -> String {
        if let Some(c) = &msg.call {
            return c.describe(self.wall(), msg.sent_at);
        }
        if let Some(p) = &msg.poll {
            return format!("📊 {}", p.question);
        }
        // As Signal's notifications say it; never its content.
        if msg.view_once {
            return view_once::once_text(msg.once.as_ref()).into();
        }
        // On a lock screen too: what's behind a spoiler stays there.
        let text = rich::covered(&msg.body, &msg.ranges, &|a| self.display_name(a, manifest));
        let text = text.trim();
        if !text.is_empty() {
            const MAX: usize = 200;
            return match text.char_indices().nth(MAX) {
                Some((i, _)) => format!("{}…", &text[..i]),
                None => text.to_string(),
            };
        }
        if let Some(s) = self.special_summary(msg, manifest) {
            return s;
        }
        if let Some(s) = &msg.sticker {
            return tr!("Sticker {emoji}", in "a message in a notification: a sticker, by the emoji it goes with", emoji = s.emoji);
        }
        match msg.attachments.first() {
            Some(a) if a.content_type.starts_with("image/") => tr!("📷 Photo", in "a message in a notification").into(),
            // Not its file's name, which says nothing to the person.
            Some(a) if a.voice => tr!("🎤 Voice message", in "a message in a notification").into(),
            // Which comes without a name.
            Some(a) if a.file_name.is_none() && a.content_type.starts_with("video/") => tr!("🎥 Video", in "a message in a notification").into(),
            Some(a) => match &a.file_name {
                Some(name) => format!("📎 {name}"),
                None => tr!("📎 File", in "a message in a notification").into(),
            },
            None => String::new(),
        }
    }

    /// Where a group is, for lists that mix channels: "#general · Night
    /// Owls", or the group's name.
    pub fn place_title(&self, group: &GroupId) -> String {
        if let Some(peer) = dm_peer(group) {
            return self.dm_name(&peer);
        }
        match self.locate(group) {
            Some((s, Some(c))) => crate::lang::facts([format!("#{}", c.name), s.manifest.name.clone()]),
            // Not translated: a name.
            _ => self.groups.get(group).map(|g| g.title.clone()).unwrap_or_else(|| "Signal".into()),
        }
    }

    // ---------------------------------------------------------------- search

    /// Get a search ready: which groups, who `from:` means, and matches
    /// still in memory. `scope`: a server id, a group (base64), or all.
    pub fn search_plan(&self, query: crate::search::SearchQuery, scope: Option<&str>) -> crate::search::SearchPlan {
        let scope_group = scope.and_then(|s| GroupId::from_base64(s).ok());
        let mut groups: Vec<GroupId> = self
            .groups
            .keys()
            .filter(|g| !self.looks_like_control(g) && !self.app_group(g) && !matches!(self.locate(g), Some((_, None))))
            .filter(|g| match (scope, scope_group) {
                (None, _) => true,
                (_, Some(sg)) => **g == sg,
                (Some(HOME), None) => self.locate(g).is_none(),
                (Some(s), None) => self.locate(g).map(|(st, _)| st.manifest.server_id.0 == s).unwrap_or(false),
            })
            .copied()
            .collect();
        if let Some(name) = &query.in_channel {
            groups.retain(|g| {
                let n = match self.locate(g) {
                    Some((_, Some(c))) => c.name.to_lowercase(),
                    _ => self.groups.get(g).map(|i| i.title.to_lowercase()).unwrap_or_default(),
                };
                n.contains(name.as_str())
            });
        }
        // `from:` matches any name someone goes by where we'd see it.
        let authors = query.from.as_ref().map(|name| {
            let mut who: BTreeSet<Aci> = BTreeSet::new();
            let mut consider = |a: &Aci, m: Option<&Manifest>| {
                if self.display_name(a, m).to_lowercase().contains(name.as_str()) {
                    who.insert(a.clone());
                }
            };
            consider(&self.me, None);
            for a in self.contacts.keys() {
                consider(a, None);
            }
            // Each server's members once (its channels share them), and
            // plain groups' members.
            let mut servers_done: HashSet<&ServerId> = HashSet::new();
            for g in &groups {
                match self.locate(g) {
                    Some((s, _)) => {
                        if servers_done.insert(&s.manifest.server_id) {
                            for a in s.manifest.members.keys() {
                                consider(a, Some(&s.manifest));
                            }
                        }
                    }
                    None => {
                        for a in self.groups.get(g).map(|i| &i.members).into_iter().flatten() {
                            consider(a, None);
                        }
                    }
                }
            }
            who
        });
        let discord = groups.iter().filter_map(|g| Some((*g, Self::discord_hosts(&self.locate(g)?.0.manifest)))).filter(|(_, hosts)| !hosts.is_empty()).collect::<HashMap<_, _>>();
        let mut held = vec![];
        let mut skip: HashSet<MessageRef> = self.removed.iter().cloned().collect();
        for g in &groups {
            for m in self.messages.get(g).into_iter().flatten().chain(self.pending.get(g).into_iter().flatten()) {
                skip.insert(MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at });
                if query.matches(m, authors.as_ref(), &self.me, discord.get(g).is_some_and(|d| d.contains(&m.author))) {
                    held.push((*g, m.clone()));
                }
            }
        }
        crate::search::SearchPlan { query, me: self.me.clone(), groups, authors, discord, held, skip, store: self.store.clone() }
    }

    pub fn search_views(&self, hits: Vec<(GroupId, StoredMessage)>) -> Vec<SearchHit> {
        hits.into_iter()
            .map(|(g, m)| {
                let message = self.message_view(&g, &m, self.server_of_group(&g));
                SearchHit { preview: crate::inbox_words::preview(&message), message, title: self.place_title(&g), server: self.locate(&g).map(|(s, _)| s.manifest.server_id.0.clone()) }
            })
            .collect()
    }

    /// Remind us of events we're interested in as they start (within 15
    /// minutes of the start, so coming online hours late says nothing).
    /// Muted servers, a level of Nothing, Do Not Disturb and a notification
    /// profile that leaves them out stay quiet.
    pub fn remind_events(&mut self) {
        let now = self.wall();
        let mut due = vec![];
        let mut live: BTreeSet<String> = BTreeSet::new();
        for s in self.servers.values() {
            let m = &s.manifest;
            for e in &m.events {
                live.insert(e.id.clone());
                let mine = m.members.get(&self.me).is_some_and(|x| x.interested.contains(&e.id));
                if !mine || e.cancelled || self.reminded.contains(&e.id) || now < e.start || now > e.start + 15 * 60_000 {
                    continue;
                }
                let group = e.channel.as_ref().and_then(|c| m.channel(c)).map(|c| c.group.id).unwrap_or(m.control_group.id);
                let quiet = self.server_muted(&m.server_id.0)
                    || self.notify_setting(&m.server_id.0).level == NotifyLevel::Nothing
                    || self.my_presence.do_not_disturb()
                    || !self.profile_lets(&group, crate::notify_profiles::Kind::Event);
                due.push((e.id.clone(), quiet, Notification {
                    group: group.to_base64(),
                    server: Some(m.server_id.0.clone()),
                    title: m.name.clone(),
                    author: e.created_by.0.clone(),
                    author_name: self.display_name(&e.created_by, Some(m)),
                    body: tr!("{event} is starting now", event = e.name),
                    sent_at: e.start,
                    mention: false,
                    request: false,
                    event: Some(e.id.clone()),
                    direct: false,
                    can_send: false,
                    ..Default::default()
                }));
            }
        }
        for (id, quiet, n) in due {
            self.reminded.insert(id);
            self.state_dirty = true;
            if !quiet {
                self.notes.push(n);
            }
        }
        // Forget events that are gone.
        let before = self.reminded.len();
        self.reminded.retain(|id| live.contains(id));
        if self.reminded.len() != before {
            self.state_dirty = true;
        }
    }

    pub fn take_notifications(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.notes)
    }

    fn last_activity(&self, group: &GroupId) -> u64 {
        self.activity.get(group).map(|a| a.last).unwrap_or(0)
    }

    // ----------------------------------------------------------------- views

    pub fn servers_view(&self) -> Vec<ServerView> {
        let mut v: Vec<ServerView> = self
            .servers
            .values()
            .filter(|s| s.manifest.is_member(&self.me))
            .map(|s| {
                let m = &s.manifest;
                let unread = m.channels.iter().filter(|c| !self.is_muted(&c.group.id)).map(|c| self.unread(&c.group.id)).sum();
                let mentions = m.channels.iter().map(|c| self.mentions(&c.group.id)).sum();
                ServerView {
                    id: m.server_id.0.clone(),
                    name: m.name.clone(),
                    icon_emoji: m.icon_emoji.clone(),
                    unread,
                    mentions,
                    version: m.version,
                    muted: self.server_muted(&m.server_id.0),
                    badge: Badge::for_server(false, unread, mentions),
                    waiting: Default::default(),
                    spoken: String::new(),
                }
            })
            .collect();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.arrange_views(&mut v);
        let managed: BTreeSet<GroupId> = self
            .servers
            .values()
            .flat_map(|s| {
                std::iter::once(s.manifest.control_group.id).chain(s.manifest.channels.iter().map(|c| c.group.id))
            })
            .collect();
        let home: Vec<&GroupId> = self.groups.keys().filter(|g| !managed.contains(g) && !self.looks_like_control(g) && !self.app_group(g)).collect();
        let loud: Vec<&GroupId> = home.iter().copied().filter(|g| !self.is_muted(g)).collect();
        let unread = loud.iter().map(|g| self.unread(g)).sum();
        // "Hide and mute plain Signal chats": nothing counts, mentions included.
        let shown: Vec<&GroupId> = home.into_iter().filter(|g| !self.plain_hidden(g)).collect();
        let mentions = shown.iter().map(|g| self.mentions(g)).sum();
        // Of the chats the badge is of: whichever is more.
        let by_mention = mentions > unread;
        v.insert(
            0,
            ServerView {
                id: HOME.into(),
                name: crate::share::SIGNAL.into(),
                icon_emoji: None,
                unread,
                mentions,
                version: 0,
                muted: self.chats.hide_plain,
                badge: Badge::for_server(true, unread, mentions),
                waiting: self.waiting(if by_mention { &shown } else { &loud }, by_mention),
                spoken: String::new(),
            },
        );
        for s in &mut v {
            s.spoken = crate::spoken::server(s);
        }
        v
    }

    pub fn channels_view(&self, server: &str) -> ChannelTree {
        if server == HOME {
            let managed: BTreeSet<GroupId> = self
                .servers
                .values()
                .flat_map(|s| {
                    std::iter::once(s.manifest.control_group.id).chain(s.manifest.channels.iter().map(|c| c.group.id))
                })
                .collect();
            let mut chans: Vec<ChannelView> = self
                .groups
                .values()
                .filter(|g| g.members.contains(&self.me))
                .filter(|g| !managed.contains(&g.group.id) && !self.looks_like_control(&g.group.id) && !self.app_group(&g.group.id))
                .map(|g| ChannelView {
                    id: g.group.id.to_base64(),
                    group: g.group.id.to_base64(),
                    name: dm_peer(&g.group.id).map(|p| self.dm_name(&p)).unwrap_or_else(|| g.title.clone()),
                    topic: g.description.clone(),
                    kind: if dm_peer(&g.group.id).is_some() { "dm".into() } else { "group".into() },
                    unread: self.unread(&g.group.id),
                    mentions: self.mentions(&g.group.id),
                    can_send: self.group_rights(Some(g)).send,
                    send_refusal: self.refusal_words(self.group_send_hold(Some(g))),
                    can_react: self.group_rights(Some(g)).react,
                    joined: true,
                    locked: false,
                    last_activity: self.last_activity(&g.group.id),
                    opt_in: false,
                    following: false,
                    can_follow: false,
                    follow_waiting: false,
                    join_note: None,
                    disappearing: g.disappearing_timer,
                    muted: self.is_muted(&g.group.id),
                    request: self.asks_request(&g.group.id),
                    blocked: dm_peer(&g.group.id).is_some_and(|p| self.blocked.contains(&p)),
                    can_call: dm_peer(&g.group.id).is_some_and(|p| p != self.me && !self.blocked.contains(&p)) && !self.is_request(&g.group.id),
                    ended: g.ended,
                    safety_changed: dm_peer(&g.group.id).is_some_and(|p| self.safety_changed.contains(&p)),
                    tags: vec![],
                    bridged: None,
                    age_restricted: false,
                    age_gate: false,
                    slowmode: 0,
                    slowmode_wait: 0,
                    slowmode_exempt: false,
                    speakers: vec![],
                    stage_moderator: false,
                    pinned: crate::chats::pin_rank(&self.chats.org.pinned, &g.group.id).is_some(),
                    archived: self.chats.org.marks(&g.group.id).archived,
                    marked_unread: self.chats.marked_unread(&g.group.id),
                    can_report_spam: dm_peer(&g.group.id).is_none_or(|p| p != self.me),
                    can_block: dm_peer(&g.group.id).is_some_and(|p| p != self.me),
                    has_safety_number: dm_peer(&g.group.id).is_some_and(|p| p != self.me),
                    can_delete_chat: dm_peer(&g.group.id).is_some(),
                    can_set_timer: dm_peer(&g.group.id).is_some_and(|p| !self.blocked.contains(&p)) && !self.is_request(&g.group.id),
                    note_to_self: dm_peer(&g.group.id).is_some_and(|p| p == self.me),
                    // From the rest, in with_badge.
                    can_mark_read: false,
                    can_mark_unread: false,
                    timer_note: None,
                    badge: None,
                    spoken: String::new(),
                })
                .map(crate::admin_view::with_badge)
                .collect();
            chans.sort_by(|a, b| b.last_activity.cmp(&a.last_activity).then(a.name.cmp(&b.name)));
            return ChannelTree {
                server: HOME.into(),
                name: crate::share::SIGNAL.into(),
                categories: vec![CategoryView { id: None, name: tr!("Groups", in "a heading: your Signal chats that are in no server").into(), channels: chans }],
                permissions: vec![],
                is_owner: false,
                can_manage: false,
                can: Default::default(),
                caps: Default::default(),
                timed_out_until: None,
                rules: vec![],
                must_agree: false,
                must_onboard: false,
                automod_words: vec![],
                invites: "off".into(),
                invite_expires_at: None,
                invite_max_uses: None,
                invite_uses: 0,
                invite_live: false,
                invite_status: None,
                invite_link: None,
                join_requests: 0,
                invite_codes: vec![],
                // Never Home's chats at once (Client::mark_server_read).
                can_mark_read: false,
                can_leave: false,
            };
        }
        let Some(s) = self.servers.get(&ServerId(server.to_string())) else {
            return ChannelTree::default();
        };
        let m = &s.manifest;
        let perms = m.permissions_of(&self.me);
        let now = self.wall();
        let timed_out_until = m.timed_out(&self.me, now);
        let categories: Vec<CategoryView> = m
            .channel_tree()
            .into_iter()
            .map(|(cat, chans)| CategoryView {
                id: cat.map(|c| c.id.0.clone()),
                name: cat.map(|c| c.name.clone()).unwrap_or_default(),
                channels: chans
                    .into_iter()
                    .filter(|c| m.can_view(&self.me, c) || perms.contains(Permissions::MANAGE_CHANNELS))
                    .map(|c| {
                        let info = self.groups.get(&c.group.id);
                        let joined = info.map(|i| i.members.contains(&self.me)).unwrap_or(false);
                        let rights = self.channel_rights(m, c);
                        ChannelView {
                            id: c.id.0.clone(),
                            group: c.group.id.to_base64(),
                            name: c.name.clone(),
                            topic: c.topic.clone(),
                            kind: match c.kind {
                                _ if c.media => "media".into(),
                                _ if c.forum => "forum".into(),
                                ChannelKind::Text => "text".into(),
                                ChannelKind::Announcement => "announcement".into(),
                                ChannelKind::Voice => "voice".into(),
                                ChannelKind::Stage => "stage".into(),
                            },
                            unread: self.unread(&c.group.id),
                            mentions: self.mentions(&c.group.id),
                            // One rule with each message's actions (DESIGN.md, The message view).
                            can_react: rights.react,
                            can_send: rights.send,
                            send_refusal: self.refusal_words(self.channel_send_hold(m, c)),
                            joined,
                            locked: !matches!(c.visibility, Visibility::Everyone),
                            last_activity: self.last_activity(&c.group.id),
                            opt_in: c.opt_in,
                            following: m.members.get(&self.me).map(|x| x.follows.contains(&c.id)).unwrap_or(false),
                            can_follow: m.can_follow(&self.me, c),
                            follow_waiting: c.opt_in && !joined && m.members.get(&self.me).is_some_and(|x| x.follows.contains(&c.id)),
                            // From joined, can_follow and follow_waiting, in with_note.
                            join_note: None,
                            disappearing: self.groups.get(&c.group.id).and_then(|g| g.disappearing_timer),
                            muted: self.is_muted(&c.group.id),
                            request: false,
                            blocked: false,
                            can_call: false,
                            ended: self.has_ended(&c.group.id),
                            safety_changed: false,
                            tags: c.tags.clone(),
                            bridged: self.channel_bridged(m, c),
                            age_restricted: c.age_restricted,
                            age_gate: c.age_restricted && !self.adult,
                            slowmode: c.slowmode,
                            slowmode_wait: self.slowmode_wait(m, c, now),
                            slowmode_exempt: c.slowmode > 0 && self.slowmode_exempt(m),
                            speakers: m.stages.get(&c.id).into_iter().flatten().map(|a| a.0.clone()).collect(),
                            stage_moderator: c.kind == ChannelKind::Stage
                                && perms.intersects(Permissions::MANAGE_CHANNELS.union(Permissions::MODERATE_MEMBERS)),
                            pinned: false,
                            archived: false,
                            // Ours only: Signal's mark is for plain chats.
                            marked_unread: self.chats.marked.chat(&c.group.id),
                            can_report_spam: false,
                            can_block: false,
                            has_safety_number: false,
                            can_delete_chat: false,
                            can_set_timer: false,
                            note_to_self: false,
                            can_mark_read: false,
                            can_mark_unread: false,
                            timer_note: None,
                            badge: None,
                            spoken: String::new(),
                        }
                    })
                    .map(crate::admin_view::with_badge)
                    .map(crate::join_words::with_note)
                    .collect(),
            })
            .collect();
        let can_mark_read = crate::views::chat_flags::server_to_read(&categories).next().is_some();
        ChannelTree {
            server: m.server_id.0.clone(),
            name: m.name.clone(),
            categories,
            can_mark_read,
            can_leave: m.owner != self.me,
            permissions: perms.names().into_iter().map(String::from).collect(),
            is_owner: m.owner == self.me,
            can_manage: perms.intersects(Permissions::NEEDS_SIGNAL_ADMIN.union(Permissions::MANAGE_EMOJI)),
            can: crate::admin_view::Can::of(m, &self.me),
            caps: crate::admin_view::server_caps(m, &self.me, if perms.contains(Permissions::INVITE_MEMBERS) { self.join_requests(&m.server_id).len() } else { 0 }),
            timed_out_until,
            rules: m.rules.clone(),
            must_agree: m.must_agree(&self.me),
            must_onboard: m.must_onboard(&self.me),
            automod_words: if perms.contains(Permissions::MANAGE_SERVER) { m.automod.words.clone() } else { vec![] },
            invites: m.invites.as_str().into(),
            invite_link: perms
                .contains(Permissions::INVITE_MEMBERS)
                .then(|| self.groups.get(&m.control_group.id).and_then(|g| g.invite_link.as_ref()).map(|l| l.url.clone()))
                .flatten()
                .filter(|_| m.invite_live(self.wall())),
            invite_expires_at: m.invite_limits.expires_at,
            invite_max_uses: m.invite_limits.max_uses,
            invite_uses: m.invite_limits.uses,
            invite_live: m.invite_live(self.wall()),
            invite_status: (!m.invites.is_off()).then(|| crate::admin_view::invite_status(&m.invite_limits, self.wall())),
            join_requests: if perms.contains(Permissions::INVITE_MEMBERS) { self.join_requests(&m.server_id).len() } else { 0 },
            invite_codes: if perms.contains(Permissions::INVITE_MEMBERS) { self.invite_code_views(m) } else { vec![] },
        }
    }

    fn invite_code_views(&self, m: &Manifest) -> Vec<crate::views::InviteCodeView> {
        let link = self.groups.get(&m.control_group.id).and_then(|g| g.invite_link.as_ref()).map(|l| l.url.clone()).filter(|_| m.invite_live(self.wall()));
        let mut out: Vec<_> = m
            .invite_codes
            .iter()
            .map(|c| crate::views::InviteCodeView {
                code: c.code.clone(),
                url: link.as_deref().and_then(|l| crate::invite_code::with_code(l, &c.code, &c.by)),
                by: c.by.0.clone(),
                by_name: self.display_name(&c.by, Some(m)),
                mine: c.by == self.me,
                created_at: c.created_at,
                expires_at: c.limits.expires_at,
                max_uses: c.limits.max_uses,
                uses: c.limits.uses,
                live: c.live(self.wall()),
                status: crate::admin_view::invite_status(&c.limits, self.wall()),
            })
            .collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        out
    }

    pub fn members_view(&self, server: &str) -> MemberList {
        let Some(s) = self.servers.get(&ServerId(server.to_string())) else {
            return MemberList::default();
        };
        let m = &s.manifest;
        let mut sections: Vec<MemberSection> = vec![];
        let mut placed: BTreeSet<&Aci> = BTreeSet::new();
        let member_view = |who: &Aci| -> MemberView {
            let top = m.top_role(who);
            let uses_client = who == &self.me || s.clients.contains(who);
            let syncs = m.members.get(who).is_some_and(|mm| mm.sync);
            // Discord's role icon: the highest role that has one.
            let badge_emoji = m
                .members
                .get(who)
                .and_then(|mm| mm.roles.iter().filter_map(|r| m.role(r)).filter(|r| r.emoji.as_deref().is_some_and(|e| !e.trim().is_empty())).max_by_key(|r| r.position))
                .and_then(|r| r.emoji.clone());
            let mut v = MemberView {
                aci: who.0.clone(),
                name: self.display_name(who, Some(m)),
                color: m.display_color(who),
                roles: m
                    .members
                    .get(who)
                    .map(|mm| mm.roles.iter().filter_map(|r| m.role(r)).map(|r| r.name.clone()).collect())
                    .unwrap_or_default(),
                label: top.map(|r| format!("{}{}", r.emoji.clone().map(|e| e + " ").unwrap_or_default(), r.name)),
                badge_emoji,
                sub_line: crate::menu_words::sub_line(top.map(|r| r.name.as_str()), uses_client, syncs, s.would_have_heard(who)),
                uses_client,
                is_owner: who == &m.owner,
                syncs,
                client_line: crate::menu_words::client_line(uses_client, syncs, s.would_have_heard(who)).into(),
                timed_out_until: m.timed_out(who, self.wall()),
                presence: self.presence_of(who).0,
                status_text: self.presence_of(who).1,
                status_emoji: self.presence_of(who).2,
                spoken: String::new(),
            };
            v.spoken = crate::spoken::member(&v);
            v
        };
        let mut pending: Vec<MemberView> = vec![];
        for who in m.members.keys().filter(|a| m.is_member(a)) {
            if let Some(line) = self.pending_line(m, who) {
                placed.insert(who);
                let mut v = MemberView { sub_line: line.into(), ..member_view(who) };
                v.spoken = crate::spoken::member(&v);
                pending.push(v);
            }
        }
        pending.sort_by_key(|a| a.name.to_lowercase());
        for role in m.sorted_roles().into_iter().filter(|r| r.hoist) {
            let mut people: Vec<MemberView> = m
                .members
                .iter()
                .filter(|(a, mm)| !placed.contains(a) && m.is_member(a) && mm.roles.contains(&role.id))
                .map(|(a, _)| a)
                .collect::<Vec<_>>()
                .into_iter()
                .map(|a| {
                    placed.insert(a);
                    member_view(a)
                })
                .collect();
            if people.is_empty() {
                continue;
            }
            people.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            sections.push(MemberSection { title: role.name.clone(), color: Some(role.color), offline: false, members: people });
        }
        let mut rest: Vec<MemberView> = m
            .members
            .keys()
            .filter(|a| !placed.contains(a) && m.is_member(a))
            .map(member_view)
            .collect();
        rest.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        if !rest.is_empty() {
            sections.push(MemberSection { title: tr!("Members", in "a heading in a server's member list: those without a role of their own there").into(), color: None, offline: false, members: rest });
        }
        let mut sections = crate::admin_view::by_presence(sections);
        if !pending.is_empty() {
            sections.push(MemberSection { title: pending::TITLE.text().into(), color: None, offline: false, members: pending });
        }
        let roles = m
            .sorted_roles()
            .into_iter()
            .map(|r| RoleView {
                id: r.id.0.clone(),
                name: r.name.clone(),
                color: r.color,
                emoji: r.emoji.clone(),
                position: r.position,
                permissions: r.permissions.names().into_iter().map(String::from).collect(),
                hoist: r.hoist,
                mentionable: r.mentionable,
                self_assignable: m.self_assignable(&r.id),
                members: m.members.values().filter(|mm| mm.roles.contains(&r.id)).count() as u32,
                editable: crate::admin_view::role_editable(m, &self.me, r),
            })
            .collect();
        MemberList { sections, roles, bans: m.bans.iter().map(|a| a.0.clone()).collect(), removing: None }
    }

    pub fn messages_view(&self, group: &GroupId, limit: usize, before: Option<u64>) -> Vec<MessageView> {
        let mut out = self.stored_view(group, limit, before);
        // Bots' answers for us alone go into the page of their time.
        if self.ephemeral.iter().any(|(g, _)| g == group) {
            let manifest = self.server_of_group(group);
            let oldest = if out.len() >= limit { out.first().map(|m| m.sent_at).unwrap_or(0) } else { 0 };
            for (_, m) in self.ephemeral.iter().filter(|(g, m)| g == group && m.sent_at >= oldest && before.is_none_or(|b| m.sent_at < b)) {
                let mut v = self.message_view(group, m, manifest);
                v.ephemeral = true;
                // Ours alone, kept here: nothing to do on Signal.
                v.actions = crate::views::MessageActions::default();
                out.push(v);
            }
            out.sort_by_key(|m| m.sent_at);
            if out.len() > limit {
                out.drain(..out.len() - limit);
            }
        }
        out
    }

    /// A message of ours that isn't stored yet (on its way out), as a view:
    /// no actions until it's gone (its strip has Cancel, Retry and Delete).
    pub fn unsent_view(&self, group: &GroupId, msg: &StoredMessage) -> MessageView {
        let mut v = self.message_view(group, msg, self.server_of_group(group));
        v.actions = crate::views::MessageActions::default();
        v
    }

    /// Put away a bot's answer for us alone.
    pub fn dismiss_ephemeral(&mut self, group: &GroupId, author: &Aci, sent_at: u64) -> Vec<Change> {
        let before = self.ephemeral.len();
        self.ephemeral.retain(|(g, m)| !(g == group && &m.author == author && m.sent_at == sent_at));
        if self.ephemeral.len() == before {
            return vec![];
        }
        vec![Change::Messages { group: *group }]
    }

    /// Which channel a 1:1 message from `bot` answers us in privately, and
    /// its text: it starts "🔒 Only you can see this · Server #channel",
    /// `bot` answers commands in that server, and both of us are in the
    /// channel (a bot can't answer where it can't see). A
    /// header that names no such channel, or two, leaves it a 1:1 message.
    fn ephemeral_target(&self, bot: &Aci, body: &str) -> Option<(GroupId, String)> {
        let rest = body.strip_prefix(crate::EPHEMERAL_HEAD)?;
        let (head, text) = rest.split_once('\n').unwrap_or((rest, ""));
        let mut found = vec![];
        for s in self.servers.values() {
            let m = &s.manifest;
            if !m.is_member(&self.me) || !m.commands.iter().any(|c| &c.bot == bot) {
                continue;
            }
            for c in &m.channels {
                if head == format!("{} #{}", m.name, c.name) && self.groups.get(&c.group.id).is_some_and(|i| i.members.contains(&self.me) && i.members.contains(bot)) {
                    found.push(c.group.id);
                }
            }
        }
        match found[..] {
            [g] => Some((g, text.to_string())),
            _ => None,
        }
    }

    /// A channel's stored messages, newest `limit` before `before`.
    fn stored_view(&self, group: &GroupId, limit: usize, before: Option<u64>) -> Vec<MessageView> {
        let manifest = self.server_of_group(group);
        let Some(list) = self.messages.get(group) else { return vec![] };
        let end = before.map(|b| list.partition_point(|m| m.sent_at < b)).unwrap_or(list.len());
        let roots = manifest.map(|m| self.thread_roots(m, group)).unwrap_or_default();
        // Thread messages show in their thread, not here, and a card's video
        // in its card.
        let mut memo = HashMap::new();
        let here = |msg: &&StoredMessage| (roots.is_empty() || self.thread_of(group, &roots, msg, &mut memo).is_none()) && !self.in_card(group, msg);
        let picked: Vec<&StoredMessage> = list[..end].iter().rev().filter(here).take(limit).collect();
        let started = if roots.is_empty() { Started::default() } else { self.started(group, roots, &picked) };
        picked.iter().rev().map(|msg| self.message_view_with(group, msg, manifest, &started)).collect()
    }

    /// A group's pinned messages, newest pin first.
    pub fn pinned_view(&self, group: &GroupId) -> Vec<MessageView> {
        let manifest = self.server_of_group(group);
        let now = now_ms();
        let Some(pins) = self.pins.get(group) else { return vec![] };
        let pinned: Vec<StoredMessage> =
            pins.iter().rev().filter(|p| p.until.map(|u| u > now).unwrap_or(true)).filter_map(|p| self.lookup(&p.target)).filter(|m| !m.deleted).collect();
        let roots = manifest.map(|m| self.thread_roots(m, group)).unwrap_or_default();
        let started = self.started(group, roots, &pinned.iter().collect::<Vec<_>>());
        pinned.iter().map(|m| self.message_view_with(group, m, manifest, &started)).collect()
    }

    /// A message wherever it is: in memory, waiting to be written, or on disk.
    pub fn lookup(&self, r: &MessageRef) -> Option<StoredMessage> {
        if let Some(m) = self.held_message(r) {
            return Some(m.clone());
        }
        if let Some(m) = self.pending.get(&r.group).and_then(|l| l.iter().find(|m| m.author == r.author && m.sent_at == r.sent_at)) {
            return Some(m.clone());
        }
        if self.held(r) || self.removed.contains(r) {
            return None;
        }
        self.store.as_ref()?.get(r)
    }

    fn is_pinned(&self, r: &MessageRef) -> bool {
        let now = now_ms();
        self.pins.get(&r.group).map(|l| l.iter().any(|p| &p.target == r && p.until.map(|u| u > now).unwrap_or(true))).unwrap_or(false)
    }

    fn message_view(&self, group: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>) -> MessageView {
        self.message_view_with(group, msg, manifest, &self.started_alone(manifest, group, msg))
    }

    /// [`Self::message_view`], one of a page whose threads are counted.
    fn message_view_with(&self, group: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>, started: &Started) -> MessageView {
        let r = MessageRef { group: *group, author: msg.author.clone(), sent_at: msg.sent_at };
        let reactions = self
            .reactions_shown(&r, msg)
            .map(|st| st.summarize(&self.me, manifest))
            .unwrap_or_default()
            .into_iter()
            .map(|s| ReactionView {
                label: s.emoji.label(),
                custom: match &s.emoji {
                    ReactionEmoji::Custom(n) => manifest.and_then(|m| m.emoji_named(n)).map(emoji::custom_segment),
                    _ => None,
                },
                twemoji: match &s.emoji {
                    ReactionEmoji::Unicode(u) => emoji::twemoji_files(u),
                    _ => vec![],
                },
                fallback: fallback_for(&s.emoji, manifest),
                count: (s.users.len() + s.burst.len()) as u32,
                me: s.me,
                users: s.users.iter().map(|u| self.display_name(u, manifest)).collect(),
                people: s.users.iter().map(|u| self.person_ref(u, manifest)).collect(),
                burst_count: s.burst.len() as u32,
                me_burst: s.me_burst,
                burst_users: s.burst.iter().map(|u| self.display_name(u, manifest)).collect(),
                burst_people: s.burst.iter().map(|u| self.person_ref(u, manifest)).collect(),
                emoji: s.emoji,
            })
            .collect();
        let name_of = |a: &Aci| self.display_name(a, manifest);
        // A passed-on post shows its source as a header, and the post.
        let crosspost = manifest.and_then(|m| self.crosspost_of(m, group, msg));
        // A webhook's post shows the webhook's name, and the post.
        let webhook = manifest.and_then(|m| self.webhook_of(m, group, msg));
        let said = if webhook.is_some() && msg.sticker.is_some() { crate::bridge::beside_sticker(&msg.body) } else { &msg.body };
        let headless;
        let (text, ranges): (&str, &[rich::BodyRange]) = if crosspost.is_some() || webhook.is_some() {
            headless = crate::discord::after_head(said, &msg.ranges);
            (&headless.0, &headless.1)
        } else {
            (&msg.body, &msg.ranges)
        };
        // One from Discord is in its markdown, or came with what stands for it.
        let discord = manifest.filter(|_| !msg.deleted).and_then(|m| Self::discord_post(m, group, &msg.author, said, &msg.ranges));
        let call = msg.call.as_ref().map(|c| {
            let now = self.wall();
            let line = if c.group { tr!("{name} started a group call", name = self.display_name(&msg.author, manifest)) } else { c.words(now, msg.sent_at) };
            crate::views::CallView {
                state: c.state_at(now, msg.sent_at).to_string(),
                video: c.video,
                group: c.group,
                outgoing: c.outgoing,
                text: crate::backend::pictured(&line),
                line,
            }
        });
        let webhook_avatar = webhook.as_ref().and_then(|name| self.persona_avatar(manifest?, &msg.author, name));
        let bridged_from = webhook.as_ref().and_then(|_| Self::bridge_of(manifest?, &msg.author)).map(|b| b.name.clone());
        let tag = crate::name_tag::of_post(webhook.is_some(), bridged_from.as_deref());
        let thread = manifest.and_then(|m| self.started_from(m, group, msg, started));
        let mut actions = self.message_actions(group, msg, webhook.is_some(), crosspost.is_some(), thread.is_some());
        // A reply to an archived thread's root would land in the thread,
        // which takes none (Client::quote_of refuses it).
        if thread.as_ref().is_some_and(|t| t.archived) {
            actions.can_reply = false;
        }
        // The group mentions that count, everyone first, then roles; the
        // text's spans name them by their place here.
        let mut look = None;
        let (group_mentions, group_ranges) = match manifest {
            Some(m) if !msg.deleted => {
                let g = m.group_mentions(&msg.body, &msg.ranges, &msg.author);
                let roles: Vec<&crate::manifest::Role> = g.roles.iter().filter_map(|r| m.role(r)).collect();
                let mut list: Vec<RoleMentionView> = g.everyone.then(|| RoleMentionView { name: "everyone".into(), color: None }).into_iter().collect();
                list.extend(roles.iter().map(|r| RoleMentionView { name: r.name.clone(), color: (r.color != 0).then_some(r.color) }));
                let at = |t: &crate::manifest::GroupTarget| match t {
                    crate::manifest::GroupTarget::Everyone => g.everyone.then_some(0),
                    crate::manifest::GroupTarget::Role(id) => roles.iter().position(|r| &r.id == id).map(|i| i + usize::from(g.everyone)),
                };
                let mut find = |open: &str| m.group_mention_ranges(open, &msg.author).into_iter().filter_map(|(r, t)| Some((r, at(&t)? as u16))).collect::<Vec<_>>();
                look = discord.as_ref().map(|d| crate::discord::look(d, manifest, &mut find));
                let ranges = if look.is_some() { vec![] } else { find(&rich::outside_code(text, ranges)) };
                (list, ranges)
            }
            _ => (vec![], vec![]),
        };
        let crate::discord::TextLook { body, spans, blocks } = look.unwrap_or_else(|| {
            let spans = if msg.deleted { vec![] } else { rich::render(text, ranges, &name_of, manifest, &group_ranges) };
            crate::discord::TextLook { body: rich::plain(text, ranges, &name_of), spans, blocks: vec![] }
        });
        crate::spoken::with_message(MessageView {
            ephemeral: false,
            sending: self.unheard_view(group, msg),
            call,
            crosspost,
            webhook,
            webhook_avatar,
            tag,
            bridged_from,
            group: group.to_base64(),
            author: msg.author.0.clone(),
            author_name: self.display_name(&msg.author, manifest),
            author_color: manifest.and_then(|m| m.display_color(&msg.author)),
            sent_at: msg.sent_at,
            segments: if msg.deleted { vec![] } else { emoji::segment(&body, manifest) },
            jumbo: blocks.is_empty() && crate::views::message::jumbo(&spans),
            right_to_left: rich::right_to_left(&spans),
            spans,
            blocks,
            actions,
            grouped: false,
            imported: msg.imported.is_some(),
            activity: if msg.deleted { None } else { crate::activity::parse_start(&msg.body) },
            mentions_me: rich::mentions(&msg.ranges, &self.me)
                || manifest.is_some_and(|m| m.group_mentioned(&msg.body, &msg.ranges, &msg.author, &self.me)),
            group_mentions,
            source: rich::source(&msg.body, &msg.ranges),
            body,
            line: None,
            quote: msg.quote.as_ref().map(|q| {
                // A private reply's is another chat's.
                let (group, manifest) = match &q.group {
                    Some(g) => (g, self.server_of_group(g)),
                    None => (group, manifest),
                };
                // A quoted webhook or bridged post reads "@Dee …", as it
                // shows, not "@Ada 🪝 Dee …". What official Signal shows
                // is untouched: its own quote of Ada's message.
                let hook = manifest.and_then(|m| Self::webhook_name(m, group, &q.author, &q.text));
                let (text, ranges) = match hook {
                    Some(_) => crate::discord::after_head(&q.text, &q.ranges),
                    None => (q.text.clone(), q.ranges.clone()),
                };
                // A reply to view-once media never shows it (Signal's
                // "View-once media"), whatever the quote carries.
                let once = self.is_view_once(&MessageRef { group: *group, author: q.author.clone(), sent_at: q.sent_at });
                let mut text = match once {
                    true => view_once::once_text(None).into(),
                    false => self.discord_quoted(manifest, group, q).unwrap_or_else(|| rich::covered(&text, &ranges, &name_of)),
                };
                // A quoted contact card or payment has no text of its own.
                if text.is_empty() {
                    text = self.quoted_special(group, q, manifest).unwrap_or_default();
                }
                QuoteView {
                    author: q.author.0.clone(),
                    webhook: hook.is_some(),
                    tag: crate::name_tag::of_post(hook.is_some(), manifest.and_then(|m| Self::bridge_of(m, &q.author)).map(|b| b.name.as_str())),
                    author_name: hook.unwrap_or_else(|| self.display_name(&q.author, manifest)),
                    sent_at: q.sent_at,
                    text,
                    from: self.quoted_in(q),
                }
            }),
            sticker: msg.sticker.clone(),
            attachments: msg.attachments.clone(),
            reactions,
            edited: msg.edited,
            deleted: msg.deleted,
            is_me: msg.author == self.me,
            expires_in: msg.expires_in,
            expires_at: msg.expire_at(),
            view_once: msg.view_once,
            once: self.once_view(msg),
            viewed: self.viewed_view(group, msg, manifest),
            poll: msg.poll.as_ref().map(|p| self.poll_view(p, manifest)),
            // An activity's card says where its link goes: no preview too.
            previews: if crate::activity::parse_start(&msg.body).is_some() { vec![] } else { msg.previews.clone() },
            card_video: self.card_video(group, msg, manifest),
            pinned: self.is_pinned(&r),
            buttons: self.buttons.get(&MessageRef { group: *group, author: msg.author.clone(), sent_at: msg.sent_at }).cloned().unwrap_or_default(),
            flagged: manifest.and_then(|m| m.automod_violation(&msg.author, &msg.body, &msg.ranges)).is_some()
                || self.spam_flagged.contains(&MessageRef { group: *group, author: msg.author.clone(), sent_at: msg.sent_at }),
            thread,
            special: if msg.deleted { None } else { self.special_view(group, msg, manifest) },
            spoken: Default::default(),
        })
    }

    // --------------------------------------------------------------- threads

    /// The threads in a chat, by root message.
    fn thread_roots<'a>(&self, m: &'a Manifest, g: &GroupId) -> HashMap<(Aci, u64), &'a Thread> {
        let Some(ch) = m.channel_by_group(g) else { return HashMap::new() };
        m.threads.values().filter(|t| t.channel == ch.id).map(|t| ((t.root_author.clone(), t.root_sent_at), t)).collect()
    }

    /// Which thread a message is in: it replies to the thread's root (after
    /// the thread began) or to a message already in the thread. Worked out
    /// from the reply chain, so arrival order doesn't matter.
    fn thread_of(
        &self,
        g: &GroupId,
        roots: &HashMap<(Aci, u64), &Thread>,
        msg: &StoredMessage,
        memo: &mut HashMap<(Aci, u64), Option<String>>,
    ) -> Option<String> {
        let mut chain = vec![];
        let (mut key, mut quote, mut sent) = ((msg.author.clone(), msg.sent_at), msg.quote.as_ref().map(|q| (q.author.clone(), q.sent_at)), msg.sent_at);
        let result = loop {
            if let Some(r) = memo.get(&key) {
                break r.clone();
            }
            chain.push(key.clone());
            let Some(target) = quote.take() else { break None };
            if let Some(t) = roots.get(&target) {
                // Clocks differ: a minute's grace.
                break (sent + 60_000 >= t.created_at).then(|| t.id.clone());
            }
            if chain.len() > 64 {
                break None;
            }
            match self.lookup(&MessageRef { group: *g, author: target.0.clone(), sent_at: target.1 }) {
                Some(m) => {
                    quote = m.quote.as_ref().map(|q| (q.author.clone(), q.sent_at));
                    sent = m.sent_at;
                    key = target;
                }
                None => break None,
            }
        };
        for k in chain {
            memo.insert(k, result.clone());
        }
        result
    }

    /// How many messages each of these threads has, and when its last was
    /// sent. (None: it has none.)
    fn thread_tallies(&self, g: &GroupId, roots: &HashMap<(Aci, u64), &Thread>, from: u64) -> HashMap<String, (u32, u64)> {
        let began: HashMap<&str, u64> = roots.values().map(|t| (t.id.as_str(), t.since())).collect();
        let (mut memo, mut out) = (HashMap::new(), HashMap::<String, (u32, u64)>::new());
        let Some(list) = self.messages.get(g) else { return out };
        #[cfg(test)]
        thread_counts::TALLIED.set(thread_counts::TALLIED.get() + 1);
        for msg in list.iter().skip(list.partition_point(|x| x.sent_at < from)).filter(|m| !m.deleted && !self.in_card(g, m)) {
            let Some(id) = self.thread_of(g, roots, msg, &mut memo) else { continue };
            if began.get(id.as_str()).is_some_and(|at| msg.sent_at >= *at) {
                let (count, last_at) = out.entry(id).or_default();
                (*count, *last_at) = (*count + 1, (*last_at).max(msg.sent_at));
            }
        }
        out
    }

    fn thread_view(&self, m: &Manifest, g: &GroupId, t: &Thread, tally: Option<(u32, u64)>) -> ThreadView {
        let (count, last_at) = tally.map_or((0, t.created_at), |(n, at)| (n, at.max(t.created_at)));
        let root = self.lookup(&MessageRef { group: *g, author: t.root_author.clone(), sent_at: t.root_sent_at });
        ThreadView {
            id: t.id.clone(),
            name: t.name.clone(),
            group: g.to_base64(),
            root_author: t.root_author.0.clone(),
            root_sent_at: t.root_sent_at,
            created_by_name: self.display_name(&t.created_by, Some(m)),
            count,
            last_at,
            archived: t.archived,
            can_manage: t.created_by == self.me || m.permissions_of(&self.me).contains(Permissions::MANAGE_CHANNELS),
            tags: t.tags.iter().cloned().collect(),
            // A post's root starts with its title: the preview is the rest.
            preview: root
                .as_ref()
                .map(|r| {
                    let discord = Self::discord_post(m, g, &r.author, &r.body, &r.ranges).map(|d| crate::discord::covered(&d));
                    let body = &*discord.unwrap_or_else(|| rich::covered(&r.body, &r.ranges, &|a| self.display_name(a, Some(m))));
                    match body.split_once('\n') {
                        Some((first, rest)) if first.trim() == t.name.trim() => rest.chars().take(200).collect(),
                        None if body.trim() == t.name.trim() => String::new(),
                        _ => body.chars().take(200).collect(),
                    }
                })
                .unwrap_or_default(),
            cover: root.and_then(|r| {
                r.attachments.into_iter().find(|a| a.content_type.starts_with("image/") || a.content_type.starts_with("video/"))
            }),
            sending: None,
        }
    }

    /// A chat's threads, most recently active first.
    pub fn threads_view(&self, g: &GroupId) -> Vec<ThreadView> {
        let Some(m) = self.server_of_group(g) else { return vec![] };
        let roots = self.thread_roots(m, g);
        // All of them in one go through the messages: a forum has hundreds,
        // and the desktop asks at every frame.
        let from = roots.values().map(|t| t.since()).min().unwrap_or(0);
        let mut tallies = self.thread_tallies(g, &roots, from);
        let mut out: Vec<ThreadView> = roots.values().map(|t| self.thread_view(m, g, t, tallies.remove(&t.id))).collect();
        // (The roots come in no order: two of one moment would change places.)
        out.sort_by(|a, b| (a.archived, b.last_at, b.root_sent_at, &a.id).cmp(&(b.archived, a.last_at, a.root_sent_at, &b.id)));
        out
    }

    /// Where a thread is: its chat and root.
    pub fn thread_place(&self, server: &ServerId, id: &str) -> Option<(GroupId, MessageRef)> {
        let m = self.manifest(server)?;
        let t = m.threads.get(id)?;
        let g = m.channel(&t.channel)?.group.id;
        Some((g, MessageRef { group: g, author: t.root_author.clone(), sent_at: t.root_sent_at }))
    }

    /// A thread's root, then its messages, oldest first.
    pub fn thread_messages_view(&self, server: &ServerId, id: &str) -> Vec<MessageView> {
        let Some(m) = self.manifest(server) else { return vec![] };
        let Some((g, root)) = self.thread_place(server, id) else { return vec![] };
        let roots = self.thread_roots(m, &g);
        let mut memo = HashMap::new();
        let first = self.lookup(&root);
        let mut page: Vec<&StoredMessage> = first.iter().collect();
        if let Some(list) = self.messages.get(&g) {
            let since = m.threads.get(id).map_or(root.sent_at, |t| t.since());
            let start = list.partition_point(|x| x.sent_at < since);
            page.extend(list[start..].iter().filter(|msg| self.thread_of(&g, &roots, msg, &mut memo).as_deref() == Some(id) && !self.in_card(&g, msg)));
        }
        let started = self.started(&g, roots, &page);
        let mut out: Vec<MessageView> = page.into_iter().map(|msg| self.message_view_with(&g, msg, Some(m), &started)).collect();
        // The read position is the channel's, which a thread's messages
        // don't show in: no Mark Unread here (engine/mark_unread.rs).
        for v in &mut out {
            v.actions.can_mark_unread = false;
        }
        out
    }

    /// Which thread a message of ours still on its way out would be in.
    pub fn thread_of_unsent(&self, g: &GroupId, msg: &StoredMessage) -> Option<String> {
        let roots = self.thread_roots(self.server_of_group(g)?, g);
        if roots.is_empty() {
            return None;
        }
        self.thread_of(g, &roots, msg, &mut HashMap::new())
    }

    /// Whether a message is in that thread (or is its root).
    pub fn in_thread(&self, server: &ServerId, id: &str, r: &MessageRef) -> bool {
        let Some(m) = self.manifest(server) else { return false };
        let Some((g, root)) = self.thread_place(server, id) else { return false };
        if r == &root {
            return true;
        }
        let Some(msg) = self.lookup(r) else { return false };
        self.thread_of(&g, &self.thread_roots(m, &g), &msg, &mut HashMap::new()).as_deref() == Some(id)
    }

    /// People asking to join a server through its link (not banned, not
    /// already in).
    /// `who` says our invite `code` brought them: let them in if they've
    /// asked to join and the code is good, or remember it until they have.
    fn invite_claim(&mut self, who: &Aci, code: &str) -> Vec<Command> {
        let now = self.now();
        let Some(m) = self.servers.values().map(|s| &s.manifest).find(|m| m.invite_codes.iter().any(|c| c.code == code && c.by == self.me)) else {
            return vec![];
        };
        let sid = m.server_id.clone();
        if !m.invite_codes.iter().any(|c| c.code == code && c.live(now)) || m.bans.contains(who) || m.members.contains_key(who) {
            return vec![];
        }
        if self.join_requests(&sid).contains(who) {
            return vec![Command::AdmitByCode { server: sid, who: who.clone(), code: code.to_string() }];
        }
        self.invite_claims.retain(|_, (_, _, at)| now < *at + 10 * 60_000);
        if self.invite_claims.len() < 1000 {
            self.invite_claims.insert(who.clone(), (sid, code.to_string(), now));
        }
        vec![]
    }

    /// Remembered claims whose request to join has now reached us.
    fn claims_now_asking(&mut self, control: &GroupId) -> Vec<Command> {
        if self.invite_claims.is_empty() {
            return vec![];
        }
        let Some((s, None)) = self.locate(control) else { return vec![] };
        let sid = s.manifest.server_id.clone();
        let asking = self.join_requests(&sid);
        let ready: Vec<Aci> = self.invite_claims.iter().filter(|(who, (s, _, _))| s == &sid && asking.contains(*who)).map(|(w, _)| w.clone()).collect();
        ready
            .into_iter()
            .filter_map(|who| self.invite_claims.remove(&who).map(|(server, code, _)| Command::AdmitByCode { server, who, code }))
            .collect()
    }

    pub fn join_requests(&self, server: &ServerId) -> Vec<Aci> {
        let Some(m) = self.manifest(server) else { return vec![] };
        if m.invites.is_off() {
            return vec![];
        }
        self.groups
            .get(&m.control_group.id)
            .map(|g| g.requesting.iter().filter(|a| !m.bans.contains(*a) && !m.members.contains_key(*a)).cloned().collect())
            .unwrap_or_default()
    }

    /// Ask for channels' history (at most every ten minutes per channel),
    /// in one request, if we're a syncing member of their server.
    fn ask_history(&mut self, groups: Vec<GroupId>) -> Option<Command> {
        let now = self.wall();
        let groups: Vec<GroupId> = groups.into_iter().filter(|g| !self.history_last_ask.get(g).is_some_and(|t| now < t + 600_000)).collect();
        for g in &groups {
            self.history_last_ask.insert(*g, now);
        }
        // The latest, whatever our clock says: messages from after we joined
        // that we got through Signal are skipped as duplicates.
        let cmd = self.ask_history_before(groups.clone(), u64::MAX)?;
        self.history_awaited(&groups);
        Some(cmd)
    }

    fn ask_history_before(&mut self, groups: Vec<GroupId>, before: u64) -> Option<Command> {
        let (s, _) = self.locate(groups.first()?)?;
        let sid = s.manifest.server_id.clone();
        let control = s.manifest.control_group.id;
        if !s.manifest.members.get(&self.me).is_some_and(|m| m.sync) || !self.groups.get(&control).is_some_and(|i| i.members.contains(&self.me)) {
            return None;
        }
        let now = self.wall();
        let groups: Vec<GroupId> =
            groups.into_iter().filter(|g| matches!(self.locate(g), Some((s, Some(_))) if s.manifest.server_id == sid)).collect();
        if groups.is_empty() {
            return None;
        }
        // Not translated: for the log.
        tracing::info!("asking for the history of {} channels{}", groups.len(), if before == u64::MAX { "" } else { ", a page further back" });
        let (secret, key) = crate::history::new_key().ok()?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.history_asked.retain(|_, r| now < r.at + 3_600_000);
        self.history_asked.insert(id.clone(), above::Request { left: groups.iter().copied().collect(), secret, at: now, page: above::Page { before, most: crate::history::per_channel(groups.len()) } });
        Some(Command::SendControl { group: control, event: ControlEvent::HistoryRequest { groups, id, key, before } })
    }

    /// Up to `limit` messages from before `before`, as history to share:
    /// never deleted, disappearing or view-once ones, nor imported ones.
    pub fn history_items(&mut self, g: &GroupId, before: u64, limit: usize) -> Vec<crate::history::HistoryItem> {
        self.prepare_view(g, limit * 2, Some(before));
        let Some(list) = self.messages.get(g) else { return vec![] };
        let end = list.partition_point(|m| m.sent_at < before);
        let mut out: Vec<crate::history::HistoryItem> = list[..end]
            .iter()
            .rev()
            .filter(|m| !m.deleted && m.expires_in.is_none() && !m.view_once && m.imported.is_none() && m.call.is_none())
            // Shares carry no cards, payments and the like: without them
            // these would be empty messages.
            .filter(|m| m.special.is_none())
            // A bridge's copy still on its way: not yet (see `engine/bridge.rs`).
            .filter(|m| !self.bridge.held(g, m.sent_at))
            .take(limit)
            .map(|m| crate::history::HistoryItem {
                author: m.author.clone(),
                sent_at: m.sent_at,
                body: m.body.clone(),
                ranges: m.ranges.clone(),
                quote: m.quote.clone(),
                sticker: m.sticker.clone(),
                attachments: m.attachments.iter().map(|a| self.now_at(a)).collect(),
                edited: m.edited,
                ..Default::default()
            })
            .collect();
        out.reverse();
        out
    }

    /// A file as it's given on: at its new place, if Signal had deleted it
    /// and someone uploaded it again.
    fn now_at(&self, a: &Attachment) -> Attachment {
        Attachment { id: self.store.as_ref().and_then(|s| s.now_at(&a.id)).unwrap_or_else(|| a.id.clone()), ..a.clone() }
    }

    /// History someone shared with us: messages we don't have yet, marked
    /// as theirs to vouch for, without unread counts or notifications.
    pub fn history_arrived(&mut self, g: GroupId, from: &Aci, items: Vec<crate::history::HistoryItem>) -> Vec<Change> {
        // What `history_items` never shares isn't taken from a share either.
        let items = items
            .into_iter()
            .take(crate::history::MAX_ITEMS)
            .filter(|i| !i.deleted && !i.view_once && i.call.is_none())
            .map(|i| crate::history::HistoryItem { poll: None, previews: vec![], reactions: vec![], special: None, pin: None, viewed_by: vec![], ..i });
        self.history_awaited.remove(&g);
        if self.add_old(g, items, Some(from)) == 0 {
            return vec![];
        }
        self.state_dirty = true;
        let mut changes = vec![Change::Messages { group: g }];
        changes.extend(self.bridge_news());
        changes
    }

    /// Older messages we didn't have, in their places. `imported`: whose
    /// history answer they came from. How many were new.
    fn add_old(&mut self, g: GroupId, items: impl Iterator<Item = crate::history::HistoryItem>, imported: Option<&Aci>) -> usize {
        let mut added = 0;
        let now = self.wall();
        for mut it in items {
            let r = MessageRef { group: g, author: it.author.clone(), sent_at: it.sent_at };
            let reactions = std::mem::take(&mut it.reactions);
            let (pin, viewed_by) = (it.pin.take(), std::mem::take(&mut it.viewed_by));
            let have = self.held_message(&r).is_some()
                || self.pending.get(&g).is_some_and(|l| l.iter().any(|m| m.author == r.author && m.sent_at == r.sent_at))
                // Disappeared here: someone's copy doesn't bring it back.
                || self.is_erased(&r)
                || (!self.held(&r) && self.store.as_ref().and_then(|s| s.get(&r)).is_some());
            if have {
                continue;
            }
            let quote = it.quote.take().and_then(|q| self.allowed_quote(&g, &it.author, q));
            let mut msg = StoredMessage {
                author: it.author,
                sent_at: it.sent_at,
                received_at: it.sent_at,
                body: it.body,
                quote,
                sticker: it.sticker,
                // As live: view-once media is never kept.
                attachments: if it.view_once { vec![] } else { it.attachments },
                edited: it.edited,
                deleted: false,
                // A disappearing message keeps its timer, so it goes when
                // it would have on the phone.
                expires_in: it.expires_in.filter(|t| *t > 0),
                expire_start: it.expire_start,
                view_once: it.view_once,
                // Never openable here: the phone (or whoever shared it)
                // keeps any that's unopened.
                once: None,
                ranges: it.ranges,
                poll: it.poll,
                previews: it.previews,
                imported: imported.cloned(),
                call: it.call,
                special: it.special,
                viewed_by: vec![],
                server_guid: None,
                was_in_card: false,
            };
            if it.deleted {
                Patch::Delete.apply(&mut msg);
            }
            if let Some(p) = self.early_patches.remove(&r) {
                p.apply(&mut msg);
            }
            if imported.is_none() {
                self.viewed_from_phone(&r, &mut msg, viewed_by);
            }
            // Already gone: never shown, never written.
            if msg.expire_at().is_some_and(|t| t <= now) {
                continue;
            }
            // Its reactions (only the phone's history has any), as the live
            // path takes them. Someone's that came live first is newer, and
            // stays; a deleted message shows none.
            if !msg.deleted {
                for x in reactions.into_iter().filter(|x| emoji::is_signal_reaction_emoji(&x.emoji)) {
                    let st = self.reaction_mut(&r);
                    if st.signal_of(&x.author).is_none() {
                        st.apply_signal(&x.author, &x.emoji, false, x.at);
                    }
                }
                if let Some(p) = pin {
                    self.pin_from_phone(&r, p);
                }
            }
            self.note_carried(&g, [&msg]);
            if self.held(&r) && (self.store.is_none() || self.loaded.contains(&g)) {
                let list = self.messages.entry(g).or_default();
                let pos = list.partition_point(|m| (m.sent_at, &m.author) <= (r.sent_at, &r.author));
                list.insert(pos, msg);
                if self.store.is_some() {
                    self.dirty_msgs.insert(r);
                }
            } else {
                self.pending.entry(g).or_default().push(msg);
            }
            added += 1;
        }
        added
    }

    /// Someone's presence ("" when not shared) and custom status, now.
    pub fn presence_of(&self, who: &Aci) -> (String, Option<String>, Option<String>) {
        let now = self.wall();
        let p = if who == &self.me { self.my_presence.event(now, false) } else { self.presence.get(who).cloned().unwrap_or_default() };
        let state = p.state_at(now).map(|s| s.as_str().to_string()).unwrap_or_default();
        let (text, emoji) = p.status_at(now).unwrap_or((None, None));
        (state, text, emoji)
    }

    pub fn my_presence(&self) -> &crate::presence::MyPresence {
        &self.my_presence
    }

    /// Our own presence as the apps show it (see presence.rs's `my_view`).
    pub fn my_presence_view(&self) -> crate::presence::MyPresenceView {
        crate::presence::my_view(&self.my_presence, self.wall(), self.connected, self.made_up)
    }

    /// Change our presence choices, then tell every server if that's news
    /// (or an online state is due for renewal). `offline`: the app is
    /// closing, without changing the chosen state.
    pub fn update_presence(&mut self, f: impl FnOnce(&mut crate::presence::MyPresence), offline: bool) -> Vec<Command> {
        f(&mut self.my_presence);
        // Strictly after the last one sent: receivers keep only newer ones.
        let now = self.wall().max(self.my_presence.sent.as_ref().map_or(0, |x| x.at + 1));
        let ev = self.my_presence.event(now, offline);
        if !self.my_presence.due(&ev, now) {
            return vec![];
        }
        self.my_presence.sent = Some(ev.clone());
        self.state_dirty = true;
        self.servers
            .values()
            .filter(|s| s.manifest.members.get(&self.me).is_some_and(|m| m.sync))
            .filter(|s| self.groups.get(&s.manifest.control_group.id).is_some_and(|g| g.members.contains(&self.me)))
            .map(|s| Command::SendControl { group: s.manifest.control_group.id, event: ControlEvent::Presence { presence: ev.clone() } })
            .collect()
    }

    pub fn is_media(&self, g: &GroupId) -> bool {
        self.locate(g).and_then(|(_, c)| c).is_some_and(|c| c.media)
    }

    /// Age-restricted, and we haven't said we're 18 or over.
    pub fn age_gated(&self, g: &GroupId) -> bool {
        !self.adult && self.locate(g).and_then(|(_, c)| c).is_some_and(|c| c.age_restricted)
    }

    /// Control groups we're in whose server we still don't have: the ask
    /// when we joined went unanswered (nobody who could answer was online,
    /// our app was closed then, or the answer didn't hold up). Ask again,
    /// at once after a start and then 1, 2, 4… minutes apart, at most an
    /// hour. Each ask makes the owner and managers resend the whole
    /// manifest, so it backs off.
    pub fn ask_unknown_servers(&mut self) -> Vec<Command> {
        let now = self.wall();
        let unknown: Vec<GroupId> = self
            .groups
            .iter()
            .filter(|(g, i)| i.members.contains(&self.me) && i.description.contains(crate::planner::CONTROL_MARKER) && self.locate(g).is_none() && !self.of_deleted(g))
            .map(|(g, _)| *g)
            .collect();
        self.asked_unknown.retain(|g, _| unknown.contains(g));
        let mut cmds = vec![];
        for g in unknown {
            let (last, tries) = self.asked_unknown.get(&g).copied().unwrap_or((0, 0));
            let wait = (60_000u64 << tries.saturating_sub(1).min(6)).min(3_600_000);
            if tries > 0 && now.saturating_sub(last) < wait {
                continue;
            }
            self.asked_unknown.insert(g, (now, tries + 1));
            tracing::info!("still don't know the server of control group {g:?}: asking for it (ask {})", tries + 1);
            cmds.push(Command::SendControl { group: g, event: ControlEvent::SyncRequest { server_id: ServerId(String::new()), have_version: 0 } });
        }
        cmds
    }

    /// Servers we run whose invite link expired since we last looked:
    /// reconcile them, to turn the link off.
    pub fn invite_expiries(&mut self) -> Vec<Command> {
        let now = self.wall();
        let since = std::mem::replace(&mut self.invites_checked, now);
        self.servers
            .values()
            .filter(|s| s.manifest.invite_limits.expires_at.is_some_and(|t| t > since && t <= now) && !s.manifest.invites.is_off())
            .map(|s| s.manifest.server_id.clone())
            .filter(|sid| self.can_manage_signal(sid))
            .map(|server| Command::Reconcile { server })
            .collect()
    }

    fn put_buttons(&mut self, target: MessageRef, buttons: Vec<crate::control::Button>) {
        if buttons.is_empty() {
            self.buttons.remove(&target);
        } else {
            if self.buttons.len() >= 2000 {
                // Forget the oldest.
                if let Some(old) = self.buttons.keys().min_by_key(|r| r.sent_at).cloned() {
                    self.buttons.remove(&old);
                }
            }
            self.buttons.insert(target, buttons);
        }
        self.state_dirty = true;
    }

    /// Put buttons under our own message (we must answer a server command
    /// as a bot); empty takes them away.
    // Not translated: whoever wrote the bot reads these.
    pub fn set_buttons(&mut self, target: MessageRef, buttons: Vec<crate::control::Button>) -> Result<(Vec<Change>, Vec<Command>), String> {
        let Some(m) = self.server_of_group(&target.group) else { return Err("not a server channel".into()) };
        if target.author != self.me || !m.commands.iter().any(|c| c.bot == self.me) {
            return Err("only a bot puts buttons under its own messages".into());
        }
        if !crate::control::valid_buttons(&buttons) {
            return Err("at most ten buttons, each with its own id and a short label".into());
        }
        let control = m.control_group.id;
        let g = target.group;
        self.put_buttons(target.clone(), buttons.clone());
        Ok((vec![Change::Messages { group: g }], vec![Command::SendControl { group: control, event: ControlEvent::Buttons { target, buttons } }]))
    }

    /// Open a form for `to`, about channel `g`: our bot must answer a
    /// command in that server. Returns the form's id.
    // Not translated: whoever wrote the bot reads these.
    pub fn open_modal(&mut self, to: &Aci, g: GroupId, title: &str, fields: Vec<crate::modal::ModalField>) -> Result<(String, Command), String> {
        let Some((s, Some(_))) = self.locate(&g) else { return Err("not a server channel".into()) };
        let m = &s.manifest;
        if !m.commands.iter().any(|c| c.bot == self.me) || !m.is_member(to) {
            return Err("only a bot opens forms, for a member".into());
        }
        if !crate::modal::valid_form(title, &fields) {
            return Err("a form needs a title and one to five boxes, each with its own id and a label".into());
        }
        let control = m.control_group.id;
        let (secret, key) = crate::modal::new_key()?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let now = self.wall();
        self.modals_open.retain(|_, (_, _, _, at)| now < *at + crate::modal::LIFETIME_MS);
        if self.modals_open.len() >= 1000 {
            return Err("too many forms open".into());
        }
        self.modals_open.insert(id.clone(), (secret, to.clone(), g, now));
        let ev = ControlEvent::Modal { id: id.clone(), to: to.clone(), group: g, title: title.trim().to_string(), fields, key };
        Ok((id, Command::SendControl { group: control, event: ev }))
    }

    /// Forms waiting for us.
    pub fn modals(&self) -> Vec<crate::views::ModalView> {
        let now = self.wall();
        self.modals_for_me.iter().filter(|(_, _, at)| now < at + crate::modal::LIFETIME_MS).map(|(v, _, _)| v.clone()).collect()
    }

    /// Answer a form (or, with `None`, put it away).
    pub fn submit_modal(&mut self, id: &str, values: Option<BTreeMap<String, String>>) -> Result<Option<Command>, String> {
        let pos = self.modals_for_me.iter().position(|(v, _, _)| v.id == id).ok_or_else(|| tr!("no such form", in "why a form of a bot's couldn't be sent"))?;
        let Some(values) = values else {
            self.modals_for_me.remove(pos);
            return Ok(None);
        };
        let (view, key, _) = &self.modals_for_me[pos];
        let values: BTreeMap<String, String> = values.into_iter().map(|(k, v)| (k, v.trim().to_string())).filter(|(_, v)| !v.is_empty()).collect();
        crate::modal::valid_answers(&view.fields, &values)?;
        let g = GroupId::from_base64(&view.group).map_err(|e| e.to_string())?;
        let control = self.server_of_group(&g).map(|m| m.control_group.id).ok_or_else(|| tr!("no longer in that server", in "why a form of a bot's couldn't be sent"))?;
        let (mine, data) = crate::modal::seal(key, id, &values)?;
        use base64::Engine as _;
        let ev = ControlEvent::ModalSubmit { id: id.to_string(), key: mine, data: base64::engine::general_purpose::STANDARD.encode(data) };
        self.modals_for_me.remove(pos);
        Ok(Some(Command::SendControl { group: control, event: ev }))
    }

    /// Press a button under a bot's message, or pick from a select menu
    /// there (`values`: the choices' values).
    pub fn press_button(&self, target: &MessageRef, id: &str, values: Vec<String>) -> Result<Command, String> {
        // Not translated: bots' buttons are nowhere else.
        let Some(m) = self.server_of_group(&target.group) else { return Err("not a server channel".into()) };
        let Some(b) = self.buttons.get(target).and_then(|b| b.iter().find(|x| x.id == id)) else {
            return Err(tr!("no such button", in "why pressing a button under a bot's message did nothing").into());
        };
        if !b.accepts(&values) {
            if b.is_select() {
                return Err(tr_n!(most = b.max_picks(), "pick {least} to {most} of the choices", in "a bot's menu takes that many", least = b.min));
            }
            // Not translated: the apps send none.
            return Err("a button has no choices".into());
        }
        Ok(Command::SendControl { group: m.control_group.id, event: ControlEvent::ButtonPress { target: target.clone(), id: id.to_string(), values } })
    }

    /// Why AutoMod's spam rule would flag this message in `g` from
    /// `author`, if the server has it on and they aren't exempt.
    pub fn spam_reason(&self, g: GroupId, author: &Aci, at: u64, body: &str) -> Option<crate::automod::Spam> {
        let (s, Some(_)) = self.locate(&g)? else { return None };
        let m = &s.manifest;
        if !m.automod.spam || m.automod_exempt(author) {
            return None;
        }
        let joined = m.members.get(author).map_or(0, |x| x.joined_at);
        self.spam.check(&m.server_id, author, g, at, body, joined)
    }

    /// Check a message against the spam rule, then remember it.
    fn note_for_spam(&mut self, g: GroupId, author: &Aci, at: u64, body: &str) -> Option<String> {
        let why = self.spam_reason(g, author, at, body).map(|s| s.to_string());
        let sid = match self.locate(&g) {
            Some((s, Some(_))) if s.manifest.automod.spam => s.manifest.server_id.clone(),
            _ => return why,
        };
        self.spam.note(&sid, author, g, at, body);
        why
    }

    /// Members, channels and roles by what was typed for an option: an id,
    /// or a name (a member's only if no one else has it).
    fn with_lookup<R>(&self, m: &Manifest, f: impl FnOnce(&crate::options::Lookup) -> R) -> R {
        let user = |t: &str| -> Option<(String, String)> {
            if rich::is_aci(t) {
                let a = Aci(t.to_string());
                return m.is_member(&a).then(|| (t.to_string(), self.display_name(&a, Some(m))));
            }
            let mut found = m.members.keys().filter(|a| self.display_name(a, Some(m)).eq_ignore_ascii_case(t));
            match (found.next(), found.next()) {
                (Some(a), None) => Some((a.0.clone(), self.display_name(a, Some(m)))),
                _ => None,
            }
        };
        let channel = |t: &str| m.channels.iter().find(|c| c.name.eq_ignore_ascii_case(t) || c.id.to_string() == t).map(|c| (c.id.to_string(), format!("#{}", c.name)));
        let role = |t: &str| m.roles.iter().find(|r| r.name.eq_ignore_ascii_case(t) || r.id.to_string() == t).map(|r| (r.id.to_string(), r.name.clone()));
        f(&crate::options::Lookup { user: &user, channel: &channel, role: &role })
    }

    /// A used command's options, for our bot. What's wrong with them, a bot
    /// sends back to whoever used it: in English.
    pub(crate) fn parse_options(&self, m: &Manifest, opts: &[crate::options::CommandOption], args: &str) -> Result<crate::options::Parsed, String> {
        self.with_lookup(m, |l| crate::lang::english(|| crate::options::parse(opts, args, l)))
    }

    pub fn options_hint(&self, m: &Manifest, opts: &[crate::options::CommandOption], args: &str) -> crate::options::OptionsHint {
        self.with_lookup(m, |l| crate::options::hint(opts, args, l))
    }

    /// A bot's answer shown in `channel` to us alone, not kept.
    fn add_ephemeral(&mut self, channel: GroupId, author: &Aci, sent_at: u64, text: String) -> Change {
        let msg = StoredMessage {
            author: author.clone(),
            sent_at,
            received_at: self.now(),
            body: text,
            quote: None,
            sticker: None,
            attachments: vec![],
            edited: false,
            deleted: false,
            expires_in: None,
            expire_start: None,
            view_once: false,
            once: None,
            ranges: vec![],
            poll: None,
            previews: vec![],
            imported: None,
            call: None,
            special: None,
            viewed_by: vec![],
            server_guid: None,
            was_in_card: false,
        };
        self.ephemeral.retain(|(g, m)| !(*g == channel && &m.author == author && m.sent_at == sent_at));
        self.ephemeral.push((channel, msg));
        if self.ephemeral.len() > 50 {
            self.ephemeral.remove(0);
        }
        Change::Messages { group: channel }
    }

    /// Remember our use of an installed app (sent to it 1:1 at `sent_at`),
    /// to post its answer in `target`. An answer that came first is
    /// handled now.
    pub fn note_app_use(&mut self, app: Aci, sent_at: u64, target: GroupId, used: String) -> (Vec<Change>, Vec<Command>) {
        let now = crate::now_ms();
        self.app_uses.retain(|u| now.saturating_sub(u.4) < 10 * 60_000);
        self.app_uses.push((app.clone(), sent_at, target, used, now));
        if self.app_uses.len() > 50 {
            self.app_uses.remove(0);
        }
        match self.early_answers.iter().position(|a| a.0 == app && a.1 == sent_at) {
            Some(i) => {
                let (_, quoted, at, body, _) = self.early_answers.remove(i);
                self.app_answer(&app, quoted, at, &body).unwrap_or_default()
            }
            None => Default::default(),
        }
    }

    /// `app`'s answer (sent at `sent_at`) to our use of it at `quoted`.
    fn app_answer(&mut self, app: &Aci, quoted: u64, sent_at: u64, body: &str) -> Option<(Vec<Change>, Vec<Command>)> {
        let i = self.app_uses.iter().position(|u| &u.0 == app && u.1 == quoted)?;
        let (_, _, target, used, _) = self.app_uses.remove(i);
        Some(match body.strip_prefix(crate::EPHEMERAL_HEAD) {
            Some(text) => (vec![self.add_ephemeral(target, app, sent_at, text.trim_start().to_string())], vec![]),
            None => {
                let name = self.display_name(app, None);
                (vec![], vec![Command::PostAppAnswer { target, text: crate::app_invite::app_answer_text(&name, &used, body) }])
            }
        })
    }

    /// A use of one of our 1:1 commands (we're a bot that works anywhere).
    fn dm_interaction(&self, g: GroupId, author: &Aci, sent_at: u64, body: &str, ranges: &[rich::BodyRange]) -> Option<crate::views::Interaction> {
        if dm_peer(&g).as_ref() != Some(author) {
            return None;
        }
        let rest = body.strip_prefix('/')?;
        let (name, _) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let cmd = self.dm_commands.iter().find(|c| c.name == name && c.kind == crate::manifest::CommandKind::Chat)?;
        let name_of = |a: &Aci| self.display_name(a, None);
        let text = rich::plain(body, ranges, &name_of);
        let args = text.strip_prefix('/').and_then(|t| t.strip_prefix(name)).unwrap_or("").trim().to_string();
        let (options, invalid) = if cmd.options.is_empty() {
            (Default::default(), String::new())
        } else {
            let src = rich::markdown(body, ranges);
            let after = src.strip_prefix('/').and_then(|t| t.strip_prefix(name)).unwrap_or("");
            match crate::lang::english(|| crate::options::parse(&cmd.options, after, &crate::options::Lookup::none())) {
                Ok(p) => (p, String::new()),
                Err(e) => (Default::default(), e),
            }
        };
        Some(crate::views::Interaction {
            private: true,
            options: options.values,
            option_labels: options.labels,
            invalid,
            group: g.to_base64(),
            command: cmd.name.clone(),
            kind: cmd.kind.as_str().to_string(),
            args,
            author: author.0.clone(),
            author_name: self.display_name(author, None),
            sent_at,
            ..Default::default()
        })
    }

    /// `/name args` in a server channel, for a command our bot answers
    /// (or in a 1:1 with us, for one we answer anywhere).
    fn interaction(&self, g: GroupId, author: &Aci, sent_at: u64, body: &str, ranges: &[rich::BodyRange], quote: Option<&Quote>) -> Option<crate::views::Interaction> {
        if self.locate(&g).is_none() {
            return self.dm_interaction(g, author, sent_at, body, ranges);
        }
        let rest = body.strip_prefix('/')?;
        let (name, _) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let (s, Some(ch)) = self.locate(&g)? else { return None };
        let m = &s.manifest;
        let cmd = m.commands.iter().find(|c| c.name == name && c.bot == self.me)?;
        if !m.is_member(author) || !m.may_use(cmd, author, &ch.id) {
            return None;
        }
        // The arguments with @mentions as names.
        let name_of = |a: &Aci| self.display_name(a, Some(m));
        let text = rich::plain(body, ranges, &name_of);
        let args = text.strip_prefix('/').and_then(|t| t.strip_prefix(name)).unwrap_or("").trim().to_string();
        // What it was used on: the message it replies to, the first member
        // it mentions.
        let target = quote.filter(|q| q.sent_at != 0).map(|q| {
            let r = MessageRef { group: g, author: q.author.clone(), sent_at: q.sent_at };
            let (body, ranges) = self.lookup(&r).filter(|t| !t.deleted).map_or_else(|| (q.text.clone(), q.ranges.clone()), |t| self.passed(&g, &t));
            let text = rich::plain(&body, &ranges, &name_of);
            (q.author.clone(), q.sent_at, text)
        });
        let user = ranges.iter().find_map(|r| match &r.kind {
            rich::RangeKind::Mention { aci } => Some(aci.clone()),
            _ => None,
        });
        // Typed options, read from the message as written (mentions as
        // <@aci>).
        let (options, invalid) = if cmd.options.is_empty() {
            (Default::default(), String::new())
        } else {
            let src = rich::markdown(body, ranges);
            let after = src.strip_prefix('/').and_then(|t| t.strip_prefix(name)).unwrap_or("");
            match self.parse_options(m, &cmd.options, after) {
                Ok(p) => (p, String::new()),
                Err(e) => (Default::default(), e),
            }
        };
        Some(crate::views::Interaction {
            options: options.values,
            option_labels: options.labels,
            invalid,
            server: m.server_id.0.clone(),
            server_name: m.name.clone(),
            group: g.to_base64(),
            channel: ch.name.clone(),
            command: cmd.name.clone(),
            kind: cmd.kind.as_str().to_string(),
            args,
            target_author: target.as_ref().map(|t| t.0 .0.clone()).unwrap_or_default(),
            target_author_name: target.as_ref().map(|t| self.display_name(&t.0, Some(m))).unwrap_or_default(),
            target_sent_at: target.as_ref().map(|t| t.1).unwrap_or(0),
            target_text: target.map(|t| t.2).unwrap_or_default(),
            target_user_name: user.as_ref().map(|u| self.display_name(u, Some(m))).unwrap_or_default(),
            target_user: user.map(|u| u.0).unwrap_or_default(),
            author: author.0.clone(),
            author_name: self.display_name(author, Some(m)),
            sent_at,
            ..Default::default()
        })
    }

    /// Host webhooks at `base_url`: say so in every server we're in.
    pub fn host_webhooks(&mut self, base_url: &str) -> Vec<Command> {
        let url = base_url.trim().trim_end_matches('/').to_string();
        self.webhook_base = Some(url.clone());
        self.servers
            .values()
            .filter(|s| s.manifest.is_member(&self.me) && self.groups.get(&s.manifest.control_group.id).is_some_and(|i| i.members.contains(&self.me)))
            .map(|s| Command::SendControl {
                group: s.manifest.control_group.id,
                event: ControlEvent::WebhookHost { server_id: s.manifest.server_id.clone(), base_url: url.clone() },
            })
            .collect()
    }

    /// Every server's current manifest.
    pub fn servers_list(&self) -> impl Iterator<Item = &Manifest> {
        self.servers.values().map(|s| &s.manifest)
    }

    /// Who hosts webhooks for a server, and where.
    pub fn webhook_hosts(&self, server: &ServerId) -> BTreeMap<Aci, String> {
        let Some(m) = self.manifest(server) else { return BTreeMap::new() };
        let mut out: BTreeMap<Aci, String> =
            self.webhook_hosts.get(server).map(|h| h.iter().filter(|(a, _)| m.is_member(a)).map(|(a, u)| (a.clone(), u.clone())).collect()).unwrap_or_default();
        // Our own announcement doesn't come back to us.
        if let Some(base) = self.webhook_base.clone().filter(|_| m.is_member(&self.me)) {
            out.insert(self.me.clone(), base);
        }
        out
    }

    /// A webhook post's name, if this message is one: from a host of a
    /// webhook into this channel.
    fn webhook_of(&self, m: &Manifest, g: &GroupId, msg: &StoredMessage) -> Option<String> {
        Self::webhook_name(m, g, &msg.author, &msg.body)
    }

    fn bridge_of<'a>(m: &'a Manifest, host: &Aci) -> Option<&'a Bridge> {
        m.bridges.iter().find(|b| &b.host == host)
    }

    /// The name a body from `author` was posted as through a webhook or a
    /// bridge: a post's, or a quote's of one.
    fn webhook_name(m: &Manifest, g: &GroupId, author: &Aci, body: &str) -> Option<String> {
        let rest = body.strip_prefix("🪝 ")?;
        let ch = m.channel_by_group(g)?;
        let (head, _) = rest.split_once('\n').unwrap_or((rest, ""));
        let bridged = Self::bridge_of(m, author).is_some();
        (bridged || m.webhooks.iter().any(|w| w.channel == ch.id && &w.host == author)).then(|| head.to_string())
    }

    /// Connected to Signal, as far as the backend has said.
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// What always notifies comes without a sound (Do Not Disturb, or a
    /// notification profile is on).
    pub fn hushed(&self) -> bool {
        self.my_presence.do_not_disturb() || self.active_profile().is_some()
    }

    pub fn set_made_up(&mut self, made_up: bool) {
        self.made_up = made_up;
    }

    pub fn set_device(&mut self, id: String) {
        self.device = Some(id);
    }

    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// Whether a copy of a followed post is already in `target` from us (one
    /// of our other devices passed it on): same header, text and
    /// attachment sizes, sent after the post.
    pub fn passed_on(&mut self, target: &GroupId, header: &str, body: &str, attachments: &[u64], after: u64) -> bool {
        let head = header.strip_prefix("📢 ").unwrap_or(header);
        self.prepare_view(target, 100, None);
        let me = self.me.0.clone();
        self.messages_view(target, 100, None).iter().any(|m| {
            m.author == me
                && m.sent_at >= after
                && m.crosspost.as_deref() == Some(head)
                && m.body == body
                && m.attachments.iter().map(|a| a.size).collect::<Vec<_>>() == attachments
        })
    }

    /// The header our relays start a passed-on post with.
    pub fn crosspost_header(source: &str, author: &str) -> String {
        format!("📢 {source} · {author}")
    }

    /// A passed-on post's text, under its header.
    pub fn crosspost_text(header: &str, (text, ranges): &Styled) -> Styled {
        match text.is_empty() {
            true => (header.into(), vec![]),
            false => crate::discord::headed(header, text, ranges.clone()),
        }
    }

    /// A new post in an announcement channel that we pass on into other
    /// servers' channels. Not passed-on posts themselves (no loops).
    fn crossposts(&self, g: GroupId, author: &Aci, sent_at: u64, (body, ranges): (&str, &[rich::BodyRange]), atts: &[Attachment]) -> Vec<Command> {
        if body.starts_with("📢 ") || (body.trim().is_empty() && atts.is_empty()) {
            return vec![];
        }
        // Only an announcement channel's posts (by those who may post there).
        let Some((src, Some(ch))) = self.locate(&g) else { return vec![] };
        if ch.kind != ChannelKind::Announcement || !self.groups.get(&g).is_some_and(|i| i.admins.contains(author)) {
            return vec![];
        }
        let name = self.display_name(author, Some(&src.manifest));
        let mut out = vec![];
        for s in self.servers.values() {
            // (One stamped in the follow's own millisecond came after it.)
            for f in s.manifest.channel_follows.iter().filter(|f| f.source_group == g && f.by == self.me && sent_at >= f.since) {
                let Some(t) = s.manifest.channel(&f.target) else { continue };
                if !self.groups.get(&t.group.id).is_some_and(|i| i.members.contains(&self.me)) {
                    continue;
                }
                out.push(Command::Crosspost {
                    target: t.group.id,
                    header: Self::crosspost_header(&f.source, &name),
                    body: self.passed_on_text(&g, author, body, ranges),
                    attachments: atts.iter().take(4).cloned().collect(),
                    wait: self.follow_wait(f),
                    source: MessageRef { group: g, author: author.clone(), sent_at },
                });
            }
        }
        out
    }

    /// How long this device waits before passing a followed post on (or a
    /// change to one): the follow's own device goes first.
    fn follow_wait(&self, f: &crate::manifest::ChannelFollow) -> CrosspostWait {
        match (&f.device, &self.device) {
            (Some(d), Some(me)) if d == me => CrosspostWait::Own,
            (Some(_), _) => CrosspostWait::Backup,
            (None, _) => CrosspostWait::Jitter,
        }
    }

    /// Our copies of a followed post `src` (in announcement channel `g`),
    /// one per follow of ours that passed it on: the target, the copy's
    /// time, its header line and how long to wait. Found as `passed_on`
    /// finds them: from us, after the post, same source, text and files.
    fn crosspost_copies(&mut self, g: GroupId, src: &StoredMessage) -> Vec<(GroupId, u64, String, CrosspostWait)> {
        if src.deleted || src.body.starts_with("📢 ") {
            return vec![];
        }
        if !matches!(self.locate(&g), Some((_, Some(ch))) if ch.kind == ChannelKind::Announcement) {
            return vec![];
        }
        let follows: Vec<(GroupId, String, CrosspostWait)> = self
            .servers
            .values()
            .flat_map(|s| {
                let m = &s.manifest;
                m.channel_follows
                    .iter()
                    .filter(|f| f.source_group == g && f.by == self.me)
                    .filter_map(|f| m.channel(&f.target).map(|t| (t.group.id, f.source.clone(), self.follow_wait(f))))
            })
            .collect();
        let sizes: Vec<u64> = src.attachments.iter().take(4).map(|a| a.size).collect();
        let me = self.me.0.clone();
        let (body, _) = self.passed_on_text(&g, &src.author, &src.body, &src.ranges);
        let mut out = vec![];
        for (target, source, wait) in follows {
            self.prepare_view(&target, 100, None);
            let prefix = format!("{source} · ");
            let copy = self
                .messages_view(&target, 100, None)
                .into_iter()
                .filter(|m| {
                    m.author == me
                        && !m.deleted
                        && m.sent_at >= src.sent_at
                        && m.crosspost.as_deref().is_some_and(|h| h.starts_with(&prefix))
                        && m.body == body
                        && m.attachments.iter().map(|a| a.size).collect::<Vec<_>>() == sizes
                })
                .min_by_key(|m| m.sent_at);
            if let Some(c) = copy {
                out.push((target, c.sent_at, format!("📢 {}", c.crosspost.unwrap_or_default()), wait));
            }
        }
        out
    }

    fn crosspost_deletes(&self, copies: Vec<(GroupId, u64, String, CrosspostWait)>) -> Vec<Command> {
        let at = self.wall();
        copies
            .into_iter()
            .map(|(target, copy_sent_at, header, wait)| Command::CrosspostChange { target, copy_sent_at, header, edit: None, wait, at })
            .collect()
    }

    /// Where a channel's posts could be followed into: channels of our
    /// other servers that we manage and can post in.
    pub fn follow_targets(&self, source: &GroupId) -> Vec<(ServerId, ChannelId, String)> {
        let Some((src, Some(ch))) = self.locate(source) else { return vec![] };
        if ch.kind != ChannelKind::Announcement {
            return vec![];
        }
        let mut out = vec![];
        for s in self.servers.values().filter(|s| s.manifest.server_id != src.manifest.server_id) {
            let m = &s.manifest;
            if !m.permissions_of(&self.me).contains(Permissions::MANAGE_CHANNELS) {
                continue;
            }
            for c in m.channels.iter().filter(|c| !c.forum && !c.media) {
                let posts = m.permissions_in(&self.me, c).contains(Permissions::SEND_MESSAGES)
                    && (c.kind != ChannelKind::Announcement || self.groups.get(&c.group.id).is_some_and(|i| i.admins.contains(&self.me)));
                let followed = m.channel_follows.iter().any(|f| f.source_group == *source && f.target == c.id);
                if posts && !followed && self.groups.get(&c.group.id).is_some_and(|i| i.members.contains(&self.me)) {
                    out.push((m.server_id.clone(), c.id.clone(), format!("{} #{}", m.name, c.name)));
                }
            }
        }
        out
    }

    /// A passed-on post's header (`source · author`), if this message is
    /// one: from the follow's relayer, into its channel.
    fn crosspost_of(&self, m: &Manifest, g: &GroupId, msg: &StoredMessage) -> Option<String> {
        let rest = msg.body.strip_prefix("📢 ")?;
        let ch = m.channel_by_group(g)?;
        let (head, _) = rest.split_once('\n').unwrap_or((rest, ""));
        m.channel_follows
            .iter()
            .any(|f| f.target == ch.id && f.by == msg.author && head.starts_with(&format!("{} · ", f.source)))
            .then(|| head.to_string())
    }

    /// A server's onboarding, with our answers.
    pub fn onboarding_view(&self, server: &ServerId) -> crate::views::OnboardingView {
        use crate::views::{OnboardingOptionView, OnboardingQuestionView, OnboardingView};
        let Some(m) = self.manifest(server) else { return OnboardingView::default() };
        let me = m.members.get(&self.me);
        let mine = me.map(|x| x.answers.clone()).unwrap_or_default();
        OnboardingView {
            done: me.is_some_and(|x| x.onboarded),
            required: m.onboarding.iter().any(|q| q.required),
            questions: m
                .onboarding
                .iter()
                .map(|q| OnboardingQuestionView {
                    id: q.id.clone(),
                    title: q.title.clone(),
                    multiple: q.multiple,
                    required: q.required,
                    options: q
                        .options
                        .iter()
                        .map(|o| OnboardingOptionView {
                            id: o.id.clone(),
                            label: o.label.clone(),
                            description: o.description.clone(),
                            emoji: o.emoji.clone(),
                            selected: mine.get(&q.id).is_some_and(|s| s.contains(&o.id)),
                            roles: o.roles.iter().filter_map(|r| m.role(r)).map(|r| r.name.clone()).collect(),
                            channels: o.channels.iter().filter_map(|c| m.channel(c)).map(|c| c.name.clone()).collect(),
                            role_ids: o.roles.iter().map(|r| r.0.clone()).collect(),
                            channel_ids: o.channels.iter().map(|c| c.0.clone()).collect(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    pub fn confirm_age(&mut self) -> Vec<Change> {
        self.adult = true;
        self.state_dirty = true;
        let mut ch: Vec<Change> = self.servers.keys().map(|s| Change::Channels { server: s.0.clone() }).collect();
        ch.extend(self.servers.values().flat_map(|s| s.manifest.channels.iter().filter(|c| c.age_restricted).map(|c| Change::Messages { group: c.group.id })));
        ch
    }

    pub fn is_forum(&self, g: &GroupId) -> bool {
        self.locate(g).and_then(|(_, c)| c).is_some_and(|c| c.forum || c.media)
    }

    pub fn has_threads(&self, g: &GroupId) -> bool {
        self.server_of_group(g).is_some_and(|m| !self.thread_roots(m, g).is_empty())
    }

    /// Load history back to `since` (ms), so a thread from then is whole.
    pub fn prepare_since(&mut self, g: &GroupId, since: u64) {
        self.ensure_loaded(g);
        loop {
            let (len, first) = {
                let l = self.messages.entry(*g).or_default();
                (l.len(), l.first().map(|m| m.sent_at))
            };
            if first.is_some_and(|f| f <= since) || self.complete.contains(g) || self.store.is_none() {
                break;
            }
            self.prepare_view(g, len + 200, None);
            if self.messages.get(g).map(|l| l.len()).unwrap_or(0) == len {
                break;
            }
        }
    }

    fn poll_view(&self, p: &Poll, manifest: Option<&Manifest>) -> PollView {
        let voted = |i: usize| p.votes.iter().filter(move |v| v.options.contains(&(i as u32)));
        let voters = p.votes.iter().filter(|v| !v.options.is_empty()).count() as u32;
        let mine: Vec<bool> = (0..p.options.len()).map(|i| voted(i).any(|v| v.voter == self.me)).collect();
        PollView {
            question: p.question.clone(),
            allow_multiple: p.allow_multiple,
            ended: p.ended,
            voters,
            words: crate::poll_words::words(p.allow_multiple, p.ended, voters),
            options: p
                .options
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    let names: Vec<String> = voted(i).map(|v| self.display_name(&v.voter, manifest)).collect();
                    PollOptionView {
                        text: text.clone(),
                        votes: voted(i).count() as u32,
                        percent: crate::views::poll_percent(voted(i).count() as u32, voters),
                        me: mine[i],
                        tip: crate::poll_words::option_tip(&names),
                        voters: names,
                        people: voted(i).map(|v| self.person_ref(&v.voter, manifest)).collect(),
                        vote: crate::poll_words::next_vote(&mine, p.allow_multiple, i),
                    }
                })
                .collect(),
        }
    }

    pub fn typing_view(&self, group: &GroupId) -> Vec<String> {
        let now = now_ms();
        let manifest = self.server_of_group(group);
        self.typing
            .get(group)
            .map(|t| {
                t.iter()
                    .filter(|(a, at)| *a != &self.me && now.saturating_sub(**at) < 15_000)
                    .map(|(a, _)| self.display_name(a, manifest))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn emoji_view(&self, server: &str) -> Vec<Segment> {
        self.servers
            .get(&ServerId(server.to_string()))
            .map(|s| s.manifest.own_emoji().map(emoji::custom_segment).collect())
            .unwrap_or_default()
    }

    /// Our answer to `asker`'s "join", if we host any server's vanity name:
    /// each such server's invite link, or why not. At most one answer per
    /// person a minute, and 30 a minute in all.
    fn vanity_answer(&mut self, asker: &Aci) -> Option<String> {
        let now = self.wall();
        let hosted: Vec<&Manifest> =
            self.servers.values().map(|s| &s.manifest).filter(|m| m.vanity.as_ref().is_some_and(|v| v.host == self.me) && m.is_member(&self.me)).collect();
        if hosted.is_empty() {
            return None;
        }
        if self.vanity_asks.get(asker).is_some_and(|t| now < t + 60_000) {
            return None;
        }
        while self.vanity_recent.front().is_some_and(|t| now >= t + 60_000) {
            self.vanity_recent.pop_front();
        }
        if self.vanity_recent.len() >= 30 {
            return None;
        }
        // Not translated: whoever asked reads it, often on Signal's app.
        let lines: Vec<String> = hosted
            .iter()
            .map(|m| {
                let link = self.groups.get(&m.control_group.id).and_then(|g| g.invite_link.as_ref());
                match link {
                    Some(l) if m.invite_live(now) && !m.bans.contains(asker) => {
                        // Signal's link always asks; in open mode our apps
                        // let people in on sight.
                        let ask = if m.invites == InviteMode::Approval { " (someone lets you in)" } else { "" };
                        format!("Join {} on Signal{ask}: {}", m.name, l.url)
                    }
                    _ => format!("{} isn't taking new members just now.", m.name),
                }
            })
            .collect();
        if self.vanity_asks.len() >= 10_000 {
            self.vanity_asks.retain(|_, t| now < *t + 60_000);
        }
        self.vanity_asks.insert(asker.clone(), now);
        self.vanity_recent.push_back(now);
        Some(lines.join("\n"))
    }

    /// The server's invite link (its control group's), whoever we are.
    pub fn invite_url(&self, server: &ServerId) -> Option<String> {
        let m = self.manifest(server)?;
        self.groups.get(&m.control_group.id)?.invite_link.as_ref().map(|l| l.url.clone())
    }

    /// Our servers' directory channels' groups, with their server's name.
    pub fn directory_groups(&self) -> Vec<(GroupId, String, String)> {
        self.servers
            .values()
            .map(|s| &s.manifest)
            .filter(|m| m.is_member(&self.me))
            .flat_map(|m| m.directories.iter().filter_map(|c| m.channel(c)).map(|c| (c.group.id, m.name.clone(), c.name.clone())))
            .collect()
    }

    /// A message by reference: in memory, waiting to be written, or on
    /// disk.
    pub fn message_copy(&self, r: &MessageRef) -> Option<StoredMessage> {
        if self.removed.contains(r) {
            return None;
        }
        let waiting = || self.pending.get(&r.group)?.iter().find(|m| m.author == r.author && m.sent_at == r.sent_at).cloned();
        self.find_message(r).cloned().or_else(waiting).or_else(|| self.store.as_ref()?.get(r))
    }

    pub fn find_message(&self, r: &MessageRef) -> Option<&StoredMessage> {
        self.held_message(r)
            .or_else(|| self.messages.get(&r.group)?.iter().find(|m| m.author == r.author && m.sent_at == r.sent_at))
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;

    /// Chats saved before message requests existed stay accepted; new ones
    /// from strangers are requests.
    #[test]
    fn old_chats_are_not_requests() {
        let (me, old, new) = (Aci("me".into()), Aci("00000000-0000-4000-8000-000000000001".into()), Aci("00000000-0000-4000-8000-000000000002".into()));
        let mut e = Engine::new(me.clone());
        e.ensure_dm(&dm_group(&old).unwrap());
        let mut snap = e.snapshot();
        snap.requests = false;
        let mut e = Engine::new(me);
        e.restore(snap);
        assert!(!e.is_request(&dm_group(&old).unwrap()));
        e.ensure_dm(&dm_group(&new).unwrap());
        assert!(e.is_request(&dm_group(&new).unwrap()));
        // And once saved again, that's settled.
        let mut again = Engine::new(Aci("me".into()));
        again.restore(e.snapshot());
        assert!(again.is_request(&dm_group(&new).unwrap()));
    }

    /// In a server's control group without its server (the ask when we
    /// joined went unanswered): keep asking, backing off, and again at once
    /// after a restart.
    #[test]
    fn unknown_server_is_asked_for_again() {
        let me = Aci("00000000-0000-4000-8000-00000000000a".into());
        let control = GroupId([7; 32]);
        let info = GroupInfo {
            group: GroupRef { id: control, master_key: None },
            title: "Night Owls".into(),
            description: format!("{} do not leave", crate::planner::CONTROL_MARKER),
            members: [me.clone()].into(),
            admins: BTreeSet::new(),
            announcement_only: false,
            pending: BTreeSet::new(),
            requesting: BTreeSet::new(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        };
        let asks = |cmds: &[Command]| cmds.iter().filter(|c| matches!(c, Command::SendControl { group, event: ControlEvent::SyncRequest { .. } } if *group == control)).count();
        let mut e = Engine::new(me.clone());
        let (_, cmds) = e.handle(BackendEvent::GroupUpdated { info: info.clone() });
        assert_eq!(asks(&cmds), 1, "asks on joining");
        assert_eq!(asks(&e.ask_unknown_servers()), 0, "not again straight away");
        // A minute on: again. Then it waits twice as long.
        let then = e.wall() - 61_000;
        e.asked_unknown.insert(control, (then, 1));
        assert_eq!(asks(&e.ask_unknown_servers()), 1);
        let then = e.wall() - 61_000;
        e.asked_unknown.insert(control, (then, 2));
        assert_eq!(asks(&e.ask_unknown_servers()), 0, "two minutes apart now");
        // Restarted: the group is known (so joining won't ask), and it asks
        // on the first look.
        let mut e2 = Engine::new(me);
        e2.restore(e.snapshot());
        let (_, cmds) = e2.handle(BackendEvent::GroupUpdated { info });
        assert_eq!(asks(&cmds), 0);
        assert_eq!(asks(&e2.ask_unknown_servers()), 1);
        // Not in a group that isn't a control group, or once the server's here.
        let mut other = e2.groups[&control].clone();
        other.group.id = GroupId([8; 32]);
        other.description = "just friends".into();
        e2.handle(BackendEvent::GroupUpdated { info: other });
        e2.asked_unknown.clear();
        assert_eq!(e2.ask_unknown_servers().len(), 1);
    }

    /// A server we took in while we had our own ACI wrong (signal-cli gave
    /// us our PNI): we never saw ourselves in it, so never said hello, and
    /// never kept its groups. Started again as ourselves, its control group
    /// comes in as new to us: we say hello and ask what's newer.
    #[test]
    fn a_known_server_we_find_ourselves_in_gets_our_hello() {
        let (aci, pni, owner) = (
            Aci("00000000-0000-4000-8000-0000000000a1".into()),
            Aci("00000000-0000-4000-8000-0000000000f1".into()),
            Aci("00000000-0000-4000-8000-0000000000b1".into()),
        );
        let control = GroupId([9; 32]);
        let mut m = Manifest::new("Spire Guild", owner.clone(), GroupRef { id: control, master_key: None });
        m.members.insert(aci.clone(), crate::manifest::Member { sync: true, ..Default::default() });
        let sid = m.server_id.clone();
        let mut wrong = Engine::new(pni);
        let (_, cmds) = wrong.handle_control(control, &owner, ControlEvent::Manifest { manifest: m.clone() }, &[]);
        assert!(wrong.servers.contains_key(&sid), "taken in on its owner's word");
        assert!(!cmds.iter().any(|c| matches!(c, Command::SendControl { event: ControlEvent::Hello { .. }, .. })));
        let mut e = Engine::new(aci.clone());
        e.restore(wrong.snapshot());
        // From JSON, so fields GroupInfo gains later take their defaults.
        let info: GroupInfo = serde_json::from_value(serde_json::json!({
            "group": {"id": control},
            "title": "Spire Guild sync",
            "description": crate::planner::control_description(&m),
            "members": [aci, owner],
            "admins": [owner],
        }))
        .unwrap();
        let (_, cmds) = e.handle(BackendEvent::GroupUpdated { info });
        let said = |f: fn(&ControlEvent) -> bool| cmds.iter().any(|c| matches!(c, Command::SendControl { group, event } if *group == control && f(event)));
        assert!(said(|ev| matches!(ev, ControlEvent::Hello { .. })), "{cmds:?}");
        assert!(said(|ev| matches!(ev, ControlEvent::SyncRequest { have_version: 1, .. })), "{cmds:?}");
        // Noted: a later start doesn't say it again.
        assert!(e.greet_servers().is_empty());
    }

    /// The same server, but the run that had our ACI wrong kept its
    /// control group (a start's read of all groups lists us by ACI, which
    /// that run didn't take for ours). Started as ourselves, the group is
    /// no news, as we're in it as saved: joining's hello never comes, and
    /// the start's look for servers that never had our hello says it.
    /// Once: it's noted, and kept across a restart.
    #[test]
    fn a_server_that_never_had_our_hello_gets_it_once() {
        let (aci, pni, owner) = (
            Aci("00000000-0000-4000-8000-0000000000a1".into()),
            Aci("00000000-0000-4000-8000-0000000000f1".into()),
            Aci("00000000-0000-4000-8000-0000000000b1".into()),
        );
        let control = GroupId([9; 32]);
        let chan = GroupId([10; 32]);
        let mut m = Manifest::new("Spire Guild", owner.clone(), GroupRef { id: control, master_key: None });
        m.members.insert(aci.clone(), crate::manifest::Member { sync: true, ..Default::default() });
        let general: crate::manifest::Channel =
            serde_json::from_value(serde_json::json!({"id": "general", "group": {"id": chan}, "name": "general", "position": 0})).unwrap();
        m.channels.push_back(general);
        let sid = m.server_id.clone();
        let group = |id: GroupId, description: String| -> GroupInfo {
            serde_json::from_value(serde_json::json!({
                "group": {"id": id}, "title": "Spire Guild", "description": description,
                "members": [aci, owner], "admins": [owner],
            }))
            .unwrap()
        };
        let mut wrong = Engine::new(pni);
        wrong.handle_control(control, &owner, ControlEvent::Manifest { manifest: m.clone() }, &[]);
        wrong.handle(BackendEvent::GroupUpdated { info: group(control, crate::planner::control_description(&m)) });
        wrong.handle(BackendEvent::GroupUpdated { info: group(chan, String::new()) });
        assert!(wrong.greet_servers().is_empty(), "not a server that names the id it had");

        let mut e = Engine::new(aci.clone());
        e.restore(wrong.snapshot());
        let (_, cmds) = e.handle(BackendEvent::GroupUpdated { info: group(control, crate::planner::control_description(&m)) });
        let hello = |cmds: &[Command]| cmds.iter().any(|c| matches!(c, Command::SendControl { group, event: ControlEvent::Hello { .. } } if *group == control));
        assert!(!hello(&cmds), "no news to joining: {cmds:?}");
        let cmds = e.greet_servers();
        assert!(hello(&cmds), "{cmds:?}");
        let to_control = |f: fn(&ControlEvent) -> bool| cmds.iter().any(|c| matches!(c, Command::SendControl { group, event } if *group == control && f(event)));
        assert!(to_control(|ev| matches!(ev, ControlEvent::SyncRequest { have_version: 1, .. })), "{cmds:?}");
        assert!(to_control(|ev| matches!(ev, ControlEvent::HistoryRequest { groups, .. } if groups.len() == 1)), "{cmds:?}");
        assert!(e.servers[&sid].clients.contains(&aci));
        assert!(e.greet_servers().is_empty(), "once");
        let mut again = Engine::new(aci);
        again.restore(e.snapshot());
        assert!(again.greet_servers().is_empty(), "noted across a restart");
    }
}

#[cfg(test)]
mod call_tests {
    use super::*;
    use crate::backend::CallUpdate;

    /// A call's end finds its line while the line still waits to be
    /// written to disk (both in one batch, as when a client catches up).
    #[test]
    fn end_finds_a_line_waiting_for_disk() {
        let dir = std::env::temp_dir().join(format!("sg-call-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Arc::new(crate::store::Store::open(&dir.join("m.db")).unwrap());
        let (me, grace) = (Aci("00000000-0000-4000-8000-00000000000a".into()), Aci("00000000-0000-4000-8000-00000000000b".into()));
        let mut e = Engine::new(me);
        e.attach_store(store, Limits::default());
        e.answer_request(&grace, crate::backend::RequestAnswer::Accept);
        let group = dm_group(&grace).unwrap();
        let call = |update| BackendEvent::Call { group, peer: grace.clone(), at: 1_000, id: 7, update };
        e.handle(call(CallUpdate::Ringing { video: false }));
        e.handle(call(CallUpdate::Ended { accepted: false }));
        let r = MessageRef { group, author: grace.clone(), sent_at: 1_000 };
        assert_eq!(e.message_copy(&r).and_then(|m| m.call).map(|c| c.state), Some("missed".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
