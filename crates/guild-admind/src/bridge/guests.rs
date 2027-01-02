//! Emoji and stickers of other guilds that came up in a bridged one's posts
//! and reactions (docs/design/bridges-fletcher-emoji.md, Other servers'
//! emoji). Fletcher says which are wanted (`emoji_sync`, `guests`); they're
//! in the server's manifest beside the guild's own, in packs that the
//! bridge's entry there names (`Bridge::guests`), so apps draw them and offer
//! them nowhere.

use super::emoji::{in_manifest, make, title, Made, Want};
use super::proto::*;
use super::store::{EmojiState, GuildEmoji, Guests, PackState, StickerState};
use super::Bridge;
use guild_core::bridge_emoji as be;
use guild_core::emoji::{is_signal_reaction_emoji, unicode_shortcode};
use guild_core::ids::ServerId;
use guild_core::manifest::{Manifest, Permissions};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The title of their packs, after the server's name.
pub(super) const TITLE: &str = "from other servers";
/// So many a server has.
const MOST: usize = be::PACK_MAX;
/// A pack can't change, so what's new goes as one more, small; after so many,
/// all go as one.
const PACKS: usize = 10;

/// An admin who took one out of the server's emoji doesn't want it there. (If
/// the whole pack isn't known there, the server went back to records from
/// before it: that's nobody's wish.)
pub(super) fn note_taken_off(m: &Manifest, g: &mut Guests) {
    let there = |pack: &str, i: u32| m.emoji.iter().any(|e| e.sticker_id == i && e.pack.pack_id == pack);
    let off: Vec<u64> = g
        .emoji
        .iter()
        .filter(|(id, e)| g.place(**id).is_some_and(|(p, i)| m.is_guest(&p.pack_id) && !there(&p.pack_id, i)) && m.emoji_named(&e.ours).is_none())
        .map(|(id, _)| *id)
        .collect();
    g.emoji.retain(|id, _| !off.contains(id));
    g.out.extend(off);
}

/// Give them names that aren't `taken`, nor the guild's own emoji's, nor a
/// standard emoji's: one called `fire` would be drawn wherever `:fire:` is
/// written. A name once given stays while it can.
pub(super) fn name(ge: &mut GuildEmoji, mut taken: BTreeSet<String>) {
    taken.extend(ge.emoji.values().map(|e| e.ours.clone()));
    let items: Vec<(u64, String)> = ge.guests.emoji.iter().map(|(id, e)| (*id, e.name.clone())).collect();
    for (_, n) in &items {
        let base = be::base_name(n);
        taken.extend(std::iter::once(base.clone()).chain((2..10).map(|k| format!("{base}_{k}"))).filter(|n| unicode_shortcode(n).is_some()));
    }
    let previous: BTreeMap<u64, (String, String)> = ge.guests.emoji.iter().map(|(id, e)| (*id, (e.name.clone(), e.ours.clone()))).collect();
    for (id, ours) in be::assign_names(&items, &previous, &taken) {
        if let Some(e) = ge.guests.emoji.get_mut(&id) {
            e.ours = ours;
        }
    }
}

impl Bridge {
    /// The guests' packs in a server, with `next` for what a guild of it has
    /// now: more than one guild can be in a server.
    pub(super) fn guest_packs(&self, server: &ServerId, next: Option<(u64, &GuildEmoji)>) -> BTreeSet<String> {
        let (st, book) = (self.state(), self.emoji.lock().unwrap());
        let now = |id: &u64| next.filter(|(g, _)| g == id).map(|(_, ge)| ge).or_else(|| book.get(id));
        st.guilds.iter().filter(|(_, g)| &g.server == server).filter_map(|(id, _)| now(id)).flat_map(|ge| ge.guests.pack_ids()).collect()
    }

    /// At the start: an older app can have handed on the server's records
    /// without the list, which it doesn't know.
    pub(super) async fn say_guests(&self, server: &ServerId) {
        match self.client.bridge_guests(server, self.guest_packs(server, None)).await {
            Ok(true) => tracing::info!("bridge: said which emoji are other servers' in {}", server.0),
            Ok(false) => {}
            Err(e) => tracing::warn!("bridge: couldn't say which emoji are other servers' in {}: {e}", server.0),
        }
    }

