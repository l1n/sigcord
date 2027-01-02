//! `guild-admind --bridge`: the sigcord half of Fletcher's Discord bridge.
//!
//! Fletcher (the Discord bot) starts this as a child and speaks JSON lines
//! with it on stdin and stdout (see `proto.rs`); logs go to stderr. This
//! account is the bridge's own (a bot number, never a person's). It owns a
//! sigcord server per Discord guild and posts each Discord message as its
//! author (`guild_core::bridge`). What sigcord members write in bridged
//! channels goes back to Fletcher, which posts it through a webhook.
//!
//! Requests from Fletcher (each answered `{"re": id, "ok": …}` or `err`):
//!
//! * `mirror {guild, categories, channels, invite}` → `{server, invite,
//!   channels: {discord id: {channel, group, since, made}}}`: `since` (ms)
//!   is when it went live; a copy is of what came before. With `attach`
//!   (a server's name or id; `create`, and a channel's `target`) it goes
//!   into a server that's there already (`attach.rs`): first `{pending:
//!   {server, name, code, expires, bridge}, missing}` until someone who
//!   manages that server sends the bridge's account the code 1:1, then
//!   `{server, name, attached, invite, channels, skipped: [{id, name,
//!   why, needs?}], missing}`: `needs` and `missing` are permissions its
//!   account hasn't got. `invite` is only ever for Fletcher to hand to
//!   whoever asked, privately
//! * `roles {guild, roles: [{id, name, color, position, hoist,
//!   mentionable}], channels: [{id, everyone, roles: [ids]}], remake?}`: the
//!   guild's roles, all of them, and who reads each channel (`roles.rs`) →
//!   `{roles: how many, changed, open, admins, hand, held, deleted, clash,
//!   stuck, leftover: how many, missing, administrator?: {give, blind}}`:
//!   Discord ids of channels open to roles, for admins only, whose readers
//!   were chosen in the server, and that take nothing more; of roles deleted
//!   there, called otherwise, and out of reach. `leftover` are gone from
//!   Discord and can't be deleted, as somebody above the bridge has them.
//!   With `people: [{id, here, roles, reads}]`, each linked person's roles
//!   on Discord and the channels they read there, those follow them here; the
//!   answer then has how many it did so for (`linked`), and how many it
//!   can't change (`above`)
//! * `link {guild, guild_name, user, user_name}` → `{code, expires, name,
//!   bridge?, linked}`: for that person's Signal account to send 1:1;
//!   `unlink {guild, user}` → `{linked}`: whether it was; `links {guild}` →
//!   `{users}` (links.rs)
//! * `post {channel, thread?, id, author, content, files, links,
//!   reply_to?, private?, card?, stickers?}` → `{sent_at, need_avatar}`.
//!   `stickers`, here and in `edit`: `[{id, name}]`, which are words in
//!   `content` too, for those we haven't got (`stickers.rs`); in `post`
//!   another guild's has its picture's `path`, for the first time. `private`,
//!   here, in `edit`, `card_video` and `history`: whether the channel is on
//!   Discord; then the answer may be `{later: seconds, why}`, to be asked
//!   again, or `{held}`. `card: {url, title, description, picture?}`, here
//!   and in `edit`, is Discord's embed of a link in the words (`cards.rs`)
//! * `card_video {id, url, path, gif?, private?}`: the video of that card,
//!   once the post has it → `{sent_at}` or `{skipped}`. It runs beside other
//!   requests: it may wait minutes for Signal
//! * `edit {id, author, content, card?, in_words?, stickers?}`,
//!   `delete {id}`, `react {id, emoji, user, remove, near?}`. Text and
//!   reactions may hold custom emoji as Discord writes them (`<:name:id>`,
//!   `<a:name:id>`); `near` is the real one to take for that while its picture
//!   isn't here (`reactions.rs`)
//! * `reactions {id}` → `{reactions: [{emoji, names}]}`, who on sigcord
//!   reacted to that message, the first emoji first and each as in a
//!   `reaction` event; or `{skipped}` if it isn't on sigcord. It changes
//!   nothing and runs beside other requests
//! * `persona {guild, author, path}`: the author's picture, once per change
//! * `emoji_sync {guild, emoji?: [{id, name, animated, available?, path |
//!   image, fallback?}], stickers?: [{id, name, emoji, format, path |
//!   image}]}` → `{emoji, stickers, packs, uploaded, names: {discord id:
//!   ours}, need: [ids sent without a picture], failed: [{id, why}],
//!   unchanged?}`: the guild's emoji and stickers become the server's, in
//!   sticker packs (`emoji.rs`). A list left out stays as it is. It runs
//!   beside other requests, one sync at a time. Or `emoji_sync {guild, guests:
//!   [{id, name, animated, sticker, fallback, path | image}]}` → `{guests, packs,
//!   uploaded, need, failed, out: [ids an admin took off]}`: other guilds' that
//!   came up in its messages, all that are wanted, the last used first
//!   (`guests.rs`)
//! * `history {channel, thread?, items, done}` → `{added, skipped,
//!   need_avatar: [author names]}`. An item's `files: [{id, filename, size,
//!   url}]` are those on it: one given before with `file` is an attachment,
//!   any other a link. Its threads are added to the server many at a time,
//!   the last once the channel's `done`
//! * `file {id, message, path, filename, voice?}`: one of a copied message's
//!   files, to upload before the message comes (`files.rs`). It runs beside
//!   other requests, and is answered once the file is up, which can take
//!   minutes: Signal says how fast files go. `files {messages}` → `{done:
//!   [messages copied already], have: [files uploaded already]}`, so that a
//!   copy that goes on fetches nothing twice
//! * `unmirror {guild, channels}` → `{channels, made, detached}`: an
//!   attached server keeps everything; `made` names the channels the
//!   bridge made there. The whole guild unbridged detaches it
//! * `status`, `ping`
//!
//! Events to Fletcher: `ready {aci, max_file, roles, links, cards, reactions,
//! guests, files?: {gap, rate}}`: the biggest file Signal takes, that `roles`,
//! `link`, a `card`, `reactions` and `guests` are taken, and, if `file` is, the
//! seconds from one to the next and the bytes a second they go at, at best;
//! `linked {guild, user, name, server, member}` and `unlinked {guild, user,
//! by}`, for it to tell that person; `compare {guild}`: somebody linked has
//! other roles here, so give the picture again; `message {guild, channel, thread?,
//! author: {aci, name}, content, files, reply_to?}`, answered with the
//! Discord message's `{id}`; `edit {channel, thread?, id, content}`;
//! `delete {channel, thread?, id}`; `reaction {channel, thread?, id, emoji,
//! remove, custom?: {id, name, animated}}`; `fetch {channel, thread?, id,
//! file}`, a copied message's file from Discord once more, answered with its
//! `{path}`. A file is `{path, filename,
//! content_type, size}`, written to the data folder's outbox for Fletcher
//! to upload and then delete. The guild's emoji go out as Discord's markup
//! (a reaction's also as `custom`), and a sticker from the guild's sticker
//! pack as `sticker: {id, name}` on the message.
//!
//! Nothing the bridge's own account sends goes back to Fletcher, and
//! Fletcher drops its own webhook's posts, so nothing echoes.
//!
//! The servers the bridge's account owns are listed, and one it's done
//! with deleted, through the dev bot's socket rather than Fletcher's
//! requests (`own.rs`).

mod attach;
mod cards;
mod channels;
mod emoji;
mod files;
mod files_out;
mod guests;
pub mod later;
mod links;
mod own;
pub mod proto;
mod reactions;
mod refused;
mod roles;
mod stickers;
pub mod store;
pub mod tap;
mod tell;
#[cfg(test)]
pub(crate) mod tests;

use guild_core::backend::{BackendEvent, Quote};
use guild_core::client::{BridgeCard, BridgeFiles, Client, LayoutCategory, LayoutChannel, LayoutThread};
use guild_core::control;
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Permissions, Visibility};
use guild_signalcli::received::Received;
use guild_signalcli::uploads::Uploader;
use proto::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use reactions::Layer;
use store::{AttachOk, ChannelState, EmojiBook, GuildState, Placed, State, Store, ThreadState, Unnamed};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};

/// What goes up again for members in a day (a person's app gives 250 MB):
/// some 50 minutes of the uploads' pace (`uploads::Pace`), which copying
/// shares.
pub const SHARE_A_DAY: u64 = 2_000_000_000;
/// How long Fletcher has to post a sigcord message to Discord.
const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// Persona pictures go to every member: at most one this often.
const PERSONA_GAP: Duration = if cfg!(test) { Duration::from_millis(1) } else { Duration::from_secs(2) };
/// Old threads added to the server in one change, at most: two control
/// messages, where each thread by itself was one.
const THREADS_AT_ONCE: usize = 50;

