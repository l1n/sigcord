//! Plain, serialisable view models. The GPUI app uses them directly and the
//! Flutter app gets them as JSON over FFI.

use crate::backend::{Attachment, Sticker};
use crate::control::ReactionEmoji;
use crate::emoji::Segment;
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

pub mod chat_flags;
pub mod message;
pub mod people;
pub mod sticker_pack;
pub mod waiting;
pub use message::MessageActions;
pub use people::PersonRef;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerView {
    pub id: String,
    pub name: String,
    pub icon_emoji: Option<String>,
    /// Unread messages in channels that aren't muted.
    pub unread: u32,
    /// Unread messages that mention us (Discord's red badge).
    #[serde(default)]
    pub mentions: u32,
    pub version: u64,
    #[serde(default)]
    pub muted: bool,
    /// The rail's count: mentions for a server, every unread message for
    /// Home (see [`Badge`]).
    #[serde(default)]
    pub badge: Option<Badge>,
    /// Home's: who its badge is of, in place of its icon ([`waiting`]).
    /// Where the badge isn't drawn (it's open), nor are they.
    #[serde(default)]
    pub waiting: waiting::Waiting,
    /// How a screen reader says it (`spoken::server`).
    #[serde(default)]
    pub spoken: String,
}

/// A count on a server or a chat, as Discord draws it: red, "99+" at
/// most. Servers and their channels count mentions; Home and plain Signal
/// chats (DMs and groups) count every unread message, mentions alone once
/// muted. The apps draw it as it is (and not on what's open).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    /// "mention" or "unread": what it counts.
    pub kind: String,
    /// "3", "99+".
    pub text: String,
}

impl Badge {
    fn of(kind: &str, n: u32) -> Option<Badge> {
        (n > 0).then(|| Badge { kind: kind.into(), text: if n > 99 { "99+".into() } else { n.to_string() } })
    }

    /// A server's (`home`: the Signal home's) badge on the rail.
    pub fn for_server(home: bool, unread: u32, mentions: u32) -> Option<Badge> {
        if home {
            Badge::of("unread", unread.max(mentions))
        } else {
            Badge::of("mention", mentions)
        }
    }

