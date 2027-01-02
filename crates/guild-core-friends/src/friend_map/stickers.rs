//! Stickers on the map (docs/design/friend-map.md, Stickers): one at a
//! spot, for the friends chosen, or by one friend's pin, for them alone.
//! Its maker moves, resizes and takes it down; it's gone in a day.
//!
//! The payload names a sticker (an emoji, or one of a Signal pack's by id
//! and key); no picture is sent. A spot is rounded before it's kept, so
//! what the maker sees is what's sent. By a pin, no place is sent at all:
//! each map draws it by the pin it has. Where the maker is never goes with
//! either.

use super::{geo, FriendMap, MapEvent, Out, Person};
use crate::backend::Sticker;
use crate::ids::{Aci, PackRef};
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use unicode_segmentation::UnicodeSegmentation as _;

use super::wire::Payload;

/// How long one stays.
pub const LIFE_MS: u64 = 24 * 3_600_000;
/// Ours up at once, and so the most kept from one friend.
pub const MAX_UP: usize = 20;
/// The most kept from all friends together.
const MAX_KEPT: usize = 200;
/// The most friends one is for.
pub const MAX_TO: usize = 20;
/// New ones an hour: ours, and a friend's that say so.
const PER_HOUR: usize = 20;
/// Decimals of a degree a spot keeps: about 11 m.
const SPOT_PLACES: i32 = 4;
/// Longest emoji (bytes): a couple with two skin tones is 35.
const MAX_EMOJI: usize = 64;
/// How many taken down we remember, so a late move doesn't bring one back.
const MAX_GONE: usize = 200;

/// Percent of the usual size, and what each is called.
const SIZES: [(Word, u16); 3] = [(word!("Small", in "how big a sticker on the map is"), 60), (word!("Medium", in "how big a sticker on the map is"), 100), (word!("Large", in "how big a sticker on the map is"), 160)];
const SIZE_RANGE: (u16, u16) = (50, 200);
/// The usual size on screen, at any zoom.
const PX: f32 = 56.0;
/// Where ones by a pin sit, in pixels from the pin's point, in turn.
const BY_PIN: [(f32, f32); 6] = [(40.0, -34.0), (-40.0, -34.0), (34.0, 8.0), (-34.0, 8.0), (52.0, -72.0), (-52.0, -72.0)];

/// A sticker as a friend gets it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    /// Its maker's id for it.
    pub id: u32,
    /// Counts its changes: the highest wins.
    pub v: u32,
    /// When it was put up (ms).
    pub at: u64,
    /// Where; None: by the pin of whoever gets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<(f64, f64)>,
    /// Size, percent.
    pub z: u16,
    /// The emoji; with `k`, what that sticker stands for (may be empty).
    #[serde(default)]
    pub e: String,
    /// A Signal pack's sticker: pack id, key, sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<(String, String, u32)>,
}

/// One emoji and nothing else.
pub(super) fn is_emoji(s: &str) -> bool {
    s.len() <= MAX_EMOJI && s.graphemes(true).count() == 1 && crate::emoji::is_emoji_grapheme(s)
}

/// Whether a pack's id and key are well formed, made lower case.
pub fn pack_ids(id: &mut String, key: &mut String) -> bool {
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit());
    if !hex(id, 32) || !hex(key, 64) {
        return false;
    }
    (*id, *key) = (id.to_ascii_lowercase(), key.to_ascii_lowercase());
    true
}

impl Wire {
    /// As it may be kept: a real place, no finer than a spot is; a size in
    /// range; one emoji, or a well-formed pack. None for anything else.
    pub(super) fn checked(mut self) -> Option<Wire> {
        if let Some((la, lo)) = self.p {
            if !geo::valid(la, lo) {
                return None;
            }
            self.p = Some(spot(la, lo));
        }
        self.z = self.z.clamp(SIZE_RANGE.0, SIZE_RANGE.1);
        match &mut self.k {
            Some((id, key, _)) => {
                if !pack_ids(id, key) {
                    return None;
                }
                if !is_emoji(&self.e) {
                    self.e.clear();
                }
            }
            None if !is_emoji(&self.e) => return None,
            None => {}
        }
        Some(self)
    }

    fn over(&self, now: u64) -> bool {
        now >= self.at.saturating_add(LIFE_MS)
    }
}