pub struct Bridge {
    client: Client,
    store: Store,
    /// A copy of what's in the store, changed only by requests (one at a
    /// time) and saved with each change.
    state: Mutex<State>,
    out: mpsc::UnboundedSender<String>,
    next_id: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    /// Posts whose card's video is on its way (cards.rs).
    sending_videos: Mutex<HashSet<u64>>,
    /// Files from Signal for Fletcher to upload.
    outbox: PathBuf,
    /// Puts copied messages' files on Signal's servers; None: they're links.
    uploads: Option<Arc<Uploader>>,
    /// Deletes what signal-cli receives once we're done with it; None: it
    /// stays (later.rs).
    received: Option<Arc<Received>>,
    /// Held by the copied message's file that's going up: the same one, asked
    /// for again while it waits its turn, doesn't go twice.
    one_file: tokio::sync::Mutex<()>,
    /// Live posts' files are waiting to go up once more (later.rs).
    more_later: tokio::sync::Notify,
    persona_at: tokio::sync::Mutex<Option<Instant>>,
    /// Channels whose copy we've said is there since we started (tell.rs).
    told: Mutex<BTreeSet<GroupId>>,
    /// Each guild's emoji and stickers as the last sync left them (its own
    /// store key: a sync runs beside other requests).
    emoji: Mutex<EmojiBook>,
    emoji_lock: tokio::sync::Mutex<()>,
    /// Codes out for a server's admins to confirm an attach with.
    codes: Mutex<attach::Codes>,
    /// Who's linked (links.rs), and the codes out for it.
    links: Mutex<store::Links>,
    link_codes: Mutex<links::LinkCodes>,
    /// Held while links change, and while roles are given by them: who's
    /// linked no more isn't given one by a picture from before.
    links_turn: tokio::sync::Mutex<()>,
    /// What the linked people had when it was last looked at, by guild.
    settled: Mutex<HashMap<u64, links::Held>>,
    /// What they confirmed (its own store key: it arrives as an event,
    /// beside requests).
    attach_ok: Mutex<AttachOk>,
    /// Discord channels whose readers were compared with Discord's in this
    /// run, since they were last bridged: until then nothing goes into those
    /// that aren't for everyone (roles.rs).
    compared: Mutex<HashSet<u64>>,
    /// Held by each request while it runs, Fletcher's (but an emoji sync, a
    /// file or who reacted, which change none of `state`, and an author's
    /// picture, which takes it once it's sent)
    /// and the socket's (`own.rs`): one at a time, as `state` needs.
    turn: tokio::sync::Mutex<()>,
    /// How many of Fletcher's requests wait for that or run.
    asked: AtomicU64,
    /// Emoji have come: some can go where others stood in for them
    /// (reactions.rs, `swaps`).
    more_swaps: tokio::sync::Notify,
    /// We're stopping, and take no more of them (tell.rs, `takes`).
    closed: AtomicBool,
}

fn parse<T: DeserializeOwned>(data: Value) -> Result<T, String> {
    serde_json::from_value(data).map_err(|e| format!("bad request: {e}"))
}

fn e2s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The text, then a line per file that's linked rather than sent.
fn with_links(content: &str, links: &[LinkIn]) -> String {
    let mut out = content.trim_end().to_string();
    for l in links {
        if !out.is_empty() {
            out.push('\n');
        }
        let size = if l.size > 0 { format!(" ({})", human_size(l.size)) } else { String::new() };
        out.push_str(&format!("📎 {}{size}: {}", l.filename, l.url));
    }
    out
}

fn human_size(n: u64) -> String {
    match n {
        n if n < 1024 => format!("{n} B"),
        n if n < 1 << 20 => format!("{:.1} KB", n as f64 / 1024.0),
        n => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
    }
}

/// A Discord channel's kind as ours (kind, forum), or None to skip it.
fn kind_of(k: &str) -> Option<(ChannelKind, bool)> {
    match k {
        "text" => Some((ChannelKind::Text, false)),
        "news" | "announcement" => Some((ChannelKind::Announcement, false)),
        "forum" | "media" => Some((ChannelKind::Text, true)),
        _ => None,
    }
}