    /// A channel's or chat's badge in a list.
    pub fn for_channel(c: &ChannelView) -> Option<Badge> {
        if (c.kind == "group" || c.kind == "dm") && !c.muted {
            Badge::of("unread", c.unread.max(c.mentions))
        } else {
            Badge::of("mention", c.mentions)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelTree {
    pub server: String,
    pub name: String,
    pub categories: Vec<CategoryView>,
    pub permissions: Vec<String>,
    pub is_owner: bool,
    pub can_manage: bool,
    /// What we may do here, administrators' and the owner's powers
    /// expanded: read these, not `permissions`.
    #[serde(default)]
    pub can: crate::admin_view::Can,
    /// The settings pages we may use.
    #[serde(default)]
    pub caps: crate::admin_view::ServerCaps,
    /// We're timed out in this server until then (ms).
    #[serde(default)]
    pub timed_out_until: Option<u64>,
    /// The server's rules, and whether we must agree before posting.
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub must_agree: bool,
    /// Onboarding's required questions wait for our answers (see
    /// [`crate::client::Client::onboarding`]).
    #[serde(default)]
    pub must_onboard: bool,
    /// AutoMod's words, for people who manage the server (empty for others).
    #[serde(default)]
    pub automod_words: Vec<String>,
    /// "off", "approval" or "open".
    #[serde(default)]
    pub invites: String,
    /// The invite link to share, for people who may invite.
    #[serde(default)]
    pub invite_link: Option<String>,
    /// The link's limits, and whether it works just now (on, not expired,
    /// not used up).
    #[serde(default)]
    pub invite_expires_at: Option<u64>,
    #[serde(default)]
    pub invite_max_uses: Option<u32>,
    #[serde(default)]
    pub invite_uses: u32,
    #[serde(default)]
    pub invite_live: bool,
    /// The link's limits in words, while it's on.
    #[serde(default)]
    pub invite_status: Option<crate::admin_view::InviteStatus>,
    /// How many are asking to join, for people who may let them in.
    #[serde(default)]
    pub join_requests: usize,
    /// The server's invite codes, for people who may invite.
    #[serde(default)]
    pub invite_codes: Vec<InviteCodeView>,
    /// Mark As Read is in the server's menu, to use: a channel we're in
    /// has something to read ([`chat_flags::server_to_read`], what
    /// [`crate::client::Client::mark_server_read`] reads). Never Home.
    #[serde(default)]
    pub can_mark_read: bool,
    /// Leave Server is in its menus: a server, not Home, and not ours
    /// (the owner hands it on first, Transfer Ownership). Both apps
    /// worked it out from `server` and `is_owner`.
    #[serde(default)]
    pub can_leave: bool,
}

/// One of a server's invite codes (Discord's invites).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InviteCodeView {
    pub code: String,
    /// The link to share: the server's Signal link carrying the code. None
    /// while the server's link is off.
    pub url: Option<String>,
    pub by: String,
    pub by_name: String,
    pub mine: bool,
    pub created_at: u64,
    pub expires_at: Option<u64>,
    pub max_uses: Option<u32>,
    pub uses: u32,
    /// Not expired or used up.
    pub live: bool,
    /// Its limits in words.
    #[serde(default)]
    pub status: crate::admin_view::InviteStatus,
}

/// A profile card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileView {
    pub aci: String,
    /// What we call them (nickname, contact name, or profile name).
    pub name: String,
    /// The name on their Signal profile.
    pub profile_name: String,
    pub about: String,
    pub about_emoji: String,
    pub has_avatar: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoleMentionView {
    pub name: String,
    pub color: Option<u32>,
}

/// A channel permission override, for the channel's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverrideView {
    /// "everyone", "role" or "member".
    pub kind: String,
    /// The role's or member's id (empty for everyone).
    pub id: String,
    pub name: String,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

/// Someone asking to join a server through its invite link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JoinRequestView {
    pub aci: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryView {
    pub id: Option<String>,
    pub name: String,
    pub channels: Vec<ChannelView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelView {
    pub id: String,
    /// Base64 Signal group id; what message calls take.
    pub group: String,
    pub name: String,
    pub topic: String,
    /// "text", "announcement", "group" (a plain Signal group) or "dm" (a
    /// 1:1 chat).
    pub kind: String,
    pub unread: u32,
    /// Unread messages that mention us.
    #[serde(default)]
    pub mentions: u32,
    pub can_send: bool,
    /// Why we can't post here, in the words core refuses a send with
    /// (`ClientError::user_text`), for the composer's place; None when we
    /// can. The apps wrote their own ("You don't have permission to send
    /// messages here" on the computer, "You are not in this channel yet"
    /// on the phone, for the same chat).
    #[serde(default)]
    pub send_refusal: Option<String>,
    /// Its count in the channel list (see [`Badge`]).
    #[serde(default)]
    pub badge: Option<Badge>,
    /// We may react here.
    #[serde(default)]
    pub can_react: bool,
    /// We're actually in the Signal group (an admin may not have added us yet).
    pub joined: bool,
    /// Role-gated.
    pub locked: bool,
    pub last_activity: u64,
    /// Only followers are in its group.
    #[serde(default)]
    pub opt_in: bool,
    /// We follow it (opt-in channels).
    #[serde(default)]
    pub following: bool,
    /// Follow is offered (the row's chip, the phone's channel sheet): an
    /// opt-in channel we can see and don't follow yet
    /// ([`crate::manifest::Manifest::can_follow`]). Not `!locked`: a
    /// role-gated channel is followed by its role's members, and a channel
    /// manager sees ones they can't follow.
    #[serde(default)]
    pub can_follow: bool,
    /// Followed (an opt-in channel), and its group is still adding us: the
    /// list says it's on its way rather than offering to open it.
    #[serde(default)]
    pub follow_waiting: bool,
    /// Why it can't be opened yet, while we're not in its group: the
    /// row's tip, and what tapping it says (`join_words::join_note`).
    #[serde(default)]
    pub join_note: Option<String>,
    /// The group's disappearing-messages timer, in seconds.
    #[serde(default)]
    pub disappearing: Option<u32>,
    /// Muted (here or for its whole server): no unread dot, and
    /// notifications only for mentions.
    #[serde(default)]
    pub muted: bool,
    /// Someone we haven't accepted wrote or called in this 1:1 chat: show
    /// Accept, Block and Delete. Until accepted they get no read receipts
    /// or typing.
    #[serde(default)]
    pub request: bool,
    /// A 1:1 chat with someone we've blocked.
    #[serde(default)]
    pub blocked: bool,
    /// A 1:1 chat we may call from: not Note to Self, not someone blocked,
    /// not a message request we haven't accepted (Signal doesn't call
    /// those either).
    #[serde(default)]
    pub can_call: bool,
    /// An admin ended its Signal group, for good: no call to start in it
    /// either (docs/design/ended-groups.md).
    #[serde(default)]
    pub ended: bool,
    /// A 1:1 chat whose person's safety number changed since we last
    /// acknowledged it (a new phone, or someone in the middle).
    #[serde(default)]
    pub safety_changed: bool,
    /// A bridge carries it (`engine/bridge.rs`): the mark after its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridged: Option<crate::name_tag::NameTag>,
    /// Age-restricted, and (`age_gate`) we haven't said we're 18 or over
    /// yet: show a gate with [`crate::client::Client::confirm_age`]
    /// instead of its messages.
    #[serde(default)]
    pub age_restricted: bool,
    #[serde(default)]
    pub age_gate: bool,
    /// A forum's tags (kind is "forum" or "media").
    #[serde(default)]
    pub tags: Vec<String>,
    /// Slowmode seconds (0: off), and how long until we may post again.
    #[serde(default)]
    pub slowmode: u32,
    #[serde(default)]
    pub slowmode_wait: u32,
    /// Slowmode is on here but doesn't hold us (we manage channels), so
    /// the apps say so instead of counting down.
    #[serde(default)]
    pub slowmode_exempt: bool,
    /// A stage (kind "stage"): who's on it now (ACIs). Everyone else in
    /// its call listens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speakers: Vec<String>,
    /// We may bring people onto this stage and send them down.
    #[serde(default)]
    pub stage_moderator: bool,
    /// Plain chats, as Signal on the phone has them (read from its storage
    /// service, never written): pinned, archived, and marked unread (until
    /// read here). Marked unread here too, any chat (Mark Unread).
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub marked_unread: bool,
    /// Signal's Report Spam is in its menu: a 1:1 chat (not Note to Self)
    /// or a plain group, never a server's channel. Who it reports is
    /// [`crate::client::Client::spam_target`]'s (see DESIGN.md, Reporting).
    #[serde(default)]
    pub can_report_spam: bool,
    /// Block (or Unblock, when `blocked`) is in its menu: a 1:1 chat with
    /// someone else, never Note to Self, a group or a server's channel.
    #[serde(default)]
    pub can_block: bool,
    /// It has a safety number to compare: a 1:1 chat with someone else
    /// (Note to Self has none).
    #[serde(default)]
    pub has_safety_number: bool,
    /// Delete Chat is in its menu: a 1:1 chat, Note to Self too, as in
    /// Signal ([`crate::client::Client::delete_chat`] forgets it and its
    /// history on this device).
    #[serde(default)]
    pub can_delete_chat: bool,
    /// We may change its disappearing-messages timer: a 1:1 chat, Note to
    /// Self too, but not with someone blocked or a request we haven't
    /// accepted (the change is a message to them).
    #[serde(default)]
    pub can_set_timer: bool,
    /// Mark As Read is in its menu: there's something to read
    /// ([`chat_flags::can_mark_read`]).
    #[serde(default)]
    pub can_mark_read: bool,
    /// Mark Unread is in its menu instead: nothing to read, so marking it
    /// does something ([`chat_flags::can_mark_unread`]).
    #[serde(default)]
    pub can_mark_unread: bool,
    /// Note to Self: drawn with a note, as Signal draws it, not our own
    /// picture.
    #[serde(default)]
    pub note_to_self: bool,
    /// Its disappearing timer where we can't change it here, in words:
    /// how long, and what would let us ([`chat_flags::timer_note`]). For
    /// the timer's badge and the phone's menus.
    #[serde(default)]
    pub timer_note: Option<String>,
    /// How a screen reader says it in its list (`spoken::channel`).
    #[serde(default)]
    pub spoken: String,
}

/// Home's list of plain chats (see [`crate::client::Client::home`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HomeView {
    /// Signal's chat folders as tabs, in Signal's order, "All" (id "")
    /// among them. Empty without custom folders.
    pub folders: Vec<FolderTab>,
    /// The folder shown ("" for All).
    pub folder: String,
    /// Its chats: pinned ones first, in Signal's order, then newest first.
    /// No archived chats.
    pub chats: Vec<ChannelView>,
    /// Archived chats, newest first, for behind an "Archived chats" entry.
    pub archived: Vec<ChannelView>,
    /// That entry: "Archived chats (2)".
    #[serde(default)]
    pub archived_label: String,
    /// Unread messages in archived chats that aren't muted.
    pub archived_unread: u32,
    /// "Hide and mute plain Signal chats" is on.
    pub hide_plain: bool,
    /// It's on and the chats weren't asked for: no chats, folders or
    /// archive, just `hidden_count`, and `hidden_line` saying so.
    pub hidden: bool,
    pub hidden_count: u32,
    /// "3 plain Signal chats are hidden and muted." while `hidden`, else
    /// empty ([`crate::chats::hidden_line`]).
    #[serde(default)]
    pub hidden_line: String,
    /// What we changed in servers that Signal hasn't taken yet, above the
    /// chats ([`crate::unfinished`]), with [`crate::Client::retry_unfinished`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished: Option<crate::removals::RemovingView>,
    /// Scheduled messages that weren't sent, in any chat, one that's gone
    /// too, or that couldn't be read back: the line that opens them all
    /// ([`crate::Client::scheduled`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<String>,
}

/// One of Signal's chat folders, as a tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FolderTab {
    pub id: String,
    pub name: String,
    /// Chats in it with something unread (muted ones aside).
    pub unread: u32,
}

/// A search result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub message: MessageView,
    /// "#general · Night Owls", or the group's name.
    pub title: String,
    pub server: Option<String>,
    /// What stands in for or goes with its text, as the inbox's
    /// (`inbox_words::preview`): "Poll: Lunch?", "2 attachments".
    #[serde(default)]
    pub preview: Option<String>,
}

