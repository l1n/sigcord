//! A guild's custom emoji and stickers as its server's (`emoji_sync`; see
//! DESIGN.md, Custom emoji on a bridge). Discord's pictures become
//! stickers in packs the bridge makes, one manifest edit points the
//! server's emoji at them, and each side's markup is turned into the
//! other's as messages and reactions cross. The rules themselves (names,
//! text, pack layout, pictures) are `guild_core::bridge_emoji`.

use super::proto::*;
use super::store::{EmojiState, GuildEmoji, PackState, StickerState};
use super::{e2s, guests, Bridge};
use base64::Engine as _;
use guild_core::backend::{Sticker, StickerUpload};
use guild_core::bridge_emoji::{self as be, Fitted, PlannedPack};
use guild_core::control::ReactionEmoji;
use guild_core::discord;
use guild_core::emoji::is_signal_reaction_emoji;
use guild_core::ids::{Aci, GroupId, PackRef, ServerId};
use guild_core::manifest::{CustomEmoji, Manifest, StickerPackEntry};
use guild_core::rich::{covered, BodyRange, RangeKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Bigger than any Discord emoji (256 KB) or sticker (512 KB) by far.
const PICTURE_MAX: u64 = 8 << 20;
/// The most characters in a post. Discord takes 2,000, but Fletcher splits
/// one with a quote in it a little before.
const POST_MAX: usize = 1990;

/// One emoji or sticker a sync wants.
pub(super) struct Want {
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) fallback: String,
    pub(super) animated: bool,
    pub(super) picture: Picture,
}

/// Pictures made stickers.
#[derive(Default)]
pub(super) struct Made {
    pub(super) fitted: BTreeMap<u64, Fitted>,
    /// None was given for these, and these can't be had.
    pub(super) need: Vec<String>,
    pub(super) failed: Vec<Value>,
}

/// Off the async threads: a GIF's frames take a while.
pub(super) async fn make(new: Vec<(u64, Picture)>) -> Result<Made, String> {
    let made = tokio::task::spawn_blocking(move || new.into_iter().map(|(id, p)| (id, picture_bytes(&p).and_then(|b| b.map(|b| be::fit_sticker(&b)).transpose()))).collect::<Vec<_>>());
    let mut out = Made::default();
    for (id, r) in made.await.map_err(e2s)? {
        match r {
            Ok(Some(f)) => {
                out.fitted.insert(id, f);
            }
            Ok(None) => out.need.push(id_str(id)),
            Err(why) => out.failed.push(json!({"id": id_str(id), "why": why})),
        }
    }
    Ok(out)
}

/// The n-th pack's title, which Signal keeps.
pub(super) fn title(server: &str, what: &str, n: usize) -> String {
    format!("{server} {what}{}", if n > 1 { format!(" {n}") } else { String::new() })
}

fn kind(stickers: bool) -> &'static str {
    if stickers {
        "stickers"
    } else {
        "emoji"
    }
}

/// How the manifest has these emoji of those packs.
fn listed(packs: &[PackState], emoji: &BTreeMap<u64, EmojiState>) -> Vec<CustomEmoji> {
    let at = |id: u64| packs.iter().find_map(|p| p.items.iter().position(|x| *x == id).map(|i| (p.pack.clone(), i as u32)));
    emoji.iter().filter_map(|(id, e)| at(*id).map(|(pack, sticker_id)| CustomEmoji { name: e.ours.clone(), pack, sticker_id, fallback: e.fallback.clone(), animated: e.moves })).collect()
}

/// Read a picture Fletcher gave: `None` if it gave none.
fn picture_bytes(p: &Picture) -> Result<Option<Vec<u8>>, String> {
    if let Some(path) = &p.path {
        let len = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?.len();
        if len > PICTURE_MAX {
            return Err(format!("{path} is too big for an emoji"));
        }
        return std::fs::read(path).map(Some).map_err(|e| format!("{path}: {e}"));
    }
    match &p.image {
        Some(b64) if b64.len() as u64 <= PICTURE_MAX * 4 / 3 + 4 => base64::engine::general_purpose::STANDARD.decode(b64.trim()).map(Some).map_err(|e| format!("image isn't base64: {e}")),
        Some(_) => Err("image is too big for an emoji".into()),
        None => Ok(None),
    }
}

