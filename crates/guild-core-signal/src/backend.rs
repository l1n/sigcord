//! The narrow interface every Signal backend implements: signal-cli (desktop,
//! full admin powers), presage (mobile, no group admin yet) and the in-memory
//! mock used by tests and demo mode.

use crate::{files_again::Seal, lang, tr};
use crate::ids::*;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Can create groups and change membership, admins and settings.
    pub group_admin: bool,
    /// Can upload new sticker packs (server emoji).
    pub sticker_upload: bool,
    /// Can set its own group member label.
    pub member_labels: bool,
}

/// A group invite link (`https://signal.group/#…`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLink {
    pub url: String,
    /// Joining through it waits for an admin (else whoever has it joins).
    #[serde(default)]
    pub approval: bool,
}

/// What an invite link leads to, as someone outside the group sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitePreview {
    pub group: GroupRef,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub member_count: u32,
    /// Joining waits for an admin's approval.
    pub approval: bool,
    /// We've asked to join and are waiting.
    #[serde(default)]
    pub requested: bool,
    /// We're in.
    #[serde(default)]
    pub joined: bool,
    /// It's a server's link (its control group's); `title` is the server's
    /// name. Set by `Client::preview_invite`, not by backends.
    #[serde(default)]
    pub server: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupInfo {
    pub group: GroupRef,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub members: BTreeSet<Aci>,
    #[serde(default)]
    pub admins: BTreeSet<Aci>,
    /// Signal's "only admins can send messages".
    #[serde(default)]
    pub announcement_only: bool,
    /// Invited but not yet accepted.
    #[serde(default)]
    pub pending: BTreeSet<Aci>,
    /// Asked to join through the group's invite link, waiting for an admin.
    /// Adding one approves them; removing one turns them down.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub requesting: BTreeSet<Aci>,
    /// The group's invite link, while it's on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_link: Option<GroupLink>,
    /// Disappearing messages: seconds each message lives once seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disappearing_timer: Option<u32>,
    /// Who may edit the group's details and add people (Signal's access
    /// control). Not known yet: admins only, so nothing is offered that
    /// Signal would refuse.
    #[serde(default)]
    pub access: GroupAccess,
    /// The group's photo, as the backend names it ("" for none): it
    /// changes when the photo does. [`Backend::group_avatar`] gets it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub avatar: String,
    /// An admin ended the group, for good (docs/design/ended-groups.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
}

/// Who may do something in a Signal group: Signal's "Only admins" or "All
/// members".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhoMay {
    #[default]
    Admins,
    Members,
}

/// Signal's group permissions beyond "Send messages" (`announcement_only`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupAccess {
    /// "Edit group info": name, description, photo and timer.
    #[serde(default)]
    pub details: WhoMay,
    /// "Add members".
    #[serde(default)]
    pub members: WhoMay,
}

/// A plain Signal group to make ([`Backend::create_plain_group`]).
#[derive(Clone, Debug)]
pub struct NewPlainGroup {
    /// The new group's master key, kept across tries: it is the group.
    pub key: MasterKey,
    pub title: String,
    /// Besides us.
    pub members: Vec<Aci>,
    /// JPEG or PNG, ready to upload.
    pub photo: Option<Vec<u8>>,
    /// Its disappearing messages from the start, in seconds.
    pub timer: Option<u32>,
}

/// Details of a message beyond its text and media. Grouped so a new one
/// doesn't touch every place a message is built.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageMeta {
    /// Disappearing messages: seconds the message lives once seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_timer: Option<u32>,
    /// View-once media: opened once, then its attachment is gone (see
    /// DESIGN.md, View-once media).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    /// Mentions and formatting (see [`crate::rich`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<crate::rich::BodyRange>,
    /// The message is a poll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<PollSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<LinkPreview>,
    /// The message is a call's line (see [`BackendEvent::Call`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallInfo>,
    /// A shared contact, payment, gift badge, story reply or reaction, or
    /// a newer Signal's message (see [`crate::special`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<crate::special::Special>,
    /// The id Signal's server gave this message on its way to us (its
    /// envelope's serverGuid): what Signal's "Report spam" names (see
    /// DESIGN.md, Reporting). Only on others' messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_guid: Option<String>,
}

/// A link's preview, made by the sender's app.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub image: Option<Attachment>,
}

/// "example.org" from "https://www.example.org/a/b": a link's site, as a
/// preview card names it.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // No one's name and password, nor the port.
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_ascii_lowercase()
}

impl LinkPreview {
    /// Its site: "example.org" (see [`host_of`]).
    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    /// Its title, or with none the link itself, so a card always has
    /// something to click.
    pub fn display_title(&self) -> String {
        match self.title.trim() {
            "" => self.url.clone(),
            t => t.to_string(),
        }
    }
}

/// What [`Backend::send_full`] sent, beyond its timestamp.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub sent_at: u64,
    /// The attachments as recipients get them.
    pub attachments: Vec<Attachment>,
    /// Link previews the backend added.
    pub previews: Vec<LinkPreview>,
    /// Shared contacts as recipients get them (their photos as uploaded).
    pub contacts: Vec<crate::special::ContactCard>,
}

/// What a sticker pack holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPackInfo {
    pub title: String,
    pub author: String,
    pub stickers: Vec<PackSticker>,
    /// The sticker the pack's tab shows, if the pack names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSticker {
    pub id: u32,
    /// The emoji it stands for.
    #[serde(default)]
    pub emoji: String,
}

/// A new poll, as Signal sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollSpec {
    pub question: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub allow_multiple: bool,
}

impl MessageMeta {
    /// A timer of 0 means none.
    pub fn timer(&self) -> Option<u32> {
        self.expire_timer.filter(|t| *t > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub aci: Aci,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
}

/// Someone's Signal profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub name: Option<String>,
    /// Signal's "About".
    #[serde(default)]
    pub about: Option<String>,
    #[serde(default)]
    pub about_emoji: Option<String>,
    /// They have a profile photo (`Backend::avatar` gets it).
    #[serde(default)]
    pub has_avatar: bool,
    /// The name's two parts (`name` joins them), where the backend knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_name: Option<String>,
}

/// Our own new Signal profile, checked and with any photo ready (see
/// [`crate::my_profile::check`]), for [`Backend::set_profile`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileUpdate {
    pub given_name: String,
    pub family_name: Option<String>,
    pub about: Option<String>,
    pub about_emoji: Option<String>,
    pub avatar: AvatarUpdate,
}