/// A spot as it's kept, drawn and sent.
pub fn spot(lat: f64, lon: f64) -> (f64, f64) {
    (geo::round_to(lat, SPOT_PLACES), geo::round_to(lon, SPOT_PLACES))
}

/// One of ours; our other devices get it whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mine {
    pub s: Wire,
    pub to: BTreeSet<Aci>,
    /// By this friend's pin.
    #[serde(default)]
    pub by: Option<Aci>,
    /// Taken down (kept until everyone's been told).
    #[serde(default)]
    pub gone: bool,
    /// Who hasn't had it as it is now.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub owed: BTreeSet<Aci>,
    /// Our other devices haven't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owed_own: bool,
    /// When it last went out.
    #[serde(default)]
    pub sent: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theirs {
    pub from: Aci,
    pub s: Wire,
    /// Hidden here (kept, so its next move doesn't bring it back).
    #[serde(default)]
    pub hidden: bool,
}

/// What's kept on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stickers {
    #[serde(default)]
    pub mine: Vec<Mine>,
    #[serde(default)]
    pub theirs: Vec<Theirs>,
}

/// What isn't.
#[derive(Default)]
pub struct Memory {
    /// When ours went up, this last hour.
    placed: VecDeque<u64>,
    /// When each friend's were told of, this last hour.
    told: HashMap<Aci, VecDeque<u64>>,
    /// Taken down: (whose, None for ours; id).
    gone: VecDeque<(Option<Aci>, u32)>,
}

impl Memory {
    fn note_gone(&mut self, whose: Option<Aci>, id: u32) {
        self.gone.push_back((whose, id));
        while self.gone.len() > MAX_GONE {
            self.gone.pop_front();
        }
    }
}

fn last_hour(q: &mut VecDeque<u64>, now: u64) -> usize {
    while q.front().is_some_and(|t| now.saturating_sub(*t) >= 3_600_000) {
        q.pop_front();
    }
    q.len()
}

/// Where one goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Spot(f64, f64),
    /// By a friend's pin.
    Friend(Aci),
}

/// What it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Art {
    Emoji(String),
    Sticker(Sticker),
}

