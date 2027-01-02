//! Bursts: an emoji, a sticker or a buzz, over and over, with a count both
//! sides see. An app counts taps ([`BurstRules`]); what goes to the friend is
//! the count so far, every two seconds, never a payload a tap. Both ends hold
//! to the limits, so an app that ignores them pesters nobody.

use super::shape::{Burst, BurstArt, BurstRules, BurstView};
use super::stickers::{is_emoji, Art, ShelfArt};
use super::urgency::Carry;
use super::wire::Payload;
use super::{FriendMap, MapEvent, Out};
use crate::backend::Sticker;
use crate::ids::{Aci, PackRef};
use crate::{tr, tr_n};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};

/// The wheel until the person picks their own.
const QUICK: [&str; 8] = ["❤️", "👋", "😂", "🎉", "👀", "🔥", "☕", "🥐"];
pub const QUICK_MOST: usize = 8;

pub fn shelf_art(a: &Art) -> ShelfArt {
    match a {
        Art::Emoji(e) => ShelfArt { emoji: e.clone(), files: crate::emoji::twemoji_files(e), sticker: None },
        Art::Sticker(s) => ShelfArt { emoji: s.emoji.clone(), files: vec![], sticker: Some(s.clone()) },
    }
}

impl FriendMap {
    pub(super) fn burst_rules(&self) -> BurstRules {
        // A pack taken out of our Signal since: its stickers aren't offered
        // (and are again if it's put back).
        let have = |a: &&Art| match a {
            Art::Sticker(s) => self.packs.as_ref().is_none_or(|p| p.contains(&s.pack)),
            Art::Emoji(_) => true,
        };
        let mut quick: Vec<ShelfArt> = self.state.burst_quick.iter().filter(have).map(shelf_art).collect();
        if quick.is_empty() {
            quick = QUICK.iter().map(|e| shelf_art(&Art::Emoji(e.to_string()))).collect();
        }
        BurstRules {
            hold_ms: 150,
            press_ms: 350,
            idle_ms: IDLE_MS,
            most: MOST,
            quick,
            quick_most: QUICK_MOST,
            quick_title: tr!("Your burst wheel", in "a title: the emoji and stickers in a ring, to send a friend many of at once"),
            quick_reset: tr!("Back to the usual ones", in "a button: the emoji and stickers in a ring, to send a friend many of at once"),
            hint: tr!("Tap fast, or hold", in "how to send a friend many emoji at once"),
            mute: tr!("Mute their buzzes and bursts"),
            unmute: tr!("Unmute their buzzes and bursts"),
            buzz_back: tr!("Buzz back", in "a button: buzz a friend who buzzed you"),
        }
    }

    /// The wheel's own choice, on this device; none: back to ours. `packs`:
    /// those installed in our Signal.
    pub fn set_burst_quick(&mut self, art: Vec<Art>, packs: BTreeSet<PackRef>) -> Result<Vec<Out>, String> {
        if art.len() > QUICK_MOST {
            return Err(tr_n!(n = QUICK_MOST, "The wheel holds {n}.", in "how many emoji and stickers fit in a ring"));
        }
        for a in &art {
            check(a, &packs)?;
        }
        self.packs = Some(packs);
        self.state.burst_quick = art;
        let mut out = vec![];
        self.changed(&mut out);
        Ok(out)
    }
}

/// Whether a burst can be of this: one emoji, or a sticker of a pack of ours.
pub fn check(a: &Art, packs: &BTreeSet<PackRef>) -> Result<(), String> {
    match a {
        Art::Emoji(e) if !is_emoji(e) => Err(tr!("That isn't one emoji.").into()),
        Art::Sticker(s) if !packs.contains(&s.pack) => Err(tr!("Add its pack to your stickers first.").into()),
        _ => Ok(()),
    }
}