impl Bridge {
    pub fn new(client: Client, store: Store, out: mpsc::UnboundedSender<String>, outbox: PathBuf, uploads: Option<Arc<Uploader>>, received: Option<Arc<Received>>) -> Result<Bridge, String> {
        std::fs::create_dir_all(&outbox).map_err(e2s)?;
        // Files Fletcher never took (it was down): gone after a day.
        if let Ok(dir) = std::fs::read_dir(&outbox) {
            for f in dir.flatten() {
                if f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(86_400)) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
        let state = store.state()?;
        let emoji = store.emoji_book()?;
        let attach_ok = store.attach_ok()?;
        let links = store.links()?;
        client.set_there_before(state.there_before());
        Ok(Bridge {
            client,
            store,
            state: Mutex::new(state),
            out,
            next_id: AtomicU64::new(0),
            waiting: Mutex::new(HashMap::new()),
            sending_videos: Default::default(),
            outbox,
            uploads,
            received,
            one_file: Default::default(),
            more_later: Default::default(),
            persona_at: tokio::sync::Mutex::new(None),
            told: Default::default(),
            emoji: Mutex::new(emoji),
            emoji_lock: tokio::sync::Mutex::new(()),
            codes: Mutex::new(attach::Codes::default()),
            links: Mutex::new(links),
            link_codes: Default::default(),
            links_turn: tokio::sync::Mutex::new(()),
            settled: Default::default(),
            attach_ok: Mutex::new(attach_ok),
            compared: Mutex::new(HashSet::new()),
            turn: tokio::sync::Mutex::new(()),
            asked: AtomicU64::new(0),
            more_swaps: Default::default(),
            closed: AtomicBool::new(false),
        })
    }

    fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn save(&self, s: State) -> Result<(), String> {
        self.store.save_state(&s)?;
        self.client.set_there_before(s.there_before());
        *self.state.lock().unwrap() = s;
        Ok(())
    }

    // ------------------------------------------------------------ talking

    pub fn emit(&self, op: &str, data: Value) {
        let _ = self.out.send(request(None, op, data));
    }

    /// Send Fletcher a request and wait for its answer.
    pub async fn ask(&self, op: &str, data: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().insert(id, tx);
        let _ = self.out.send(request(Some(id), op, data));
        let r = tokio::time::timeout(wait, rx).await;
        self.waiting.lock().unwrap().remove(&id);
        match r {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => Err("dropped".into()),
            Err(_) => Err("no answer in time".into()),
        }
    }

    /// Answer one of Fletcher's requests (or log what went wrong with one
    /// it didn't want answered).
    fn reply(&self, id: Option<u64>, op: &str, r: Result<Value, String>) {
        match id {
            Some(id) => {
                let _ = self.out.send(answer(id, r));
            }
            None => {
                if let Err(e) = r {
                    tracing::warn!("bridge {op}: {e}");
                }
            }
        }
    }

    pub fn answered(&self, re: u64, result: Result<Value, String>) {
        if let Some(tx) = self.waiting.lock().unwrap().remove(&re) {
            let _ = tx.send(result);
        }
    }

    // ----------------------------------------------------------- requests

    pub async fn handle(&self, op: &str, data: Value) -> Result<Value, String> {
        match op {
            "ping" => Ok(json!({})),
            "status" => self.status(),
            "mirror" => self.mirror(parse(data)?).await,
            "roles" => self.roles(parse(data)?).await,
            "link" => self.link(parse(data)?),
            "unlink" => self.unlink(parse(data)?).await,
            "links" => self.linked(parse(data)?),
            "post" => self.post(parse(data)?).await,
            "edit" => self.edit(parse(data)?).await,
            "delete" => self.delete(parse(data)?).await,
            "react" => self.react(parse(data)?).await,
            "reactions" => self.reactions(parse(data)?),
            "persona" => self.persona(parse(data)?).await,
            "emoji_sync" => self.emoji_sync(parse(data)?).await,
            "history" => self.history(parse(data)?).await,
            "file" => self.file(parse(data)?).await,
            "card_video" => self.card_video(parse(data)?).await,
            "files" => self.files(parse(data)?),
            "unmirror" => self.unmirror(parse(data)?).await,
            _ => Err(format!("unknown op {op:?}")),
        }
    }

    fn status(&self) -> Result<Value, String> {
        let st = self.state();
        let no_room = self.no_room().map(|d| d.as_secs());
        let guilds: Vec<Value> = st
            .guilds
            .iter()
            .map(|(gid, g)| {
                let m = self.client.manifest(&g.server);
                // A server the bridge was let into: its link only while its
                // admins have invites on (as in `attach`).
                let link = m
                    .as_ref()
                    .filter(|m| !g.attached || !m.invites.is_off())
                    .and_then(|m| self.client.group_info(&m.control_group.id))
                    .and_then(|i| i.invite_link)
                    .map(|l| l.url);
                json!({
                    "guild": id_str(*gid),
                    "server": g.server.0,
                    "name": m.as_ref().map(|m| m.name.clone()),
                    "members": m.as_ref().map(|m| m.members.len()),
                    "channels": g.channels.values().filter(|c| !c.off).count(),
                    "threads": g.threads.len(),
                    "copying": g.channels.iter().filter(|(_, c)| c.copying).map(|(k, _)| id_str(*k)).collect::<Vec<_>>(),
                    "copied": g.channels.values().map(|c| c.copied).sum::<u64>(),
                    "invite": link,
                    "attached": g.attached,
                    "emoji": self.emoji_counts(*gid),
                    // Seconds until Signal takes a file again.
                    "no_room": no_room,
                    "roles": m.as_ref().map(|m| g.roles.made.values().filter(|r| m.role(&r.id).is_some()).count()),
                    "administrator": m.as_ref().and_then(|m| roles::without_administrator(m, &self.client.me(), g)),
                })
            })
            .collect();
        Ok(json!({"aci": self.client.me().0, "guilds": guilds, "messages": self.store.count()?}))
    }

    async fn mirror(&self, m: Mirror) -> Result<Value, String> {
        let st = self.state();
        let ok = self.attach_ok.lock().unwrap().get(&m.guild.id).cloned();
        match st.guilds.get(&m.guild.id) {
            Some(g) if g.attached => return self.attach(m, g.server.clone()).await,
            // Into another server means stopping the bridge to its own first.
            Some(g) if g.channels.values().any(|c| !c.off) => {
                if m.attach.is_some() {
                    return Err("This Discord server is bridged to a sigcord server of the bridge's own: stop bridging it first, then bridge it into another".into());
                }
                return self.mirror_own(m).await;
            }
            _ => {}
        }
        // Into someone else's server only when asked to, each time until
        // it's attached: an agreement alone doesn't move a guild there.
        let Some(q) = &m.attach else { return self.mirror_own(m).await };
        let sid = attach::find_server(&self.member_of(), q)?;
        if ok.as_ref() == Some(&sid) {
            self.attach(m, sid).await
        } else {
            self.ask_to_attach(&m, sid)
        }
    }

    /// The servers the bridge's account is in: (id, name).
    fn member_of(&self) -> Vec<(ServerId, String)> {
        let me = self.client.me();
        self.client
            .servers()
            .into_iter()
            .filter_map(|v| {
                let sid = ServerId(v.id);
                let m = self.client.manifest(&sid)?;
                m.is_member(&me).then(|| (sid, m.name.clone()))
            })
            .collect()
    }

    /// One Discord server per sigcord server: not one another bridges into,
    /// nor one the bridge made for another.
    fn free_for(&self, sid: &ServerId, guild: u64) -> Result<(), String> {
        if self.state().guilds.iter().any(|(g, s)| *g != guild && &s.server == sid) {
            return Err("That sigcord server is bridged to another Discord server already.".into());
        }
        Ok(())
    }

    /// Before attaching: can it, and a code for the server's admins.
    fn ask_to_attach(&self, m: &Mirror, sid: ServerId) -> Result<Value, String> {
        let man = self.client.manifest(&sid).ok_or("that server is missing")?;
        self.free_for(&sid, m.guild.id)?;
        let me = self.client.me();
        let rights = attach::Rights::of(&man, &me);
        if let Some(why) = rights.blocking(&man.name) {
            return Err(why);
        }
        let (code, expires) = self.codes.lock().unwrap().issue(m.guild.id, m.guild.name.trim(), &sid, now_ms());
        let bridge = Some(self.client.name_in(&man.control_group.id, &me)).filter(|n| n != "You");
        Ok(json!({
            "pending": {"server": sid.0, "name": man.name, "code": code, "expires": expires, "bridge": bridge},
            "missing": rights.missing(),
        }))
    }

    /// Bridge into a server that was there already, as its admins agreed:
    /// its channels found or made, nothing of its own changed (see
    /// `attach.rs`).
    async fn attach(&self, m: Mirror, server: ServerId) -> Result<Value, String> {
        let me = self.client.me();
        let mut st = self.state();
        let left = st.left.get(&m.guild.id).filter(|g| g.server == server).cloned();
        let mut gs = match st.guilds.get(&m.guild.id) {
            Some(g) if g.attached => g.clone(),
            _ => GuildState {
                server: server.clone(),
                spare_category: None,
                spare_channel: None,
                categories: Default::default(),
                channels: Default::default(),
                threads: Default::default(),
                unnamed: Default::default(),
                personas: Default::default(),
                attached: true,
                made_categories: Default::default(),
                roles: left.as_ref().map(|g| g.roles.clone()).unwrap_or_default(),
            },
        };
        let man = self.client.manifest(&gs.server).filter(|x| x.is_member(&me)).ok_or("The bridge's account isn't in that sigcord server any more.")?;
        if let Some(q) = &m.attach {
            if attach::find_server(&self.member_of(), q)? != gs.server {
                return Err(format!("This Discord server is bridged into {} already: stop that first to bridge into another.", man.name));
            }
        }
        self.free_for(&gs.server, m.guild.id)?;
        let rights = attach::Rights::of(&man, &me);
        if let Some(why) = rights.blocking(&man.name) {
            return Err(why);
        }
        self.client.ensure_bridge(&gs.server, "Discord").await.map_err(e2s)?;
        if !st.guilds.get(&m.guild.id).is_some_and(|g| g.attached) {
            // Attached from here on, whatever happens below.
            st = self.state();
            st.guilds.insert(m.guild.id, gs.clone());
            self.save(st.clone())?;
            let mut ok = self.attach_ok.lock().unwrap();
            ok.remove(&m.guild.id);
            self.store.save_attach_ok(&ok)?;
        }
        // What isn't for everyone on Discord is closed here, but for admins
        // and the bridge, until `roles` says whom to let in.
        let closed = if m.create && m.channels.iter().any(|c| c.private) { self.closed(m.guild.id).await? } else { None };
        st = self.state();
        gs.roles = st.guilds.get(&m.guild.id).map(|g| g.roles.clone()).unwrap_or_default();
        let man = self.client.manifest(&gs.server).ok_or("server gone")?;

        // Where each Discord channel goes. A group goes to one Discord
        // channel: what other guilds and channels have is taken.
        let asked: HashSet<u64> = m.channels.iter().map(|c| c.id).collect();
        let others: HashSet<GroupId> = st
            .guilds
            .iter()
            .flat_map(|(g, s)| {
                let asked = &asked;
                s.channels.iter().filter(move |(k, c)| !c.off && !(*g == m.guild.id && asked.contains(k))).map(|(_, c)| c.group)
            })
            .collect();
        let groups = |g: &GroupId| self.client.group_info(g);
        let mut claimed: HashSet<GroupId> = HashSet::new();
        let mut naming: HashSet<String> = HashSet::new();
        let (mut found, mut wanted, mut skipped) = (vec![], vec![], vec![]);
        for c in &m.channels {
            let Some((kind, forum)) = kind_of(&c.kind) else { continue };
            let known = gs.channels.get(&c.id).map(|x| x.id.clone());
            let taken = |g: &GroupId| others.contains(g) || claimed.contains(g);
            let s = attach::Server { m: &man, me: &me, groups: &groups, taken: &taken, create: m.create, may_make: rights.channels, reads_closed: closed.is_some() };
            match attach::place(&s, c, kind, forum, known.as_ref()) {
                attach::Placement::Existing(id) => {
                    if let Some(ch) = man.channel(&id) {
                        claimed.insert(ch.group.id);
                    }
                    found.push((c.id, id));
                }
                attach::Placement::New(name) if !naming.insert(name.clone()) => {
                    skipped.push(json!({"id": id_str(c.id), "name": c.name, "why": format!("another Discord channel is going to #{name}")}));
                }
                attach::Placement::New(name) => wanted.push((c, kind, forum, name)),
                attach::Placement::Skip(why) => skipped.push(json!({"id": id_str(c.id), "name": c.name, "why": why})),
                attach::Placement::Needs(what, why) => skipped.push(json!({"id": id_str(c.id), "name": c.name, "why": why, "needs": what})),
            }
        }

        // The ones it hasn't got: made, in the server's own category of the
        // same name or one the bridge makes. Nothing of the server's is
        // changed (`keep`).
        let mut made = vec![];
        if !wanted.is_empty() {
            let mut cats: Vec<LayoutCategory> = vec![];
            let mut cat_of: HashMap<u64, usize> = HashMap::new();
            let mut chans = vec![];
            for (c, kind, forum, name) in &wanted {
                let cat = c.category.and_then(|k| m.categories.iter().find(|x| x.id == k));
                let index = cat.map(|dc| {
                    *cat_of.entry(dc.id).or_insert_with(|| {
                        let id = attach::category_for(&man, &dc.name, gs.categories.get(&dc.id));
                        cats.push(LayoutCategory { keep: id.is_some(), id, name: dc.name.clone(), position: dc.position });
                        cats.len() - 1
                    })
                });
                chans.push(LayoutChannel {
                    id: None,
                    name: name.clone(),
                    topic: c.topic.clone(),
                    category: index,
                    position: c.position,
                    kind: *kind,
                    forum: *forum,
                    visibility: if c.private { closed.clone().unwrap_or(Visibility::Roles(Default::default())) } else { Visibility::Everyone },
                    age_restricted: c.nsfw,
                });
            }
            match self.client.bridge_layout(&gs.server, cats.clone(), chans).await {
                Ok((cat_ids, chan_ids)) => {
                    for (k, i) in &cat_of {
                        gs.categories.insert(*k, cat_ids[*i].clone());
                        if !cats[*i].keep {
                            gs.made_categories.insert(*k);
                        }
                    }
                    made = wanted.iter().map(|(c, ..)| c.id).zip(chan_ids).collect();
                }
                Err(e) => {
                    for (c, ..) in &wanted {
                        skipped.push(json!({"id": id_str(c.id), "name": c.name, "why": format!("couldn't make it: {e}")}));
                    }
                }
            }
        }

        let man = self.client.manifest(&gs.server).ok_or("server gone")?;
        let now = now_ms();
        let mut out = serde_json::Map::new();
        let all = found.into_iter().map(|(k, id)| (k, id, false)).chain(made.into_iter().map(|(k, id)| (k, id, true)));
        for (k, id, new) in all {
            let group = man.channel(&id).ok_or("a bridged channel is missing")?.group.id;
            // One it made before it was detached is its still.
            let before = || left.as_ref().and_then(|g| g.channels.values().find(|c| c.id == id && !c.attached));
            let prev = gs.channels.get(&k).or_else(before).cloned();
            let since = prev.as_ref().filter(|p| !p.off).map(|p| p.since).unwrap_or(now);
            // Ours if the bridge made it, now or before.
            let attached = if new { false } else { prev.as_ref().is_none_or(|p| p.attached || p.id != id) };
            let (readers, setting) = match &prev {
                _ if new => (man.channel(&id).map(|c| c.visibility.clone()), None),
                Some(p) if p.id == id => (p.readers.clone(), p.setting.clone()),
                _ => (None, None),
            };
            gs.channels.insert(k, ChannelState { id: id.clone(), group, since, copying: prev.as_ref().is_some_and(|p| p.copying), told_at: prev.as_ref().map_or(0, |p| p.told_at), told: prev.as_ref().is_some_and(|p| p.told), round: prev.as_ref().map_or(0, |p| p.round), copied: prev.map_or(0, |p| p.copied), off: false, attached, readers, setting });
            out.insert(id_str(k), json!({"channel": id.0, "group": group.to_base64(), "since": since, "made": !attached}));
        }
        let server = gs.server.clone();
        st = self.state();
        st.left.remove(&m.guild.id);
        st.guilds.insert(m.guild.id, gs);
        self.save(st)?;
        self.uncompare(&m);
        self.say_channels(&server).await;
        // Its own link, if its admins have one on; never changed.
        let invite = (!man.invites.is_off()).then(|| self.client.group_info(&man.control_group.id)).flatten().and_then(|i| i.invite_link).map(|l| l.url);
        Ok(json!({"server": server.0, "name": man.name, "attached": true, "invite": invite, "channels": out, "skipped": skipped, "missing": rights.missing()}))
    }

    /// A server of the bridge's own for the guild: made the first time, then
    /// kept as the guild is (its name, channels, categories).
    async fn mirror_own(&self, m: Mirror) -> Result<Value, String> {
        let mut st = self.state();
        let name: String = m.guild.name.trim().chars().take(100).collect();
        let mut gs = match st.guilds.get(&m.guild.id) {
            Some(g) if self.client.manifest(&g.server).is_some() => g.clone(),
            Some(_) => return Err("this guild's server isn't in the bridge account's data any more".into()),
            None => {
                let sid = self.client.create_server(if name.is_empty() { "Discord" } else { &name }, None).await.map_err(e2s)?;
                let man = self.client.manifest(&sid).ok_or("the new server is missing")?;
                let g = GuildState {
                    server: sid,
                    spare_category: man.categories.first().map(|c| c.id.clone()),
                    spare_channel: man.channels.front().map(|c| c.id.clone()),
                    categories: Default::default(),
                    channels: Default::default(),
                    threads: Default::default(),
                    unnamed: Default::default(),
                    personas: Default::default(),
                    attached: false,
                    made_categories: Default::default(),
                    roles: Default::default(),
                };
                // Saved at once: a failure below must not make a second server.
                st.guilds.insert(m.guild.id, g.clone());
                self.save(st.clone())?;
                g
            }
        };
        let server = gs.server.clone();
        self.client.ensure_bridge(&server, "Discord").await.map_err(e2s)?;
        let man = self.client.manifest(&server).ok_or("server gone")?;
        let description: String = m.guild.description.chars().take(1000).collect();
        if (!name.is_empty() && man.name != name) || man.description != description {
            self.client.edit_server(&server, (!name.is_empty()).then(|| name.clone()), Some(description), None).await.map_err(e2s)?;
        }

        let mut cats = vec![];
        let mut cat_index = HashMap::new();
        for c in &m.categories {
            let known = gs.categories.get(&c.id).filter(|id| man.categories.iter().any(|x| &x.id == *id)).cloned();
            let id = known.or_else(|| gs.spare_category.take());
            cat_index.insert(c.id, cats.len());
            cats.push(LayoutCategory { id, name: c.name.clone(), position: c.position, keep: false });
        }
        let closed = self.closed(m.guild.id).await?.unwrap_or(Visibility::Roles(Default::default()));
        st = self.state();
        gs.roles = st.guilds.get(&m.guild.id).map(|g| g.roles.clone()).unwrap_or_default();
        let man = self.client.manifest(&server).ok_or("server gone")?;
        let mut chans = vec![];
        let mut keys = vec![];
        for c in &m.channels {
            let Some((kind, forum)) = kind_of(&c.kind) else { continue };
            let known = gs.channels.get(&c.id).map(|x| x.id.clone()).filter(|id| man.channel(id).is_some());
            let id = known.or_else(|| if kind == ChannelKind::Text && !forum { gs.spare_channel.take() } else { None });
            // One it has already is narrowed here if need be, and opened by
            // `roles`, if at all.
            let cs = gs.channels.get_mut(&c.id);
            let now = id.as_ref().and_then(|id| man.channel(id)).map(|ch| &ch.visibility);
            let theirs = cs.as_ref().zip(now).is_some_and(|(cs, now)| roles::by_hand(&man, cs, now));
            let visibility = match now {
                Some(now) if theirs => now.clone(),
                Some(now) if c.private && *now != Visibility::Everyone => now.clone(),
                _ if c.private => closed.clone(),
                _ => Visibility::Everyone,
            };
            if let Some(cs) = cs.filter(|_| !theirs) {
                cs.setting = Some(visibility.clone());
            }
            chans.push(LayoutChannel {
                id,
                name: c.name.clone(),
                topic: c.topic.clone(),
                category: c.category.and_then(|k| cat_index.get(&k).copied()),
                position: c.position,
                kind,
                forum,
                visibility,
                age_restricted: c.nsfw,
            });
            keys.push(c.id);
        }
        // Noted before it's done: cut off in between, it mustn't look like
        // somebody's choice (`by_hand`).
        if let Some(g) = st.guilds.get_mut(&m.guild.id) {
            for (k, c) in g.channels.iter_mut() {
                c.setting = gs.channels.get(k).and_then(|x| x.setting.clone());
            }
        }
        self.save(st.clone())?;
        let (cat_ids, chan_ids) = self.client.bridge_layout(&server, cats, chans).await.map_err(e2s)?;
        for (c, id) in m.categories.iter().zip(cat_ids) {
            gs.categories.insert(c.id, id);
        }
        let man = self.client.manifest(&server).ok_or("server gone")?;
        let now = now_ms();
        let mut out = serde_json::Map::new();
        for (k, id) in keys.iter().zip(chan_ids) {
            let ch = man.channel(&id).ok_or("a mirrored channel is missing")?;
            let group = ch.group.id;
            let prev = gs.channels.get(k).cloned();
            let readers = match &prev {
                Some(p) if p.id == id && p.setting.is_none() => p.readers.clone(),
                _ => Some(ch.visibility.clone()),
            };
            // Bridged again after a break: what was said meanwhile can be
            // copied in (what was bridged before is known, and skipped).
            let since = prev.as_ref().filter(|p| !p.off).map(|p| p.since).unwrap_or(now);
            gs.channels.insert(*k, ChannelState { id: id.clone(), group, since, copying: prev.as_ref().is_some_and(|p| p.copying), told_at: prev.as_ref().map_or(0, |p| p.told_at), told: prev.as_ref().is_some_and(|p| p.told), round: prev.as_ref().map_or(0, |p| p.round), copied: prev.map_or(0, |p| p.copied), off: false, attached: false, readers, setting: None });
            out.insert(id_str(*k), json!({"channel": id.0, "group": group.to_base64(), "since": since, "made": true}));
        }
        // What the server was made with and nothing took over: a mirror of
        // a guild shouldn't have a #general the guild hasn't.
        if !keys.is_empty() {
            if let Some(c) = gs.spare_channel.take() {
                let _ = self.client.delete_channel(&server, &c).await;
            }
            if let Some(c) = gs.spare_category.take() {
                if !self.client.manifest(&server).is_some_and(|m| m.channels.iter().any(|ch| ch.category.as_ref() == Some(&c))) {
                    let _ = self.client.delete_category(&server, &c).await;
                }
            }
        }
        st.guilds.insert(m.guild.id, gs);
        self.save(st)?;
        self.uncompare(&m);
        self.say_channels(&server).await;

        let mut invite = self.client.bridge_invite(&server, m.invite).await.map_err(e2s)?;
        let start = Instant::now();
        while m.invite && invite.is_none() && start.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            invite = self.client.bridge_invite(&server, false).await.map_err(e2s)?;
        }
        Ok(json!({"server": server.0, "invite": invite, "channels": out}))
    }

