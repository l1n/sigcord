//! What the bridge remembers (`bridge.redb` in the data folder): which
//! sigcord server mirrors which guild, where every bridged message is on
//! each side, and the sticker packs it made of each guild's emoji. That's
//! what makes a copy resumable without duplicates (a Discord id is placed
//! once), what lets edits, deletes, reactions and replies find their
//! message, and what turns an emoji's markup on one side into the other's.

use super::cards::CardKept;
use super::proto::LinkIn;
use guild_core::ids::*;
use guild_core::manifest::Visibility;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Discord message id → where it is on sigcord (JSON [`Placed`]).
const D2S: TableDefinition<u64, &[u8]> = TableDefinition::new("discord_to_signal");
/// (group, sent_at, author; "" for our own posts) → Discord message id.
const S2D: TableDefinition<(&[u8], u64, &str), u64> = TableDefinition::new("signal_to_discord");
/// (Discord message id, side, emoji) → who reacted (JSON list). Side "d":
/// Discord users, whose reaction the bridge's account makes on sigcord;
/// "s": sigcord members, whose reaction Fletcher makes on Discord.
const REACTS: TableDefinition<(u64, &str, &str), &[u8]> = TableDefinition::new("reactions");
/// Discord message id → sigcord's reactions to it (JSON [`SigReactions`]).
const SIG_REACTS: TableDefinition<u64, &[u8]> = TableDefinition::new("signal_reactions");
/// Discord message id → its files on Signal's servers (JSON, a list of
/// [`Kept`] in the order our message has them).
const FILES: TableDefinition<u64, &[u8]> = TableDefinition::new("files");
/// Discord message id → the card its post has on sigcord (JSON [`CardKept`]).
const CARDS: TableDefinition<u64, &[u8]> = TableDefinition::new("cards");
/// Discord message id → its stickers that aren't words (JSON list of Discord's
/// sticker id and when it was sent, as a message of its own; 0: a file of the
/// post's).
const STICKERS: TableDefinition<u64, &[u8]> = TableDefinition::new("stickers");
/// In the order they'll go → live posts' files yet to go up once more (JSON
/// [`Later`]).
const LATER: TableDefinition<u64, &[u8]> = TableDefinition::new("files_later");
/// (Discord custom emoji id, message id) → what's there in its place, until
/// its picture is here (JSON [`StandIn`]).
const STAND_INS: TableDefinition<(u64, u64), &[u8]> = TableDefinition::new("stand_ins");
/// (Discord message id, custom emoji id) → the name here that our account
/// reacted under: it's taken back under that one, whatever it's called now.
const GIVEN_AS: TableDefinition<(u64, u64), &str> = TableDefinition::new("given_as");
const META: TableDefinition<&str, &[u8]> = TableDefinition::new("meta");
/// Its key in `META`, once core has the seals of what was copied before it
/// took them (files.rs).
const SEALS_GIVEN: &str = "seals_given";

/// Where a Discord message is on sigcord.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub group: GroupId,
    /// Who wrote it on sigcord; `None`: our own post of a Discord message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Aci>,
    pub sent_at: u64,
    /// The Discord channel (a thread's parent) and thread it's in.
    pub channel: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    /// Copied as history rather than posted live.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copied: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// What stands in our live post for files that couldn't go with it: an
    /// edit's words have it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<LinkIn>,
    /// It's only a sticker, and an edit gave it words: when our message with
    /// those was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<u64>,
}

impl Placed {
    /// When the message with its words was sent, which its card is on.
    pub fn said_at(&self) -> u64 {
        self.words.unwrap_or(self.sent_at)
    }

    pub fn target(&self, me: &Aci) -> MessageRef {
        MessageRef { group: self.group, author: self.author.clone().unwrap_or_else(|| me.clone()), sent_at: self.sent_at }
    }
}

/// One of a copied message's files, uploaded. No `Debug`: whoever has the
/// attachment's id can open the file.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The attachment's Discord id.
    pub id: u64,
    pub attachment: guild_core::backend::Attachment,
    /// What shows the same file to be the same
    /// (`guild_signalcli::uploads::Seal`).
    pub seal: guild_signalcli::uploads::Seal,
}

/// A live post's file that has yet to go up once more (later.rs).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Later {
    /// Its message on sigcord.
    pub at: MessageRef,
    /// And on Discord, if it's there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord: Option<u64>,
    /// The attachment's Discord id, or if that isn't known its place on the
    /// message.
    pub id: u64,
    pub file: Waiting,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Waiting {
    /// One from Discord, under this name in our folder, and what it's called.
    Ours { here: String, name: String, voice: bool },
    /// A member's: which of the message's it is, and its id at signal-cli.
    Theirs { index: usize, id: String },
}