/// What a sync was given, as a hash: the same again changes nothing.
fn set_hash(title: &str, emoji: &[Want], stickers: &[Want], names: &BTreeMap<u64, String>) -> String {
    let e: Vec<Value> = emoji.iter().map(|w| json!([w.id, w.name, w.animated, w.fallback, names.get(&w.id)])).collect();
    let s: Vec<Value> = stickers.iter().map(|w| json!([w.id, w.name, w.fallback])).collect();
    guild_core::control::sha256_hex(json!([title, e, s]).to_string().as_bytes())
}

/// Whether the server's manifest holds just these emoji of these packs:
/// someone may have changed the bridge's emoji on sigcord since (Discord's
/// are the ones that count, so the next sync puts them back).
pub(super) fn in_manifest(m: &Manifest, packs: &[PackState], emoji: &BTreeMap<u64, EmojiState>) -> bool {
    let ours: BTreeSet<&str> = packs.iter().map(|p| p.pack.pack_id.as_str()).collect();
    let key = |e: &CustomEmoji| (e.name.clone(), e.pack.pack_id.clone(), e.sticker_id, e.fallback.clone());
    let want: BTreeSet<_> = listed(packs, emoji).iter().map(key).collect();
    let have: BTreeSet<_> = m.emoji.iter().filter(|e| ours.contains(e.pack.pack_id.as_str())).map(key).collect();
    want == have && packs.iter().all(|p| m.sticker_packs.iter().any(|q| q.pack == p.pack))
}

fn names_json(ge: &GuildEmoji) -> Value {
    Value::Object(ge.emoji.iter().map(|(id, e)| (id_str(*id), json!(e.ours))).collect())
}

fn dedup(list: Vec<Want>) -> Vec<Want> {
    let mut seen = BTreeSet::new();
    list.into_iter().filter(|w| seen.insert(w.id)).collect()
}

/// What a custom emoji's Discord users are kept under: its name can change.
pub(super) fn custom_key(id: u64) -> String {
    format!("<:{id}>")
}

pub(super) fn custom_of(key: &str) -> Option<u64> {
    key.strip_prefix("<:")?.strip_suffix('>')?.parse().ok()
}