    pub(super) async fn guest_sync(&self, guild: u64, list: &[GuestIn]) -> Result<Value, String> {
        let _one = self.emoji_lock.lock().await;
        let server = self.state().guilds.get(&guild).ok_or("that guild isn't bridged")?.server.clone();
        let m = self.client.manifest(&server).ok_or("the guild's server is missing")?;
        let may = m.permissions_of(&self.client.me());
        // Manage webhooks for the bridge's entry, which says whose they are.
        for (p, called) in [(Permissions::MANAGE_EMOJI, "Manage emoji"), (Permissions::MANAGE_WEBHOOKS, "Manage webhooks")] {
            if !may.contains(p) {
                return Err(format!("the bridge's account can't add emoji to {} (it needs {called}); other servers' show as their :names:", m.name));
            }
        }
        let was = self.emoji.lock().unwrap().get(&guild).cloned().unwrap_or_default();
        let mut next = was.clone();
        let g = &mut next.guests;
        note_taken_off(&m, g);

        let mut seen = BTreeSet::new();
        let own = |id: u64| was.emoji.contains_key(&id) || was.stickers.contains_key(&id);
        let wanted = list.iter().filter(|x| !own(x.id) && !g.out.contains(&x.id) && seen.insert(x.id)).take(MOST);
        let wants: Vec<(bool, Want)> = wanted
            .map(|x| {
                let given = x.fallback.as_deref().unwrap_or_default();
                let real = if x.sticker { be::named_emoji(given) } else { is_signal_reaction_emoji(given).then(|| given.to_string()) };
                (x.sticker, Want { id: x.id, name: x.name.clone(), fallback: real.unwrap_or_else(|| be::guess_fallback(&x.name)), animated: x.animated, picture: x.picture.clone() })
            })
            .collect();
        let placed: BTreeSet<u64> = g.packs.iter().flat_map(|p| p.items.iter().copied()).collect();
        let Made { mut fitted, need, failed } = make(wants.iter().filter(|(_, w)| !placed.contains(&w.id)).map(|(_, w)| (w.id, w.picture.clone())).collect()).await?;
        let wants: Vec<(bool, Want)> = wants.into_iter().filter(|(_, w)| placed.contains(&w.id) || fitted.contains_key(&w.id)).collect();

        let here: BTreeSet<u64> = wants.iter().map(|(_, w)| w.id).collect();
        g.packs.retain(|p| p.items.iter().any(|id| here.contains(id)));
        let mut moves: BTreeMap<u64, bool> = g.emoji.iter().map(|(id, e)| (*id, e.moves)).collect();
        let uploaded = !fitted.is_empty();
        if uploaded {
            if !self.client.capabilities().sticker_upload {
                return Err("this backend can't upload sticker packs".into());
            }
            let all = g.packs.len() >= PACKS;
            let (mut items, mut stickers) = (vec![], vec![]);
            let into: Vec<&Want> = wants.iter().map(|(_, w)| w).filter(|w| all || fitted.contains_key(&w.id)).collect();
            for w in into {
                let f = match fitted.remove(&w.id) {
                    Some(f) => f,
                    None => self.sticker_again(g.place(w.id), w).await?,
                };
                items.push(w.id);
                moves.insert(w.id, f.animated);
                stickers.push((f.bytes, w.fallback.clone()));
            }
            if all {
                g.packs.clear();
            }
            let pack = self.make_pack(title(&m.name, TITLE, g.packs.len() + 1), stickers).await?;
            g.packs.push(PackState { pack, stickers: false, items });
        }
        let named = std::mem::take(&mut g.emoji);
        g.stickers.clear();
        for (sticker, w) in wants {
            if sticker {
                g.stickers.insert(w.id, StickerState { name: w.name, emoji: w.fallback });
            } else {
                let ours = named.get(&w.id).map(|e| e.ours.clone()).unwrap_or_default();
                g.emoji.insert(w.id, EmojiState { moves: moves.get(&w.id).copied().unwrap_or(false), name: w.name, ours, animated: w.animated, fallback: w.fallback });
            }
        }

        let said = |g: &Guests| json!({"guests": g.emoji.len() + g.stickers.len(), "packs": g.packs.len(), "uploaded": uploaded as u32, "need": need, "failed": failed, "out": g.out.iter().map(|id| id_str(*id)).collect::<Vec<_>>()});
        let known = |ge: &GuildEmoji| m.bridges.iter().find(|b| b.host == self.client.me()).is_some_and(|b| b.guests == self.guest_packs(&server, Some((guild, ge))));
        if next.guests == was.guests && in_manifest(&m, &next.guests.packs, &next.guests.emoji) && known(&next) {
            return Ok(said(&next.guests));
        }
        self.put_in_manifest(guild, &server, &was, &mut next).await?;
        let answer = said(&next.guests);
        self.keep_emoji(guild, next)?;
        Ok(answer)
    }
}