impl ProfileUpdate {
    /// The name as Signal shows it: first, then last.
    pub fn joined_name(&self) -> String {
        match &self.family_name {
            Some(f) => format!("{} {f}", self.given_name),
            None => self.given_name.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AvatarUpdate {
    #[default]
    Keep,
    Remove,
    /// A square JPEG of at most 640 px, without metadata (from
    /// [`crate::my_profile::prepare_photo`]).
    Set(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sticker {
    pub pack: PackRef,
    pub sticker_id: u32,
    #[serde(default)]
    pub emoji: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Backend-specific handle for fetching the bytes.
    pub id: String,
    pub content_type: String,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// A voice message: show a player, not a file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice: bool,
    /// A video to loop silently like a GIF.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gif: bool,
}

/// A file's handle on Signal itself is its `AttachmentPointer`, encoded so.
/// guild-presage and the bridge's uploader (guild-signalcli) both make them,
/// and each opens the other's: they go through here, so neither can have
/// another base64 than the other.
const HANDLE: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

impl Attachment {
    pub fn handle(pointer: &[u8]) -> String {
        base64::Engine::encode(&HANDLE, pointer)
    }

    pub fn pointer(handle: &str) -> Result<Vec<u8>, base64::DecodeError> {
        base64::Engine::decode(&HANDLE, handle)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub author: Aci,
    pub sent_at: u64,
    #[serde(default)]
    pub text: String,
    /// Mentions and formatting in `text`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<crate::rich::BodyRange>,
    /// The chat it's from, if that isn't the message's own: a private reply
    /// to what someone wrote in a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
}

/// Something that happened on Signal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum BackendEvent {
    /// What one thing from Signal came to, in order, from a backend that
    /// keeps it until [`Backend::saved`] says its id (or a later one) is on
    /// our disk. `again`: the app ended before it said so, and this is the
    /// backend's copy; `told`: it had been given to that earlier run, which
    /// may have notified of it (see docs/design/broken-sessions.md, "Until
    /// core has saved it", and client/saving.rs).
    Kept {
        id: u64,
        #[serde(default)]
        again: bool,
        #[serde(default)]
        told: bool,
        events: Vec<BackendEvent>,
    },
    /// A message in a group. Messages we sent from another of our devices
    /// arrive here too, with `author` = us.
    Message {
        group: GroupId,
        author: Aci,
        sent_at: u64,
        #[serde(default)]
        body: String,
        #[serde(default)]
        quote: Option<Quote>,
        #[serde(default)]
        sticker: Option<Sticker>,
        #[serde(default)]
        attachments: Vec<Attachment>,
        /// Set when this edits an earlier message (its original timestamp).
        #[serde(default)]
        edit_of: Option<u64>,
        #[serde(default)]
        meta: MessageMeta,
    },
    /// "Delete for everyone".
    Delete { group: GroupId, author: Aci, target_sent_at: u64 },
    Reaction { group: GroupId, author: Aci, target: MessageRef, emoji: String, remove: bool, at: u64 },
    /// A call: we can't place or answer calls, but show them as Signal
    /// Desktop does without a camera ("Missed voice call"). `id` is the
    /// call's (for a group call, a hash of its era).
    Call { group: GroupId, peer: Aci, at: u64, id: u64, update: CallUpdate },
    /// A call signaling message for a calling engine (see [`CallSignal`]),
    /// from `peer`'s device `device`; `to_device` names which of ours it's
    /// for, if only one.
    CallSignal { peer: Aci, device: u32, at: u64, to_device: Option<u32>, signal: CallSignal },
    Typing { group: GroupId, author: Aci, started: bool },
    /// Group state changed (or was first learned about).
    GroupUpdated { info: GroupInfo },
    /// We were removed from, or left, a group.
    GroupLeft { group: GroupId },
    /// The message that told us an admin ended the group (`GroupInfo::ended`)
    /// went at `at`, by Signal's clock. After its [`BackendEvent::GroupUpdated`].
    GroupEnded { group: GroupId, at: u64 },
    Contact { contact: Contact },
    /// The backend lost or regained its connection.
    Connection { connected: bool },
    /// Another of our devices read these messages (author, sent_at).
    ReadSync { reads: Vec<(Aci, u64)> },
    /// Another of our devices opened this view-once message (Signal's
    /// `ViewOnceOpen` sync): it's viewed here too.
    ViewOnceOpened { author: Aci, sent_at: u64 },
    /// Another of our devices made or changed a call link (Signal's
    /// `SyncMessage.callLinkUpdate`).
    CallLinkSynced { link: SyncedLink },
    /// `by` viewed or played these messages of ours (Signal's VIEWED
    /// receipt, which names them by their times alone; see DESIGN.md,
    /// Viewed receipts).
    Viewed { by: Aci, sent_at: Vec<u64> },
    /// Another of our devices viewed or played these (author, sent_at):
    /// Signal's `SyncMessage.viewed`.
    ViewedSync { viewed: Vec<(Aci, u64)> },
    /// Someone's story (Signal's `StoryMessage`; see DESIGN.md, Stories):
    /// to their friends, or with `group`, to a group's members.
    Story {
        author: Aci,
        sent_at: u64,
        #[serde(default)]
        group: Option<GroupId>,
        story: crate::stories::StoryContent,
    },
    /// One of ours, posted from another of our devices (Signal's sent
    /// transcript of a story), with who it went to.
    StorySent {
        sent_at: u64,
        #[serde(default)]
        group: Option<GroupId>,
        story: crate::stories::StoryContent,
        #[serde(default)]
        recipients: Vec<crate::stories::StoryRecipient>,
    },
    /// Who has one of ours changed, on another of our devices (a sent
    /// transcript's recipient update): those with no list left lost it,
    /// and with no one left it was deleted for everyone.
    StoryRecipients { sent_at: u64, recipients: Vec<crate::stories::StoryRecipient> },
    /// A vote in a poll. Replaces the voter's earlier vote when `count`
    /// (the voter's own counter for this poll) is higher.
    PollVote { group: GroupId, author: Aci, target: MessageRef, options: Vec<u32>, count: u32 },
    /// The poll's author closed it.
    PollEnd { group: GroupId, author: Aci, target_sent_at: u64 },
    /// A message pinned (until a time in ms, or for good) or unpinned.
    Pin {
        group: GroupId,
        author: Aci,
        target: MessageRef,
        pinned: bool,
        #[serde(default)]
        until: Option<u64>,
    },
    /// A group admin deleted someone's message for everyone. Honoured only
    /// if `author` is an admin of the Signal group.
    AdminDelete { group: GroupId, author: Aci, target: MessageRef },
    /// A 1:1 chat's disappearing timer was changed (by either side).
    /// Groups' timers come with [`BackendEvent::GroupUpdated`].
    DmTimer { group: GroupId, author: Aci, timer: Option<u32> },
    /// A 1:1 chat's timer as a phone's history or backup had it, newer
    /// than what we knew; it brings back no chat deleted here.
    TimerBefore { peer: Aci, timer: Option<u32> },
    /// The chat colours and wallpapers a Signal app had when it gave us its
    /// history: only there, as nothing tells our devices of them later
    /// (docs/design/chat-colours.md, What Signal tells us).
    ChatStyles { styles: crate::chat_style::FromSignal },
    /// We answered a message request on another device.
    RequestAnswered { peer: Aci, answer: RequestAnswer },
    /// A phone's history says it had accepted this person, as of when it
    /// was written: it answers nothing we've heard about since.
    AcceptedBefore { peer: Aci },
    /// Our blocked list, from another device: everyone blocked.
    BlockedList { acis: Vec<Aci> },
    /// Someone's identity key as we now have it (any encoding, compared
    /// for equality). Sent when first seen and whenever it changes.
    Identity { peer: Aci, key: String },
    /// Messages from before we linked, from our phone's history transfer
    /// (Signal's "Transfer message history" when linking). Our own
    /// account's history, already read. An empty batch for a 1:1 chat
    /// still lists the chat, as the phone does.
    History { group: GroupId, items: Vec<crate::history::HistoryItem> },
    /// How that transfer is going (`history_progress` has the words).
    HistoryTransfer { status: TransferStatus },
    /// Just linked, and still getting what Signal keeps for the account
    /// (contacts, groups); then that it's over.
    SettingUp { on: bool },
    /// Signal no longer takes this device: it was unlinked.
    Unlinked,
    /// Our phone changed what Signal keeps in its storage service (it says
    /// so to linked devices), or we just linked: read
    /// [`Backend::chat_organisation`] again.
    StorageChanged,
    /// Someone's Signal profile changed: fetch it again. For us, another of
    /// our devices changed it (Signal's "fetch latest: local profile").
    ProfileChanged { who: Aci },
    /// One of our apps' own payloads from `from`'s device `device` (see
    /// [`Backend::send_app_payload`]). `at`: when Signal's server took it
    /// (ms), which may be days before we came for it. Backends pass on only
    /// bytes that [`is_app_payload`] accepts.
    AppPayload { from: Aci, device: u32, at: u64, bytes: Vec<u8> },
    /// Our phone answers [`Backend::ask_phone`], maybe for another of our
    /// devices that asked; and again as more of the files are up.
    PhoneFiles { target: MessageRef, answer: PhoneAnswer },
}

/// What our phone says of a message's files (Signal's
/// `SyncMessage.attachmentBackfillResponse`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneAnswer {
    /// It hasn't the message.
    NoMessage,
    /// One for each of the message's files, in its order.
    Files(Vec<PhoneFile>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneFile {
    /// Up again: its id there.
    At(String),
    /// On its way.
    Coming,
    /// The phone hasn't got it either.
    Gone,
}

/// The friend map's payloads' (friend_map/wire.rs).
pub const MAP_MAGIC: &[u8; 6] = b"sgloc1";
/// What our own payloads are padded to, so their size says little.
pub const PAYLOAD_SIZES: [usize; 5] = [512, 1024, 4096, 16384, 61440];
/// How our apps' payloads start: one magic per kind. Anything else in a
/// NullMessage is Signal's own random padding, or a newer sigcord's: both
/// are dropped unseen, so a new kind needs no word with older ones.
pub const APP_PAYLOAD_MAGICS: &[&[u8]] = &[MAP_MAGIC, crate::report::MAGIC, crate::server_folders::MAGIC, crate::notify_profiles::MAGIC];
/// The biggest app payload sent or taken (a handover between our own
/// devices; a friend's is at most 1 KiB).
pub const MAX_APP_PAYLOAD: usize = 61440;

/// What Signal's server does with an app payload for devices that aren't
/// connected (those that are get it at once, whichever it is).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Carry {
    /// Kept for them, and their phones are pushed at once.
    #[default]
    Urgent,
    /// Kept for them, with a quiet push at most every 20 minutes.
    Quiet,
    /// Not kept, and nothing's pushed.
    Now,
}

/// Whether bytes are one of our apps' payloads.
pub fn is_app_payload(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_APP_PAYLOAD && APP_PAYLOAD_MAGICS.iter().any(|m| bytes.starts_with(m))
}

/// A history transfer's progress, from linking until it's in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum TransferStatus {
    /// Our phone is packing it up (it may take a few minutes), since then
    /// (ms).
    Waiting { since: u64 },
    /// Bytes had, of how many (if the server said).
    Downloading { done: u64, total: Option<u64> },
    /// Bytes read of the archive; its messages so far came before this.
    Adding { done: u64, total: u64 },
    Done { messages: u64 },
    /// The phone chose not to send it.
    Declined,
    /// The phone asks us to link again to get it.
    Relink,
    Failed { reason: String },
}

impl TransferStatus {
    /// Nothing more comes of it.
    pub fn ended(&self) -> bool {
        !matches!(self, TransferStatus::Waiting { .. } | TransferStatus::Downloading { .. } | TransferStatus::Adding { .. })
    }
}

/// An answer to a message request (Signal's choices).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestAnswer {
    Accept,
    Delete,
    Block,
    BlockAndDelete,
}

/// How urgent a message's files are, the most first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum FilesTurn {
    /// People wait for it.
    #[default]
    Live,
    /// An answer to an app that asked for history.
    History,
    /// Someone's picture beside their bridged posts.
    Picture,
    /// The video of a card that's there already
    /// (docs/design/card-videos.md).
    Video,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingMessage {
    /// Before which others its files go up, where there's room for only so
    /// many (guild-signalcli's `uploads/room.rs`).
    #[serde(skip)]
    pub turn: FilesTurn,
    pub body: String,
    #[serde(default)]
    pub quote: Option<Quote>,
    #[serde(default)]
    pub sticker: Option<Sticker>,
    /// Local file paths.
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub edit_of: Option<u64>,
    /// The group's disappearing timer, so other clients expire it too.
    #[serde(default)]
    pub expire_timer: Option<u32>,
    /// Mentions and formatting in `body` (see [`crate::rich::compose`]).
    #[serde(default)]
    pub ranges: Vec<crate::rich::BodyRange>,
    #[serde(default)]
    pub poll: Option<PollSpec>,
    /// The attachment is a voice message.
    #[serde(default)]
    pub voice: bool,
    /// View-once media: the recipient's phone shows it once.
    #[serde(default)]
    pub view_once: bool,
    /// The attachment is a GIF: loop it, muted (Signal's GIF flag).
    #[serde(default)]
    pub gif: bool,
    /// The timestamp to send it under (Signal knows a message by it), as
    /// Signal's apps stamp a message when you press send: a message with
    /// files shows under it while they upload. None: when it goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<u64>,
    /// An edit: the cards the message has, for the backend to send again if
    /// the text still has their link (an edit is the whole message).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<LinkPreview>,
    /// A reply (or with `emoji`, a reaction) to a story: Signal's
    /// `StoryContext` (see DESIGN.md, Stories).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<StoryReplyTo>,
    /// Shared contacts, passed on ([`crate::forward`]); their photos are
    /// among `pictures`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<crate::special::ContactCard>,
    /// What `previews` and `contacts` picture, when they're passed on: new
    /// files to upload, by the id their `image` or `avatar` has here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<crate::forward::Picture>,
    /// How big its photos go ([`crate::photo_quality`]), made so before a
    /// backend gets it. None: as they are (a GIF, a bridge's, a forward's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photos: Option<crate::photo_quality::Quality>,
}

impl OutgoingMessage {
    /// What it shows besides text and files.
    pub fn special(&self) -> Option<crate::special::Special> {
        match &self.story {
            Some(s) => Some(s.special()),
            None => (!self.contacts.is_empty()).then(|| crate::special::Special::Contact { cards: self.contacts.clone() }),
        }
    }

    /// The new file `a` stands for, if it's one of `pictures`.
    pub fn picture(&self, a: &Attachment) -> Option<&crate::forward::Picture> {
        self.pictures.iter().find(|p| p.id == a.id)
    }
}

/// The story a message answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryReplyTo {
    pub author: Aci,
    pub sent_at: u64,
    /// A reaction: the emoji (then the message has no text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
}

impl StoryReplyTo {
    /// How the message shows (crate::special): "Replied to a story from
    /// Ada", "Reacted ❤️ to your story".
    pub fn special(&self) -> crate::special::Special {
        let (author, sent_at) = (Some(self.author.clone()), Some(self.sent_at));
        match &self.emoji {
            Some(emoji) => crate::special::Special::StoryReaction { author, emoji: emoji.clone(), sent_at },
            None => crate::special::Special::StoryReply { author, sent_at },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupChange {
    #[serde(default)]
    pub add_members: Vec<Aci>,
    #[serde(default)]
    pub remove_members: Vec<Aci>,
    #[serde(default)]
    pub make_admin: Vec<Aci>,
    #[serde(default)]
    pub revoke_admin: Vec<Aci>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub announcement_only: Option<bool>,
    /// Some(true): the invite link on, joins waiting for an admin (with a
    /// fresh password if it had none). Some(false): off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_link: Option<bool>,
    /// A new link password: links given out so far stop working.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset_invite_link: bool,
    /// With the link on (or turned on): whether joining waits for an admin
    /// (Signal's "Approve new members"). None keeps it; a link turned on
    /// without it asks, as servers' do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_approval: Option<bool>,
    /// Who may edit the group's details ("Edit group info").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details_access: Option<WhoMay>,
    /// Who may add people ("Add members").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members_access: Option<WhoMay>,
    /// A new group photo (a square JPEG from
    /// [`crate::my_profile::prepare_photo`]); empty removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Vec<u8>>,
}

impl GroupChange {
    pub fn is_empty(&self) -> bool {
        self == &GroupChange::default()
    }
}

// Signal's limits for stickers. The maker, emoji uploads, the bridge and
// guild-presage use these (as `sticker_maker::MAX_STICKERS`, `SIZE` and
// `MAX_BYTES`).

/// Stickers in a pack, at most (Signal's sticker creator; presage's too).
pub const STICKERS_IN_PACK: usize = 200;
/// A sticker's side, at most: a still is drawn into 512 × 512.
pub const STICKER_SIDE: u32 = 512;
/// A sticker's file, at most: 300 KiB.
pub const STICKER_FILE_MAX: usize = 300 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerUpload {
    pub title: String,
    pub author: String,
    /// (image bytes as PNG/WebP/APNG, emoji) per sticker, ids assigned in order.
    pub stickers: Vec<(Vec<u8>, String)>,
    /// The cover's place in `stickers` (the manifest names it); none: the
    /// first, as Signal's sticker creator does.
    #[serde(default)]
    pub cover: Option<u32>,
}

/// Its `Display` is the log's, in English; people get
/// [`BackendError::user_text`].
// Not translated: for the log.
#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("not supported by this backend: {0}")]
    Unsupported(&'static str),
    #[error("not allowed: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Other(String),
    /// A send we cancelled while its files uploaded.
    #[error("cancelled")]
    Cancelled,
    /// Signal took no more from this account until it answers a spam
    /// check (see DESIGN.md, Spam checks).
    #[error("{}", .0.text())]
    Challenge(crate::challenge::Challenge),
    /// Signal's file servers didn't answer in time, or have just failed
    /// several times in a row: a messaging-only network (an airplane's)
    /// lets messages through but blocks them (see DESIGN.md, Slow networks).
    #[error("can't reach Signal's file servers on this network")]
    Unreachable,
    /// Signal wants fewer requests from this account for a while (its
    /// 429), for this long if it said.
    #[error("Signal is limiting how fast this device sends")]
    RateLimited { retry_after: Option<std::time::Duration> },
    /// This device's storage is full (`at_rest::is_full`).
    #[error("this device's storage is full")]
    Full,
    /// A group change named a revision someone else's change took first
    /// (Signal's 409): fetch the group again and rebuild the change (see
    /// DESIGN.md, Reconciliation, and `group_retry.rs`). Backends only
    /// give it once their own retries are spent.
    #[error("someone else changed the Signal group at the same moment")]
    Conflict,
    /// What's on the file servers isn't the file its message has: its
    /// digest is another's (see docs/design/files-again.md).
    #[error("it isn't the file that was sent")]
    WrongFile,
}

impl BackendError {
    /// What it says to people. What a backend or a library adds about why
    /// comes as it is.
    pub fn user_text(&self) -> String {
        match self {
            // Signal's own backend does all we ask of one: only bots and
            // the signal-cli one come here.
            BackendError::Unsupported(_) => self.to_string(),
            BackendError::Forbidden(why) => lang::because(tr!("not allowed", in "why something didn't work, and what Signal says about it follows"), why),
            BackendError::NotFound(what) => lang::because(tr!("not found", in "why something didn't work, and what wasn't found follows"), what),
            BackendError::Other(why) => why.clone(),
            BackendError::Cancelled => tr!("cancelled", in "why something didn't happen").into(),
            BackendError::Challenge(c) => c.text().into(),
            BackendError::Unreachable => tr!("Signal's file servers can't be reached on this network.").into(),
            BackendError::RateLimited { .. } => tr!("Signal is limiting how fast this device sends.").into(),
            BackendError::Full => crate::at_rest::words::full(crate::at_rest::words::Os::here()),
            BackendError::Conflict => tr!("Someone else changed the Signal group at the same moment.").into(),
            BackendError::WrongFile => tr!("It isn't the file that was sent.", in "why a photo or file couldn't be downloaded").into(),
        }
    }
}

pub type BResult<T> = Result<T, BackendError>;

// Not translated: what a backend can't do (`Unsupported`): only bots' can't,
// and their log has it.
#[async_trait]
pub trait Backend: Send + Sync + 'static {
    fn me(&self) -> Aci;
    fn capabilities(&self) -> Capabilities;
    /// Our own PNI, if the backend can say and it isn't [`Backend::me`]:
    /// the id on anything made while a backend took our PNI for us (see
    /// DESIGN.md, Deleting a server, Made under our PNI).
    async fn own_pni(&self) -> Option<Aci> {
        None
    }

    /// Wait for the next event. `None` means the backend has shut down.
    async fn next_event(&self) -> Option<BackendEvent>;

    async fn groups(&self) -> BResult<Vec<GroupInfo>>;
    async fn contacts(&self) -> BResult<Vec<Contact>>;

    /// Returns the timestamp Signal will identify the message by.
    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64>;
    /// [`Backend::send`], also returning what the backend added (uploaded
    /// attachments, link previews), so our own copy of the message has it.
    async fn send_full(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        Ok(Sent { sent_at: self.send(group, msg).await?, ..Default::default() })
    }
    /// [`Backend::send_full`] for a message with files, telling `progress`
    /// how the upload goes, and stopping before anyone gets it if it's
    /// cancelled meanwhile (see DESIGN.md, Sending files). This default
    /// uploads and sends in one go, so it can't be cancelled.
    async fn send_tracked(&self, group: &GroupId, msg: OutgoingMessage, progress: crate::outbox::SendProgress) -> BResult<Sent> {
        progress.commit()?;
        self.send_full(group, msg).await
    }
    /// A message goes under the timestamp it carries
    /// ([`OutgoingMessage::sent_at`]), so Retry sends the same message
    /// again, and a new forum post can queue with its thread to come (see
    /// DESIGN.md, Sending files). Not by default: signal-cli stamps each
    /// message itself.
    fn keeps_sent_at(&self) -> bool {
        false
    }
    async fn react(&self, group: &GroupId, target: &MessageRef, emoji: &str, remove: bool) -> BResult<u64>;
    async fn delete(&self, group: &GroupId, target_sent_at: u64) -> BResult<()>;
    async fn typing(&self, _group: &GroupId, _started: bool) -> BResult<()> {
        Ok(())
    }

    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef>;
    /// Make a plain group, for people: with the settings Signal's own apps
    /// give a new group (all members add people and edit its details, no
    /// link), where [`Backend::create_group`]'s, for servers, leave those
    /// to admins. Whoever can't be added directly is invited (pending).
    /// Asked again with the same key, it answers with the group already
    /// made.
    async fn create_plain_group(&self, _new: NewPlainGroup) -> BResult<GroupRef> {
        Err(BackendError::Unsupported("making plain groups"))
    }
    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()>;
    async fn leave_group(&self, group: &GroupId) -> BResult<()>;
    /// The revision of the group as last fetched, if the backend can say
    /// (for the log).
    async fn group_revision(&self, _group: &GroupId) -> Option<u32> {
        None
    }

    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef>;
    /// A sticker pack's title, author and stickers (without images).
    async fn sticker_pack(&self, _pack: &PackRef) -> BResult<StickerPackInfo> {
        Err(BackendError::Unsupported("listing sticker packs"))
    }
    /// Image bytes of one sticker (fetching and caching the pack as needed).
    async fn sticker_image(&self, pack: &PackRef, sticker_id: u32) -> BResult<Vec<u8>>;
    /// The sticker packs installed in this account's Signal, as (pack,
    /// title). The phone tells linked devices of each install and removal.
    async fn installed_sticker_packs(&self) -> BResult<Vec<(PackRef, String)>> {
        Ok(vec![])
    }
    /// Install a pack in (or remove it from) this account's Signal, on all
    /// its devices.
    async fn install_sticker_pack(&self, _pack: &PackRef, _install: bool) -> BResult<()> {
        Err(BackendError::Unsupported("installing sticker packs"))
    }
    async fn attachment(&self, id: &str) -> BResult<Vec<u8>>;

    // A file Signal has deleted, had again (docs/design/files-again.md).
    // By default a backend can't tell, and asks nobody and answers nobody.

    /// [`Backend::attachment`], and what it takes to make its encrypted
    /// file again, if that can be done.
    async fn attachment_sealed(&self, id: &str) -> BResult<(Vec<u8>, Option<Seal>)> {
        Ok((self.attachment(id).await?, None))
    }
    /// What proves a file the same: the digest its message has of it.
    fn file_mark(&self, _id: &str) -> Option<[u8; 32]> {
        None
    }
    /// When a file was uploaded (ms), as its id says.
    fn file_uploaded_at(&self, _id: &str) -> Option<u64> {
        None
    }
    /// Where a file is, as others are told: of its id, only what changes
    /// when it's uploaded again.
    fn file_place(&self, _id: &str) -> Option<String> {
        None
    }
    /// `id`, but at `place`, which may come from anyone: key, digest and
    /// size stay `id`'s own. None: that's no place.
    fn file_at(&self, _id: &str, _place: &str) -> Option<String> {
        None
    }
    /// The seal of a file we have (`bytes`), from its first bytes on the
    /// file servers. None: it can't be made again as it was.
    async fn find_seal(&self, _id: &str, _bytes: Vec<u8>) -> BResult<Option<Seal>> {
        Err(BackendError::Unsupported("making a file again"))
    }
    /// Upload a file we have again, the very same: [`BackendError::WrongFile`]
    /// if it wouldn't be. Its id at its new place.
    async fn put_again(&self, _id: &str, _bytes: Vec<u8>, _seal: Seal) -> BResult<String> {
        Err(BackendError::Unsupported("uploading a file again"))
    }
    /// Ask our own phone to upload a message's files again; it answers with
    /// [`BackendEvent::PhoneFiles`].
    async fn ask_phone(&self, _message: &MessageRef) -> BResult<()> {
        Err(BackendError::Unsupported("asking our phone for a file"))
    }

    async fn set_member_label(&self, _group: &GroupId, _emoji: Option<&str>, _text: &str) -> BResult<()> {
        Err(BackendError::Unsupported("member labels"))
    }

    /// We read these messages here: tell our other devices, and with
    /// `receipts` (never for a message request) the senders too, if the
    /// account sends read receipts.
    async fn mark_read(&self, _group: &GroupId, _read: &[MessageRef], _receipts: bool) -> BResult<()> {
        Ok(())
    }

    /// We opened someone's view-once message here: tell our other devices
    /// (Signal's `ViewOnceOpen` sync), so they show it viewed and drop it.
    async fn view_once_opened(&self, _target: &MessageRef) -> BResult<()> {
        Err(BackendError::Unsupported("view-once syncs"))
    }

    /// We made or changed a call link here: tell our other devices
    /// (Signal's `callLinkUpdate` sync), which list it and look it up.
    async fn call_link_updated(&self, _root_key: &[u8], _passkey: &[u8]) -> BResult<()> {
        Err(BackendError::Unsupported("call link syncs"))
    }

    /// We viewed or played these here (view-once media, a voice message,
    /// a video): tell our other devices (Signal's viewed sync), and with
    /// `receipts` (never in a message request) their authors too, if the
    /// account sends read receipts (Signal's VIEWED receipt).
    async fn mark_viewed(&self, _viewed: &[MessageRef], _receipts: bool) -> BResult<()> {
        Err(BackendError::Unsupported("viewed receipts"))
    }

    /// We viewed someone's story here: tell our other devices (Signal's
    /// viewed sync), and with `receipts` (our story view receipts), its
    /// author (a VIEWED receipt). As a message's, unless the backend knows
    /// better (see DESIGN.md, Stories).
    async fn story_viewed(&self, author: &Aci, sent_at: u64, receipts: bool) -> BResult<()> {
        let Some(group) = dm_group(author) else { return Ok(()) };
        self.mark_viewed(&[MessageRef { group, author: author.clone(), sent_at }], receipts).await
    }

    /// Post a story: Signal's `StoryMessage`, flagged as a story, to each
    /// person in its audience (a list's people, or a group's members), and
    /// the sent transcript to our other devices. Returns the file as sent.
    async fn send_story(&self, _story: &crate::stories::OutgoingStory) -> BResult<Option<Attachment>> {
        Err(BackendError::Unsupported("posting stories"))
    }

    /// Delete one of our stories for everyone: a delete naming it to each
    /// person it went to (`to`; for a group story, its members), and the
    /// transcript to our other devices.
    async fn delete_story(&self, _sent_at: u64, _group: Option<&GroupId>, _to: &[Aci]) -> BResult<()> {
        Err(BackendError::Unsupported("deleting stories"))
    }

    /// Someone's profile (we need their profile key: a contact, or someone
    /// we share a group with).
    async fn profile(&self, _who: &Aci) -> BResult<Profile> {
        Err(BackendError::Unsupported("profiles"))
    }

    /// Whose Signal username this is (`name.42`), if anyone's.
    async fn lookup_username(&self, _username: &str) -> BResult<Option<Aci>> {
        Err(BackendError::Unsupported("username search"))
    }

    /// Who a `https://signal.me/#eu/…` username link belongs to.
    async fn lookup_username_link(&self, _link: &str) -> BResult<Option<Aci>> {
        Err(BackendError::Unsupported("username links"))
    }

    /// Send a call signaling message to `peer` (one of their devices, or
    /// all). Only a calling engine asks for this.
    async fn send_call_signal(&self, _peer: &Aci, _to_device: Option<u32>, _signal: CallSignal) -> BResult<()> {
        Err(BackendError::Unsupported("calls"))
    }

    /// Identity keys for a call with `peer` (an error if we have no session
    /// with them yet), and our device.
    async fn call_keys(&self, _peer: &Aci) -> BResult<CallKeys> {
        Err(BackendError::Unsupported("calls"))
    }

    /// A group call's token and members (see [`GroupCallAuth`]). Asked for
    /// only as we join or look in on a group's call.
    async fn group_call_auth(&self, _group: &GroupId) -> BResult<GroupCallAuth> {
        Err(BackendError::Unsupported("group calls"))
    }

    /// What Signal's call server needs to let us into (or read) a call
    /// link: a zero-knowledge presentation of today's call-link credential
    /// for the link's root key. Asked for only as we open a link.
    async fn call_link_auth(&self, _root_key: &[u8]) -> BResult<CallLinkAuth> {
        Err(BackendError::Unsupported("call links"))
    }

    /// What creating a call link needs: a one-time credential for the
    /// link's room (`room_id`, derived from the root key) from Signal's
    /// chat server, presented, and the link's public zkgroup params.
    async fn call_link_create_auth(&self, _root_key: &[u8], _room_id: &[u8]) -> BResult<CallLinkCreateAuth> {
        Err(BackendError::Unsupported("call links"))
    }

    /// Signal's relay servers for calls. Asked for only as a call starts.
    async fn call_relays(&self) -> BResult<Vec<CallRelay>> {
        Err(BackendError::Unsupported("calls"))
    }

    /// A plain HTTPS GET, not through Signal, of at most `max` bytes. Core
    /// asks only for GIPHY's hosts (see `gifsearch`), when the user has set
    /// a GIPHY key, and about a post whose card we send (`card_video`).
    async fn http_get(&self, _url: &str, _max: usize) -> BResult<Vec<u8>> {
        Err(BackendError::Unsupported("web requests"))
    }

    /// The same for a file, in the time one of `max` bytes may take; None if
    /// it's bigger. Core asks only for a link card's video
    /// ([`crate::card_video::allowed`]), when we send the card.
    async fn http_file(&self, _url: &str, _max: usize) -> BResult<Option<Vec<u8>>> {
        Err(BackendError::Unsupported("web requests"))
    }

    /// Their profile photo, decrypted (JPEG or PNG), if they have one.
    async fn avatar(&self, _who: &Aci) -> BResult<Option<Vec<u8>>> {
        Err(BackendError::Unsupported("profile photos"))
    }

    /// Write our own Signal profile, then tell our other devices to fetch
    /// it again (Signal's "fetch latest: local profile" sync). `update` has
    /// passed [`crate::my_profile::check`].
    async fn set_profile(&self, _update: &ProfileUpdate) -> BResult<()> {
        Err(BackendError::Unsupported("editing your profile"))
    }

    /// A group's photo, decrypted (JPEG or PNG), if it has one
    /// ([`GroupInfo::avatar`]).
    async fn group_avatar(&self, _group: &GroupId) -> BResult<Option<Vec<u8>>> {
        Err(BackendError::Unsupported("group photos"))
    }

    /// What a group invite link leads to.
    async fn invite_preview(&self, _url: &str) -> BResult<InvitePreview> {
        Err(BackendError::Unsupported("invite links"))
    }

    /// Join through a group invite link, or ask to when it needs approval.
    async fn join_by_link(&self, _url: &str) -> BResult<InvitePreview> {
        Err(BackendError::Unsupported("invite links"))
    }

    /// Our safety number with someone (Signal's 60 digits).
    async fn safety_number(&self, _peer: &Aci) -> BResult<String> {
        Err(BackendError::Unsupported("safety numbers"))
    }

    /// Everyone this account has blocked, if the backend knows. (One that
    /// reports changes with [`BackendEvent::BlockedList`] needn't.)
    async fn blocked(&self) -> BResult<Vec<Aci>> {
        Err(BackendError::Unsupported("blocked list"))
    }
    /// Block or unblock someone, telling our other devices.
    async fn set_blocked(&self, _who: &Aci, _blocked: bool) -> BResult<()> {
        Err(BackendError::Unsupported("blocking"))
    }
    /// Answer a message request (blocking if the answer says to) and tell
    /// our other devices.
    async fn answer_request(&self, peer: &Aci, answer: RequestAnswer) -> BResult<()> {
        match answer {
            RequestAnswer::Block | RequestAnswer::BlockAndDelete => self.set_blocked(peer, true).await,
            _ => Ok(()),
        }
    }

    /// Vote in a poll (replacing our earlier vote); `count` goes up by one
    /// with each vote we cast in it.
    async fn vote(&self, _group: &GroupId, _poll: &MessageRef, _options: &[u32], _count: u32) -> BResult<()> {
        Err(BackendError::Unsupported("polls"))
    }
    async fn end_poll(&self, _group: &GroupId, _sent_at: u64) -> BResult<()> {
        Err(BackendError::Unsupported("polls"))
    }
    /// Pin (for `duration` seconds, or for good) or unpin a message.
    async fn pin(&self, _group: &GroupId, _target: &MessageRef, _pinned: bool, _duration: Option<u32>) -> BResult<()> {
        Err(BackendError::Unsupported("pinned messages"))
    }
    /// Set a 1:1 chat's disappearing timer (`group` is a
    /// [`crate::ids::dm_group`] id).
    async fn set_dm_timer(&self, _group: &GroupId, _timer: Option<u32>) -> BResult<()> {
        Err(BackendError::Unsupported("direct messages"))
    }
    /// As a group admin, delete someone else's message for everyone.
    async fn admin_delete(&self, _group: &GroupId, _target: &MessageRef) -> BResult<()> {
        Err(BackendError::Unsupported("deleting others' messages"))
    }

    /// Send one of our apps' payloads (see [`is_app_payload`]) to every
    /// device of `to`, where only our apps read it: presage puts it in a
    /// 1:1 NullMessage's padding, which every Signal app drops unseen. To
    /// ourselves it goes to our other devices, in the padding of a sync
    /// message with nothing else in it (which Signal's apps ignore too).
    async fn send_app_payload(&self, _to: &Aci, _bytes: Vec<u8>) -> BResult<()> {
        Err(BackendError::Unsupported("app payloads"))
    }
    /// The same, saying what it may wake. A backend that can't tell them
    /// apart sends it as ever.
    async fn send_app_payload_as(&self, to: &Aci, bytes: Vec<u8>, _carry: Carry) -> BResult<()> {
        self.send_app_payload(to, bytes).await
    }
    /// How Signal on our phone organises plain chats: chat folders, pinned
    /// chats, archived, muted and marked-unread chats, from Signal's
    /// storage service. Read only: nothing may ever write it back. `None`:
    /// this backend can't tell (the client keeps what it had).
    async fn chat_organisation(&self) -> BResult<Option<crate::chats::ChatOrganisation>> {
        Ok(None)
    }
    /// How a history transfer ended ([`TransferStatus::ended`]), and all it
    /// brought, is on core's disk: the backend may let go of what it kept
    /// to do it over.
    async fn history_settled(&self) {}
    /// Look at a Signal backup in this folder (backup_import.rs), and check
    /// that its key fits (`None`: the one we have from linking), that it's
    /// ours and that its messages are whole. Changes nothing.
    async fn open_backup(&self, _: std::sync::Arc<dyn crate::backup_import::Folder>, _key: Option<crate::backup_import::RecoveryKey>, _: crate::backup_import::Stop) -> Result<std::sync::Arc<dyn crate::backup_import::OpenBackup>, crate::backup_import::Refusal> {
        Err(crate::backup_import::Refusal::Unsupported)
    }
    /// Everything given up to this [`BackendEvent::Kept`] is on our disk:
    /// the backend may let go of its copies. Must not wait.
    fn saved(&self, _up_to: u64) {}
    /// Whether the same data folder may come to hold another account, by
    /// linking again: that account then starts empty. A bot's folder is its
    /// account's, though `me` may change: once its PNI, now its ACI.
    fn may_change_account(&self) -> bool {
        false
    }
    /// The demo's made-up network: nothing leaves this device, and our own
    /// line says so rather than "Connected to Signal".
    fn made_up(&self) -> bool {
        false
    }
    /// It says when it's connected and has everything that waited for us
    /// ([`BackendEvent::Connection`]), at start too: until then our copy of
    /// a chat may be hours old, and nothing goes out by itself.
    fn tells_connected(&self) -> bool {
        false
    }
    /// Ask Signal anew for all that waits for us, however connected we seem:
    /// a connection can be dead for a minute before anyone notices. It says
    /// [`BackendEvent::Connection`] again once it has. Must not wait.
    fn catch_up(&self) {}
    /// Get ready to link anew: unlink from Signal if it can be done now,
    /// and have the next start show a code, everything else kept.
    async fn link_again(&self) -> BResult<()> {
        // Not translated: both apps' backend has its own; this is the others'.
        Err(BackendError::Other("this app can't link again".into()))
    }
    /// Answer a [`BackendError::Challenge`] with its token and a solved
    /// captcha (the part after `signalcaptcha://`). Ok once Signal took it:
    /// what it held up may go again.
    async fn answer_challenge(&self, _token: &str, _captcha: &str) -> BResult<()> {
        Err(BackendError::Unsupported("answering Signal's spam check"))
    }
    /// Signal's "Report spam": tell Signal's server that `sender` may be
    /// sending spam, naming the server GUIDs of some of their messages to
    /// us (at most three, Signal's limit), as Signal's apps do. The backend
    /// adds the reporting token Signal gave with their messages, if it kept
    /// one. Nothing of what they said goes (see DESIGN.md, Reporting).
    async fn report_spam(&self, _sender: &Aci, _server_guids: &[String]) -> BResult<()> {
        Err(BackendError::Unsupported("reporting spam to Signal"))
    }
    /// Who added (or invited) us to a group, if the backend knows: a
    /// group's "Report spam" reports them, as Signal's apps do.
    async fn group_inviter(&self, _group: &GroupId) -> BResult<Option<Aci>> {
        Ok(None)
    }
    /// After a "Report spam" in `chat`, tell our other devices as Signal's
    /// apps do: one MessageRequestResponse sync naming the chat (its
    /// person, or the group), SPAM, or BLOCK_AND_SPAM with `block`. With
    /// `block` a 1:1 chat's person is blocked here too, as by
    /// [`Backend::set_blocked`], but our other devices get that one sync
    /// rather than a Block as well. The client sets `block` only for a 1:1
    /// chat (see DESIGN.md, Reporting). A backend with no such sync just
    /// blocks.
    async fn spam_reported(&self, chat: &GroupId, block: bool) -> BResult<()> {
        match dm_peer(chat) {
            Some(peer) if block => self.set_blocked(&peer, true).await,
            _ => Ok(()),
        }
    }
}

/// What we learned about a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallUpdate {
    /// Someone is calling us (1:1); our phone rings too.
    Ringing { video: bool },
    /// The caller stopped: hung up, got busy, or (`accepted`) another of
    /// our devices answered.
    Ended { accepted: bool },
    /// Our phone's call log, synced: how a 1:1 call went.
    Logged { video: bool, outgoing: bool, accepted: bool },
    /// Someone started or joined a group call.
    GroupCall,
}

/// A call's words where no app draws an icon beside them.
pub fn pictured(call: &str) -> String {
    format!("📞 {call}")
}

/// A call as a line in a chat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallInfo {
    pub id: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
    /// A group call (someone started it in a group).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outgoing: bool,
    /// "ringing", "missed", "answered", "unanswered" (ours, not picked
    /// up) or "started" (a group call).
    pub state: String,
    /// It never rang here: the notification profile that was on held it back
    /// (see DESIGN.md, Notification profiles).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

impl CallInfo {
    /// The line's text, as Signal words it, with a picture where it's
    /// among others' ("📞 Missed voice call").
    pub fn describe(&self, now: u64, at: u64) -> String {
        pictured(&self.words(now, at))
    }

    /// The same beside a picture the app draws.
    pub fn words(&self, now: u64, at: u64) -> String {
        let outgoing = || if self.video { tr!("Outgoing video call") } else { tr!("Outgoing voice call") };
        match (self.state_at(now, at), self.video) {
            ("answered", _) if self.outgoing => outgoing(),
            ("unanswered", _) => return lang::facts([outgoing(), tr!("no answer", in "a call you made, in a chat, after what kind it was")]),
            ("ringing" | "answered", true) => tr!("Incoming video call"),
            ("ringing" | "answered", false) => tr!("Incoming voice call"),
            ("missed", true) if self.held => tr!("Missed video call while notification profile on"),
            ("missed", false) if self.held => tr!("Missed voice call while notification profile on"),
            ("missed", true) => tr!("Missed video call"),
            ("missed", false) => tr!("Missed voice call"),
            _ => tr!("Group call", in "a call in a group, in its chat"),
        }
        .into()
    }

    /// Ringing for over a minute without word means missed; one held back
    /// is from the start, as in Signal.
    pub fn state_at(&self, now: u64, at: u64) -> &str {
        if self.state == "ringing" && (self.held || now > at.saturating_add(60_000)) {
            "missed"
        } else {
            &self.state
        }
    }
}

/// Signal's call signaling, as a calling engine (RingRTC) sends and takes
/// it. We only carry it: `opaque` is the engine's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallSignal {
    Offer { id: u64, video: bool, opaque: Vec<u8> },
    Answer { id: u64, opaque: Vec<u8> },
    /// Network paths (ICE candidates), each the engine's own bytes.
    Ice { id: u64, candidates: Vec<Vec<u8>> },
    Busy { id: u64 },
    /// `device`: the callee device that accepted or declined, if any.
    Hangup { id: u64, kind: HangupKind, device: u32 },
    /// Group calls' messages between members.
    Opaque { data: Vec<u8>, urgent: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HangupKind {
    #[default]
    Normal,
    /// Answered on another device.
    Accepted,
    /// Declined on another device.
    Declined,
    /// Busy on another device.
    Busy,
    /// The caller may not call us (a message request we haven't accepted).
    NeedPermission,
}

/// What a calling engine needs to secure a 1:1 call: both identity keys
/// (the 32 key bytes, without the type byte) and our own device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallKeys {
    pub ours: Vec<u8>,
    pub theirs: Vec<u8>,
    pub device: u32,
}

/// A relay (TURN) server for calls, with short-lived credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallRelay {
    pub username: String,
    pub password: String,
    pub urls: Vec<String>,
    /// The same with IP addresses, checked against `hostname`.
    pub urls_with_ips: Vec<String>,
    pub hostname: Option<String>,
}

/// A call link as another of our devices tells of it: in a sync message,
/// or Signal's storage service (`CallLinkRecord`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedLink {
    pub root_key: Vec<u8>,
    /// Empty: that device isn't its admin.
    pub passkey: Vec<u8>,
    /// When that device deleted it (ms); 0: it didn't.
    pub deleted_at: u64,
}

/// Both keys open the link: neither is for a log.
impl std::fmt::Debug for SyncedLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not translated: for the log.
        write!(f, "SyncedLink(admin: {}, deleted: {})", !self.passkey.is_empty(), self.deleted_at != 0)
    }
}

/// What a group call needs: Signal's token showing we're in the group (its
/// call server checks it), each member's id encrypted for the group, and our
/// device.
/// Joining or reading a call link (see [`Backend::call_link_auth`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallLinkAuth {
    /// A `CallLinkAuthCredentialPresentation`, serialized.
    pub presentation: Vec<u8>,
    /// The key the call server's send endorsements are checked against
    /// (from Signal's server public params).
    pub endorsement_public_key: Vec<u8>,
}

/// Creating a call link (see [`Backend::call_link_create_auth`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallLinkCreateAuth {
    /// A `CreateCallLinkCredentialPresentation`, serialized.
    pub presentation: Vec<u8>,
    /// The link's `CallLinkPublicParams`, serialized.
    pub public_params: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCallAuth {
    pub proof: Vec<u8>,
    pub members: Vec<(Aci, Vec<u8>)>,
    pub device: u32,
}