impl Bridge {
    pub(super) async fn emoji_sync(&self, s: EmojiSync) -> Result<Value, String> {
        if let Some(list) = &s.guests {
            return self.guest_sync(s.guild, list).await;
        }
        // One at a time: a second waits, then finds what the first did.
        let _one = self.emoji_lock.lock().await;
        let server = self.state().guilds.get(&s.guild).ok_or("that guild isn't bridged")?.server.clone();
        let m = self.client.manifest(&server).ok_or("the guild's server is missing")?;
        // A server the bridge was let into takes Discord's emoji only if its
        // admins gave it Manage emoji; said before uploading anything.
        if !m.permissions_of(&self.client.me()).contains(guild_core::manifest::Permissions::MANAGE_EMOJI) {
            return Err(format!("the bridge's account can't add emoji to {} (it needs Manage emoji); Discord's show as their :names:", m.name));
        }
        let ge = self.emoji.lock().unwrap().get(&s.guild).cloned().unwrap_or_default();
        // Not failures: what Signal can't show at all, every time.
        let mut unshowable: Vec<Value> = vec![];

        // What's wanted: the lists given, or what we have for one left out.
        let emoji: Vec<Want> = match &s.emoji {
            Some(list) => list
                .iter()
                .filter(|e| e.available)
                .map(|e| Want {
                    id: e.id,
                    name: e.name.clone(),
                    fallback: e.fallback.clone().filter(|f| is_signal_reaction_emoji(f)).unwrap_or_else(|| be::guess_fallback(&e.name)),
                    animated: e.animated,
                    picture: e.picture.clone(),
                })
                .collect(),
            None => ge.emoji.iter().map(|(id, e)| Want { id: *id, name: e.name.clone(), fallback: e.fallback.clone(), animated: e.animated, picture: Picture::default() }).collect(),
        };
        let stickers: Vec<Want> = match &s.stickers {
            Some(list) => {
                let mut out = vec![];
                for t in list.iter().filter(|t| t.available) {
                    if t.format.eq_ignore_ascii_case("lottie") {
                        unshowable.push(json!({"id": id_str(t.id), "why": "Lottie stickers can't be shown on Signal"}));
                        continue;
                    }
                    let fallback = be::named_emoji(&t.emoji).unwrap_or_else(|| be::guess_fallback(&t.name));
                    out.push(Want { id: t.id, name: t.name.clone(), fallback, animated: false, picture: t.picture.clone() });
                }
                out
            }
            None => ge.stickers.iter().map(|(id, t)| Want { id: *id, name: t.name.clone(), fallback: t.emoji.clone(), animated: false, picture: Picture::default() }).collect(),
        };
        let (emoji, stickers) = (dedup(emoji), dedup(stickers));

        // Our names avoid the server's own emoji (those not in our packs).
        // The guests come after these: they make way.
        let ours: BTreeSet<&str> = ge.packs.iter().chain(&ge.guests.packs).map(|p| p.pack.pack_id.as_str()).collect();
        let native: BTreeSet<String> = m.emoji.iter().filter(|e| !ours.contains(e.pack.pack_id.as_str())).map(|e| e.name.clone()).collect();
        let previous: BTreeMap<u64, (String, String)> = ge.emoji.iter().map(|(id, e)| (*id, (e.name.clone(), e.ours.clone()))).collect();
        let names = be::assign_names(&emoji.iter().map(|w| (w.id, w.name.clone())).collect::<Vec<_>>(), &previous, &native);

        let hash = set_hash(&m.name, &emoji, &stickers, &names);
        if hash == ge.hash && in_manifest(&m, &ge.packs, &ge.emoji) {
            return Ok(json!({"unchanged": true, "emoji": ge.emoji.len(), "stickers": ge.stickers.len(), "packs": ge.packs.len(), "uploaded": 0, "names": names_json(&ge)}));
        }

        // Pictures for what has no sticker yet.
        let placed: BTreeSet<u64> = ge.packs.iter().flat_map(|p| p.items.iter().copied()).collect();
        let new: Vec<(u64, Picture)> = emoji.iter().chain(&stickers).filter(|w| !placed.contains(&w.id)).map(|w| (w.id, w.picture.clone())).collect();
        let Made { mut fitted, need, failed } = make(new).await?;
        let ready = |w: &&Want| placed.contains(&w.id) || fitted.contains_key(&w.id);
        let mut e_ids: Vec<u64> = emoji.iter().filter(ready).map(|w| w.id).collect();
        let mut s_ids: Vec<u64> = stickers.iter().filter(ready).map(|w| w.id).collect();
        e_ids.sort_unstable();
        s_ids.sort_unstable();

        // Each kind in its own packs, kept where nothing in them changed.
        let old_of = |kind: bool| ge.packs.iter().enumerate().filter(|(_, p)| p.stickers == kind).map(|(i, p)| (i, p.items.clone())).collect::<Vec<_>>();
        let plan = |kind: bool, ids: &[u64]| {
            let old = old_of(kind);
            let lists: Vec<Vec<u64>> = old.iter().map(|(_, l)| l.clone()).collect();
            be::plan_packs(&lists, ids, be::PACK_MAX).into_iter().map(|p| PlannedPack { reuse: p.reuse.map(|k| old[k].0), items: p.items }).map(move |p| (kind, p)).collect::<Vec<_>>()
        };
        let mut layout = plan(false, &e_ids);
        layout.extend(plan(true, &s_ids));
        if layout.iter().any(|(_, p)| p.reuse.is_none()) && !self.client.capabilities().sticker_upload {
            return Err("this backend can't upload sticker packs".into());
        }

        let wants: BTreeMap<u64, &Want> = emoji.iter().chain(&stickers).map(|w| (w.id, w)).collect();
        let mut moves: BTreeMap<u64, bool> = ge.emoji.iter().map(|(id, e)| (*id, e.moves)).collect();
        let mut packs: Vec<PackState> = vec![];
        let mut uploaded = 0;
        let mut counts = [0usize; 2];
        for (stickers, p) in &layout {
            counts[*stickers as usize] += 1;
            if let Some(i) = p.reuse {
                packs.push(ge.packs[i].clone());
                continue;
            }
            let mut list = vec![];
            for id in &p.items {
                let w = wants[id];
                let f = match fitted.remove(id) {
                    Some(f) => f,
                    None => self.sticker_again(ge.place(*id), w).await?,
                };
                moves.insert(*id, f.animated);
                list.push((f.bytes, w.fallback.clone()));
            }
            let pack = self.make_pack(title(&m.name, kind(*stickers), counts[*stickers as usize]), list).await?;
            uploaded += 1;
            packs.push(PackState { pack, stickers: *stickers, items: p.items.clone() });
        }

        let mut next = GuildEmoji {
            hash: if need.is_empty() && failed.is_empty() { hash } else { String::new() },
            emoji: emoji
                .iter()
                .filter(|w| e_ids.binary_search(&w.id).is_ok())
                .map(|w| (w.id, EmojiState { name: w.name.clone(), ours: names[&w.id].clone(), animated: w.animated, moves: moves.get(&w.id).copied().unwrap_or(false), fallback: w.fallback.clone() }))
                .collect(),
            stickers: stickers.iter().filter(|w| s_ids.binary_search(&w.id).is_ok()).map(|w| (w.id, StickerState { name: w.name.clone(), emoji: w.fallback.clone() })).collect(),
            packs,
            guests: ge.guests.clone(),
        };
        guests::note_taken_off(&m, &mut next.guests);
        self.put_in_manifest(s.guild, &server, &ge, &mut next).await?;

        let answer = json!({
            "emoji": next.emoji.len(),
            "stickers": next.stickers.len(),
            "packs": next.packs.len(),
            "uploaded": uploaded,
            "names": names_json(&next),
            "need": need,
            "failed": failed.into_iter().chain(unshowable).collect::<Vec<_>>(),
        });
        self.keep_emoji(s.guild, next)?;
        Ok(answer)
    }