/// How much a channel or server notifies (Discord's levels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    /// Inherit: a channel takes its server's level; a server or plain
    /// group notifies for every message.
    #[default]
    Default,
    All,
    Mentions,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifySetting {
    #[serde(default)]
    pub level: NotifyLevel,
    /// Muted until then (ms); `u64::MAX` for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted_until: Option<u64>,
}

/// Something to tell the user about: a new message from someone else that
/// the notification settings and Do Not Disturb let through, its text
/// hidden if AutoMod flagged it. The apps show what
/// [`crate::notify_fold::fold`] makes of them (read back leniently: a
/// missing field is its default).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notification {
    pub group: String,
    /// The server, for a server channel.
    pub server: Option<String>,
    /// "#general · Night Owls", or the group's name.
    pub title: String,
    pub author: String,
    pub author_name: String,
    /// A short plain-text preview.
    pub body: String,
    pub sent_at: u64,
    /// It mentions us.
    pub mention: bool,
    /// It's a message request.
    #[serde(default)]
    pub request: bool,
    /// It's a reminder that this event (id) is starting.
    #[serde(default)]
    pub event: Option<String>,
    /// A 1:1 chat (else a group or channel).
    #[serde(default)]
    pub direct: bool,
    /// We may post there (not an announcement-only group we don't run).
    #[serde(default)]
    pub can_send: bool,
    /// Posted through a webhook or a bridge: the name it was posted as
    /// (`author_name` says it too, and `body` leaves out its header).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook: Option<String>,
    /// The picture its host sent for that name, fetched like an
    /// attachment: the notification's photo instead of the host's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_avatar: Option<Attachment>,
    /// The chat's read marker then (ms): what notified before it has been
    /// seen (`notify_fold` counts from it).
    pub read_up_to: u64,
    /// Another of our devices is in use, and may well read it now: it waits
    /// a little first ([`crate::notify_fold::ELSEWHERE_MS`]). Not a call's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wait: bool,
    /// Not a message: the chat was read up to `read_up_to`, here or on
    /// another of our devices, and this many of its messages are still
    /// unread. In order with the messages, so [`crate::notify_fold::fold`]
    /// can take down what's read and never show it later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<u32>,
    /// Not a message: `author`, called this till now, is `author_name`. In
    /// order with the messages, as `read` is: what's up says the new name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed: Option<String>,
    /// Not a message: the reactions to our message sent at `sent_at` that
    /// nobody has looked at, all of them in `body` (see
    /// `engine/reaction_notes.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reacted: Option<Reacted>,
    /// Not a message: shown as it is, by itself (a scheduled message that
    /// didn't go: [`crate::scheduled::not_sent`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Box<crate::notify_fold::Shown>>,
}