/// sigcord members' reactions to a bridged message: both of Signal's
/// layers (each person's one Signal reaction, and our overlay of custom
/// emoji and more than one each), merged as our apps merge them, and what
/// Fletcher was last told, so only changes go to Discord.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SigReactions {
    pub state: guild_core::reactions::ReactionState,
    /// Emoji as Discord writes them (`👍`, `<:pog:123>`).
    pub sent: BTreeSet<String>,
}

/// A real emoji that Discord users reacted with here in a custom one's place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StandIn {
    pub near: String,
    pub who: BTreeSet<u64>,
}

/// Guild → the server its admins agreed it may bridge into.
pub type AttachOk = BTreeMap<u64, ServerId>;

/// Who is linked, by guild (its own key, apart from [`State`]: it changes as
/// messages arrive, beside requests).
pub type Links = BTreeMap<u64, GuildLinks>;

/// No `Debug`: which Signal account is whose stays out of the log.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GuildLinks {
    /// The server they're linked for: into another one the guild comes
    /// without them.
    pub server: Option<ServerId>,
    /// Discord person → their Signal account; never one account twice.
    #[serde(default)]
    pub users: BTreeMap<u64, Aci>,
    /// Accounts with a link that's over, until the roles it gave are taken.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub over: BTreeSet<Aci>,
}

/// What the bridge made of each guild's emoji and stickers (its own key,
/// apart from [`State`], since a sync runs beside other requests).
pub type EmojiBook = BTreeMap<u64, GuildEmoji>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuildEmoji {
    /// What the last sync was given (a hash of its ids, names and
    /// flags): the same again changes nothing.
    #[serde(default)]
    pub hash: String,
    /// The sticker packs the bridge made, in the manifest's order.
    #[serde(default)]
    pub packs: Vec<PackState>,
    /// Discord emoji id → what it is here, for each one in a pack.
    #[serde(default)]
    pub emoji: BTreeMap<u64, EmojiState>,
    #[serde(default)]
    pub stickers: BTreeMap<u64, StickerState>,
    #[serde(default, skip_serializing_if = "Guests::is_empty")]
    pub guests: Guests,
}

/// Other guilds' emoji and stickers that came up in this one's messages
/// (guests.rs).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Guests {
    /// Both kinds are in each pack. What's in one and not wanted any more is
    /// only left out of the manifest.
    #[serde(default)]
    pub packs: Vec<PackState>,
    #[serde(default)]
    pub emoji: BTreeMap<u64, EmojiState>,
    #[serde(default)]
    pub stickers: BTreeMap<u64, StickerState>,
    /// Those that an admin took off the server stay off.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub out: BTreeSet<u64>,
}

impl Guests {
    fn is_empty(&self) -> bool {
        *self == Guests::default()
    }

    pub fn place(&self, id: u64) -> Option<(&PackRef, u32)> {
        place(&self.packs, id)
    }

    pub fn pack_ids(&self) -> BTreeSet<String> {
        self.packs.iter().map(|p| p.pack.pack_id.clone()).collect()
    }
}