    pub(super) fn keep_emoji(&self, guild: u64, next: GuildEmoji) -> Result<(), String> {
        let mut book = self.emoji.lock().unwrap().clone();
        book.insert(guild, next);
        self.store.save_emoji_book(&book)?;
        *self.emoji.lock().unwrap() = book;
        // What stood in for one that's here now.
        self.more_swaps.notify_one();
        Ok(())
    }

    pub(super) async fn make_pack(&self, title: String, stickers: Vec<(Vec<u8>, String)>) -> Result<PackRef, String> {
        let author = self.client.display_name(&self.client.me());
        let pack = guild_core::clean_media::clean_pack(StickerUpload { title, author, stickers, cover: None }).map_err(e2s)?;
        self.client.backend().upload_sticker_pack(pack).await.map_err(e2s)
    }

    /// One edit: all the bridge's emoji and packs out, and the new ones in.
    /// The guild's packs are first on the server's shelf and the guests' last,
    /// for the apps that show those. The guests get their names here.
    pub(super) async fn put_in_manifest(&self, guild: u64, server: &ServerId, was: &GuildEmoji, next: &mut GuildEmoji) -> Result<(), String> {
        let m = self.client.manifest(server).ok_or("the guild's server is missing")?;
        let ours = |ge: &GuildEmoji| ge.packs.iter().chain(&ge.guests.packs).map(|p| p.pack.pack_id.clone()).collect::<BTreeSet<_>>();
        let gone: BTreeSet<String> = ours(was).into_iter().chain(ours(next)).collect();
        guests::name(next, m.emoji.iter().filter(|e| !gone.contains(&e.pack.pack_id)).map(|e| e.name.clone()).collect());
        let mut counts = [0usize; 2];
        let entries: Vec<StickerPackEntry> = next
            .packs
            .iter()
            .map(|p| {
                counts[p.stickers as usize] += 1;
                StickerPackEntry { pack: p.pack.clone(), title: title(&m.name, kind(p.stickers), counts[p.stickers as usize]) }
            })
            .collect();
        let last: Vec<StickerPackEntry> = next.guests.packs.iter().enumerate().map(|(i, p)| StickerPackEntry { pack: p.pack.clone(), title: title(&m.name, guests::TITLE, i + 1) }).collect();
        let mut list = listed(&next.packs, &next.emoji);
        list.extend(listed(&next.guests.packs, &next.guests.emoji));
        let (me, packs) = (self.client.me(), self.guest_packs(server, Some((guild, next))));
        self.client
            .edit(server, move |m| {
                m.emoji.retain(|e| !gone.contains(&e.pack.pack_id));
                m.sticker_packs.retain(|p| !gone.contains(&p.pack.pack_id));
                // A name the server took meanwhile waits for the next sync.
                let taken: BTreeSet<String> = m.emoji.iter().map(|e| e.name.clone()).collect();
                m.emoji.extend(list.into_iter().filter(|e| !taken.contains(&e.name)));
                m.sticker_packs.splice(0..0, entries);
                m.sticker_packs.extend(last);
                if let Some(b) = m.bridges.iter_mut().find(|b| b.host == me) {
                    b.guests = packs;
                }
                Ok(())
            })
            .await
            .map_err(e2s)?;
        Ok(())
    }

