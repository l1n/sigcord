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
//!   channels: {discord id: {channel, group, since}}}`: `since` (ms) is
//!   when it went live; a copy is of what came before
//! * `post {channel, thread?, id, author, content, files, links,
//!   reply_to?}` → `{sent_at, need_avatar}`
//! * `edit {id, author, content}`, `delete {id}`, `react {id, emoji, user,
//!   remove}`. Text and reactions may hold the guild's emoji as Discord
//!   writes them (`<:name:id>`, `<a:name:id>`)
//! * `persona {guild, author, path}`: the author's picture, once per change
//! * `emoji_sync {guild, emoji?: [{id, name, animated, available?, path |
//!   image, fallback?}], stickers?: [{id, name, emoji, format, path |
//!   image}]}` → `{emoji, stickers, packs, uploaded, names: {discord id:
//!   ours}, need: [ids sent without a picture], failed: [{id, why}],
//!   unchanged?}`: the guild's emoji and stickers become the server's, in
//!   sticker packs (`emoji.rs`). A list left out stays as it is. It runs
//!   beside other requests, one sync at a time
//! * `history {channel, thread?, items, done}` → `{added, skipped,
//!   need_avatar: [author names]}`
//! * `unmirror {guild, channels}`, `status`, `ping`
//!
//! Events to Fletcher: `ready {aci}`; `message {guild, channel, thread?,
//! author: {aci, name}, content, files, reply_to?}`, answered with the
//! Discord message's `{id}`; `edit {channel, thread?, id, content}`;
//! `delete {channel, thread?, id}`; `reaction {channel, thread?, id, emoji,
//! remove, custom?: {id, name, animated}}`. A file is `{path, filename,
//! content_type, size}`, written to the data folder's outbox for Fletcher
//! to upload and then delete. The guild's emoji go out as Discord's markup
//! (a reaction's also as `custom`), and a sticker from the guild's sticker
//! pack as `sticker: {id, name}` on the message.
//!
//! Nothing the bridge's own account sends goes back to Fletcher, and
//! Fletcher drops its own webhook's posts, so nothing echoes.

mod emoji;
pub mod proto;
mod reactions;
pub mod store;
pub mod tap;
#[cfg(test)]
mod tests;

use guild_core::backend::{BackendEvent, Quote};
use guild_core::client::{Client, LayoutCategory, LayoutChannel, LayoutThread};
use guild_core::control;
use guild_core::ids::*;
use guild_core::manifest::ChannelKind;
use proto::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use reactions::Layer;
use store::{ChannelState, EmojiBook, GuildState, Placed, State, Store, ThreadState};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// How long Fletcher has to post a sigcord message to Discord.
const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// Persona pictures go to every member: at most one this often.
const PERSONA_GAP: Duration = Duration::from_secs(2);

pub struct Bridge {
    client: Client,
    store: Store,
    /// A copy of what's in the store, changed only by requests (one at a
    /// time) and saved with each change.
    state: Mutex<State>,
    out: mpsc::UnboundedSender<String>,
    next_id: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    /// Files from Signal for Fletcher to upload.
    outbox: PathBuf,
    persona_at: tokio::sync::Mutex<Option<Instant>>,
    /// Each guild's emoji and stickers as the last sync left them (its own
    /// store key: a sync runs beside other requests).
    emoji: Mutex<EmojiBook>,
    emoji_lock: tokio::sync::Mutex<()>,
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
    pub fn new(client: Client, store: Store, out: mpsc::UnboundedSender<String>, outbox: PathBuf) -> Result<Bridge, String> {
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
        Ok(Bridge {
            client,
            store,
            state: Mutex::new(state),
            out,
            next_id: AtomicU64::new(0),
            waiting: Mutex::new(HashMap::new()),
            outbox,
            persona_at: tokio::sync::Mutex::new(None),
            emoji: Mutex::new(emoji),
            emoji_lock: tokio::sync::Mutex::new(()),
        })
    }

    fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn save(&self, s: State) -> Result<(), String> {
        self.store.save_state(&s)?;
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
            "post" => self.post(parse(data)?).await,
            "edit" => self.edit(parse(data)?).await,
            "delete" => self.delete(parse(data)?).await,
            "react" => self.react(parse(data)?).await,
            "persona" => self.persona(parse(data)?).await,
            "emoji_sync" => self.emoji_sync(parse(data)?).await,
            "history" => self.history(parse(data)?).await,
            "unmirror" => self.unmirror(parse(data)?).await,
            _ => Err(format!("unknown op {op:?}")),
        }
    }

    fn status(&self) -> Result<Value, String> {
        let st = self.state();
        let guilds: Vec<Value> = st
            .guilds
            .iter()
            .map(|(gid, g)| {
                let m = self.client.manifest(&g.server);
                let link = m.as_ref().and_then(|m| self.client.group_info(&m.control_group.id)).and_then(|i| i.invite_link).map(|l| l.url);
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
                    "emoji": self.emoji_counts(*gid),
                })
            })
            .collect();
        Ok(json!({"aci": self.client.me().0, "guilds": guilds, "messages": self.store.count()?}))
    }

    async fn mirror(&self, m: Mirror) -> Result<Value, String> {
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
                    personas: Default::default(),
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
            cats.push(LayoutCategory { id, name: c.name.clone(), position: c.position });
        }
        let mut chans = vec![];
        let mut keys = vec![];
        for c in &m.channels {
            let Some((kind, forum)) = kind_of(&c.kind) else { continue };
            let known = gs.channels.get(&c.id).map(|x| x.id.clone()).filter(|id| man.channel(id).is_some());
            let id = known.or_else(|| if kind == ChannelKind::Text && !forum { gs.spare_channel.take() } else { None });
            chans.push(LayoutChannel {
                id,
                name: c.name.clone(),
                topic: c.topic.clone(),
                category: c.category.and_then(|k| cat_index.get(&k).copied()),
                position: c.position,
                kind,
                forum,
                private: c.private,
                age_restricted: c.nsfw,
            });
            keys.push(c.id);
        }
        let (cat_ids, chan_ids) = self.client.bridge_layout(&server, cats, chans).await.map_err(e2s)?;
        for (c, id) in m.categories.iter().zip(cat_ids) {
            gs.categories.insert(c.id, id);
        }
        let man = self.client.manifest(&server).ok_or("server gone")?;
        let now = now_ms();
        let mut out = serde_json::Map::new();
        for (k, id) in keys.iter().zip(chan_ids) {
            let group = man.channel(&id).ok_or("a mirrored channel is missing")?.group.id;
            let prev = gs.channels.get(k).cloned();
            // Bridged again after a break: what was said meanwhile can be
            // copied in (what was bridged before is known, and skipped).
            let since = prev.as_ref().filter(|p| !p.off).map(|p| p.since).unwrap_or(now);
            gs.channels.insert(*k, ChannelState { id: id.clone(), group, since, copying: prev.as_ref().is_some_and(|p| p.copying), copied: prev.map_or(0, |p| p.copied), off: false });
            out.insert(id_str(*k), json!({"channel": id.0, "group": group.to_base64(), "since": since}));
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

        let mut invite = self.client.bridge_invite(&server, m.invite).await.map_err(e2s)?;
        let start = Instant::now();
        while m.invite && invite.is_none() && start.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            invite = self.client.bridge_invite(&server, false).await.map_err(e2s)?;
        }
        Ok(json!({"server": server.0, "invite": invite, "channels": out}))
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
        self.save(st)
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
                self.store.put(&[(t.id, Placed { group, author: None, sent_at: at, channel, thread: Some(t.id), copied: false, deleted: false })])?;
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
            _ => root,
        };
        let text = with_links(&self.text_in(Some(guild), &p.content), &p.links);
        let files = p.files.iter().map(|f| f.path.clone()).collect();
        let at = self.client.bridge_post(&group, &p.author.name, &text, files, quote.as_ref()).await.map_err(e2s)?;
        let placed = Placed { group, author: None, sent_at: at, channel: p.channel, thread: p.thread.as_ref().map(|t| t.id), copied: false, deleted: false };
        self.store.put(&[(p.id, placed)])?;
        if let Some(t) = starts {
            self.add_thread(guild, p.channel, &MessageRef { group, author: me, sent_at: at }, t).await?;
        }
        let need_avatar = p.author.avatar.as_ref().is_some_and(|k| gs.personas.get(&p.author.name) != Some(k));
        Ok(json!({"sent_at": at, "need_avatar": need_avatar}))
    }

    async fn edit(&self, e: Edit) -> Result<Value, String> {
        let Some(p) = self.store.placed(e.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        if p.author.is_some() || p.deleted {
            return Ok(json!({"skipped": "not ours to edit"}));
        }
        let text = with_links(&self.text_in(self.state().guild_of(p.channel), &e.content), &e.links);
        self.client.bridge_edit(&p.group, p.sent_at, &e.author.name, &text).await.map_err(e2s)?;
        Ok(json!({}))
    }

    async fn delete(&self, d: Target) -> Result<Value, String> {
        let Some(mut p) = self.store.placed(d.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        if p.deleted {
            return Ok(json!({"skipped": "already deleted"}));
        }
        let r = match &p.author {
            None => self.client.delete_message(&p.group, p.sent_at).await,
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
        self.store.put(&[(d.id, p)])?;
        r.map(|_| json!({})).map_err(e2s)
    }

    async fn react(&self, r: Target) -> Result<Value, String> {
        let Some(p) = self.store.placed(r.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        // Kept under the emoji, or a guild emoji's id (its name can change).
        let Some((key, emoji)) = self.reaction_in(self.state().guild_of(p.channel), &r.emoji) else {
            return Ok(json!({"skipped": "not an emoji Signal takes"}));
        };
        let mut who = self.store.reactors(r.id, "d", &key)?;
        let was = !who.is_empty();
        let user = r.user.to_string();
        who.retain(|u| u != &user);
        if !r.remove {
            who.push(user);
        }
        if was != !who.is_empty() {
            let target = p.target(&self.client.me());
            self.client.react(&target, emoji, !who.is_empty()).await.map_err(e2s)?;
        }
        self.store.set_reactors(r.id, "d", &key, &who)?;
        Ok(json!({}))
    }

    async fn persona(&self, p: Persona) -> Result<Value, String> {
        let mut st = self.state();
        let gs = st.guilds.get_mut(&p.guild).ok_or("that guild isn't bridged")?;
        {
            let mut last = self.persona_at.lock().await;
            if let Some(wait) = last.and_then(|t| PERSONA_GAP.checked_sub(t.elapsed())) {
                tokio::time::sleep(wait).await;
            }
            *last = Some(Instant::now());
        }
        self.client.send_persona(&gs.server, &p.author.name, &p.path).await.map_err(e2s)?;
        gs.personas.insert(p.author.name.clone(), p.author.avatar.clone().unwrap_or_default());
        self.save(st)?;
        Ok(json!({}))
    }

    async fn history(&self, h: History) -> Result<Value, String> {
        let me = self.client.me();
        let st = self.state();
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
        let mut here: HashMap<u64, (u64, String)> = HashMap::new();
        if let (Some(t), None) = (&h.thread, &root) {
            // A thread with no starter message: a line naming it, at its start.
            if h.items.first().is_none_or(|i| i.id != t.id) {
                let at = slot(snowflake_ms(t.id))?;
                let body = guild_core::bridge::body("Discord", &format!("🧵 {}", t.name));
                items.push(guild_core::history::HistoryItem { author: me.clone(), sent_at: at, body, ..Default::default() });
                placed.push((t.id, Placed { group, author: None, sent_at: at, channel: h.channel, thread: Some(t.id), copied: true, deleted: false }));
                root = Some(MessageRef { group, author: me.clone(), sent_at: at });
            }
        }
        let mut skipped = 0;
        for it in &h.items {
            if here.contains_key(&it.id) || self.store.placed(it.id)?.is_some() {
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
                Quote { author: r.author, sent_at: r.sent_at, text, ranges: vec![] }
            });
            let body = guild_core::bridge::body(&it.author.name, &with_links(&self.text_in(Some(guild), &it.content), &it.links));
            here.insert(it.id, (at, body.clone()));
            items.push(guild_core::history::HistoryItem { author: me.clone(), sent_at: at, body, quote, edited: it.edited, ..Default::default() });
            placed.push((it.id, Placed { group, author: None, sent_at: at, channel: h.channel, thread: h.thread.as_ref().map(|t| t.id), copied: true, deleted: false }));
            if h.thread.as_ref().is_some_and(|t| t.id == it.id) {
                root = Some(MessageRef { group, author: me.clone(), sent_at: at });
            }
        }
        let added = self.client.bridge_import(&group, items).map_err(e2s)?;
        // On disk before they're noted as placed: a crash in between sends
        // them again, and the engine skips what it has.
        self.client.save_now();
        self.store.put(&placed)?;

        if let (Some(t), None, Some(r)) = (&h.thread, &known_thread, &root) {
            self.add_thread(guild, h.channel, r, t).await?;
        }
        let mut st = self.state();
        let cs = st.guilds.get_mut(&guild).and_then(|g| g.channels.get_mut(&h.channel)).ok_or("channel gone")?;
        cs.copied += added as u64;
        cs.copying = !h.done;
        let copied = cs.copied;
        self.save(st)?;
        if h.done && self.client.history_hold(&group).is_some() {
            self.client.set_history_hold(&group, None);
            self.client.save_now();
            if copied > 0 {
                self.client.announce_history(&server, vec![group]).await.map_err(e2s)?;
            }
        }
        Ok(json!({"added": added, "skipped": skipped, "need_avatar": need_avatar}))
    }

    /// The server and its channels stay (and are remembered, so bridging
    /// again carries on where it left off); they just stop being bridged.
    async fn unmirror(&self, u: Unmirror) -> Result<Value, String> {
        let mut st = self.state();
        let Some(gs) = st.guilds.get_mut(&u.guild) else { return Ok(json!({"channels": 0})) };
        let mut groups = vec![];
        for (k, c) in gs.channels.iter_mut() {
            if !c.off && (u.channels.is_empty() || u.channels.contains(&Snowflake(*k))) {
                c.off = true;
                c.copying = false;
                groups.push(c.group);
            }
        }
        self.save(st)?;
        for g in &groups {
            self.client.set_history_hold(g, None);
            if let Err(e) = self.client.bridge_post(g, "Discord", "This channel is no longer bridged to Discord.", vec![], None).await {
                tracing::warn!("unbridged notice: {e}");
            }
        }
        Ok(json!({"channels": groups.len()}))
    }

    // ------------------------------------------------------------- events

    /// What sigcord members do in bridged channels, to Fletcher, in order.
    pub async fn events(&self, mut rx: mpsc::UnboundedReceiver<BackendEvent>) {
        while let Some(ev) = rx.recv().await {
            if let Err(e) = self.on_event(ev).await {
                tracing::warn!("bridge: {e}");
            }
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
                let Some((guild, channel)) = st.by_group(&group) else { return Ok(()) };
                // Disappearing and view-once messages stay on Signal.
                if meta.timer().is_some() || meta.view_once {
                    return Ok(());
                }
                let text = guild_core::rich::plain(&body, &meta.ranges, &|a: &Aci| self.client.name_in(&group, a));
                let mut text = self.text_out(guild, &text);
                if let Some(orig) = edit_of {
                    if let Some(id) = self.store.discord_of(&group, orig, Some(&author))? {
                        let thread = self.store.placed(id)?.and_then(|p| p.thread);
                        self.emit("edit", json!({"channel": id_str(channel), "thread": thread.map(id_str), "id": id_str(id), "content": text}));
                    }
                    return Ok(());
                }
                if let Some(p) = &meta.poll {
                    let opts: Vec<String> = p.options.iter().map(|o| format!("• {o}")).collect();
                    text = format!("📊 {}\n{}", p.question, opts.join("\n"));
                }
                let mut discord_sticker = None;
                if let Some(s) = &sticker {
                    text = format!("[sticker {}]", s.emoji);
                    if let Some((t, d)) = self.sticker_out(guild, s) {
                        (text, discord_sticker) = (t, d);
                    }
                }
                let mut files = vec![];
                for a in &attachments {
                    match self.client.attachment(&a.id).await {
                        Ok(bytes) => {
                            let name = outbox_name(a.file_name.as_deref());
                            let path = self.outbox.join(format!("{}-{name}", uuid::Uuid::new_v4().simple()));
                            // One file that can't be written mustn't lose the message.
                            if let Err(e) = std::fs::write(&path, &bytes) {
                                tracing::warn!("bridge: couldn't save an attachment: {e}");
                                continue;
                            }
                            files.push(FileOut { path: path.to_string_lossy().into_owned(), filename: name, content_type: a.content_type.clone(), size: bytes.len() as u64 });
                        }
                        Err(e) => tracing::warn!("bridge: couldn't fetch an attachment: {e}"),
                    }
                }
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
                    "files": files,
                    "reply_to": reply_to.map(id_str),
                    "sent_at": sent_at,
                });
                if let Some(d) = discord_sticker {
                    data["sticker"] = d;
                }
                let answer = self.ask("message", data, ANSWER_WAIT).await;
                let id = answer.as_ref().ok().and_then(|v| v.get("id")).and_then(|i| match i {
                    Value::String(s) => s.parse().ok(),
                    v => v.as_u64(),
                });
                match (id, answer) {
                    (Some(id), _) => self.store.put(&[(id, Placed { group, author: Some(author), sent_at, channel, thread, copied: false, deleted: false })])?,
                    (None, Err(e)) => tracing::warn!("bridge: Fletcher didn't post a message: {e}"),
                    (None, Ok(_)) => {}
                }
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

    fn deleted(&self, st: &State, group: &GroupId, sent_at: u64, author: &Aci) -> Result<(), String> {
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
    bridge.emit("ready", json!({"aci": bridge.client.me().0}));
    let b = bridge.clone();
    tokio::spawn(async move { b.events(events).await });
    // Requests run one at a time, in order, an emoji sync beside them;
    // answers to ours don't wait.
    let (tx, mut rx) = mpsc::unbounded_channel::<(Option<u64>, String, Value)>();
    let b = bridge.clone();
    tokio::spawn(async move {
        while let Some((id, op, data)) = rx.recv().await {
            // A sync may upload packs for minutes: posts don't wait for it.
            if op == "emoji_sync" {
                let b = b.clone();
                tokio::spawn(async move {
                    let r = b.handle(&op, data).await;
                    b.reply(id, &op, r);
                });
                continue;
            }
            let r = b.handle(&op, data).await;
            b.reply(id, &op, r);
        }
    });
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        match parse_line(&line) {
            Ok(Line::Answer { re, result }) => bridge.answered(re, result),
            Ok(Line::Request { id, op, data }) => {
                let _ = tx.send((id, op, data));
            }
            Err(e) => tracing::warn!("bridge: unreadable line from Fletcher: {e}"),
        }
    }
    tracing::info!("bridge: stdin closed; stopping");
    Ok(())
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
    use super::outbox_name;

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
