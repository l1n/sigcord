//! sigcord members' reactions to bridged messages, for Discord. Signal
//! carries one real emoji each; our apps add an overlay in the server's
//! control group with custom emoji and more than one each (DESIGN.md,
//! Reactions). The bridge keeps both per message and merges them as our
//! apps do (`ReactionState`), so Discord gets what sigcord shows: a custom
//! emoji of the guild's as itself, and not also its fallback.

use super::proto::{id_str, Target};
use super::store::{SigReactions, State};
use super::Bridge;
use guild_core::control::{self, ControlEvent, ReactionEmoji};
use guild_core::emoji::is_signal_reaction_emoji;
use guild_core::ids::*;
use guild_core::manifest::Permissions;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// A change to one person's reactions to one message.
pub(super) enum Layer {
    /// Their one Signal reaction (from any Signal app).
    Signal { emoji: String, remove: bool },
    /// Our overlay (from our apps, beside their Signal one).
    Overlay { emoji: ReactionEmoji, add: bool },
}

impl Bridge {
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
        let now: BTreeSet<String> = r.state.summarize(&me, m.as_ref()).iter().filter(|s| !s.users.is_empty()).map(|s| self.reaction_out(guild, &s.emoji, m.as_ref())).collect();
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
        for s in self.store.sig_reactions(t.id)?.state.summarize(&self.client.me(), m.as_ref()) {
            // Another Signal app could send any words as one.
            if matches!(&s.emoji, ReactionEmoji::Unicode(e) if !is_signal_reaction_emoji(e)) {
                continue;
            }
            let emoji = self.reaction_out(guild, &s.emoji, m.as_ref());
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