    /// The sticker an emoji already has, to pack again: from its pack, or
    /// made again from a picture given now.
    pub(super) async fn sticker_again(&self, at: Option<(&PackRef, u32)>, w: &Want) -> Result<Fitted, String> {
        if let Some((pack, i)) = at {
            if let Ok(bytes) = self.client.backend().sticker_image(pack, i).await {
                let animated = guild_core::emoji::image_format(&bytes).is_some_and(|f| f.animated());
                return Ok(Fitted { bytes, animated });
            }
        }
        match picture_bytes(&w.picture)? {
            Some(b) => be::fit_sticker(&b),
            None => Err(format!("{}'s sticker couldn't be had from its pack: send its picture", w.name)),
        }
    }

    // ------------------------------------------------------------ markup

    /// What an emoji of Discord's is called in the guild's server, if its
    /// picture is there.
    pub(super) fn name_here(&self, guild: u64, id: u64) -> Option<String> {
        let ours = self.emoji.lock().unwrap().get(&guild)?.emoji_here(id)?.ours.clone();
        let server = self.state().guilds.get(&guild)?.server.clone();
        self.client.manifest(&server)?.emoji_named(&ours).is_some().then_some(ours)
    }

    /// A Discord message's text from a guild, as ours.
    pub(super) fn text_in(&self, guild: Option<u64>, text: &str) -> String {
        let book = self.emoji.lock().unwrap();
        let ge = guild.and_then(|g| book.get(&g));
        be::to_signal_text(text, |id| ge.and_then(|g| g.emoji_here(id)).map(|e| e.ours.clone()))
    }

    /// What was written in `group`, for its guild's Discord: in plain words
    /// (what's hidden covered), which Fletcher shows as they are and reads
    /// commands in, and if it has styles, also in Discord's markdown, in as
    /// many posts as it takes.
    pub(super) fn text_out(&self, guild: u64, group: &GroupId, body: &str, ranges: &[BodyRange]) -> (String, Vec<String>) {
        let name_of = |a: &Aci| self.client.name_in(group, a);
        let plain = covered(body, ranges, &name_of);
        let book = self.emoji.lock().unwrap();
        let theirs = |n: &str| book.get(&guild)?.discord(n);
        let marked = match ranges.iter().all(|r| matches!(r.kind, RangeKind::Mention { .. })) {
            true => vec![],
            false => discord::written(body, ranges, &name_of, &|n| theirs(n).map(|e| e.markup()), POST_MAX),
        };
        (be::to_discord_text(&plain, theirs), marked)
    }

    /// A sigcord reaction to a Discord message as Discord writes it: one of
    /// the guild's emoji as its markup; another of ours as its fallback, as
    /// official Signal shows it. Another guild's a bot can only add where it
    /// is already: `sent` is what we've put there.
    pub(super) fn reaction_out(&self, guild: u64, message: u64, sent: &BTreeSet<String>, e: &ReactionEmoji, m: Option<&Manifest>) -> String {
        if let ReactionEmoji::Custom(n) = e {
            let found = self.emoji.lock().unwrap().get(&guild).and_then(|g| g.discord(n).map(|d| (g.emoji.contains_key(&d.id), d)));
            if let Some((own, d)) = found {
                let there = || self.store.reactors(message, "d", &custom_key(d.id)).is_ok_and(|who| !who.is_empty());
                if own || sent.contains(&d.markup()) || there() {
                    return d.markup();
                }
            }
        }
        guild_core::reactions::fallback_for(e, m)
    }

    /// A sigcord sticker from one of the guild's packs: the emoji's markup
    /// as the text (Discord shows it big), or the Discord sticker it is.
    pub(super) fn sticker_out(&self, guild: u64, s: &Sticker) -> Option<(String, Option<Value>)> {
        let book = self.emoji.lock().unwrap();
        let ge = book.get(&guild)?;
        let (id, is_sticker) = ge.item_at(&s.pack.pack_id, s.sticker_id)?;
        if is_sticker {
            let t = ge.stickers.get(&id)?;
            return Some((format!("[sticker {}]", t.name), Some(json!({"id": id_str(id), "name": t.name}))));
        }
        let e = ge.emoji.get(&id)?;
        Some((be::DiscordEmoji { id, name: e.name.clone(), animated: e.animated }.markup(), None))
    }

    /// How many emoji, stickers and packs a guild has here (for status).
    pub(super) fn emoji_counts(&self, guild: u64) -> Value {
        let book = self.emoji.lock().unwrap();
        let ge = book.get(&guild).cloned().unwrap_or_default();
        json!({"emoji": ge.emoji.len(), "stickers": ge.stickers.len(), "packs": ge.packs.len()})
    }
}