impl FriendMap {
    /// Put one up. `to`: who sees one at a spot (one by a friend's pin is
    /// that friend's alone). Returns its id.
    pub fn place_sticker(&mut self, at: At, art: Art, to: BTreeSet<Aci>, size: u16, now: u64) -> Result<(u32, Vec<Out>), String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        let (p, by, to) = match at {
            At::Spot(lat, lon) if !geo::valid(lat, lon) => return Err(tr!("That isn't a place on Earth.").into()),
            At::Spot(lat, lon) => (Some((lat, lon)), None, to),
            At::Friend(f) => (None, Some(f.clone()), BTreeSet::from([f])),
        };
        if to.is_empty() {
            return Err(tr!("Choose who sees it.", in "a sticker on the map").into());
        }
        if to.len() > MAX_TO {
            return Err(tr_n!(n = MAX_TO, "A sticker can be for {n} friends at most."));
        }
        if to.iter().any(|f| !self.is_friend(f, now)) {
            return Err(tr!("Stickers are for friends on your map.").into());
        }
        if let Some(p) = p {
            self.may_show_spot(p, &to)?;
        }
        if self.state.stickers.mine.iter().filter(|m| !m.gone).count() >= MAX_UP {
            return Err(tr_n!(n = MAX_UP, "You have {n} stickers up: take one down first.", in "on the map"));
        }
        if last_hour(&mut self.sticker_memory.placed, now) >= PER_HOUR {
            return Err(tr!("That's a lot of stickers: try again later.").into());
        }
        let (e, k) = match art {
            Art::Emoji(e) => (e, None),
            Art::Sticker(s) => (s.emoji, Some((s.pack.pack_id, s.pack.pack_key, s.sticker_id))),
        };
        // Random, not counted: our other devices put them up too.
        let mut b = [0; 4];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        let id = u32::from_le_bytes(b);
        let s = Wire { id, v: 1, at: now, p, z: size, e, k }.checked().ok_or(tr!("That can't be a sticker."))?;
        self.sticker_memory.placed.push_back(now);
        self.state.stickers.mine.push(Mine { s, owed: to.clone(), to, by, gone: false, owed_own: true, sent: 0 });
        let mut out = vec![];
        self.changed(&mut out);
        self.run(now, &mut out);
        Ok((id, out))
    }

    fn change_sticker(&mut self, id: u32, now: u64, f: impl FnOnce(&mut Mine) -> Result<(), String>) -> Result<Vec<Out>, String> {
        let m = self.state.stickers.mine.iter_mut().find(|m| m.s.id == id && !m.gone).ok_or(tr!("That sticker isn't up any more.", in "on the map"))?;
        let before = m.clone();
        f(m)?;
        if *m == before {
            return Ok(vec![]);
        }
        m.s.v = m.s.v.saturating_add(1);
        m.owed = m.to.clone();
        m.owed_own = true;
        let mut out = vec![];
        self.changed(&mut out);
        self.run(now, &mut out);
        Ok(out)
    }

    /// Move one of ours at a spot to another.
    pub fn move_sticker(&mut self, id: u32, lat: f64, lon: f64, now: u64) -> Result<Vec<Out>, String> {
        if !geo::valid(lat, lon) {
            return Err(tr!("That isn't a place on Earth.").into());
        }
        if let Some(m) = self.state.stickers.mine.iter().find(|m| m.s.id == id) {
            self.may_show_spot(spot(lat, lon), &m.to)?;
        }
        self.change_sticker(id, now, |m| {
            if m.by.is_some() {
                return Err(tr!("It stays by their pin.", in "why a sticker on the map can't be moved").into());
            }
            m.s.p = Some(spot(lat, lon));
            Ok(())
        })
    }

    pub fn size_sticker(&mut self, id: u32, size: u16, now: u64) -> Result<Vec<Out>, String> {
        self.change_sticker(id, now, |m| {
            m.s.z = size.clamp(SIZE_RANGE.0, SIZE_RANGE.1);
            Ok(())
        })
    }

    /// Take one of ours down, here and on their maps.
    pub fn remove_sticker(&mut self, id: u32, now: u64) -> Result<Vec<Out>, String> {
        self.change_sticker(id, now, |m| {
            m.gone = true;
            Ok(())
        })
    }

    /// Take a friend's off this map (they aren't told).
    pub fn hide_sticker(&mut self, from: &Aci, id: u32) -> Vec<Out> {
        let mut out = vec![];
        if let Some(t) = self.state.stickers.theirs.iter_mut().find(|t| &t.from == from && t.s.id == id) {
            t.hidden = true;
            self.changed(&mut out);
        }
        out
    }

    /// A friend's sticker, new or changed. The caller has judged who it's
    /// from and how many payloads they've sent.
    pub(super) fn receive_sticker(&mut self, from: &Aci, s: Wire, now: u64, out: &mut Vec<Out>) {
        // Only friends on our map, as for a buzz.
        if !self.is_friend(from, now) {
            return;
        }
        let Some(mut s) = s.checked() else { return };
        // A clock ahead of ours buys no extra time.
        s.at = s.at.min(now);
        if s.over(now) || self.sticker_memory.gone.contains(&(Some(from.clone()), s.id)) {
            return;
        }
        let kept = &mut self.state.stickers.theirs;
        if let Some(t) = kept.iter_mut().find(|t| &t.from == from && t.s.id == s.id) {
            // Moved or resized: no news, and no longer a stay.
            if s.v > t.s.v {
                t.s = Wire { at: t.s.at, ..s };
                self.changed(out);
            }
            return;
        }
        if kept.len() >= MAX_KEPT || kept.iter().filter(|t| &t.from == from).count() >= MAX_UP {
            return;
        }
        let (emoji, by_pin) = (s.e.clone(), s.p.is_none());
        kept.push(Theirs { from: from.clone(), s, hidden: false });
        self.changed(out);
        // Said as often as a buzz may be.
        let q = self.sticker_memory.told.entry(from.clone()).or_default();
        if last_hour(q, now) < PER_HOUR && q.back().is_none_or(|t| now.saturating_sub(*t) >= self.timings.buzz_gap_ms) {
            q.push_back(now);
            out.push(Out::Event(MapEvent::Sticker { from: from.clone(), emoji, by_pin }));
        }
    }

    /// A friend took theirs down.
    pub(super) fn receive_unstick(&mut self, from: &Aci, id: u32, out: &mut Vec<Out>) {
        if !self.sticker_memory.gone.contains(&(Some(from.clone()), id)) {
            self.sticker_memory.note_gone(Some(from.clone()), id);
        }
        let kept = &mut self.state.stickers.theirs;
        let before = kept.len();
        kept.retain(|t| &t.from != from || t.s.id != id);
        if kept.len() != before {
            self.changed(out);
        }
    }

    /// One of ours, from another of our devices.
    pub(super) fn receive_own_sticker(&mut self, m: Mine, now: u64, out: &mut Vec<Out>) {
        let Some(s) = m.s.clone().checked() else { return };
        if s.over(now) || self.sticker_memory.gone.contains(&(None, s.id)) {
            return;
        }
        let mine = &mut self.state.stickers.mine;
        let at = mine.iter().position(|x| x.s.id == s.id);
        if at.is_some_and(|i| mine[i].s.v >= s.v) {
            return;
        }
        if m.gone {
            if let Some(i) = at {
                mine.remove(i);
            }
            self.sticker_memory.note_gone(None, s.id);
        } else {
            // That device tells friends; nothing's owed from here.
            let m = Mine { s, owed: BTreeSet::new(), owed_own: false, ..m };
            match at {
                Some(i) => mine[i] = m,
                None if mine.len() < 2 * MAX_UP => mine.push(m),
                None => return,
            }
        }
        self.changed(out);
    }

    /// The map goes off here: ours come down everywhere, at once. On a
    /// device that isn't the source it's only this one's map that goes: the
    /// source's stays on, with our shares and stickers.
    pub(super) fn stickers_off(&mut self, now: u64, out: &mut Vec<Out>) {
        let mine = std::mem::take(&mut self.state.stickers).mine;
        if !self.is_source() {
            return;
        }
        for m in mine {
            for f in &m.to {
                self.limiter.note(f, now);
                out.push(Out::send(f.clone(), Payload::Unstick { id: m.s.id }));
            }
            self.sticker_memory.note_gone(None, m.s.id);
            let s = Wire { v: m.s.v.saturating_add(1), ..m.s };
            out.push(Out::Own(Payload::OwnSticker(Mine { s, gone: true, owed: BTreeSet::new(), owed_own: false, ..m })));
        }
    }

    /// What's due: ends, and changes not sent yet. Several moves in a row
    /// go as one, and one the caps hold back waits its turn.
    pub(super) fn stickers_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let mut st = std::mem::take(&mut self.state.stickers);
        let mut changed = false;
        // Someone who's left our map takes their stickers along, as they
        // drop ours. Who we share with is known on the source only.
        let before = st.theirs.len();
        st.theirs.retain(|t| !t.s.over(now) && self.is_friend(&t.from, now));
        changed |= st.theirs.len() != before;
        let source = self.is_source();
        for m in &mut st.mine {
            if source && !m.gone {
                let left: BTreeSet<Aci> = m.to.iter().filter(|f| self.is_friend(f, now)).cloned().collect();
                if left != m.to {
                    m.owed.retain(|f| left.contains(f));
                    m.to = left;
                    m.gone = m.to.is_empty();
                    m.s.v = m.s.v.saturating_add(1);
                    m.owed_own = true;
                    changed = true;
                }
            }
            if (m.owed.is_empty() && !m.owed_own) || (!m.gone && m.sent != 0 && now.saturating_sub(m.sent) < self.timings.sticker_every_ms) {
                continue;
            }
            for f in std::mem::take(&mut m.owed) {
                // Protected since, or put up on a device that didn't know.
                if !m.gone && m.s.p.is_some_and(|p| self.keeps_from(&self.state.gates.rules, &f, p)) {
                    continue;
                }
                let payload = if m.gone {
                    self.limiter.note(&f, now);
                    Payload::Unstick { id: m.s.id }
                } else if self.limiter.allow(&f, now, &self.timings.caps) {
                    Payload::Sticker(m.s.clone())
                } else {
                    m.owed.insert(f);
                    continue;
                };
                m.sent = now;
                out.push(Out::send(f, payload));
            }
            if std::mem::take(&mut m.owed_own) {
                m.sent = now;
                out.push(Out::Own(Payload::OwnSticker(Mine { owed: BTreeSet::new(), ..m.clone() })));
            }
            self.dirty = true;
        }
        let before = st.mine.len();
        st.mine.retain(|m| {
            if m.gone {
                self.sticker_memory.note_gone(None, m.s.id);
            }
            !m.gone && !m.s.over(now)
        });
        changed |= st.mine.len() != before;
        self.state.stickers = st;
        if changed {
            self.changed(out);
        }
    }

    /// Who one can be for: friends on our map.
    pub fn sticker_friends(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> Vec<Person> {
        let all: BTreeSet<&Aci> = self.state.shares.keys().chain(self.state.heard.keys()).collect();
        let mut v: Vec<Person> = all.into_iter().filter(|a| self.is_friend(a, now)).map(|a| Person { aci: a.clone(), name: name(a) }).collect();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.aci.cmp(&b.aci)));
        v
    }

    pub(super) fn sticker_views(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> Vec<StickerView> {
        let st = &self.state.stickers;
        let mut by_pin: HashMap<Option<Aci>, usize> = HashMap::new();
        let mine = st.mine.iter().filter(|m| !m.gone).map(|m| (None, &m.s, m.by.clone(), Some(&m.to)));
        let theirs = st.theirs.iter().filter(|t| !t.hidden).map(|t| (Some(t.from.clone()), &t.s, None, None));
        mine.chain(theirs)
            .filter(|(_, s, ..)| !s.over(now))
            .map(|(from, s, by, to)| {
                // By a pin: a friend's (one of ours) or our own (theirs).
                let anchor = match (&by, s.p) {
                    (_, Some(p)) => Some(p),
                    (Some(f), None) => self.state.heard.get(f).and_then(|h| h.loc.as_ref()).map(|l| (l.la, l.lo)),
                    (None, None) => self.state.me.map(|m| (m.lat, m.lon)),
                };
                let (dx, dy) = if s.p.is_none() {
                    let n = by_pin.entry(by.clone()).or_default();
                    *n += 1;
                    BY_PIN[(*n - 1) % BY_PIN.len()]
                } else {
                    (0.0, 0.0)
                };
                let where_ = match (&by, s.p) {
                    (_, Some(_)) => tr!("At this spot", in "where a sticker on the map is").to_string(),
                    (Some(f), None) => match name(f) {
                        // English writes a name that ends in "s" its own way.
                        name if name.ends_with('s') => tr!("By {name}' pin"),
                        name => tr!("By {name}'s pin"),
                    },
                    (None, None) => tr!("By your pin").into(),
                };
                let names = |to: &BTreeSet<Aci>| lang::list(&to.iter().map(name).collect::<Vec<_>>());
                StickerView {
                    id: s.id,
                    mine: from.is_none(),
                    title: match (&from, to) {
                        (Some(f), _) => tr!("From {name}", in "a sticker on the friend map", name = name(f)),
                        (None, to) => tr!("For {names}", in "a sticker on the friend map", names = to.map(names).unwrap_or_default()),
                    },
                    detail: lang::facts([where_, left(s.at.saturating_add(LIFE_MS).saturating_sub(now))]),
                    from,
                    lat: anchor.map(|a| a.0),
                    lon: anchor.map(|a| a.1),
                    dx,
                    dy,
                    px: PX * s.z as f32 / 100.0,
                    movable: to.is_some() && s.p.is_some(),
                    hint: match (to.is_some(), s.p.is_some(), anchor.is_some()) {
                        (true, true, _) => Some(tr!("Drag it to move it.", in "a sticker on the map")),
                        (_, false, false) => Some(tr!("It shows once that pin is on the map.", in "a sticker by a friend's pin")),
                        _ => None,
                    },
                    remove: if to.is_some() { tr!("Take down", in "a button: your own sticker on the map, for everyone") } else { tr!("Hide", in "a button: a friend's sticker on your map") },
                    pack_label: tr!("See its pack", in "a button: the sticker pack a sticker is from"),
                    files: crate::emoji::twemoji_files(&s.e),
                    emoji: s.e.clone(),
                    sticker: s.k.as_ref().map(|(id, key, n)| Sticker { pack: PackRef { pack_id: id.clone(), pack_key: key.clone() }, sticker_id: *n, emoji: s.e.clone() }),
                    sizes: if to.is_some() { SIZES.map(|(label, size)| Size { label: label.text(), size, chosen: size == s.z }).to_vec() } else { vec![] },
                }
            })
            .collect()
    }
}