    /// Bridged, maybe after a while of not being: who reads these has to be
    /// compared before anything private goes in.
    fn uncompare(&self, m: &Mirror) {
        let mut c = self.compared.lock().unwrap();
        c.retain(|id| !m.channels.iter().any(|x| x.id == *id));
    }

    /// Make a Discord thread a sigcord thread on `root`, dated as on
    /// Discord so what was said in it since counts as in it.
    async fn add_thread(&self, guild: u64, channel: u64, root: &MessageRef, t: &ThreadRef) -> Result<(), String> {
        let server = self.state().guilds.get(&guild).ok_or("guild gone")?.server.clone();
        let created_at = snowflake_ms(t.id).min(root.sent_at);
        let ids = self.client.bridge_threads(&server, vec![LayoutThread { root: root.clone(), name: t.name.clone(), created_at }]).await.map_err(e2s)?;
        let mut st = self.state();
        let gs = st.guilds.get_mut(&guild).ok_or("guild gone")?;
        let root_author = (root.author != self.client.me()).then(|| root.author.clone());
        gs.threads.insert(t.id, ThreadState { channel, id: ids[0].clone(), root: root.sent_at, root_author });
        gs.unnamed.remove(&t.id);
        self.save(st)
    }

    /// Add a channel's copied threads to the server, as many at a time as go
    /// in one change; fewer only once they're `all` there. One that stops
    /// halfway is safe to do again: a root has one thread.
    async fn name_threads(&self, guild: u64, channel: u64, all: bool) -> Result<(), String> {
        let me = self.client.me();
        loop {
            let st = self.state();
            let gs = st.guilds.get(&guild).ok_or("guild gone")?;
            let group = gs.channels.get(&channel).ok_or("channel gone")?.group;
            let some: Vec<(u64, Unnamed)> = gs.unnamed.iter().filter(|(_, t)| t.channel == channel).take(THREADS_AT_ONCE).map(|(id, t)| (*id, t.clone())).collect();
            if some.is_empty() || (!all && some.len() < THREADS_AT_ONCE) {
                return Ok(());
            }
            let layout = some.iter().map(|(id, t)| LayoutThread {
                root: MessageRef { group, author: t.root_author.clone().unwrap_or(me.clone()), sent_at: t.root },
                name: t.name.clone(),
                created_at: snowflake_ms(*id).min(t.root),
            });
            let ids = self.client.bridge_threads(&gs.server, layout.collect()).await.map_err(e2s)?;
            let mut st = self.state();
            let gs = st.guilds.get_mut(&guild).ok_or("guild gone")?;
            for ((discord, t), id) in some.into_iter().zip(ids) {
                gs.unnamed.remove(&discord);
                gs.threads.insert(discord, ThreadState { channel, id, root: t.root, root_author: t.root_author });
            }
            self.save(st)?;
        }
    }