/// What's new about the reactions to a message of ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reacted {
    /// None is left, or they've been looked at.
    Gone,
    /// Only fewer, or someone's name.
    Again,
    /// Another, after the first.
    More,
    /// The first.
    New,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemberList {
    pub sections: Vec<MemberSection>,
    pub roles: Vec<RoleView>,
    pub bans: Vec<String>,
    /// People Signal's groups may still hold though they were taken out,
    /// for those who may take people out (`crate::removals`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removing: Option<crate::removals::RemovingView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemberSection {
    pub title: String,
    pub color: Option<u32>,
    /// Those who aren't here, whatever it's called: drawn fainter.
    #[serde(default)]
    pub offline: bool,
    pub members: Vec<MemberView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemberView {
    pub aci: String,
    pub name: String,
    pub color: Option<u32>,
    pub roles: Vec<String>,
    pub label: Option<String>,
    /// Shown by the name: the emoji of their highest role that has one
    /// (Discord's role icon).
    #[serde(default)]
    pub badge_emoji: Option<String>,
    /// The line under the name when they set no status: their top role's
    /// name and which app they use ("Moderator · sigcord", "Signal app"):
    /// `menu_words::sub_line`.
    #[serde(default)]
    pub sub_line: String,
    /// We've seen them run sigcord. False: we haven't, not that they don't.
    pub uses_client: bool,
    pub is_owner: bool,
    pub syncs: bool,
    /// Which app they use, in words ("Uses sigcord"):
    /// `menu_words::client_line`.
    #[serde(default)]
    pub client_line: String,
    /// Timed out until then (ms).
    #[serde(default)]
    pub timed_out_until: Option<u64>,
    /// "online", "idle", "dnd", "offline", or "" when they don't share it.
    #[serde(default)]
    pub presence: String,
    /// Their custom status.
    #[serde(default)]
    pub status_text: Option<String>,
    #[serde(default)]
    pub status_emoji: Option<String>,
    /// How a screen reader says them in the list (`spoken::member`).
    #[serde(default)]
    pub spoken: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleView {
    pub id: String,
    pub name: String,
    pub color: u32,
    pub emoji: Option<String>,
    pub position: i32,
    pub permissions: Vec<String>,
    pub hoist: bool,
    /// Anyone may @mention it.
    #[serde(default)]
    pub mentionable: bool,
    /// May be offered in onboarding (gives nothing beyond @everyone but
    /// sending and reacting).
    #[serde(default)]
    pub self_assignable: bool,
    pub members: u32,
    /// We may edit or delete it (`admin_view::role_editable`).
    #[serde(default)]
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageView {
    pub group: String,
    pub author: String,
    pub author_name: String,
    pub author_color: Option<u32>,
    pub sent_at: u64,
    /// The text as shown: mentions as "@Name", without formatting. What's
    /// behind a spoiler is in it: see `line`.
    pub body: String,
    /// What stands for it in a line somewhere else, where that isn't its
    /// `body`: its hidden words covered, or a word for what it is
    /// ([`crate::message_line::of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    pub segments: Vec<Segment>,
    /// The text with formatting and mentions, for display.
    #[serde(default)]
    pub spans: Vec<crate::rich::Span>,
    /// For each line of `spans`, whether it starts at the right edge.
    /// Empty for a text without Arabic or Hebrew in it, as nearly all are:
    /// it's drawn as if this weren't there (docs/design/right-to-left.md).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub right_to_left: Vec<bool>,
    /// For a post from Discord: the headings, quotes, lists and code its
    /// `spans` stand in, top to bottom. Empty for words alone and for
    /// everything else, which draw the spans by themselves. Lists, search
    /// and the like do so for all: between two blocks are a line break and
    /// what stands before a list's item (docs/design/bridges-markdown.md).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<crate::discord::TextBlock>,
    #[serde(default)]
    pub mentions_me: bool,
    /// Passed on from a followed announcement channel: "Server #channel ·
    /// Author" (the body is the post alone).
    #[serde(default)]
    pub crosspost: Option<String>,
    /// Posted through a webhook or a bridge: the name to show (with `tag`)
    /// instead of its host's.
    #[serde(default)]
    pub webhook: Option<String>,
    /// The picture its host sent for that name (a bridged Discord
    /// author's avatar), fetched like an attachment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_avatar: Option<Attachment>,
    /// For a bridged post, what it was bridged from ("Discord"), for its
    /// author's card; none for a webhook's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridged_from: Option<String>,
    /// What's after the name: APP for a webhook's post, the service's mark
    /// for a bridged one. From the two above ([`crate::name_tag::of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<crate::name_tag::NameTag>,
    /// Shared from before we joined (by another member's app), not
    /// received through Signal.
    #[serde(default)]
    pub imported: bool,
    /// The line that started an activity: shown as a card with Join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<crate::activity::Started>,
    /// @everyone/@here (as "everyone") and @Role mentions that count, to
    /// highlight "@Name" in the text.
    #[serde(default)]
    pub group_mentions: Vec<RoleMentionView>,
    /// The text as typed, formatting markers and `<@aci>` mentions
    /// included: what to put in the box to edit it.
    #[serde(default)]
    pub source: String,
    pub quote: Option<QuoteView>,
    pub sticker: Option<Sticker>,
    /// Each with its `kind` in JSON (see [`crate::media::kind`]).
    #[serde(serialize_with = "message::attachments_with_kinds")]
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<ReactionView>,
    pub edited: bool,
    pub deleted: bool,
    pub is_me: bool,
    /// What we may do to it here: the apps offer these and nothing else
    /// (see DESIGN.md, The message view).
    #[serde(default)]
    pub actions: MessageActions,
    /// It goes on under the message before it in the list, with no name
    /// or picture of its own (Discord's grouping): see
    /// [`message::continues`]. The apps still start a group at their NEW
    /// line.
    #[serde(default)]
    pub grouped: bool,
    /// Its text is nothing but a few emoji: drawn large.
    #[serde(default)]
    pub jumbo: bool,
    /// Disappearing messages: seconds it lives once seen.
    #[serde(default)]
    pub expires_in: Option<u32>,
    /// When it will disappear (ms); `None` until its timer starts.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// View-once media: no text, files or previews, only [`OnceView`].
    #[serde(default)]
    pub view_once: bool,
    /// How view-once media shows (see DESIGN.md, View-once media).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<OnceView>,
    /// Ours, viewed or played by someone (see DESIGN.md, Viewed receipts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewed: Option<ViewedView>,
    #[serde(default)]
    pub poll: Option<PollView>,
    #[serde(default)]
    pub pinned: bool,
    /// Link previews; an image is fetched like an attachment. Each with
    /// its `host` and `display_title` in JSON (see
    /// [`crate::backend::LinkPreview::host`]).
    #[serde(default, serialize_with = "message::previews_with_words")]
    pub previews: Vec<crate::backend::LinkPreview>,
    /// The video of the first of those cards, played in it: the message it
    /// came as, which has no row of its own (docs/design/card-videos.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_video: Option<Box<MessageView>>,
    /// AutoMod would have blocked it (sent from an app without the filter):
    /// show it hidden behind a click.
    #[serde(default)]
    pub flagged: bool,
    /// A call's line rather than a message: show `text` as Signal does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallView>,
    /// A bot's buttons under the message (press with `Client::press_button`),
    /// each select menu with its `rule` and `max_picks` in the JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty", serialize_with = "message::buttons_with_rules")]
    pub buttons: Vec<crate::control::Button>,
    /// A bot's answer only we can see (Discord's ephemeral reply): kept in
    /// memory until dismissed or the app restarts.
    #[serde(default)]
    pub ephemeral: bool,
    /// Ours, still on its way out (its files uploading, or failed): show
    /// progress, or "Couldn't send" with Retry and Delete. Its files go by
    /// local ids until they're up (see DESIGN.md, Sending files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sending: Option<crate::outbox::SendingView>,
    /// A thread hangs off this message.
    #[serde(default)]
    pub thread: Option<ThreadView>,
    /// A shared contact, payment, gift badge, story reply or reaction, or
    /// a message from a newer Signal: its lines (see [`crate::special`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<crate::special::SpecialView>,
    /// How a screen reader says it (`spoken::message`).
    #[serde(default)]
    pub spoken: crate::spoken::Said,
}

/// A thread, for a channel's thread list or the chip on its root message.
/// Counts cover the history loaded so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThreadView {
    pub id: String,
    pub name: String,
    pub group: String,
    pub root_author: String,
    pub root_sent_at: u64,
    pub created_by_name: String,
    pub count: u32,
    pub last_at: u64,
    pub archived: bool,
    /// We may rename, archive or delete it.
    pub can_manage: bool,
    /// A forum post's tags.
    pub tags: Vec<String>,
    /// A media post's image or video (the root message's first), for the
    /// gallery, with its `kind` in JSON.
    #[serde(default, serialize_with = "message::cover_with_kind")]
    pub cover: Option<crate::backend::Attachment>,
    /// The start of the root message, for a forum's post list.
    pub preview: String,
    /// A new post of ours still on its way, or failed: only we have it,
    /// and its thread is made once it has gone (see DESIGN.md, Sending
    /// files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sending: Option<crate::outbox::SendingView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PollView {
    pub question: String,
    pub allow_multiple: bool,
    /// Closed by its author: no more votes.
    pub ended: bool,
    pub options: Vec<PollOptionView>,
    /// People with a vote in.
    pub voters: u32,
    /// What the card says around its options (crate::poll_words).
    #[serde(default)]
    pub words: crate::poll_words::PollWords,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PollOptionView {
    pub text: String,
    pub votes: u32,
    /// Of the people who voted, the share who picked this (0 to 100,
    /// rounded): with several choices allowed they add up to more than 100.
    /// Every app shows this one, not a share of its own working.
    #[serde(default)]
    pub percent: u8,
    /// We voted for it.
    pub me: bool,
    pub voters: Vec<String>,
    /// The same people, for the list of votes.
    #[serde(default)]
    pub people: Vec<PersonRef>,
    /// Our vote once it's tapped (crate::poll_words::next_vote).
    #[serde(default)]
    pub vote: Vec<u32>,
    /// Its tooltip: who voted for it, or "No votes yet".
    #[serde(default)]
    pub tip: String,
}

/// `votes` of `voters` as a whole percent, rounded half up (0 with no
/// voters).
pub fn poll_percent(votes: u32, voters: u32) -> u8 {
    if voters == 0 {
        return 0;
    }
    let (v, n) = (votes.min(voters) as u64, voters as u64);
    ((v * 200 + n) / (2 * n)) as u8
}

/// A view-once message's bubble, as Signal's apps show one: "View photo"
/// (or video) until it's opened, "Viewed" after, and ours as "Photo" (or
/// "Video"), which we can't open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnceView {
    /// A video (else a photo).
    #[serde(default)]
    pub video: bool,
    pub state: OnceState,
    /// What the bubble says: "View photo", "View video", "Viewed",
    /// "Photo" or "Video".
    #[serde(default)]
    pub label: String,
}

impl OnceView {
    pub fn new(video: bool, state: OnceState) -> Self {
        let label = match state {
            OnceState::Unopened if video => tr!("View video", in "a button on a message that can be opened once"),
            OnceState::Unopened => tr!("View photo", in "a button on a message that can be opened once"),
            OnceState::Sent if video => tr!("Video", in "a message of yours that they can open once"),
            OnceState::Sent => tr!("Photo", in "a message of yours that they can open once"),
            OnceState::Viewed => tr!("Viewed", in "a photo or video that could be opened once, and was"),
        };
        OnceView { video, state, label: label.into() }
    }
}

/// Our view-once media or voice message, once someone has viewed or
/// played it (Signal's viewed receipts): the mark beside it. Signal shows
/// it as a played dot on a voice message, "Viewed" on view-once media
/// (Android), and "Viewed by" in message details; we have no details
/// screen, so a group's mark names who.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewedView {
    /// A voice message: "Played" (else "Viewed").
    pub played: bool,
    /// "Viewed" or "Played" in a 1:1 chat; in a group, with who:
    /// "Played by Ada", "Viewed by Ada and Bo", "Viewed by Ada and 3 others".
    pub label: String,
    /// The same with everyone named: the tooltip, and for a screen reader.
    #[serde(default)]
    pub spoken: String,
    /// Everyone who has, by name (Signal's message details list them).
    pub by: Vec<String>,
    /// The same people, for the list of them.
    #[serde(default)]
    pub people: Vec<PersonRef>,
}

impl ViewedView {
    pub fn new(played: bool, one_to_one: bool, people: Vec<PersonRef>) -> Self {
        let by: Vec<String> = people.iter().map(|p| p.name.clone()).collect();
        let plain = || if played { tr!("Played", in "under a voice message of ours: they played it") } else { tr!("Viewed", in "under a photo of ours that can be seen once: they opened it") }.to_string();
        let with = |names: &str| if played { tr!("Played by {names}", in "under a voice message of ours") } else { tr!("Viewed by {names}", in "under a photo of ours that can be seen once") };
        let label = match (one_to_one, by.as_slice()) {
            (true, _) | (_, []) => plain(),
            (false, [_] | [_, _]) => with(&lang::list(&by)),
            (false, [first, rest @ ..]) => with(&tr_n!(n = rest.len(), "{name} and 1 other", "{name} and {n} others", in "who opened a message: the first, and how many more", name = first)),
        };
        let spoken = if by.is_empty() { plain() } else { with(&lang::commas(&by)) };
        ViewedView { played, label, spoken, by, people }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnceState {
    /// Someone else's, ours to open once (`Client::open_view_once`).
    Unopened,
    /// Opened, here or on another of our devices, or expired unopened.
    Viewed,
    /// Ours.
    Sent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuoteView {
    pub author: String,
    pub author_name: String,
    pub sent_at: u64,
    pub text: String,
    /// Posted through a webhook or a bridge: the name isn't `author`'s,
    /// so theirs isn't the menu to open on it.
    #[serde(default)]
    pub webhook: bool,
    /// What's after that name, as on the post itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<crate::name_tag::NameTag>,
    /// A private reply's: the chat the original is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<QuotedIn>,
}

/// Where a private reply's original is, to name it and to go there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedIn {
    /// Base64.
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// "#general · Night Owls", or the group's name.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReactionView {
    pub emoji: ReactionEmoji,
    /// "👍" or ":party_parrot:".
    pub label: String,
    /// Image to draw for a custom emoji.
    pub custom: Option<Segment>,
    /// Twemoji image names (best first) for a standard emoji; empty for
    /// custom ones.
    #[serde(default)]
    pub twemoji: Vec<String>,
    /// What official Signal clients show.
    pub fallback: String,
    /// Everyone's, super reactions included (as Discord counts).
    pub count: u32,
    pub me: bool,
    /// Their names, for the tooltip.
    pub users: Vec<String>,
    /// The same people, for the list of who reacted.
    #[serde(default)]
    pub people: Vec<PersonRef>,
    /// Super reactions: how many, whether ours is one, and whose.
    #[serde(default)]
    pub burst_count: u32,
    #[serde(default)]
    pub me_burst: bool,
    #[serde(default)]
    pub burst_users: Vec<String>,
    #[serde(default)]
    pub burst_people: Vec<PersonRef>,
}

/// A scheduled event, for a server's Events list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub start: u64,
    pub end: Option<u64>,
    /// In a channel (its id and name), or at a place.
    pub channel: Option<String>,
    pub channel_name: Option<String>,
    /// Its channel's kind, as the channel editor's keys ("text", "voice",
    /// "stage", "forum", …), for the icon the card draws beside the name:
    /// both apps drew "#" for every channel, a voice channel's too.
    #[serde(default)]
    pub channel_kind: Option<String>,
    pub location: Option<String>,
    pub creator: String,
    pub creator_name: String,
    pub interested: u32,
    pub me_interested: bool,
    /// "scheduled", "live", "ended" or "cancelled".
    pub status: String,
    /// We may edit or delete it.
    pub can_manage: bool,
}

/// One audit log line: who did what to what, when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AuditView {
    pub at: u64,
    pub by: String,
    pub by_name: String,
    /// "channel_create", "member_kick", "role_update", ...
    pub kind: String,
    pub target: String,
    pub detail: String,
    /// Who did what to whom, and why if they said: one line, its names bold
    /// (see `admin_view::audit_words`).
    #[serde(default)]
    pub line: lang::Line,
    /// What's under it: this, or `admin_view::audit_until` of `until`.
    #[serde(default)]
    pub detail_label: String,
    #[serde(default)]
    pub until: Option<u64>,
    /// Its filter group (`admin_view::AUDIT_GROUPS`).
    #[serde(default)]
    pub group: String,
    /// The moderator's reason, if they gave one (the line ends with it).
    #[serde(default)]
    pub reason: String,
}

/// A server's onboarding questions, with our answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OnboardingView {
    pub questions: Vec<OnboardingQuestionView>,
    /// We've answered (or skipped) it.
    pub done: bool,
    /// Some question must be answered before posting.
    pub required: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OnboardingQuestionView {
    pub id: String,
    pub title: String,
    pub multiple: bool,
    pub required: bool,
    pub options: Vec<OnboardingOptionView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OnboardingOptionView {
    pub id: String,
    pub label: String,
    pub description: String,
    pub emoji: Option<String>,
    pub selected: bool,
    /// Names of the roles and channels it gives, and their ids.
    pub roles: Vec<String>,
    pub channels: Vec<String>,
    #[serde(default)]
    pub role_ids: Vec<String>,
    #[serde(default)]
    pub channel_ids: Vec<String>,
}

/// An announcement channel followed into one of a server's channels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FollowView {
    pub id: String,
    /// "Server #channel" it comes from.
    pub source: String,
    /// Our channel's name.
    pub target: String,
    /// Whose app passes posts on.
    pub by: String,
    pub mine: bool,
}

/// An incoming webhook.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebhookView {
    pub id: String,
    pub name: String,
    pub channel: String,
    pub channel_name: String,
    pub host: String,
    pub host_name: String,
    /// Where its host takes posts, if it has said: the URL is this, then
    /// `/api/webhooks/{id}/{token}` (the token is only shown when made).
    pub base_url: Option<String>,
    pub created_by_name: String,
    /// Its line in the list, the same on both apps: "Posts in #general ·
    /// Hosted by Ada", " (offline)" while its host hasn't said where it
    /// takes posts; no "#" for a voice channel. The computer wrote "Posts
    /// in #…", the phone "#… · hosted by … (not taking posts)".
    #[serde(default)]
    pub line: String,
    /// "Made by Owner".
    #[serde(default)]
    pub made_by: String,
}