/// While one goes on, its count goes out this often.
const EVERY_MS: u64 = 2_000;
/// With nothing added for this long, it's over...
const IDLE_MS: u64 = 2_500;
/// ...and stays on screen this much longer. A friend's count comes every
/// [`EVERY_MS`], late now and then, so theirs isn't over as soon.
const SHOWN_MS: u64 = 4_000;
const THEIRS_IDLE_MS: u64 = 6_000;
/// The most in one, and taps taken at once.
const MOST: u32 = 200;
const TAPS: u32 = 25;
/// Bursts an hour to one friend, and from one.
const PER_HOUR: usize = 20;

/// What a friend gets: the count so far, not a payload a tap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub id: u32,
    pub n: u32,
    /// The emoji; with `k`, what that sticker stands for. Neither: a buzz, held.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub e: String,
    /// A Signal pack's sticker: pack id, key, sticker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<(String, String, u32)>,
    /// It's over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub x: bool,
}

impl Wire {
    fn of(id: u32, n: u32, art: &BurstArt, x: bool) -> Wire {
        let (e, k) = match art {
            BurstArt::Buzz => (String::new(), None),
            BurstArt::Emoji(e) => (e.clone(), None),
            BurstArt::Sticker(s) => (s.emoji.clone(), Some((s.pack.pack_id.clone(), s.pack.pack_key.clone(), s.sticker_id))),
        };
        Wire { id, n, e, k, x }
    }

    /// None for what can't be one.
    pub(super) fn checked(mut self) -> Option<Wire> {
        self.n = self.n.clamp(1, MOST);
        match &mut self.k {
            Some((id, key, _)) => {
                if !super::stickers::pack_ids(id, key) {
                    return None;
                }
                if !is_emoji(&self.e) {
                    self.e.clear();
                }
            }
            None if !self.e.is_empty() && !is_emoji(&self.e) => return None,
            None => {}
        }
        Some(self)
    }

    fn art(self) -> BurstArt {
        match self.k {
            Some((pack_id, pack_key, sticker_id)) => BurstArt::Sticker(Sticker { pack: PackRef { pack_id, pack_key }, sticker_id, emoji: self.e }),
            None if self.e.is_empty() => BurstArt::Buzz,
            None => BurstArt::Emoji(self.e),
        }
    }
}

struct Going {
    id: u32,
    art: BurstArt,
    count: u32,
    /// When it last grew.
    at: u64,
    over: bool,
    /// Ours: what they've been told, and when.
    told: u32,
    told_at: u64,
}

/// Never kept: a burst is over in seconds.
#[derive(Default)]
pub struct Bursts {
    mine: HashMap<Aci, Going>,
    theirs: HashMap<Aci, Going>,
    sent: HashMap<Aci, VecDeque<u64>>,
    heard: HashMap<Aci, VecDeque<u64>>,
}

fn last_hour(q: &mut VecDeque<u64>, now: u64) -> usize {
    while q.front().is_some_and(|t| now.saturating_sub(*t) >= 3_600_000) {
        q.pop_front();
    }
    q.len()
}

fn counter(n: u32) -> String {
    tr!("×{n}", in "how many times, over an emoji a friend sends many of: ×12")
}

fn kind(a: &BurstArt) -> &'static str {
    match a {
        BurstArt::Buzz => "buzz",
        BurstArt::Emoji(_) => "emoji",
        BurstArt::Sticker(_) => "sticker",
    }
}

fn drawn(a: &BurstArt) -> Option<ShelfArt> {
    match a {
        BurstArt::Buzz => None,
        BurstArt::Emoji(e) => Some(shelf_art(&Art::Emoji(e.clone()))),
        BurstArt::Sticker(s) => Some(shelf_art(&Art::Sticker(s.clone()))),
    }
}

