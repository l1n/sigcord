//! sigcord members' reactions to bridged messages, for Discord. Signal
//! carries one real emoji each; our apps add an overlay in the server's
//! control group with custom emoji and more than one each (DESIGN.md,
//! Reactions). The bridge keeps both per message and merges them as our
//! apps do (`ReactionState`), so Discord gets what sigcord shows: a custom
//! emoji of the guild's as itself, and not also its fallback.

use super::proto::{id_str, snowflake_at, Target};
use super::emoji::{custom_key, custom_of};
use super::store::{SigReactions, StandIn, State};
use super::{e2s, Bridge};
use guild_core::bridge_emoji::parse_discord_emoji;
use guild_core::control::{self, ControlEvent, ReactionEmoji};
use guild_core::emoji::is_signal_reaction_emoji;
use guild_core::ids::*;
use guild_core::manifest::Permissions;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The bridge's own half hasn't the picture of every emoji Discord's people
/// use; then a real one stands in. Once the picture comes, it goes where that
/// stood on messages since this long ago, so many at a time, with this between
/// them.
const SWAP_SINCE: Duration = Duration::from_secs(3 * 86_400);
const SWAPS: usize = 100;
const SWAP_GAP: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(2) };

/// A change to one person's reactions to one message.
pub(super) enum Layer {
    /// Their one Signal reaction (from any Signal app).
    Signal { emoji: String, remove: bool },
    /// Our overlay (from our apps, beside their Signal one).
    Overlay { emoji: ReactionEmoji, add: bool },
}

/// Whom a real emoji is from that stands in for a user's custom one: not the
/// user, who can have used the real one too. The last of either leaves the
/// other there.
fn stood_by(user: u64, custom: u64) -> u64 {
    user ^ custom
}