fn place(packs: &[PackState], id: u64) -> Option<(&PackRef, u32)> {
    packs.iter().find_map(|p| p.items.iter().position(|x| *x == id).map(|i| (&p.pack, i as u32)))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackState {
    pub pack: PackRef,
    /// Discord's stickers rather than its emoji.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stickers: bool,
    /// Discord ids, a sticker each, in sticker id order.
    pub items: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmojiState {
    /// Its name on Discord, and ours.
    pub name: String,
    pub ours: String,
    /// Discord's flag (its markup is `<a:…>`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
    /// Our sticker moves (false for one too big to, kept still).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moves: bool,
    pub fallback: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StickerState {
    pub name: String,
    pub emoji: String,
}

impl GuildEmoji {
    /// Where a Discord id's sticker is: (pack, sticker id).
    pub fn place(&self, id: u64) -> Option<(&PackRef, u32)> {
        place(&self.packs, id)
    }

    /// An emoji that's here, the guild's own or a guest.
    pub fn emoji_here(&self, id: u64) -> Option<&EmojiState> {
        self.emoji.get(&id).or_else(|| self.guests.emoji.get(&id))
    }

    /// The Discord id behind one of our stickers, and whether it's a
    /// Discord sticker (else an emoji).
    pub fn item_at(&self, pack_id: &str, sticker_id: u32) -> Option<(u64, bool)> {
        let p = self.packs.iter().find(|p| p.pack.pack_id == pack_id)?;
        p.items.get(sticker_id as usize).map(|id| (*id, p.stickers))
    }

    /// The Discord emoji one of ours is.
    pub fn discord(&self, ours: &str) -> Option<guild_core::bridge_emoji::DiscordEmoji> {
        self.emoji.iter().chain(&self.guests.emoji).find(|(_, e)| e.ours == ours).map(|(id, e)| guild_core::bridge_emoji::DiscordEmoji { id: *id, name: e.name.clone(), animated: e.animated })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub guilds: BTreeMap<u64, GuildState>,
    /// Guilds detached from a server that's still there: its roles and the
    /// channels they open stay, kept by nobody, and have to be known for the
    /// bridge's if the guild goes into it again (roles.rs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub left: BTreeMap<u64, GuildState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuildState {
    pub server: ServerId,
    /// What the server was made with and no Discord one has taken yet: the
    /// first category and text channel mirrored take them over.
    #[serde(default)]
    pub spare_category: Option<CategoryId>,
    #[serde(default)]
    pub spare_channel: Option<ChannelId>,
    #[serde(default)]
    pub categories: BTreeMap<u64, CategoryId>,
    #[serde(default)]
    pub channels: BTreeMap<u64, ChannelState>,
    #[serde(default)]
    pub threads: BTreeMap<u64, ThreadState>,
    /// Old threads whose messages are copied and that the server hasn't got
    /// yet: they're added many at a time, each change being a message to
    /// everyone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unnamed: BTreeMap<u64, Unnamed>,
    /// Author name → the picture (Discord's avatar hash) last sent for it.
    #[serde(default)]
    pub personas: BTreeMap<String, String>,
    /// A server that was there before, which the bridge was let into
    /// (see `attach.rs`), rather than one it made: its own channels and
    /// categories are never changed, and stopping the bridge forgets it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attached: bool,
    /// Attached: the Discord categories whose category the bridge made
    /// (the others were the server's own).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub made_categories: BTreeSet<u64>,
    /// Discord's roles here (roles.rs).
    #[serde(default, skip_serializing_if = "Roles::is_empty")]
    pub roles: Roles,
}

/// The roles the bridge made in a server, each noted before it's made, so
/// that one cut off halfway makes none twice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Roles {
    /// By Discord role.
    #[serde(default)]
    pub made: BTreeMap<u64, RoleState>,
    /// The bridge account's own, which nobody else has: by it the account
    /// reads the channels that aren't for everyone.
    #[serde(default)]
    pub own: Option<RoleState>,
    /// By Discord channel: for linked people who read it there, but by none
    /// of their roles.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub access: BTreeMap<u64, AccessRole>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccessRole {
    /// In its name, as the channel's isn't for everybody.
    pub n: u32,
    #[serde(flatten)]
    pub role: RoleState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoleState {
    pub id: RoleId,
    /// It was in the server: if it isn't now, somebody there deleted it.
    #[serde(default)]
    pub there: bool,
}

impl Roles {
    fn is_empty(&self) -> bool {
        self.made.is_empty() && self.own.is_none() && self.access.is_empty()
    }

    pub fn ids(&self) -> BTreeSet<RoleId> {
        self.given().chain(&self.own).map(|r| r.id.clone()).collect()
    }

    /// Those that people can have.
    pub fn given(&self) -> impl Iterator<Item = &RoleState> {
        self.made.values().chain(self.access.values().map(|a| &a.role))
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelState {
    pub id: ChannelId,
    pub group: GroupId,
    /// When it was first mirrored (ms): live posts are from then on, and
    /// a copy is of what came before.
    pub since: u64,
    /// A copy of its past is on its way.
    #[serde(default)]
    pub copying: bool,
    /// Messages copied so far.
    #[serde(default)]
    pub copied: u64,
    /// When members' apps were last told that its copy is there (ms).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub told_at: u64,
    /// And whoever asked for it then got it (tell.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
    /// In which round it was last told of (tell.rs).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub round: u64,
    /// No longer bridged (kept, to carry on if it's bridged again).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The server's own channel, there before the bridge (an attached
    /// server's), rather than one the bridge made.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attached: bool,
    /// Who the bridge last said reads it, and, until that's done, whom it's
    /// being set to: anything else is somebody's choice there (roles.rs).
    /// None: from before the bridge kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<Visibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setting: Option<Visibility>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadState {
    /// Its parent channel (Discord).
    pub channel: u64,
    /// The sigcord thread, and its root's time and author (`None`: one of
    /// our posts).
    pub id: String,
    pub root: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_author: Option<Aci>,
}

/// A thread to be (as [`ThreadState`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unnamed {
    pub channel: u64,
    pub name: String,
    pub root: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_author: Option<Aci>,
}

impl State {
    /// The channels that were there before we bridged them: what was said in
    /// them until then isn't ours to know.
    pub fn there_before(&self) -> BTreeSet<GroupId> {
        self.guilds.values().flat_map(|g| g.channels.values()).filter(|c| c.attached).map(|c| c.group).collect()
    }

    /// The guild and channel (Discord) a sigcord group mirrors.
    pub fn by_group(&self, g: &GroupId) -> Option<(u64, u64)> {
        self.guilds.iter().find_map(|(gid, s)| s.channels.iter().find(|(_, c)| &c.group == g && !c.off).map(|(cid, _)| (*gid, *cid)))
    }

    /// The guild a Discord channel is in, bridged now or before.
    pub fn guild_of(&self, channel: u64) -> Option<u64> {
        self.guilds.iter().find(|(_, s)| s.channels.contains_key(&channel)).map(|(gid, _)| *gid)
    }

    pub fn channel(&self, channel: u64) -> Option<(u64, &GuildState, &ChannelState)> {
        self.guilds.iter().find_map(|(gid, s)| s.channels.get(&channel).filter(|c| !c.off).map(|c| (*gid, s, c)))
    }

    /// The Discord thread whose sigcord root is (group, sent_at).
    pub fn thread_by_root(&self, g: &GroupId, root: u64) -> Option<u64> {
        self.guilds.values().find_map(|s| {
            s.threads.iter().find(|(_, t)| t.root == root && s.channels.get(&t.channel).is_some_and(|c| &c.group == g)).map(|(id, _)| *id)
        })
    }
}

pub struct Store {
    db: Database,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, String> {
        let db = Database::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let w = db.begin_write().map_err(err)?;
        {
            w.open_table(D2S).map_err(err)?;
            w.open_table(S2D).map_err(err)?;
            w.open_table(REACTS).map_err(err)?;
            w.open_table(SIG_REACTS).map_err(err)?;
            w.open_table(FILES).map_err(err)?;
            w.open_table(CARDS).map_err(err)?;
            w.open_table(STICKERS).map_err(err)?;
            w.open_table(STAND_INS).map_err(err)?;
            w.open_table(GIVEN_AS).map_err(err)?;
            w.open_table(LATER).map_err(err)?;
            w.open_table(META).map_err(err)?;
        }
        w.commit().map_err(err)?;
        Ok(Store { db })
    }

    pub fn state(&self) -> Result<State, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(META).map_err(err)?;
        let v = t.get("state").map_err(err)?;
        match v {
            Some(v) => serde_json::from_slice(v.value()).map_err(err),
            None => Ok(State::default()),
        }
    }

    pub fn save_state(&self, s: &State) -> Result<(), String> {
        let json = serde_json::to_vec(s).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(META).map_err(err)?.insert("state", json.as_slice()).map_err(err)?;
        w.commit().map_err(err)
    }

    pub fn emoji_book(&self) -> Result<EmojiBook, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(META).map_err(err)?;
        let v = t.get("emoji").map_err(err)?;
        match v {
            Some(v) => serde_json::from_slice(v.value()).map_err(err),
            None => Ok(EmojiBook::default()),
        }
    }

    pub fn save_emoji_book(&self, b: &EmojiBook) -> Result<(), String> {
        let json = serde_json::to_vec(b).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(META).map_err(err)?.insert("emoji", json.as_slice()).map_err(err)?;
        w.commit().map_err(err)
    }

    /// Guilds a server's admins agreed to let in, not attached yet (guild
    /// → server; see `attach.rs`). Its own key: it's written as the
    /// confirmation arrives, beside requests.
    pub fn attach_ok(&self) -> Result<AttachOk, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(META).map_err(err)?;
        let v = t.get("attach_ok").map_err(err)?;
        match v {
            Some(v) => serde_json::from_slice(v.value()).map_err(err),
            None => Ok(AttachOk::default()),
        }
    }

    pub fn save_attach_ok(&self, ok: &AttachOk) -> Result<(), String> {
        let json = serde_json::to_vec(ok).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(META).map_err(err)?.insert("attach_ok", json.as_slice()).map_err(err)?;
        w.commit().map_err(err)
    }

    pub fn links(&self) -> Result<Links, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(META).map_err(err)?;
        let v = t.get("links").map_err(err)?;
        match v {
            Some(v) => serde_json::from_slice(v.value()).map_err(err),
            None => Ok(Links::default()),
        }
    }

    pub fn save_links(&self, l: &Links) -> Result<(), String> {
        let json = serde_json::to_vec(l).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(META).map_err(err)?.insert("links", json.as_slice()).map_err(err)?;
        w.commit().map_err(err)
    }

    pub fn placed(&self, discord: u64) -> Result<Option<Placed>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(D2S).map_err(err)?;
        let v = t.get(discord).map_err(err)?;
        v.map(|v| serde_json::from_slice(v.value()).map_err(err)).transpose()
    }

    /// The Discord message a sigcord one is (`author` None: our own post).
    pub fn discord_of(&self, g: &GroupId, sent_at: u64, author: Option<&Aci>) -> Result<Option<u64>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(S2D).map_err(err)?;
        let v = t.get((g.0.as_slice(), sent_at, author.map(|a| a.0.as_str()).unwrap_or(""))).map_err(err)?.map(|v| v.value());
        Ok(v)
    }

    /// Place these, in one write.
    pub fn put(&self, list: &[(u64, Placed)]) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut d2s = w.open_table(D2S).map_err(err)?;
            let mut s2d = w.open_table(S2D).map_err(err)?;
            let mut files = w.open_table(FILES).map_err(err)?;
            for (id, p) in list {
                // What opens a deleted message's files goes with it.
                if p.deleted {
                    files.remove(*id).map_err(err)?;
                }
                d2s.insert(*id, serde_json::to_vec(p).map_err(err)?.as_slice()).map_err(err)?;
                let who = p.author.as_ref().map(|a| a.0.as_str()).unwrap_or("");
                for at in std::iter::once(p.sent_at).chain(p.words) {
                    s2d.insert((p.group.0.as_slice(), at, who), *id).map_err(err)?;
                }
            }
        }
        w.commit().map_err(err)
    }

    pub fn card(&self, discord: u64) -> Result<Option<CardKept>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(CARDS).map_err(err)?;
        let v = t.get(discord).map_err(err)?;
        v.map(|v| serde_json::from_slice(v.value()).map_err(err)).transpose()
    }

    pub fn set_card(&self, discord: u64, card: Option<&CardKept>) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(CARDS).map_err(err)?;
            match card {
                Some(c) => t.insert(discord, serde_json::to_vec(c).map_err(err)?.as_slice()).map_err(err)?,
                None => t.remove(discord).map_err(err)?,
            };
        }
        w.commit().map_err(err)
    }

    pub fn stickers(&self, discord: u64) -> Result<Vec<(u64, u64)>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(STICKERS).map_err(err)?;
        let v = t.get(discord).map_err(err)?;
        v.map_or(Ok(vec![]), |v| serde_json::from_slice(v.value()).map_err(err))
    }

    /// A post's sticker went, as a message of its own in `group`, which is
    /// that Discord message too (the post itself, if that's all it is); or
    /// with the post, as a file (at 0).
    pub fn add_sticker(&self, discord: u64, group: &GroupId, sticker: u64, sent_at: u64) -> Result<(), String> {
        let mut all = self.stickers(discord)?;
        all.push((sticker, sent_at));
        let w = self.db.begin_write().map_err(err)?;
        {
            w.open_table(STICKERS).map_err(err)?.insert(discord, serde_json::to_vec(&all).map_err(err)?.as_slice()).map_err(err)?;
            if sent_at != 0 {
                w.open_table(S2D).map_err(err)?.insert((group.0.as_slice(), sent_at, ""), discord).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    /// A copied message's files: in its order once it's copied, in the order
    /// they went up before that.
    pub fn files(&self, discord: u64) -> Result<Vec<Kept>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(FILES).map_err(err)?;
        let v = t.get(discord).map_err(err)?;
        v.map_or(Ok(vec![]), |v| serde_json::from_slice(v.value()).map_err(err))
    }

    /// The files of every copied message there is, once: None from when
    /// [`Store::seals_given`] was said.
    pub fn seals_to_give(&self) -> Result<Option<Vec<Kept>>, String> {
        let r = self.db.begin_read().map_err(err)?;
        if r.open_table(META).map_err(err)?.get(SEALS_GIVEN).map_err(err)?.is_some() {
            return Ok(None);
        }
        let mut all = vec![];
        for e in r.open_table(FILES).map_err(err)?.iter().map_err(err)? {
            let (id, list) = e.map_err(err)?;
            if self.placed(id.value())?.is_some_and(|p| p.copied && !p.deleted) {
                all.extend(serde_json::from_slice::<Vec<Kept>>(list.value()).map_err(err)?);
            }
        }
        Ok(Some(all))
    }

    pub fn seals_given(&self) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(META).map_err(err)?.insert(SEALS_GIVEN, &[][..]).map_err(err)?;
        w.commit().map_err(err)
    }

    /// As the version before seals were given left it.
    #[cfg(test)]
    pub(super) fn as_before_seals(&self) {
        let w = self.db.begin_write().unwrap();
        w.open_table(META).unwrap().remove(SEALS_GIVEN).unwrap();
        w.commit().unwrap();
    }

    /// Note one that's uploaded, in place of an earlier upload of it.
    pub fn keep_file(&self, discord: u64, file: Kept) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(FILES).map_err(err)?;
            let mut list: Vec<Kept> = t.get(discord).map_err(err)?.map_or(Ok(vec![]), |v| serde_json::from_slice(v.value())).map_err(err)?;
            match list.iter_mut().find(|k| k.id == file.id) {
                Some(k) => *k = file,
                None => list.push(file),
            }
            t.insert(discord, serde_json::to_vec(&list).map_err(err)?.as_slice()).map_err(err)?;
        }
        w.commit().map_err(err)
    }

    /// Each message's files are these, in this order; none: forgotten.
    pub fn set_files(&self, of: &[(u64, Vec<Kept>)]) -> Result<(), String> {
        if of.is_empty() {
            return Ok(());
        }
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(FILES).map_err(err)?;
            for (discord, list) in of {
                if list.is_empty() {
                    t.remove(*discord).map_err(err)?;
                } else {
                    t.insert(*discord, serde_json::to_vec(list).map_err(err)?.as_slice()).map_err(err)?;
                }
            }
        }
        w.commit().map_err(err)
    }

    /// These go up once more, after the others.
    pub fn add_later(&self, list: &[Later]) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(LATER).map_err(err)?;
            for l in list {
                let key = t.last().map_err(err)?.map_or(0, |(k, _)| k.value() + 1);
                t.insert(key, serde_json::to_vec(l).map_err(err)?.as_slice()).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    pub fn next_later(&self) -> Result<Option<(u64, Later)>, String> {
        let t = self.db.begin_read().map_err(err)?.open_table(LATER).map_err(err)?;
        let first = t.first().map_err(err)?;
        first.map(|(k, v)| Ok((k.value(), serde_json::from_slice(v.value()).map_err(err)?))).transpose()
    }

    pub fn all_later(&self) -> Result<Vec<Later>, String> {
        let t = self.db.begin_read().map_err(err)?.open_table(LATER).map_err(err)?;
        let all = t.iter().map_err(err)?.map(|r| serde_json::from_slice(r.map_err(err)?.1.value()).map_err(err));
        all.collect()
    }

    /// That one has had its turn. `again`: it goes to the end. Whether it was
    /// still there: [`Store::drop_later`] may have come in between.
    pub fn done_later(&self, key: u64, again: Option<&Later>) -> Result<bool, String> {
        let w = self.db.begin_write().map_err(err)?;
        let was;
        {
            let mut t = w.open_table(LATER).map_err(err)?;
            let end = t.last().map_err(err)?.map_or(0, |(k, _)| k.value() + 1);
            was = t.remove(key).map_err(err)?.is_some();
            if let Some(l) = again.filter(|_| was) {
                t.insert(end, serde_json::to_vec(l).map_err(err)?.as_slice()).map_err(err)?;
            }
        }
        w.commit().map_err(err)?;
        Ok(was)
    }

    /// None of that message's files go up any more: those that waited.
    pub fn drop_later(&self, at: &MessageRef) -> Result<Vec<Later>, String> {
        let w = self.db.begin_write().map_err(err)?;
        let mut out = vec![];
        {
            let mut t = w.open_table(LATER).map_err(err)?;
            let mut keys = vec![];
            for r in t.iter().map_err(err)? {
                let (k, v) = r.map_err(err)?;
                let l: Later = serde_json::from_slice(v.value()).map_err(err)?;
                if l.at == *at {
                    keys.push(k.value());
                    out.push(l);
                }
            }
            for k in keys {
                t.remove(k).map_err(err)?;
            }
        }
        w.commit().map_err(err)?;
        Ok(out)
    }

    pub fn reactors(&self, discord: u64, side: &str, emoji: &str) -> Result<Vec<String>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(REACTS).map_err(err)?;
        let v = t.get((discord, side, emoji)).map_err(err)?;
        Ok(v.and_then(|v| serde_json::from_slice(v.value()).ok()).unwrap_or_default())
    }

    pub fn set_reactors(&self, discord: u64, side: &str, emoji: &str, who: &[String]) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(REACTS).map_err(err)?;
            if who.is_empty() {
                t.remove((discord, side, emoji)).map_err(err)?;
            } else {
                t.insert((discord, side, emoji), serde_json::to_vec(who).map_err(err)?.as_slice()).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    pub fn stand_in(&self, emoji: u64, message: u64) -> Result<Option<StandIn>, String> {
        let t = self.db.begin_read().map_err(err)?.open_table(STAND_INS).map_err(err)?;
        let v = t.get((emoji, message)).map_err(err)?;
        v.map(|v| serde_json::from_slice(v.value()).map_err(err)).transpose()
    }

    /// With nobody left it's forgotten.
    pub fn set_stand_in(&self, emoji: u64, message: u64, s: &StandIn) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(STAND_INS).map_err(err)?;
            if s.who.is_empty() {
                t.remove((emoji, message)).map_err(err)?;
            } else {
                t.insert((emoji, message), serde_json::to_vec(s).map_err(err)?.as_slice()).map_err(err)?;
            }
        }
        w.commit().map_err(err)
    }

    /// (emoji, message) of every one there is; those on messages from before
    /// `since` (a Discord id) are forgotten.
    pub fn stand_ins(&self, since: u64) -> Result<Vec<(u64, u64)>, String> {
        let w = self.db.begin_write().map_err(err)?;
        let all = {
            let mut t = w.open_table(STAND_INS).map_err(err)?;
            t.retain(|(_, message), _| message >= since).map_err(err)?;
            let all = t.iter().map_err(err)?.map(|r| r.map(|(k, _)| k.value()).map_err(err)).collect::<Result<Vec<_>, _>>()?;
            all
        };
        w.commit().map_err(err)?;
        Ok(all)
    }

    pub fn given_as(&self, message: u64, emoji: u64) -> Result<Option<String>, String> {
        let t = self.db.begin_read().map_err(err)?.open_table(GIVEN_AS).map_err(err)?;
        let v = t.get((message, emoji)).map_err(err)?;
        Ok(v.map(|v| v.value().to_string()))
    }

    pub fn set_given_as(&self, message: u64, emoji: u64, name: Option<&str>) -> Result<(), String> {
        let w = self.db.begin_write().map_err(err)?;
        {
            let mut t = w.open_table(GIVEN_AS).map_err(err)?;
            match name {
                Some(n) => t.insert((message, emoji), n).map_err(err)?,
                None => t.remove((message, emoji)).map_err(err)?,
            };
        }
        w.commit().map_err(err)
    }

    /// Each emoji reacted with to a message on one side, and who.
    pub fn reactions(&self, discord: u64, side: &str) -> Result<Vec<(String, Vec<String>)>, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(REACTS).map_err(err)?;
        let mut out = vec![];
        for row in t.range((discord, side, "")..).map_err(err)? {
            let (k, v) = row.map_err(err)?;
            let (id, s, emoji) = k.value();
            if id != discord || s != side {
                break;
            }
            out.push((emoji.to_string(), serde_json::from_slice(v.value()).unwrap_or_default()));
        }
        Ok(out)
    }

    /// sigcord's reactions to a message. Before they were kept merged,
    /// only Signal's one each was, as side "s" of [`Store::reactions`]:
    /// that's where a message bridged then starts from.
    pub fn sig_reactions(&self, discord: u64) -> Result<SigReactions, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(SIG_REACTS).map_err(err)?;
        if let Some(v) = t.get(discord).map_err(err)? {
            return serde_json::from_slice(v.value()).map_err(err);
        }
        let mut out = SigReactions::default();
        for (emoji, who) in self.reactions(discord, "s")? {
            for a in who {
                out.state.apply_signal(&Aci(a), &emoji, false, 0);
            }
            out.sent.insert(emoji);
        }
        Ok(out)
    }

    pub fn set_sig_reactions(&self, discord: u64, r: &SigReactions) -> Result<(), String> {
        let json = serde_json::to_vec(r).map_err(err)?;
        let w = self.db.begin_write().map_err(err)?;
        w.open_table(SIG_REACTS).map_err(err)?.insert(discord, json.as_slice()).map_err(err)?;
        w.commit().map_err(err)
    }

    /// How many Discord messages are placed (for status).
    pub fn count(&self) -> Result<u64, String> {
        let r = self.db.begin_read().map_err(err)?;
        let t = r.open_table(D2S).map_err(err)?;
        let n = redb::ReadableTableMetadata::len(&t).map_err(err)?;
        Ok(n)
    }
}