/// "gone in 23 h", "gone in 5 min".
fn left(ms: u64) -> String {
    let min = ms.div_ceil(60_000);
    if min < 60 {
        tr_n!(n = min, "gone in 1 min", "gone in {n} min", in "a sticker on the friend map, after where it is")
    } else {
        tr_n!(n = min / 60, "gone in 1 h", "gone in {n} h", in "a sticker on the friend map, after where it is")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Size {
    pub label: &'static str,
    /// For [`FriendMap::size_sticker`].
    pub size: u16,
    pub chosen: bool,
}

/// A sticker as both apps draw it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StickerView {
    pub id: u32,
    pub mine: bool,
    /// Whose (None: ours). With `id`, which one it is.
    pub from: Option<Aci>,
    /// "From Ada", "For Ada and Grace".
    pub title: String,
    /// "By your pin · gone in 23 h".
    pub detail: String,
    /// Where it hangs; None: by a pin that isn't on this map now.
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Its middle, in pixels from there.
    pub dx: f32,
    pub dy: f32,
    /// Its side on screen, in pixels.
    pub px: f32,
    /// Ours, at a spot: a drag moves it.
    pub movable: bool,
    pub hint: Option<&'static str>,
    /// The button that takes ours down everywhere, or hides a friend's here.
    pub remove: &'static str,
    /// The button that opens `sticker`'s pack, where it can be kept.
    pub pack_label: &'static str,
    pub emoji: String,
    /// The emoji's Twemoji images, best first.
    pub files: Vec<String>,
    /// One of a Signal pack's: its pack view opens from it, where the
    /// pack can be added to ours. None: the emoji itself.
    pub sticker: Option<Sticker>,
    /// Empty for a friend's.
    pub sizes: Vec<Size>,
}

/// The words around putting one up: at a spot, or by `pin`'s pin.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Editor {
    pub title: String,
    /// What they'll see, and what they won't.
    pub note: String,
    pub action: &'static str,
    /// In place of all that, with no friend on the map.
    pub nobody: &'static str,
    pub search: &'static str,
    /// The search found none.
    pub none: &'static str,
}