impl Bridge {
    /// `react`: a Discord user's reaction to a bridged message, or one taken
    /// back. A custom emoji goes as its picture, or as `near` while that isn't
    /// here.
    pub(super) async fn react(&self, r: Target) -> Result<Value, String> {
        let Some(p) = self.store.placed(r.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        let on = p.target(&self.client.me());
        let no_emoji = || Ok(json!({"skipped": "not an emoji Signal takes"}));
        let real = |e: &str| is_signal_reaction_emoji(e).then(|| ReactionEmoji::Unicode(e.to_string()));
        let Some(custom) = parse_discord_emoji(&r.emoji).map(|d| d.id) else {
            let Some(e) = real(&r.emoji) else { return no_emoji() };
            self.ours(&on, r.id, &r.emoji, e, r.user, !r.remove).await?;
            return Ok(json!({}));
        };
        let mut stand_in = self.store.stand_in(custom, r.id)?.unwrap_or(StandIn { near: r.near.clone().unwrap_or_default(), who: Default::default() });
        let near = real(&stand_in.near);
        // From before the bridge kept them as well.
        let stands = self.store.reactors(r.id, "d", &stand_in.near)?.contains(&stood_by(r.user, custom).to_string());
        let here = self.state().guild_of(p.channel).and_then(|g| self.name_here(g, custom));
        if r.remove {
            if self.store.reactors(r.id, "d", &custom_key(custom))?.contains(&r.user.to_string()) {
                if let Some(name) = self.store.given_as(r.id, custom)?.or(here) {
                    self.ours(&on, r.id, &custom_key(custom), ReactionEmoji::Custom(name), r.user, false).await?;
                }
            }
            if let Some(e) = near.filter(|_| stands) {
                self.ours(&on, r.id, &stand_in.near, e, stood_by(r.user, custom), false).await?;
            }
            stand_in.who.remove(&r.user);
            self.store.set_stand_in(custom, r.id, &stand_in)?;
        } else if let Some(name) = here.clone().filter(|_| !stands) {
            self.ours(&on, r.id, &custom_key(custom), ReactionEmoji::Custom(name), r.user, true).await?;
        } else if let Some(e) = near {
            self.ours(&on, r.id, &stand_in.near, e, stood_by(r.user, custom), true).await?;
            stand_in.who.insert(r.user);
            self.store.set_stand_in(custom, r.id, &stand_in)?;
            if here.is_some() {
                self.swap(custom, r.id).await?;
            }
        } else {
            return no_emoji();
        }
        Ok(json!({}))
    }

    /// Our account's reaction to message `id`, on sigcord `on`, is there as
    /// long as somebody on Discord has theirs: `user` has now, or not.
    async fn ours(&self, on: &MessageRef, id: u64, key: &str, emoji: ReactionEmoji, user: u64, add: bool) -> Result<(), String> {
        let mut who = self.store.reactors(id, "d", key)?;
        let (was, user) = (!who.is_empty(), user.to_string());
        who.retain(|u| u != &user);
        if add {
            who.push(user);
        }
        if was != !who.is_empty() {
            self.client.react(on, emoji.clone(), add).await.map_err(e2s)?;
            if let (ReactionEmoji::Custom(name), Some(custom)) = (&emoji, custom_of(key)) {
                self.store.set_given_as(id, custom, add.then_some(name))?;
            }
        }
        self.store.set_reactors(id, "d", key, &who)
    }

    /// Each time emoji have come, and at the start.
    pub async fn swaps(&self) {
        loop {
            if let Err(e) = self.swap_all().await {
                tracing::warn!("bridge: a real emoji stays in a picture's place: {e}");
            }
            self.more_swaps.notified().await;
        }
    }

    /// Behind all that Fletcher asks for: the newest messages first.
    async fn swap_all(&self) -> Result<(), String> {
        let since = snowflake_at(now_ms().saturating_sub(SWAP_SINCE.as_millis() as u64));
        let here = |custom: u64, id: u64| -> Option<String> { self.name_here(self.state().guild_of(self.store.placed(id).ok()??.channel)?, custom) };
        let mut due: Vec<(u64, u64)> = self.store.stand_ins(since)?.into_iter().filter(|(e, id)| here(*e, *id).is_some()).collect();
        due.sort_by_key(|(_, id)| std::cmp::Reverse(*id));
        for (custom, id) in due.into_iter().take(SWAPS) {
            tokio::time::sleep(SWAP_GAP).await;
            while self.asked.load(Ordering::SeqCst) > 0 {
                tokio::time::sleep(SWAP_GAP).await;
            }
            let _turn = self.turn.lock().await;
            self.swap(custom, id).await?;
        }
        Ok(())
    }

    /// Put the picture where a real emoji stands in for it, which also stays if
    /// somebody meant that.
    async fn swap(&self, custom: u64, id: u64) -> Result<(), String> {
        let (Some(p), Some(s)) = (self.store.placed(id)?, self.store.stand_in(custom, id)?) else { return Ok(()) };
        // Once: one that fails is as well as it was.
        self.store.set_stand_in(custom, id, &StandIn::default())?;
        let Some(name) = self.state().guild_of(p.channel).and_then(|g| self.name_here(g, custom)).filter(|_| !p.deleted) else { return Ok(()) };
        let key = custom_key(custom);
        let (mut now, mut before) = (self.store.reactors(id, "d", &key)?, self.store.reactors(id, "d", &s.near)?);
        let new = now.is_empty();
        now.extend(s.who.iter().map(u64::to_string).filter(|u| !now.contains(u)).collect::<Vec<_>>());
        before.retain(|u| !s.who.iter().any(|w| stood_by(*w, custom).to_string() == *u));
        let old = before.is_empty().then(|| ReactionEmoji::Unicode(s.near.clone()));
        self.client.bridge_swap_reaction(&p.target(&self.client.me()), new.then(|| ReactionEmoji::Custom(name.clone())), old).await.map_err(e2s)?;
        if new {
            self.store.set_given_as(id, custom, Some(&name))?;
        }
        self.store.set_reactors(id, "d", &key, &now)?;
        self.store.set_reactors(id, "d", &s.near, &before)
    }

    /// A control message in a bridged server's control group: its
    /// reactions matter here. Only one-part messages are read; a reaction
    /// is always one, and the rest (snapshots, deltas) aren't ours to read.
    pub(super) fn on_control(&self, st: &State, group: &GroupId, author: &Aci, body: &str) -> Result<(), String> {
        let one_part = body.strip_prefix(control::PREFIX).and_then(|r| r.split(' ').nth(1)) == Some("1/1");
        if !one_part {
            return Ok(());
        }
        let Some(m) = st.guilds.values().filter_map(|g| self.client.manifest(&g.server)).find(|m| &m.control_group.id == group) else { return Ok(()) };
        let Ok(Some(ControlEvent::Reaction { target, emoji, add })) = control::Reassembler::default().push(author, body, now_ms()) else { return Ok(()) };
        // As the engine takes them: from a member, into a channel of this
        // server, adding only where they may react.
        let Some(ch) = m.channel_by_group(&target.group) else { return Ok(()) };
        if !m.is_member(author) || (add && !m.permissions_in(author, ch).contains(Permissions::ADD_REACTIONS)) {
            return Ok(());
        }
        self.member_reacted(st, &target, author, Layer::Overlay { emoji, add })
    }

    /// Fold one change into a bridged message's reactions and tell
    /// Fletcher what that adds or takes away on Discord.
    pub(super) fn member_reacted(&self, st: &State, target: &MessageRef, author: &Aci, change: Layer) -> Result<(), String> {
        let me = self.client.me();
        let Some((guild, channel)) = st.by_group(&target.group) else { return Ok(()) };
        let who = (target.author != me).then_some(&target.author);
        let Some(id) = self.store.discord_of(&target.group, target.sent_at, who)? else { return Ok(()) };
        let mut r: SigReactions = self.store.sig_reactions(id)?;
        let at = now_ms();
        match change {
            Layer::Signal { emoji, remove } => r.state.apply_signal(author, &emoji, remove, at),
            Layer::Overlay { emoji, add } => r.state.apply_overlay(author, emoji, add, at),
        }
        let m = st.guilds.get(&guild).and_then(|g| self.client.manifest(&g.server));
        let now: BTreeSet<String> = r.state.summarize(&me, m.as_ref()).iter().filter(|s| !s.users.is_empty()).map(|s| self.reaction_out(guild, id, &r.sent, &s.emoji, m.as_ref())).collect();
        let thread = self.store.placed(id)?.and_then(|p| p.thread);
        let emit = |e: &String, remove: bool| {
            let mut data = json!({"channel": id_str(channel), "thread": thread.map(id_str), "id": id_str(id), "emoji": e, "remove": remove});
            if let Some(d) = guild_core::bridge_emoji::parse_discord_emoji(e) {
                data["custom"] = json!({"id": id_str(d.id), "name": d.name, "animated": d.animated});
            }
            self.emit("reaction", data);
        };
        for e in r.sent.difference(&now) {
            emit(e, true);
        }
        for e in now.difference(&r.sent) {
            emit(e, false);
        }
        r.sent = now;
        self.store.set_sig_reactions(id, &r)
    }

    /// `reactions`: who on sigcord reacted to a Discord message. Two emoji
    /// that are one on Discord (the server's own with the same fallback) are
    /// one here, and who gave both is named once.
    pub(super) fn reactions(&self, t: Target) -> Result<Value, String> {
        let Some(p) = self.store.placed(t.id)? else { return Ok(json!({"skipped": "not bridged"})) };
        let st = self.state();
        let Some((guild, g)) = st.guild_of(p.channel).and_then(|id| Some((id, st.guilds.get(&id)?))) else { return Ok(json!({"skipped": "not bridged"})) };
        let m = self.client.manifest(&g.server);
        let mut by: Vec<(String, Vec<Aci>)> = vec![];
        let r = self.store.sig_reactions(t.id)?;
        for s in r.state.summarize(&self.client.me(), m.as_ref()) {
            // Another Signal app could send any words as one.
            if matches!(&s.emoji, ReactionEmoji::Unicode(e) if !is_signal_reaction_emoji(e)) {
                continue;
            }
            let emoji = self.reaction_out(guild, t.id, &r.sent, &s.emoji, m.as_ref());
            let i = by.iter().position(|(e, _)| *e == emoji).unwrap_or_else(|| {
                by.push((emoji, vec![]));
                by.len() - 1
            });
            for who in s.users {
                if !by[i].1.contains(&who) {
                    by[i].1.push(who);
                }
            }
        }
        let list: Vec<Value> = by
            .into_iter()
            .filter(|(_, who)| !who.is_empty())
            .map(|(emoji, who)| json!({"emoji": emoji, "names": who.iter().map(|a| self.client.name_in(&p.group, a)).collect::<Vec<_>>()}))
            .collect();
        Ok(json!({"reactions": list}))
    }
}