/// Make the store at `path` what b1200cdc would have left: no table of files,
/// and a state that says nothing of threads to come.
#[cfg(test)]
pub(super) fn as_before_files(path: &Path) {
    let db = Database::create(path).unwrap();
    let state = db.begin_read().unwrap().open_table(META).unwrap().get("state").unwrap().unwrap().value().to_vec();
    assert!(!String::from_utf8(state).unwrap().contains("unnamed"), "no older build knows it");
    let w = db.begin_write().unwrap();
    assert!(w.delete_table(FILES).unwrap() && w.delete_table(LATER).unwrap());
    w.commit().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_across_opens() {
        let dir = std::env::temp_dir().join(format!("sg-bridge-store-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bridge.redb");
        let g = GroupId([3; 32]);
        {
            let s = Store::open(&path).unwrap();
            let mut st = State::default();
            st.guilds.insert(
                1,
                GuildState {
                    server: ServerId("srv".into()),
                    spare_category: None,
                    spare_channel: None,
                    categories: BTreeMap::new(),
                    channels: [(5, ChannelState { id: ChannelId("c".into()), group: g, since: 9, copying: true, copied: 0, told_at: 0, told: false, round: 0, off: false, attached: true, readers: None, setting: None })].into(),
                    threads: BTreeMap::new(),
                    unnamed: BTreeMap::new(),
                    personas: BTreeMap::new(),
                    attached: true,
                    made_categories: [7].into(),
                    roles: Default::default(),
                },
            );
            s.save_state(&st).unwrap();
            let ours = Placed { group: g, author: None, sent_at: 100, channel: 5, thread: None, copied: true, deleted: false, instead: None, words: None };
            let theirs = Placed { author: Some(Aci::new("ada")), sent_at: 100, copied: false, ..ours.clone() };
            s.put(&[(10, ours), (11, theirs)]).unwrap();
            s.set_reactors(10, "d", "👍", &["7".into()]).unwrap();
            s.set_reactors(10, "s", "🎉", &["ada".into()]).unwrap();
            s.set_reactors(11, "s", "👀", &["ada".into()]).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.state().unwrap().by_group(&g), Some((1, 5)));
        let gs = &s.state().unwrap().guilds[&1];
        assert!(gs.attached && gs.channels[&5].attached && gs.made_categories.contains(&7), "what was there before is told from what the bridge made");
        assert_eq!(s.placed(10).unwrap().unwrap().sent_at, 100);
        assert_eq!(s.discord_of(&g, 100, None).unwrap(), Some(10), "ours and Ada's at the same time are told apart");
        assert_eq!(s.discord_of(&g, 100, Some(&Aci::new("ada"))).unwrap(), Some(11));
        assert_eq!(s.discord_of(&g, 101, None).unwrap(), None);
        assert_eq!(s.reactors(10, "d", "👍").unwrap(), ["7"]);
        assert_eq!(s.reactions(10, "s").unwrap(), [("🎉".to_string(), vec!["ada".to_string()])], "one message and side only");
        assert!(s.reactions(10, "d").unwrap().iter().all(|(_, who)| !who.contains(&"ada".to_string())));
        // A message's sigcord reactions from before they were kept merged.
        let old = s.sig_reactions(10).unwrap();
        assert_eq!((old.state.signal_of(&Aci::new("ada")), old.sent.iter().map(String::as_str).collect::<Vec<_>>()), (Some("🎉"), vec!["🎉"]));
        let mut new = old.clone();
        new.state.apply_overlay(&Aci::new("ada"), guild_core::ReactionEmoji::Custom("owl".into()), true, 5);
        new.sent.insert("<:owl:1>".into());
        s.set_sig_reactions(10, &new).unwrap();
        assert_eq!(s.sig_reactions(10).unwrap().sent.len(), 2, "kept merged from then on");
        let mut book = EmojiBook::new();
        book.insert(1, GuildEmoji { hash: "h".into(), ..Default::default() });
        s.save_emoji_book(&book).unwrap();
        assert_eq!(s.emoji_book().unwrap(), book);
        assert!(s.attach_ok().unwrap().is_empty());
        s.save_attach_ok(&[(1, ServerId("lantern".into()))].into()).unwrap();
        assert_eq!(s.attach_ok().unwrap()[&1], ServerId("lantern".into()));
        // State from before attaching was a thing: a server of its own.
        let old: GuildState = serde_json::from_value(serde_json::json!({"server": "s", "channels": {"5": {"id": "c", "group": g.to_base64(), "since": 9}}})).unwrap();
        assert!(!old.attached && !old.channels[&5].attached && old.made_categories.is_empty());
        s.set_reactors(10, "d", "👍", &[]).unwrap();
        assert!(s.reactors(10, "d", "👍").unwrap().is_empty());
        assert_eq!(s.count().unwrap(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