impl FriendMap {
    /// Add `taps` to our burst for a friend, or start one. `packs`: those
    /// installed in our Signal.
    pub fn burst(&mut self, friend: &Aci, art: BurstArt, taps: u32, packs: &BTreeSet<PackRef>, now: u64) -> Result<(Burst, Vec<Out>), String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        if !self.is_friend(friend, now) {
            return Err(tr!("Bursts are for friends on your map.").into());
        }
        let taps = taps.clamp(1, TAPS);
        let mut out = vec![];
        self.bursts_due(now, &mut out);
        // The app has the count from here, so growing alone redraws nothing.
        match self.bursts.mine.get_mut(friend).filter(|b| !b.over && b.art == art) {
            Some(b) => {
                b.count = (b.count + taps).min(MOST);
                b.at = now;
            }
            None => {
                match &art {
                    BurstArt::Emoji(e) => check(&Art::Emoji(e.clone()), packs)?,
                    BurstArt::Sticker(s) => check(&Art::Sticker(s.clone()), packs)?,
                    BurstArt::Buzz => {}
                }
                let q = self.bursts.sent.entry(friend.clone()).or_default();
                if last_hour(q, now) >= PER_HOUR {
                    return Err(tr!("That's a lot of bursts: give them a while.").into());
                }
                q.push_back(now);
                // The one before it, of something else, ends here.
                self.end_burst(friend, now, &mut out);
                let mut b = [0; 4];
                getrandom::fill(&mut b).map_err(|e| e.to_string())?;
                self.bursts.mine.insert(friend.clone(), Going { id: u32::from_le_bytes(b), art, count: taps, at: now, over: false, told: 0, told_at: 0 });
                self.changed(&mut out);
            }
        }
        self.bursts_due(now, &mut out);
        let b = &self.bursts.mine[friend];
        Ok((Burst { id: b.id, count: b.count, counter: counter(b.count), full: b.count >= MOST }, out))
    }

    /// Ours for `friend` is over: they get the last count now.
    pub fn burst_end(&mut self, friend: &Aci, now: u64) -> Vec<Out> {
        let mut out = vec![];
        self.end_burst(friend, now, &mut out);
        out
    }

    fn end_burst(&mut self, friend: &Aci, now: u64, out: &mut Vec<Out>) {
        let Some(b) = self.bursts.mine.get_mut(friend).filter(|b| !b.over) else { return };
        b.over = true;
        b.at = now;
        b.told = b.count;
        out.push(Out::Send { to: friend.clone(), payload: Payload::Burst(Wire::of(b.id, b.count, &b.art, true)), carry: Carry::Quiet });
        self.limiter.note(friend, now);
        self.changed(out);
    }

    /// Counts to send, and bursts that are over.
    pub(super) fn bursts_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let idle: Vec<Aci> = self.bursts.mine.iter().filter(|(_, b)| !b.over && now.saturating_sub(b.at) >= IDLE_MS).map(|(a, _)| a.clone()).collect();
        for a in idle {
            self.end_burst(&a, now, out);
        }
        for (a, b) in &mut self.bursts.mine {
            if b.over || b.count == b.told || (b.told > 0 && now.saturating_sub(b.told_at) < EVERY_MS) || !self.limiter.allow_act(now, &self.timings.caps) {
                continue;
            }
            // Only the first is worth waking anything for, and only the last
            // (end_burst) worth keeping for a phone that's away.
            let carry = if b.told == 0 { Carry::Urgent } else { Carry::Now };
            (b.told, b.told_at) = (b.count, now);
            out.push(Out::Send { to: a.clone(), payload: Payload::Burst(Wire::of(b.id, b.count, &b.art, false)), carry });
        }
        let before = self.bursts.mine.len() + self.bursts.theirs.len();
        self.bursts.mine.retain(|_, b| !b.over || now.saturating_sub(b.at) < SHOWN_MS);
        self.bursts.theirs.retain(|_, b| {
            b.over |= now.saturating_sub(b.at) >= THEIRS_IDLE_MS;
            now.saturating_sub(b.at) < if b.over { THEIRS_IDLE_MS.max(SHOWN_MS) + SHOWN_MS } else { THEIRS_IDLE_MS }
        });
        if self.bursts.mine.len() + self.bursts.theirs.len() != before {
            self.changed(out);
        }
    }

    /// A friend's count. The caller has judged who it's from and how many
    /// payloads they've sent.
    // Not translated: for the log.
    pub(super) fn receive_burst(&mut self, from: &Aci, w: Wire, now: u64, out: &mut Vec<Out>) -> Result<(), &'static str> {
        if !self.is_friend(from, now) {
            return Err("not from a friend this device knows on the map");
        }
        if self.state.muted.contains(from) {
            return Err("their bursts are muted");
        }
        let Some(w) = w.checked() else { return Err("not a burst") };
        let known = self.bursts.theirs.get(from).filter(|b| b.id == w.id);
        let first = known.is_none();
        if first {
            let q = self.bursts.heard.entry(from.clone()).or_default();
            if last_hour(q, now) >= PER_HOUR {
                return Err("too many bursts from them");
            }
            q.push_back(now);
        } else if known.is_some_and(|b| b.count > w.n || (b.count == w.n && (b.over || !w.x))) {
            return Ok(());
        }
        let (id, n, over) = (w.id, w.n, w.x);
        let grew = known.is_none_or(|b| n > b.count);
        let art = w.art();
        let emoji = match &art {
            BurstArt::Buzz => String::new(),
            BurstArt::Emoji(e) => e.clone(),
            BurstArt::Sticker(s) => s.emoji.clone(),
        };
        let kind = kind(&art);
        self.bursts.theirs.insert(from.clone(), Going { id, art, count: n, at: now, over, told: 0, told_at: 0 });
        if grew {
            // One notice a burst, and no more often than a buzz.
            let told = first && self.buzzed_by.get(from).is_none_or(|t| now.saturating_sub(*t) >= self.timings.buzz_gap_ms);
            if told {
                self.buzzed_by.insert(from.clone(), now);
            }
            out.push(Out::Event(MapEvent::Burst { from: from.clone(), id, kind, emoji, count: n, first: told }));
        }
        self.changed(out);
        Ok(())
    }

    pub(super) fn burst_views(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> Vec<BurstView> {
        let theirs = self.bursts.theirs.iter().filter(|(a, _)| !self.state.muted.contains(*a)).map(|(a, b)| (a, b, false));
        let mut v: Vec<BurstView> = theirs
            .chain(self.bursts.mine.iter().map(|(a, b)| (a, b, true)))
            .map(|(a, b, mine)| {
                let n = name(a);
                BurstView {
                    aci: a.clone(),
                    line: if mine { tr!("You to {name}", in "who sends many emoji to whom: You to Ada", name = n) } else { tr!("{name} to you", in "who sends many emoji to whom: Ada to you", name = n) },
                    name: n,
                    mine,
                    id: b.id,
                    kind: kind(&b.art),
                    art: drawn(&b.art),
                    count: b.count,
                    counter: counter(b.count),
                    going: !b.over && now.saturating_sub(b.at) < THEIRS_IDLE_MS,
                    full: b.count >= MOST,
                    at: b.at,
                }
            })
            .collect();
        v.sort_by(|a, b| b.at.cmp(&a.at).then(a.aci.cmp(&b.aci)).then(a.mine.cmp(&b.mine)));
        v
    }

    /// Keep a friend's buzzes, bursts and asks quiet on this device. They
    /// aren't told.
    pub fn mute(&mut self, who: &Aci, on: bool) -> Vec<Out> {
        let changed = if on { self.state.muted.insert(who.clone()) } else { self.state.muted.remove(who) };
        let mut out = vec![];
        if changed {
            self.bursts.theirs.remove(who);
            self.changed(&mut out);
        }
        out
    }

    /// They're off the map.
    pub(super) fn drop_bursts(&mut self, who: &Aci) {
        self.bursts.mine.remove(who);
        self.bursts.theirs.remove(who);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MapState, Share, ShareMode, Timings};
    use super::*;

    const S: u64 = 1_000;
    const T0: u64 = 1_765_000_000_000;

    fn pair() -> (FriendMap, FriendMap, Aci, Aci) {
        let (ada, bea) = (Aci("ada".into()), Aci("bea".into()));
        let ghost = Share { mode: Some(ShareMode::Ghost), ..Default::default() };
        let mut a = FriendMap::new(MapState::default(), Timings::default());
        let mut b = FriendMap::new(MapState::default(), Timings::default());
        a.set_enabled(true, T0);
        b.set_enabled(true, T0);
        a.set_share(&bea, ghost.clone(), T0).unwrap();
        b.set_share(&ada, ghost, T0).unwrap();
        (a, b, ada, bea)
    }
    fn wires(out: &[Out]) -> Vec<(Wire, Carry)> {
        out.iter().filter_map(|o| if let Out::Send { payload: Payload::Burst(w), carry, .. } = o { Some((w.clone(), *carry)) } else { None }).collect()
    }
    fn heard(out: &[Out]) -> Vec<(u32, bool)> {
        out.iter().filter_map(|o| if let Out::Event(MapEvent::Burst { count, first, .. }) = o { Some((*count, *first)) } else { None }).collect()
    }
    fn heart() -> BurstArt {
        BurstArt::Emoji("❤️".into())
    }

    /// Held for 20 s: 134 hearts, and a payload every two seconds.
    #[test]
    fn a_held_burst_counts_up_on_both_sides() {
        let (mut a, mut b, ada, bea) = pair();
        let none = BTreeSet::new();
        let (mut sent, mut shown) = (vec![], vec![]);
        let mut t = T0;
        while t < T0 + 20 * S {
            let (mine, out) = a.burst(&bea, heart(), 1, &none, t).unwrap();
            assert_eq!(mine.count as u64, (t - T0) / 150 + 1);
            for (w, c) in wires(&out) {
                shown.extend(heard(&b.take_in(&ada, 1, Payload::Burst(w.clone()), t, true).unwrap()));
                sent.push((w, c));
            }
            t += 150;
        }
        let end = wires(&a.burst_end(&bea, t));
        assert_eq!((end[0].0.n, end[0].0.x), (134, true));
        b.take_in(&ada, 1, Payload::Burst(end[0].0.clone()), t, true).unwrap();
        assert!((10..=11).contains(&sent.len()), "{}", sent.len());
        assert!(sent[0].1 == Carry::Urgent && sent[1..].iter().all(|(_, c)| *c == Carry::Now) && end[0].1 == Carry::Quiet, "only the first wakes anything");
        assert_eq!(shown.iter().filter(|(_, first)| *first).count(), 1, "one notice");
        let v = b.view(t, &|a| a.0.clone()).bursts;
        assert_eq!((v[0].count, v[0].counter.as_str(), v[0].line.as_str(), v[0].going), (134, "×134", "ada to you", false));
        assert_eq!(a.view(t, &|a| a.0.clone()).bursts[0].line, "You to bea");
        for m in [&mut a, &mut b] {
            m.tick(t + 15 * S);
            assert!(m.view(t + 15 * S, &|a| a.0.clone()).bursts.is_empty(), "gone soon after");
        }
    }

    #[test]
    fn a_burst_ends_by_itself_and_is_never_endless() {
        let (mut a, _, _, bea) = pair();
        let none = BTreeSet::new();
        let (b, _) = a.burst(&bea, BurstArt::Buzz, 25, &none, T0).unwrap();
        for i in 1..12 {
            let (now, _) = a.burst(&bea, BurstArt::Buzz, 25, &none, T0 + i * 100).unwrap();
            assert_eq!((now.id, now.full), (b.id, now.count == 200));
        }
        let end = wires(&a.tick(T0 + 1_100 + 2_500));
        assert_eq!((end.last().unwrap().0.n, end.last().unwrap().0.x), (200, true));
        // Then a new one; twenty an hour.
        for i in 1..20 {
            assert_ne!(a.burst(&bea, BurstArt::Buzz, 1, &none, T0 + i * 10 * S).unwrap().0.id, b.id);
        }
        assert!(a.burst(&bea, BurstArt::Buzz, 1, &none, T0 + 300 * S).is_err());
        assert!(a.burst(&bea, BurstArt::Buzz, 1, &none, T0 + 3_600 * S + 1).is_ok());
        assert!(a.burst(&Aci("cy".into()), heart(), 1, &none, T0).is_err(), "not on our map");
        assert!(a.burst(&bea, BurstArt::Emoji("no".into()), 1, &none, T0 + 3_700 * S).is_err());
    }

    /// Someone who ignores the limits is held to them here.
    #[test]
    fn nobody_can_pester() {
        let (_, mut b, ada, _) = pair();
        let w = |id, n| Payload::Burst(Wire { id, n, e: "👋".into(), k: None, x: false });
        let mut notices = 0;
        for i in 0..600u32 {
            if let Ok(out) = b.take_in(&ada, 1, w(i, 5_000), T0 + i as u64 * S, true) {
                notices += heard(&out).iter().filter(|(_, first)| *first).count();
            }
        }
        assert!(notices <= 20, "{notices} in ten minutes");
        assert!(b.view(T0, &|a| a.0.clone()).bursts.iter().all(|b| b.count <= 200));
        // Muted: nothing at all, of buzzes too, until unmuted.
        let t = T0 + 7_200 * S;
        b.mute(&ada, true);
        assert!(b.take_in(&ada, 1, w(1, 1), t, true).is_err() && b.take_in(&ada, 1, Payload::Buzz, t, true).is_err());
        assert!(b.play(&ada, t).muted);
        b.mute(&ada, false);
        assert_eq!(heard(&b.take_in(&ada, 1, w(2, 3), t, true).unwrap()), [(3, true)]);
        // Someone not on the map, and nonsense.
        assert!(b.take_in(&Aci("cy".into()), 1, w(3, 1), t, true).is_err());
        assert!(Wire { id: 1, n: 1, e: "words".into(), k: None, x: false }.checked().is_none());
        assert!(Wire { id: 1, n: 1, e: String::new(), k: Some(("zz".into(), "zz".into(), 1)), x: false }.checked().is_none());
    }

    #[test]
    fn the_wheel_is_ours_to_choose() {
        let (mut a, ..) = pair();
        let pack = PackRef { pack_id: "ab".repeat(16), pack_key: "cd".repeat(32) };
        let sticker = Art::Sticker(Sticker { pack: pack.clone(), sticker_id: 3, emoji: "🦉".into() });
        let owl = Art::Emoji("🦉".into());
        assert_eq!(a.burst_rules().quick.len(), QUICK_MOST);
        assert!(a.set_burst_quick(vec![sticker.clone()], BTreeSet::new()).is_err(), "not a pack of ours");
        assert!(a.set_burst_quick(vec![Art::Emoji("two words".into())], BTreeSet::new()).is_err());
        assert!(a.set_burst_quick(vec![owl.clone(); QUICK_MOST + 1], BTreeSet::new()).is_err());
        a.set_burst_quick(vec![owl, sticker], [pack].into()).unwrap();
        assert_eq!(a.burst_rules().quick.len(), 2);
        // Its pack is taken out: gone from the wheel, not from what's kept.
        a.packs = Some(BTreeSet::new());
        assert_eq!(a.burst_rules().quick.iter().map(|q| q.sticker.is_some()).collect::<Vec<_>>(), [false]);
        let again = FriendMap::new(serde_json::from_str(&serde_json::to_string(&a.state).unwrap()).unwrap(), Timings::default());
        assert_eq!(again.state.burst_quick.len(), 2, "kept over a restart");
        a.set_burst_quick(vec![], BTreeSet::new()).unwrap();
        assert_eq!(a.burst_rules().quick[0].emoji, "❤️");
    }
}