/// A member who hosts webhooks, and where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebhookHostView {
    pub aci: String,
    pub name: String,
    pub base_url: String,
}

/// A slash command someone used, for the bot that answers it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    /// Used in a 1:1 chat with the bot (Discord's DM and user-installed
    /// contexts): there's no server or channel, and the answer goes back
    /// 1:1. Buttons and forms need a server, so answers are text.
    #[serde(default)]
    pub private: bool,
    pub server: String,
    pub server_name: String,
    /// The channel's group (base64), and its name.
    pub group: String,
    pub channel: String,
    pub command: String,
    /// What followed the command, trimmed.
    pub args: String,
    /// For a button press: the button's id (`command` is then empty), on
    /// the bot's message `message_author`/`sent_at`.
    #[serde(default)]
    pub button: String,
    #[serde(default)]
    pub message_author: String,
    /// For a form's answers: the form's id (`command` is then empty) and
    /// what was typed in each box.
    #[serde(default)]
    pub modal: String,
    #[serde(default)]
    pub values: std::collections::BTreeMap<String, String>,
    /// For a select menu: the choices picked (their values).
    #[serde(default)]
    pub selected: Vec<String>,
    /// The command's kind: "chat", "message" or "user".
    #[serde(default)]
    pub kind: String,
    /// The message the use replied to (what a message command is used on):
    /// its author, their name, when it was sent and its text.
    #[serde(default)]
    pub target_author: String,
    #[serde(default)]
    pub target_author_name: String,
    #[serde(default)]
    pub target_sent_at: u64,
    #[serde(default)]
    pub target_text: String,
    /// The first member the use @mentions (who a user command is used on).
    #[serde(default)]
    pub target_user: String,
    #[serde(default)]
    pub target_user_name: String,
    /// The command's typed options, by name: the value (ids for members,
    /// channels and roles) and what to show for it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub options: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub option_labels: std::collections::BTreeMap<String, String>,
    /// Why the options don't fit what the command takes ("" if they do):
    /// Signal's apps send whatever was typed. Answer with how to use it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub invalid: String,
    pub author: String,
    pub author_name: String,
    pub sent_at: u64,
}