/// The map's words for stickers outside the editor.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Words {
    /// Over the list of them.
    pub section: Word,
    /// On a spot's card, and on a friend's: opens the editor.
    pub here: Word,
    pub friend: Word,
}

pub const WORDS: Words = Words {
    section: word!("Stickers", in "a heading over those on the map"),
    here: word!("Put a sticker here", in "a button: at a spot on the map"),
    friend: word!("Sticker", in "a button: puts one by a friend's pin on the map"),
};

/// How many emoji are listed before a search: ours most used, then the
/// catalog's first.
pub const SHELF_EMOJI: usize = 120;

pub fn editor(pin: Option<&str>) -> Editor {
    Editor {
        title: match pin {
            // English writes a name that ends in "s" its own way.
            Some(name) if name.ends_with('s') => tr!("A sticker by {name}' pin"),
            Some(name) => tr!("A sticker by {name}'s pin"),
            None => tr!("A sticker at this spot", in "a title: on the map").into(),
        },
        note: match pin {
            Some(name) => tr!("Only {name} sees it, by their own pin. No location is sent with it, theirs or yours. It's gone in a day, or when you take it down."),
            None => tr!("The friends you pick see this spot, to about 10 metres. Your own location isn't sent with it. It's gone in a day, or when you take it down.", in "a sticker you're about to put on the map").into(),
        },
        action: tr!("Put it there", in "a button: a sticker, on the map"),
        nobody: tr!("Stickers are for friends on your map. Share with one, or have them share with you, first."),
        search: tr!("Search emoji and stickers", in "in an empty search field"),
        none: tr!("Nothing by that name.", in "a search for emoji and stickers"),
    }
}

/// A tab of what a sticker can be: the emoji, or one pack.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shelf {
    pub title: String,
    pub art: Vec<ShelfArt>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShelfArt {
    pub emoji: String,
    /// The emoji's Twemoji images, best first (none for a pack's sticker).
    pub files: Vec<String>,
    /// None: the emoji itself.
    pub sticker: Option<Sticker>,
}

impl ShelfArt {
    pub fn art(&self) -> Art {
        match &self.sticker {
            Some(s) => Art::Sticker(s.clone()),
            None => Art::Emoji(self.emoji.clone()),
        }
    }
}