    /// The sigcord thread a Discord thread is, made if need be, for a live
    /// post: its root.
    async fn live_thread(&self, guild: u64, channel: u64, group: GroupId, t: &ThreadRef) -> Result<MessageRef, String> {
        let me = self.client.me();
        if let Some(ts) = self.state().guilds.get(&guild).and_then(|g| g.threads.get(&t.id)) {
            return Ok(MessageRef { group, author: ts.root_author.clone().unwrap_or(me), sent_at: ts.root });
        }
        // Its starter message, if we have it; else a line naming it.
        let root = match self.store.placed(t.id)?.filter(|p| p.group == group) {
            Some(p) => p.target(&me),
            None => {
                let at = self.client.bridge_post(&group, "Discord", &format!("🧵 {}", t.name), vec![], None).await.map_err(e2s)?;
                self.store.put(&[(t.id, Placed { group, author: None, sent_at: at, channel, thread: Some(t.id), copied: false, deleted: false, instead: None, words: None })])?;
                MessageRef { group, author: me.clone(), sent_at: at }
            }
        };
        self.add_thread(guild, channel, &root, t).await?;
        Ok(root)
    }

    async fn post(&self, p: Post) -> Result<Value, String> {
        if let Some(done) = self.store.placed(p.id)? {
            return Ok(json!({"sent_at": done.sent_at, "again": true}));
        }
        let me = self.client.me();
        let st = self.state();
        if let Some(wait) = self.gate(&st, p.channel, p.private)?.answer() {
            return Ok(wait);
        }
        let (guild, gs, cs) = st.channel(p.channel).ok_or("that channel isn't bridged")?;
        let group = cs.group;
        // A forum post's first message has the thread's id: it's the root.
        let starts = p.thread.as_ref().filter(|t| t.id == p.id);
        let root = match &p.thread {
            Some(t) if starts.is_none() => Some(self.live_thread(guild, p.channel, group, t).await?),
            _ => None,
        };
        let quote = match p.reply_to.map(|r| self.store.placed(r)).transpose()?.flatten() {
            Some(pl) if !pl.deleted && pl.group == group => Some(pl.target(&me)),
            _ => root.clone(),
        };
        let stickers::Told { content, ours: mut stickers, pictures } = self.stickers_in(guild, &p.stickers, &p.content);
        let url = refused::on_discord(guild, p.thread.as_ref().map_or(p.channel, |t| t.id), p.id);
        // Its files, and then the stickers' pictures: one of those that can't go
        // is words.
        let all: Vec<FileIn> = p.files.iter().chain(pictures.iter().map(|(f, _)| f)).cloned().collect();
        let mut files = self.client.bridge_files(all.iter().map(|f| f.path.clone()).collect()).await;
        files.voice = matches!(&all[..], [f] if f.voice) && files.left_out.is_empty();
        let mut went: Vec<FileIn> = all.iter().enumerate().filter(|(i, _)| !files.left_out.contains(i)).map(|(_, f)| f.clone()).collect();
        let mut instead = refused::instead(&files.left_out.iter().filter_map(|i| p.files.get(*i)).collect::<Vec<_>>(), &url);
        let mut seen: Vec<&(FileIn, String)> = pictures.iter().filter(|(f, _)| went.contains(f)).collect();
        let text_of = |seen: &[&(FileIn, String)]| self.text_in(Some(guild), &seen.iter().fold(content.clone(), |c, (_, words)| stickers::without(&c, words)));
        let with = |instead: &Option<LinkIn>| p.links.iter().chain(instead).cloned().collect::<Vec<_>>();
        let card = p.card.filter(|_| all.is_empty()).map(BridgeCard::from);
        let mut text = with_links(&text_of(&seen), &with(&instead));
        // Nothing but a sticker: that's the message.
        let only = (text.trim().is_empty() && all.is_empty() && !stickers.is_empty()).then(|| stickers.remove(0));
        let mut is_one = false;
        let mut sent = match &only {
            Some(s) => self.post_sticker(&group, &p.author.name, s, quote.as_ref()).await.map(|(at, is)| {
                is_one = is;
                at
            }),
            None => self.client.bridge_post_card(&group, &p.author.name, &text, &files, quote.as_ref(), card.as_ref()).await,
        };
        if let Some(e) = sent.as_ref().err().filter(|e| only.is_none() && refused::refused(e)) {
            tracing::warn!("bridge: a post goes as words with a link: {e}");
            went.clear();
            seen.clear();
            instead = refused::instead(&p.files.iter().collect::<Vec<_>>(), &url);
            text = refused::words_only(&p.author.name, &text_of(&seen), &with(&instead), url);
            sent = self.client.bridge_post_card(&group, &p.author.name, &text, &BridgeFiles::default(), quote.as_ref(), card.as_ref()).await;
        }
        let at = sent.map_err(e2s)?;
        let placed = Placed { group, author: None, sent_at: at, channel: p.channel, thread: p.thread.as_ref().map(|t| t.id), copied: false, deleted: false, instead, words: None };
        // First this: what's placed isn't posted again.
        if let Some(s) = only.as_ref().filter(|_| is_one) {
            self.store.add_sticker(p.id, &group, s.id, at)?;
        }
        self.store.put(&[(p.id, placed)])?;
        self.keep().await;
        self.keep_card(p.id, card.as_ref(), &text)?;
        for id in seen.iter().filter_map(|(f, _)| f.id) {
            self.store.add_sticker(p.id, &group, id, 0)?;
        }
        // The post is out, whatever becomes of this.
        if let Err(e) = self.ours_later(&MessageRef { group, author: me.clone(), sent_at: at }, p.id, &went) {
            tracing::warn!("bridge: a post's files won't be there for who joins later: {e}");
        }
        let this = MessageRef { group, author: me, sent_at: at };
        if let Some(t) = starts {
            self.add_thread(guild, p.channel, &this, t).await?;
        }
        let thread = root.as_ref().or(starts.map(|_| &this));
        if let Err(e) = self.stickers_after(p.id, &p.author.name, &stickers, &group, thread).await {
            tracing::warn!("bridge: a post goes without a sticker: {e}");
        }
        let need_avatar = p.author.avatar.as_ref().is_some_and(|k| gs.personas.get(&p.author.name) != Some(k));
        Ok(json!({"sent_at": at, "need_avatar": need_avatar}))
    }