/// A slash command, for the autocomplete.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CommandView {
    /// From an app we installed (its name), not the server: the use goes
    /// to it 1:1 and its answer is posted here under our name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    pub name: String,
    pub description: String,
    pub usage: String,
    pub bot: String,
    pub bot_name: String,
    /// "chat" (typed), "message" or "user" (from an Apps menu).
    #[serde(default)]
    pub kind: String,
    /// What it takes after its name (Discord's options).
    #[serde(default)]
    pub options: Vec<crate::options::CommandOption>,
    /// Who may use it, and where (role and channel ids; empty: no limit).
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    /// Both, for people: "Everyone", "Moderator, Staff · #bots".
    #[serde(default)]
    pub access: String,
    /// One of sigcord's own (Discord's built-in commands): core runs it,
    /// no bot (see `crate::slash_builtin`). The apps label it "Built-in".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
}

/// A bot's form waiting for us to fill in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModalView {
    pub id: String,
    pub server: String,
    pub server_name: String,
    /// The channel it's about (base64 group) and its name.
    pub group: String,
    pub channel: String,
    pub bot: String,
    pub bot_name: String,
    pub title: String,
    pub fields: Vec<crate::modal::ModalField>,
    /// When the bot stops waiting for answers (ms).
    #[serde(default)]
    pub expires_at: u64,
}