    /// What we've just sent, changed or taken back is so in our own copy too,
    /// on disk before we answer: who joins later has their past from it, and
    /// we may be killed at any moment.
    async fn keep(&self) {
        let c = self.client.clone();
        let _ = tokio::task::spawn_blocking(move || c.save_now()).await;
    }

    async fn edit(&self, e: Edit) -> Result<Value, String> {
        let Some(mut p) = self.store.placed(e.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        if p.author.is_some() || p.deleted {
            return Ok(json!({"skipped": "not ours to edit"}));
        }
        if let Some(wait) = self.gate(&self.state(), p.channel, e.private)?.answer() {
            return Ok(wait);
        }
        let mut links = if p.copied && !e.files.is_empty() { self.files_on(e.id, &e.files)?.1 } else { e.links };
        links.extend(p.instead.clone());
        let guild = self.state().guild_of(p.channel);
        let card = e.card.filter(|_| !p.copied).map(BridgeCard::from);
        let content = self.without_sent(e.id, &e.stickers, e.in_words.as_deref().filter(|_| p.copied).unwrap_or(&e.content))?;
        let content = self.text_in(guild, &content);
        let mut text = with_links(&content, &links);
        if text.trim().is_empty() && self.is_sticker(e.id, &p)? {
            self.unsay(e.id, p).await?;
            return Ok(json!({}));
        }
        self.video_goes(e.id, &p, card.as_ref().filter(|c| c.fits(&text)).map(|c| c.url.as_str())).await?;
        let mut sent = self.say(e.id, &p, &e.author.name, &text, card.as_ref()).await;
        if let (Some(why), Some(guild)) = (sent.as_ref().err().filter(|e| refused::refused(e)), guild) {
            tracing::warn!("bridge: an edit goes cut short, with a link: {why}");
            text = refused::words_only(&e.author.name, &content, &links, refused::on_discord(guild, p.thread.unwrap_or(p.channel), e.id));
            self.video_goes(e.id, &p, card.as_ref().filter(|c| c.fits(&text)).map(|c| c.url.as_str())).await?;
            sent = self.say(e.id, &p, &e.author.name, &text, card.as_ref()).await;
        }
        let at = sent.map_err(e2s)?;
        if at != p.said_at() {
            p.words = Some(at);
            self.store.put(&[(e.id, p)])?;
        }
        self.keep().await;
        self.keep_card(e.id, card.as_ref(), &text)?;
        Ok(json!({}))
    }

    async fn delete(&self, d: Target) -> Result<Value, String> {
        let Some(mut p) = self.store.placed(d.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        if p.deleted {
            return Ok(json!({"skipped": "already deleted"}));
        }
        let st = self.state();
        let attached = st.guild_of(p.channel).and_then(|g| st.guilds.get(&g)).is_some_and(|g| g.attached);
        let r = match &p.author {
            None => {
                if let Err(e) = self.video_goes(d.id, &p, None).await {
                    tracing::warn!("bridge: a card's video stays: {e}");
                }
                self.stickers_go(d.id, &p).await;
                self.client.delete_message(&p.group, p.sent_at).await
            }
            // In a server the bridge was let into, its members' messages
            // are its admins' to take down, not Discord's.
            Some(_) if attached => {
                p.deleted = true;
                self.store.put(&[(d.id, p)])?;
                return Ok(json!({"skipped": "a member's message in a server the bridge was let into"}));
            }
            // A sigcord member's message, deleted on Discord: as the
            // channel's Signal admin, if this backend can (signal-cli
            // can't yet), else it stays on sigcord.
            Some(_) => match self.client.delete_for_everyone(&p.target(&self.client.me())).await {
                Err(e) => {
                    p.deleted = true;
                    self.store.put(&[(d.id, p)])?;
                    return Ok(json!({"skipped": e.to_string()}));
                }
                ok => ok,
            },
        };
        p.deleted = true;
        self.store.put(&[(d.id, p.clone())])?;
        self.keep().await;
        // One that arrived meanwhile.
        if p.author.is_none() {
            self.video_goes(d.id, &p, None).await?;
        }
        r.map(|_| json!({})).map_err(e2s)
    }

    async fn persona(&self, p: Persona) -> Result<Value, String> {
        let server = self.state().guilds.get(&p.guild).ok_or("that guild isn't bridged")?.server.clone();
        {
            let mut last = self.persona_at.lock().await;
            if let Some(wait) = last.and_then(|t| PERSONA_GAP.checked_sub(t.elapsed())) {
                tokio::time::sleep(wait).await;
            }
            *last = Some(Instant::now());
        }
        self.client.send_persona(&server, &p.author.name, &p.path).await.map_err(e2s)?;
        // It may have waited for posts to go first, so they don't wait for it.
        let _turn = self.turn.lock().await;
        let mut st = self.state();
        let gs = st.guilds.get_mut(&p.guild).ok_or("that guild isn't bridged")?;
        gs.personas.insert(p.author.name.clone(), p.author.avatar.clone().unwrap_or_default());
        self.save(st)?;
        Ok(json!({}))
    }

    /// Whether a message from before its channel went live is here. What's
    /// placed for one that starts a thread can be the line naming that, for
    /// someone wrote in the thread before the past was copied (`live_thread`):
    /// the message itself is still to come.
    fn has_old(&self, id: u64) -> Result<bool, String> {
        Ok(self.store.placed(id)?.is_some_and(|p| p.copied || p.thread != Some(id)))
    }

    async fn history(&self, h: History) -> Result<Value, String> {
        let me = self.client.me();
        let st = self.state();
        if let Some(wait) = self.gate(&st, h.channel, h.private)?.answer() {
            return Ok(wait);
        }
        let (guild, gs, cs) = st.channel(h.channel).ok_or("that channel isn't bridged")?;
        let (server, group, since) = (gs.server.clone(), cs.group, cs.since);
        let mut need_avatar: Vec<String> = vec![];
        for it in &h.items {
            let a = &it.author;
            if a.avatar.as_ref().is_some_and(|k| gs.personas.get(&a.name) != Some(k)) && !need_avatar.contains(&a.name) {
                need_avatar.push(a.name.clone());
            }
        }
        if !h.items.is_empty() && self.client.history_hold(&group).is_none() {
            self.client.set_history_hold(&group, Some(since));
        }
        let known_thread = h.thread.as_ref().and_then(|t| gs.threads.get(&t.id)).cloned();
        // The thread's root: what we placed under its id (its starter
        // message, or a line naming it).
        let mut root: Option<MessageRef> = match (&h.thread, &known_thread) {
            (_, Some(ts)) => Some(MessageRef { group, author: ts.root_author.clone().unwrap_or(me.clone()), sent_at: ts.root }),
            (Some(t), None) => self.store.placed(t.id)?.filter(|p| p.group == group).map(|p| p.target(&me)),
            _ => None,
        };

        // A copied message's time: its own, before the channel went live
        // (the hold covers it), and not one of ours already.
        let mut taken: HashSet<u64> = HashSet::new();
        let mut slot = |at: u64| -> Result<u64, String> {
            let mut t = at.min(since.saturating_sub(1));
            while taken.contains(&t) || self.store.discord_of(&group, t, None)?.is_some() {
                t += 1;
            }
            taken.insert(t);
            Ok(t)
        };
        let mut items = vec![];
        let mut placed = vec![];
        let mut files = vec![];
        let mut here: HashMap<u64, (u64, String)> = HashMap::new();
        if let (Some(t), None) = (&h.thread, &root) {
            // A thread with no starter message: a line naming it, at its start.
            if h.items.first().is_none_or(|i| i.id != t.id) {
                let at = slot(snowflake_ms(t.id))?;
                let body = guild_core::bridge::body("Discord", &format!("🧵 {}", t.name));
                items.push(guild_core::history::HistoryItem { author: me.clone(), sent_at: at, body, ..Default::default() });
                placed.push((t.id, Placed { group, author: None, sent_at: at, channel: h.channel, thread: Some(t.id), copied: true, deleted: false, instead: None, words: None }));
                root = Some(MessageRef { group, author: me.clone(), sent_at: at });
            }
        }
        let mut skipped = 0;
        for it in &h.items {
            if here.contains_key(&it.id) || self.has_old(it.id)? {
                skipped += 1;
                continue;
            }
            let at = slot(it.at.unwrap_or_else(|| snowflake_ms(it.id)))?;
            let target = match it.reply_to {
                Some(r) => match here.get(&r) {
                    Some((t, _)) => Some(MessageRef { group, author: me.clone(), sent_at: *t }),
                    None => self.store.placed(r)?.filter(|p| p.group == group && !p.deleted).map(|p| p.target(&me)),
                },
                None => None,
            };
            let target = target.or_else(|| root.clone().filter(|_| h.thread.as_ref().is_some_and(|t| t.id != it.id)));
            let quote = target.map(|r| {
                let text = if r.author == me { here.values().find(|(t, _)| *t == r.sent_at).map(|(_, b)| b.clone()) } else { None };
                let text = text.or_else(|| self.client.message_text(&r)).unwrap_or_default();
                Quote { author: r.author, sent_at: r.sent_at, text, ranges: vec![], group: None }
            });
            let (on, mut links) = self.files_on(it.id, &it.files)?;
            links.extend(it.links.iter().cloned());
            let body = guild_core::bridge::body(&it.author.name, &with_links(&self.text_in(Some(guild), &it.content), &links));
            here.insert(it.id, (at, body.clone()));
            let attachments = on.iter().map(|k| k.attachment.clone()).collect();
            items.push(guild_core::history::HistoryItem { author: me.clone(), sent_at: at, body, quote, attachments, edited: it.edited, ..Default::default() });
            if !it.files.is_empty() {
                files.push((it.id, on));
            }
            placed.push((it.id, Placed { group, author: None, sent_at: at, channel: h.channel, thread: h.thread.as_ref().map(|t| t.id), copied: true, deleted: false, instead: None, words: None }));
            if h.thread.as_ref().is_some_and(|t| t.id == it.id) {
                root = Some(MessageRef { group, author: me.clone(), sent_at: at });
            }
        }
        let added = self.client.bridge_import(&group, items).map_err(e2s)?;
        // On disk before they're noted as placed: a crash in between sends
        // them again, and the engine skips what it has.
        self.client.save_now();
        self.keep_seals(files.iter().flat_map(|(_, on)| on));
        self.store.set_files(&files)?;
        self.store.put(&placed)?;

        let mut st = self.state();
        let gs = st.guilds.get_mut(&guild).ok_or("guild gone")?;
        if let (Some(t), None, Some(r)) = (&h.thread, &known_thread, root) {
            let root_author = (r.author != me).then_some(r.author);
            gs.unnamed.insert(t.id, Unnamed { channel: h.channel, name: t.name.clone(), root: r.sent_at, root_author });
        }
        let cs = gs.channels.get_mut(&h.channel).ok_or("channel gone")?;
        cs.copied += added as u64;
        cs.copying = true;
        // Nobody has been told of these. Kept, as the copy may be cut off.
        cs.told &= placed.is_empty();
        let news = cs.copied > 0 && !cs.told;
        self.save(st)?;
        self.name_threads(guild, h.channel, h.done).await?;
        if h.done {
            let mut st = self.state();
            st.guilds.get_mut(&guild).and_then(|g| g.channels.get_mut(&h.channel)).ok_or("channel gone")?.copying = false;
            self.save(st)?;
        }
        if h.done && self.client.history_hold(&group).is_some() {
            self.client.set_history_hold(&group, None);
            self.client.save_now();
            if news {
                self.tell(&server, vec![group]).await?;
            }
        }
        Ok(json!({"added": added, "skipped": skipped, "need_avatar": need_avatar}))
    }

    /// The server and its channels stay (and are remembered, so bridging
    /// again carries on where it left off); they just stop being bridged.
    /// Nothing is deleted. A server the bridge was let into is forgotten
    /// once the whole guild stops (it's detached, and attaching again needs
    /// its admins again); the channels the bridge made there are named, for
    /// its admins to keep or delete.
    async fn unmirror(&self, u: Unmirror) -> Result<Value, String> {
        let mut st = self.state();
        let whole = u.channels.is_empty();
        let Some(gs) = st.guilds.get_mut(&u.guild) else { return Ok(json!({"channels": 0, "made": [], "detached": false})) };
        let server = gs.server.clone();
        let man = self.client.manifest(&server);
        let mut groups = vec![];
        let mut made = vec![];
        for (k, c) in gs.channels.iter_mut() {
            if !c.off && (whole || u.channels.contains(&Snowflake(*k))) {
                c.off = true;
                c.copying = false;
                groups.push(c.group);
                if gs.attached && !c.attached {
                    made.extend(man.as_ref().and_then(|m| m.channel(&c.id)).map(|ch| ch.name.clone()));
                }
            }
        }
        let detached = gs.attached && whole;
        if detached {
            if let Some(g) = st.guilds.remove(&u.guild).filter(|g| man.is_some() && g.channels.values().any(|c| !c.attached)) {
                st.left.insert(u.guild, g);
            }
            let mut ok = self.attach_ok.lock().unwrap();
            if ok.remove(&u.guild).is_some() {
                self.store.save_attach_ok(&ok)?;
            }
        }
        self.save(st)?;
        if man.is_some() && !groups.is_empty() {
            self.say_channels(&server).await;
        }
        for g in &groups {
            self.client.set_history_hold(g, None);
            if let Err(e) = self.client.bridge_post(g, "Discord", "This channel is no longer bridged to Discord.", vec![], None).await {
                tracing::warn!("unbridged notice: {e}");
            }
        }
        Ok(json!({"channels": groups.len(), "made": made, "detached": detached}))
    }

    // ------------------------------------------------------------- events

    /// What sigcord members do in bridged channels, to Fletcher, in order.
    pub async fn events(&self, mut rx: mpsc::UnboundedReceiver<BackendEvent>) {
        while let Some(ev) = rx.recv().await {
            // (A control message's are the client's to read.)
            let files: Vec<String> = match &ev {
                BackendEvent::Message { body, attachments, .. } if !control::is_control_body(body) => attachments.iter().map(|a| a.id.clone()).collect(),
                _ => vec![],
            };
            if let Err(e) = self.on_event(ev).await {
                tracing::warn!("bridge: {e}");
            }
            self.done_with(&files);
        }
    }

    pub async fn on_event(&self, ev: BackendEvent) -> Result<(), String> {
        let me = self.client.me();
        let st = self.state();
        match ev {
            BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, meta } => {
                if author == me {
                    return Ok(());
                }
                if control::is_control_body(&body) {
                    return self.on_control(&st, &group, &author, &body);
                }
                if edit_of.is_none() && dm_peer(&group).as_ref() == Some(&author) {
                    if !self.confirm_attach(&author, &body).await? {
                        self.about_a_link(&author, &body).await?;
                    }
                    return Ok(());
                }
                let Some((guild, channel)) = st.by_group(&group) else { return Ok(()) };
                // Disappearing and view-once messages stay on Signal.
                if meta.timer().is_some() || meta.view_once {
                    return Ok(());
                }
                if edit_of.is_none() && self.is_card_video(&MessageRef { group, author: author.clone(), sent_at }, &body, quote.as_ref(), &attachments) {
                    return Ok(());
                }
                let (mut text, mut marked) = self.text_out(guild, &group, &body, &meta.ranges);
                if let Some(orig) = edit_of {
                    if let Some(id) = self.store.discord_of(&group, orig, Some(&author))? {
                        let thread = self.store.placed(id)?.and_then(|p| p.thread);
                        let mut data = json!({"channel": id_str(channel), "thread": thread.map(id_str), "id": id_str(id), "content": text});
                        if !marked.is_empty() {
                            data["markdown"] = json!(marked);
                        }
                        self.emit("edit", data);
                    }
                    return Ok(());
                }
                if let Some(p) = &meta.poll {
                    let opts: Vec<String> = p.options.iter().map(|o| format!("• {o}")).collect();
                    text = format!("📊 {}\n{}", p.question, opts.join("\n"));
                }
                let mut discord_sticker = None;
                if let Some(s) = &sticker {
                    // (signal-cli doesn't say which emoji.)
                    text = if s.emoji.is_empty() { "[sticker]".into() } else { format!("[sticker {}]", s.emoji) };
                    if let Some((t, d)) = self.sticker_out(guild, s) {
                        (text, discord_sticker) = (t, d);
                    }
                }
                if meta.poll.is_some() || sticker.is_some() {
                    marked.clear();
                }
                let out = self.files_out(&attachments).await;
                let (reply_to, thread) = match &quote {
                    Some(q) => {
                        let who = (q.author != me).then_some(&q.author);
                        let id = self.store.discord_of(&group, q.sent_at, who)?;
                        let in_thread = id.map(|i| self.store.placed(i)).transpose()?.flatten().and_then(|p| p.thread);
                        let thread = in_thread.or_else(|| if who.is_none() { st.thread_by_root(&group, q.sent_at) } else { None });
                        // A reply to a thread's root is a message in it.
                        let reply_to = id.filter(|i| Some(*i) != thread);
                        (reply_to, thread)
                    }
                    None => (None, None),
                };
                let mut data = json!({
                    "guild": id_str(guild),
                    "channel": id_str(channel),
                    "thread": thread.map(id_str),
                    "author": {"aci": author.0, "name": self.client.name_in(&group, &author)},
                    "content": text,
                    "files": out.files,
                    "reply_to": reply_to.map(id_str),
                    "sent_at": sent_at,
                });
                if !marked.is_empty() {
                    data["markdown"] = json!(marked);
                }
                if let Some(d) = discord_sticker {
                    data["sticker"] = d;
                }
                if !out.missing.is_empty() {
                    data["missing"] = json!(out.missing);
                }
                let answer = self.ask("message", data, ANSWER_WAIT).await;
                let id = answer.as_ref().ok().and_then(|v| v.get("id")).and_then(|i| match i {
                    Value::String(s) => s.parse().ok(),
                    v => v.as_u64(),
                });
                let ids: Vec<u64> = answer.as_ref().ok().and_then(|v| v["files"].as_array()).map_or(vec![], |l| l.iter().filter_map(|i| i.as_str()?.parse().ok()).collect());
                let at = MessageRef { group, author: author.clone(), sent_at };
                match (id, answer) {
                    (Some(id), _) => self.store.put(&[(id, Placed { group, author: Some(author), sent_at, channel, thread, copied: false, deleted: false, instead: None, words: None })])?,
                    (None, Err(e)) => tracing::warn!("bridge: Fletcher didn't post a message: {e}"),
                    (None, Ok(_)) => {}
                }
                self.theirs_later(at, id, out.at.iter().map(|i| (*i, &attachments[*i])).collect(), &ids)?;
            }
            BackendEvent::Delete { group, author, target_sent_at } => {
                if author != me {
                    self.deleted(&st, &group, target_sent_at, &author)?;
                }
            }
            // An admin taking down a member's message. A bridged Discord
            // post stays on Discord: sigcord's admins don't moderate it.
            BackendEvent::AdminDelete { group, author, target } => {
                if author != me && target.author != me {
                    self.deleted(&st, &group, target.sent_at, &target.author)?;
                }
            }
            BackendEvent::Reaction { group, author, target, emoji, remove, .. } => {
                if author != me {
                    self.member_reacted(&st, &MessageRef { group, ..target }, &author, Layer::Signal { emoji, remove })?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Someone who manages a server, 1:1, with a code an attach is waiting
    /// on: that guild may bridge into it. Whether it was that.
    async fn confirm_attach(&self, author: &Aci, body: &str) -> Result<bool, String> {
        let Some((code, p)) = self.codes.lock().unwrap().find(body) else { return Ok(false) };
        let reply = match self.client.manifest(&p.server) {
            _ if now_ms() >= p.expires => "That code has run out: run the bridge command on Discord again for a new one.".to_string(),
            None => "The bridge's account isn't in that server any more.".into(),
            Some(m) if !m.permissions_of(author).contains(Permissions::MANAGE_SERVER) => {
                format!("Only someone who can manage {} (Manage server) can agree to that.", m.name)
            }
            Some(m) => match self.free_for(&p.server, p.guild) {
                Err(e) => e,
                Ok(()) => {
                    {
                        let mut ok = self.attach_ok.lock().unwrap();
                        ok.insert(p.guild, p.server.clone());
                        self.store.save_attach_ok(&ok)?;
                    }
                    self.codes.lock().unwrap().take(&code);
                    tracing::info!("bridge: a guild may attach to {:?} now", p.server);
                    format!("Done: the Discord server “{}” may bridge into {} now. Whoever asked runs the bridge command there again to start.", p.guild_name, m.name)
                }
            },
        };
        let dm = dm_group(author).ok_or("not a person's chat")?;
        self.client.send_text(&dm, &reply, None).await.map_err(e2s)?;
        Ok(true)
    }

    fn deleted(&self, st: &State, group: &GroupId, sent_at: u64, author: &Aci) -> Result<(), String> {
        self.never_later(&MessageRef { group: *group, author: author.clone(), sent_at })?;
        let Some((_, channel)) = st.by_group(group) else { return Ok(()) };
        let Some(id) = self.store.discord_of(group, sent_at, Some(author))? else { return Ok(()) };
        let Some(mut p) = self.store.placed(id)? else { return Ok(()) };
        if p.deleted {
            return Ok(());
        }
        p.deleted = true;
        let thread = p.thread;
        self.store.put(&[(id, p)])?;
        self.emit("delete", json!({"channel": id_str(channel), "thread": thread.map(id_str), "id": id_str(id)}));
        Ok(())
    }
}

/// Speak JSON lines on stdin and stdout until stdin closes (Fletcher is
/// gone or restarting; it starts us again).
pub async fn run(bridge: std::sync::Arc<Bridge>, mut out: mpsc::UnboundedReceiver<String>, events: mpsc::UnboundedReceiver<BackendEvent>) -> anyhow::Result<()> {
    tokio::spawn(async move {
        let mut so = tokio::io::stdout();
        while let Some(line) = out.recv().await {
            if so.write_all(line.as_bytes()).await.is_err() || so.write_all(b"\n").await.is_err() || so.flush().await.is_err() {
                break;
            }
        }
    });
    bridge.give_files();
    bridge.emit("ready", bridge.hello().await);
    let b = bridge.clone();
    tokio::spawn(async move { b.events(events).await });
    let b = bridge.clone();
    tokio::spawn(async move { b.watch_linked().await });
    let b = bridge.clone();
    tokio::spawn(async move { b.upload_later().await });
    let b = bridge.clone();
    tokio::spawn(async move { b.tell_again().await });
    let b = bridge.clone();
    tokio::spawn(async move { b.swaps().await });
    // Requests run one at a time, in order, an emoji sync, a file, an
    // author's picture and who reacted beside them; answers to ours don't wait.
    let (tx, mut rx) = mpsc::unbounded_channel::<(Option<u64>, String, Value)>();
    let b = bridge.clone();
    tokio::spawn(async move {
        {
            let _turn = b.turn.lock().await;
            b.say_all_channels().await;
        }
        while let Some((id, op, data)) = rx.recv().await {
            // A sync may upload packs for minutes, and a file or a picture
            // waits its turn on Signal's servers: posts don't wait for them.
            // Nor does whoever asked for a code wait for a server being
            // bridged, or who asks who reacted for posts.
            if matches!(op.as_str(), "emoji_sync" | "file" | "persona" | "card_video" | "link" | "reactions") {
                b.asked.fetch_sub(1, Ordering::SeqCst);
                let b = b.clone();
                tokio::spawn(async move {
                    let r = b.handle(&op, data).await;
                    b.reply(id, &op, r);
                });
                continue;
            }
            let r = {
                let _turn = b.turn.lock().await;
                b.handle(&op, data).await
            };
            b.reply(id, &op, r);
            b.asked.fetch_sub(1, Ordering::SeqCst);
        }
    });
    let mut lines = stdin_lines();
    while let Some(line) = lines.recv().await {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        match parse_line(&line) {
            Ok(Line::Answer { re, result }) => bridge.answered(re, result),
            Ok(Line::Request { id, op, data }) => {
                if bridge.takes() {
                    let _ = tx.send((id, op, data));
                }
            }
            Err(e) => tracing::warn!("bridge: unreadable line from Fletcher: {e}"),
        }
    }
    tracing::info!("bridge: stdin closed; stopping");
    Ok(())
}

/// Fletcher's lines, read on a thread of our own, up to the first error.
/// Not `tokio::io::stdin()`: it reads on tokio's blocking pool, the read
/// can't be cancelled, and a runtime shutting down waits for it. Fletcher
/// keeps stdin open, so a SIGINT stopped everything but the process never
/// exited. A plain thread ends with the process.
fn stdin_lines() -> mpsc::Receiver<std::io::Result<String>> {
    use std::io::BufRead as _;
    let (tx, rx) = mpsc::channel(64);
    std::thread::Builder::new()
        .name("bridge-stdin".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let failed = line.is_err();
                if tx.blocking_send(line).is_err() || failed {
                    break;
                }
            }
        })
        .expect("a thread to read stdin");
    rx
}

/// What Discord gets `a` as. A photo or video comes without a name (or
/// with a phone's, from an older app), and goes by a plain one: Discord
/// shows it by its ending.
fn name_out(a: &guild_core::backend::Attachment) -> String {
    outbox_name(Some(&guild_core::forward::file_name(a)))
}

/// A sender's file name, safe to put in the outbox: no path parts, no
/// hidden files, no control characters, and short enough for any disk
/// (the outbox adds 33 bytes in front, and names top out at 255).
fn outbox_name(name: Option<&str>) -> String {
    let mut out = String::new();
    for c in name.unwrap_or_default().chars().filter(|c| !c.is_control() && *c != '/' && *c != '\\') {
        if out.len() + c.len_utf8() > 200 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_start_matches('.').trim().to_string();
    if out.is_empty() { "file".into() } else { out }
}

#[cfg(test)]
mod outbox_name_tests {
    use super::{name_out, outbox_name};

    #[test]
    fn photos_and_videos_get_an_ending() {
        let out = |kind: &str, name: Option<&str>| name_out(&guild_core::backend::Attachment { content_type: kind.into(), file_name: name.map(Into::into), ..Default::default() });
        assert_eq!(out("image/jpeg", None), "photo.jpg");
        assert_eq!(out("video/mp4", Some("PXL_20261226_151208.mp4")), "video.mp4");
        assert_eq!(out("application/pdf", Some("Minutes.pdf")), "Minutes.pdf");
    }

    #[test]
    fn names_are_safe_and_short() {
        assert_eq!(outbox_name(Some("cat.jpg")), "cat.jpg");
        assert_eq!(outbox_name(None), "file");
        assert_eq!(outbox_name(Some("../../etc/passwd")), "etcpasswd");
        assert_eq!(outbox_name(Some("..")), "file");
        assert_eq!(outbox_name(Some(".bashrc")), "bashrc");
        assert_eq!(outbox_name(Some("a\0b\nc.txt")), "abc.txt");
        let long = "é".repeat(300);
        assert!(outbox_name(Some(&long)).len() <= 200);
        assert!(outbox_name(Some(&long)).chars().all(|c| c == 'é'));
    }
}