/// A call, as a line in a chat. We can't place or answer calls here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CallView {
    /// "ringing", "missed", "answered", "unanswered" or "started".
    pub state: String,
    pub video: bool,
    /// A group call.
    pub group: bool,
    pub outgoing: bool,
    /// "📞 Missed voice call", "📞 Ada started a group call"…
    pub text: String,
    /// The same without the picture: the chat's line has an icon of its own.
    #[serde(default)]
    pub line: String,
}

/// A GIF we saved to send again (Discord's favourite GIFs). Kept on this
/// device, newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GifView {
    /// A hash of its bytes, so saving the same GIF twice keeps one.
    pub id: String,
    /// The file, to show.
    pub path: String,
    pub content_type: String,
    pub width: u32,
    pub height: u32,
    pub size: u64,
    pub added_at: u64,
    /// The file is encrypted: ask core for its bytes to show it
    /// (`Client::gif_file`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sealed: bool,
}

/// A server listed in a directory channel (Discord's discovery). Preview
/// the link (`Client::preview_invite`) for its member count and whether
/// you're in it, then join it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListingView {
    pub url: String,
    /// The server's name, as listed (empty for a bare link: show the
    /// link's preview title).
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    /// Its name to join by, if it has one.
    pub vanity: Option<String>,
    /// Where it's listed: the directory's server and channel.
    pub directory: String,
    pub channel: String,
    /// The listing's message.
    pub group: String,
    pub author: String,
    pub author_name: String,
    pub sent_at: u64,
}

/// A directory channel we're in (where `Client::post_listing` can post).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DirectoryView {
    pub group: String,
    pub server: String,
    pub channel: String,
}

/// A command being typed, with what it takes: shown above the box.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandHint {
    pub name: String,
    pub description: String,
    /// An installed app's command: where the use goes (see CommandView).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    /// A built-in command (see CommandView).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    #[serde(flatten)]
    pub hint: crate::options::OptionsHint,
}

/// An app (a bot account) listed in one of our directory channels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppListingView {
    /// The bot's account: whoever posted the listing.
    pub bot: String,
    pub name: String,
    pub description: String,
    pub commands: Vec<String>,
    /// Where it's listed: the directory's server and channel.
    pub directory: String,
    pub channel: String,
    pub sent_at: u64,
    /// It works anywhere: we may install it for ourselves (Discord's
    /// user-installed apps) and use its commands in any chat.
    #[serde(default)]
    pub installable: bool,
    /// We've installed it.
    #[serde(default)]
    pub installed: bool,
    /// Activities it offers in calls.
    #[serde(default)]
    pub activities: Vec<crate::activity::ActivityDef>,
    /// Our servers it's in already, and those we could add it to.
    pub added: Vec<String>,
    pub addable: Vec<AppTarget>,
}

/// An activity we may start in a chat: an app's here, or one we installed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityView {
    pub bot: String,
    pub app: String,
    pub name: String,
    pub url: String,
    pub host: String,
}

/// An activity started in a chat in the last hours, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningActivityView {
    pub app: String,
    pub name: String,
    /// The session's link: everyone who opens it is in the same one.
    pub url: String,
    pub host: String,
    pub by: String,
    pub by_name: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppTarget {
    pub server: String,
    pub name: String,
}

/// Someone asking our bot account to join their server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInviteView {
    pub from: String,
    pub from_name: String,
    pub server_name: String,
    pub url: String,
}

/// An app we installed for ourselves: its commands work in any chat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledAppView {
    pub bot: String,
    pub name: String,
    pub description: String,
    pub commands: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::poll_percent;

    #[test]
    fn poll_shares_round_half_up() {
        assert_eq!([poll_percent(0, 0), poll_percent(1, 3), poll_percent(2, 3), poll_percent(1, 8), poll_percent(2, 2)], [0, 33, 67, 13, 100]);
        assert_eq!(poll_percent(5, 2), 100, "never past everyone");
    }
}
