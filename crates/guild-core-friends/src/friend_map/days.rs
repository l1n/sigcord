//! Feeding each person's day (life.rs) from what they share, what we send
//! and our own fixes, and reading the status line and the story back.
//!
//! What a friend shared goes with their share: once they stop, or share less
//! exactly, their day is forgotten here, and so is that anyone else met them.

use super::life::{Life, PlaceIs, Point};
use super::places::{self, PlaceKind};
use super::shape::{StatusView, StoryBadge, StoryHead, StoryView};
use super::status::{Reader, Said};
use super::wire::{Loc, TripWire, WireMode};
use super::{geo, status, story, Fix, FriendMap, Heard, Out};
use crate::ids::Aci;
use crate::tr;

/// Rougher than this, two locations don't say two people are together.
const SURE_M: u32 = 100;
/// More than a payload sent again can be out of order.
const CLOCK_BACK_MS: u64 = 10 * 60_000;

fn mode(h: &Heard) -> &'static str {
    if h.ghost {
        return "ghost";
    }
    match h.loc.as_ref().map(|l| l.m) {
        Some(WireMode::Approximate) => "approximate",
        Some(WireMode::Frozen) => "frozen",
        _ => "precise",
    }
}

impl FriendMap {
    /// The app starts: days carry on, meetings are seen again or over.
    pub(super) fn days_resume(&mut self) {
        let s = &mut self.state;
        for l in s.lives.values_mut().chain(s.given.values_mut()).chain([&mut s.my_life]) {
            l.resume();
        }
        // Heard by a build that kept no days.
        for (a, h) in &s.heard {
            if let Some(p) = h.loc.as_ref().and_then(|l| Point::of(l, h.received)) {
                if !s.lives.contains_key(a) {
                    s.lives.entry(a.clone()).or_default().feed(p);
                }
            }
        }
    }

    pub(super) fn day_heard(&mut self, from: &Aci, loc: &Loc, now: u64) {
        match Point::of(loc, now) {
            Some(p) => {
                let l = self.state.lives.entry(from.clone()).or_default();
                // One device's come in order, so its clock was set back:
                // begun afresh, or their day stands still till it's caught up.
                if l.last_at().is_some_and(|t| p.at + CLOCK_BACK_MS < t) {
                    *l = Life::default();
                }
                l.feed(p);
            }
            None => self.day_forget(from, now),
        }
    }

    /// Nothing exact from them any more.
    pub(super) fn day_forget(&mut self, who: &Aci, now: u64) {
        let s = &mut self.state;
        s.lives.remove(who);
        s.story_seen.remove(who);
        for l in s.lives.values_mut() {
            l.forget(who);
        }
        self.pairs.retain(|(a, b), _| a != who && b != who);
        self.day_parted(who, now);
    }

    /// A location of ours went to them: what they can tell from now on.
    pub(super) fn day_given(&mut self, to: &Aci, loc: Option<&Loc>, now: u64) {
        match loc.and_then(|l| Point::of(l, now)) {
            Some(p) => {
                self.state.given.entry(to.clone()).or_default().feed(p);
                if self.together.contains(to) {
                    self.day_met(to, now);
                }
            }
            None => {
                self.state.given.remove(to);
            }
        }
    }

    pub(super) fn day_fix(&mut self, f: &Fix) {
        let place = places::place_at(&self.state.places, f.lat, f.lon).map(|p| {
            let kind = match p.kind {
                PlaceKind::Home => PlaceIs::Home,
                PlaceKind::Work => PlaceIs::Work,
                PlaceKind::Custom => PlaceIs::Other,
            };
            (p.name.clone(), kind)
        });
        let speed = f.speed.filter(|s| s.is_finite() && *s >= 0.0).map(f64::from);
        self.state.my_life.feed(Point { at: f.at, p: (f.lat, f.lon), acc: f.acc.max(0.0).into(), speed, place, trip: None });
    }

    /// Our trip set out, or is over.
    pub(super) fn day_trip(&mut self, id: u32, to: String, over: bool, arrived: bool, now: u64) {
        if let Some(m) = self.state.me {
            self.state.my_life.trip_told(&(id, to, over, arrived), now, (m.lat, m.lon));
        }
    }

    /// We're with them: in our day, in theirs, and in ours as they have it.
    pub(super) fn day_met(&mut self, who: &Aci, now: u64) {
        let s = &mut self.state;
        let at = s.heard.get(who).and_then(|h| h.loc.as_ref()).map(|l| (l.la, l.lo));
        let Some(at) = at else { return };
        s.my_life.met(Some(who.clone()), at, now);
        for l in [s.lives.get_mut(who), s.given.get_mut(who)].into_iter().flatten() {
            l.met(None, at, now);
        }
    }

    pub(super) fn day_parted(&mut self, who: &Aci, now: u64) {
        let s = &mut self.state;
        s.my_life.parted(Some(who), now);
        for l in [s.lives.get_mut(who), s.given.get_mut(who)].into_iter().flatten() {
            l.parted(None, now);
        }
    }

    /// Time passing: who's stopped, which friends are together, and what's a
    /// day old.
    pub(super) fn days_due(&mut self, now: u64, prune: bool, out: &mut Vec<Out>) {
        self.pairs_due(now, out);
        let s = &mut self.state;
        let mut changed = false;
        for l in s.lives.values_mut().chain(s.given.values_mut()).chain([&mut s.my_life]) {
            changed |= l.settle(now);
            changed |= prune && l.prune(now);
        }
        if changed {
            self.changed(out);
        }
    }

    /// Friends who are with each other, from what both share with us.
    fn pairs_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let t = self.timings;
        let here: Vec<(Aci, (f64, f64))> = self
            .state
            .heard
            .iter()
            .filter_map(|(a, h)| {
                let l = h.loc.as_ref().filter(|l| l.m == WireMode::Precise && l.ac <= SURE_M && now.saturating_sub(l.at) <= t.fresh_ms)?;
                Some((a.clone(), (l.la, l.lo)))
            })
            .collect();
        let mut near = std::collections::BTreeSet::new();
        for (i, (a, p)) in here.iter().enumerate() {
            for (b, q) in &here[i + 1..] {
                let pair = (a.clone(), b.clone());
                let limit = if self.pairs.get(&pair).is_some_and(|x| x.1) { t.bump_apart_m } else { t.bump_m };
                if geo::distance_m(*p, *q) <= limit {
                    near.insert(pair);
                }
            }
        }
        let apart: Vec<(Aci, Aci)> = self.pairs.iter().filter(|(k, v)| v.1 && !near.contains(*k)).map(|(k, _)| k.clone()).collect();
        self.pairs.retain(|k, _| near.contains(k));
        for (a, b) in &apart {
            for (x, y) in [(a, b), (b, a)] {
                if let Some(l) = self.state.lives.get_mut(x) {
                    l.parted(Some(y), now);
                }
            }
        }
        let mut changed = !apart.is_empty();
        for (a, b) in near {
            let v = self.pairs.entry((a.clone(), b.clone())).or_insert((now, false));
            if v.1 || now.saturating_sub(v.0) < t.bump_ms {
                continue;
            }
            v.1 = true;
            changed = true;
            let at = here.iter().find(|h| h.0 == a).unwrap().1;
            for (x, y) in [(&a, &b), (&b, &a)] {
                if let Some(l) = self.state.lives.get_mut(x) {
                    l.met(Some(y.clone()), at, now);
                }
            }
        }
        if changed {
            self.changed(out);
        }
    }

    // ------------------------------------------------------------- views

    pub(super) fn reader<'a>(&'a self, now: u64, name: &'a dyn Fn(&Aci) -> String) -> Reader<'a> {
        let homes = self.state.lives.iter().flat_map(|(a, l)| l.homes().map(|p| (a.clone(), p))).collect();
        Reader { now, places: &self.state.places, homes, name, named: None }
    }

    pub(super) fn status_of(&self, a: &Aci, h: &Heard, r: &Reader) -> StatusView {
        let trip = h.loc.as_ref().and_then(|l| l.tr.as_ref());
        // What stands is said once: silence since says nothing.
        let received = if matches!(mode(h), "ghost" | "frozen") { r.now } else { h.received };
        status::of(Some(a), self.state.lives.get(a), &Said { mode: mode(h), received, trip }, r, self.timings.quiet_ms)
    }

    /// Ours, on the device that knows where we are.
    pub(super) fn my_status(&self, r: &Reader) -> Option<StatusView> {
        let m = self.state.me.filter(|m| self.is_source() && r.now.saturating_sub(m.at) < self.timings.quiet_ms)?;
        let trip = self.state.trip.as_ref().map(|t| {
            let left = self.trip_left(t, r.now);
            TripWire { id: t.id, n: self.dest_name(&t.dest), d: None, you: false, dm: left.map(|l| l.0.round() as u32), eta: left.and_then(|l| l.1), end: t.ended.is_some(), arr: false }
        });
        Some(status::of(None, Some(&self.state.my_life), &Said { mode: "precise", received: m.at, trip: trip.as_ref() }, r, self.timings.quiet_ms))
    }

    fn whose<'a>(&'a self, who: Option<&'a Aci>, name: String) -> (Option<&'a Life>, story::Whose<'a>) {
        let s = &self.state;
        match who {
            None => (Some(&s.my_life), story::Whose { who, name: tr!("You", in "your own row among your friends").into(), mode: "precise", seen: 0 }),
            Some(a) => (s.lives.get(a), story::Whose { who, name, mode: s.heard.get(a).map_or("off", mode), seen: s.story_seen.get(a).copied().unwrap_or(0) }),
        }
    }

    pub(super) fn story_badge(&self, a: &Aci, r: &Reader) -> StoryBadge {
        let (life, w) = self.whose(Some(a), String::new());
        story::badge(life, &w, r)
    }

    /// The last 24 hours of a friend (None: ours).
    pub fn story(&self, who: Option<&Aci>, now: u64, name: &dyn Fn(&Aci) -> String) -> StoryView {
        let (life, w) = self.whose(who, who.map(name).unwrap_or_default());
        story::view(life, &w, &self.reader(now, name))
    }

    pub(super) fn story_heads(&self, r: &Reader) -> Vec<StoryHead> {
        let head = |who| {
            let (life, w) = self.whose(who, who.map(r.name).unwrap_or_default());
            story::head(life, &w, r)
        };
        let mut theirs: Vec<StoryHead> = self.state.lives.keys().filter_map(|a| head(Some(a))).collect();
        theirs.sort_by(|a, b| b.at.cmp(&a.at).then(a.aci.cmp(&b.aci)));
        head(None).into_iter().chain(theirs).collect()
    }

    /// We've opened a friend's story, up to this moment of it (None: all).
    pub fn story_seen(&mut self, who: &Aci, item: Option<&str>, now: u64) -> Vec<Out> {
        let mut out = vec![];
        let to = match item {
            Some(id) => id.split('-').next().and_then(|t| t.parse().ok()).unwrap_or(0).min(now),
            None => now,
        };
        if self.state.lives.contains_key(who) && self.state.story_seen.get(who).is_none_or(|t| *t < to) {
            self.state.story_seen.insert(who.clone(), to);
            self.changed(&mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::trip::TripDest;
    use super::super::wire::Payload;
    use super::super::{MapState, Share, ShareMode, Timings};
    use super::*;

    const MIN: u64 = 60_000;
    const T0: u64 = 1_765_000_000_000;

    fn a(n: &str) -> Aci {
        Aci(n.into())
    }
    fn name(a: &Aci) -> String {
        a.0[..1].to_uppercase() + &a.0[1..]
    }
    fn loc(at: u64, m: f64, mode: WireMode, place: Option<&str>) -> Payload {
        Payload::Loc(Loc { m: mode, la: 37.77 + m / 111_195.0, lo: -122.45, ac: 8, at, bt: None, ch: false, sp: None, hd: None, wx: None, pl: place.map(Into::into), tr: None, lv: false })
    }
    fn on() -> FriendMap {
        let mut m = FriendMap::new(MapState::default(), Timings::default());
        m.set_enabled(true, T0);
        m
    }
    fn hear(m: &mut FriendMap, who: &str, at: u64, metres: f64, place: Option<&str>) {
        m.take_in(&a(who), 1, loc(at, metres, WireMode::Precise, place), at, true).unwrap();
    }
    fn line(m: &FriendMap, who: &str, now: u64) -> String {
        m.view(now, &name).friends.iter().find(|f| f.aci == a(who)).unwrap().status.clone().unwrap().line
    }

    #[test]
    fn friends_together_and_at_ones_home() {
        let mut m = on();
        hear(&mut m, "ada", T0, 0.0, Some("Home"));
        hear(&mut m, "bea", T0 + MIN, 20.0, None);
        assert_eq!(line(&m, "bea", T0 + 2 * MIN), "At Ada's home");
        m.tick(T0 + 4 * MIN);
        assert_eq!(line(&m, "ada", T0 + 4 * MIN), "At home, with Bea");
        assert_eq!(line(&m, "bea", T0 + 4 * MIN), "At Ada's home, with Ada");
        // Ada stops sharing: nothing of hers stays, in Bea's day either.
        m.take_in(&a("ada"), 1, Payload::Stop, T0 + 5 * MIN, true).unwrap();
        assert_eq!(line(&m, "bea", T0 + 5 * MIN), "Staying put");
        assert!(m.story(Some(&a("ada")), T0 + 5 * MIN, &name).items.is_empty());
        assert!(!serde_json::to_string(&m.state).unwrap().contains("ada"), "nor on the disk");
    }

    #[test]
    fn less_exact_forgets_the_day() {
        for next in [loc(T0 + 30 * MIN, 0.0, WireMode::Approximate, None), loc(T0 + 30 * MIN, 0.0, WireMode::Frozen, None), Payload::Ghost] {
            let mut m = on();
            hear(&mut m, "ada", T0, 0.0, Some("Home"));
            hear(&mut m, "ada", T0 + 20 * MIN, 0.0, Some("Home"));
            let v = m.view(T0 + 20 * MIN, &name);
            assert_eq!((v.friends[0].story.count, v.stories.len()), (1, 1));
            m.take_in(&a("ada"), 1, next, T0 + 30 * MIN, true).unwrap();
            let v = m.view(T0 + 30 * MIN, &name);
            assert_eq!((v.friends[0].story.count, v.stories.len(), m.state.lives.len()), (0, 0, 0));
            assert!(m.story(Some(&a("ada")), T0 + 30 * MIN, &name).empty.is_some());
        }
        // The map off: all of it, ours too.
        let mut m = on();
        hear(&mut m, "ada", T0, 0.0, None);
        m.fix(Fix { lat: 37.77, lon: -122.45, acc: 5.0, at: T0, ..Default::default() }, T0);
        m.set_enabled(false, T0 + 1);
        assert!(m.state.lives.is_empty() && m.state.my_life == Life::default());
    }

    #[test]
    fn a_story_is_opened_and_gone_after_a_day() {
        let mut m = on();
        hear(&mut m, "ada", T0, 0.0, Some("Home"));
        hear(&mut m, "ada", T0 + 60 * MIN, 0.0, Some("Home"));
        hear(&mut m, "ada", T0 + 63 * MIN, 1_800.0, None);
        m.tick(T0 + 80 * MIN);
        let now = T0 + 90 * MIN;
        let st = m.story(Some(&a("ada")), now, &name);
        assert_eq!(st.items.iter().map(|i| i.kind).collect::<Vec<_>>(), ["home", "driving", "spot"]);
        m.story_seen(&a("ada"), Some(&st.items[0].id), now);
        assert_eq!(m.view(now, &name).friends[0].story, StoryBadge { count: 3, unseen: 2 });
        m.story_seen(&a("ada"), None, now);
        assert_eq!(m.view(now, &name).friends[0].story.unseen, 0);
        // Kept over a restart, and not over a day.
        let state = serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap();
        let mut m = FriendMap::new(state, Timings::default());
        assert_eq!(m.story(Some(&a("ada")), now, &name).items.len(), 3);
        hear(&mut m, "ada", T0 + 25 * 60 * MIN, 1_800.0, None);
        m.tick(T0 + 26 * 60 * MIN);
        assert!(m.state.lives[&a("ada")].parts.len() <= 1, "where she still is, if anywhere");
    }

    /// "How Bea sees you" is made of what went to Bea: a day of her own map.
    #[test]
    fn what_a_friend_can_tell_is_what_she_got() {
        let (me, bea) = (a("me"), a("bea"));
        let mut m = on();
        let mut hers = on();
        m.add_place("Home", PlaceKind::Home, 37.77, -122.45, None, T0).unwrap();
        m.set_share(&bea, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0).unwrap();
        let mut quiet = 0;
        for i in 0..80u64 {
            let t = T0 + i * MIN;
            // Home for half an hour, then a walk.
            let metres = if i < 30 { 0.0 } else { (i - 30) as f64 * 80.0 };
            for o in m.fix(Fix { lat: 37.77 + metres / 111_195.0, lon: -122.45, acc: 5.0, at: t, speed: Some(if i < 30 { 0.0 } else { 1.3 }), ..Default::default() }, t) {
                if let Out::Send { payload, .. } = o {
                    m.sent(&bea, &payload, t, true);
                    hers.take_in(&me, 1, payload, t, true).unwrap();
                    quiet += 1;
                }
            }
        }
        let now = T0 + 80 * MIN;
        let mine = m.seen_as(&bea, "Bea".into(), (me.clone(), "Me".into()), None, now);
        let there = hers.view(now, &name);
        let (a1, b1) = (mine.pin.unwrap(), &there.friends[0]);
        assert_eq!((a1.status, a1.story.count), (b1.status.clone(), b1.story.count));
// The preview has the location about to go, up to 100 m ahead of hers.
        let moments = |v: StoryView| v.items.into_iter().map(|i| (i.id, i.kind, i.detail, i.until)).collect::<Vec<_>>();
        assert_eq!(moments(mine.story.clone()), moments(hers.story(Some(&me), now, &name)));
        assert!(mine.story.items.iter().all(|i| i.kind != "home"), "place names aren't shared with her");
        assert_eq!(m.story(None, now, &name).items[0].line, "At home", "ours knows");
        assert!(quiet > 10);
        // With another choice: only looked at. Nothing's kept, sent or asked for.
        let before = serde_json::to_string(&m.state).unwrap();
        let capture = m.capture(now);
        m.take_dirty();
        for mode in [None, Some(ShareMode::Precise), Some(ShareMode::Approximate), Some(ShareMode::Ghost)] {
            for who in [&bea, &a("cy")] {
                let v = m.seen_as(who, "Bea".into(), (me.clone(), "Me".into()), Some((&Share { mode, place_names: true, weather: true, ..Default::default() }, None)), now);
                assert_eq!(v.pin.is_some(), mode.is_some());
                assert_eq!(v.story.items.is_empty(), mode != Some(ShareMode::Precise) || who != &bea, "{mode:?}");
            }
        }
        assert!(!m.take_dirty() && m.capture(now) == capture);
        assert_eq!(serde_json::to_string(&m.state).unwrap(), before);
        let left: Vec<Out> = m.tick(now).into_iter().filter(|o| !matches!(o, Out::Own(Payload::Sharing { .. }))).collect();
        assert!(left.is_empty(), "nothing was left to send, but to our other devices whom we share with: {left:?}");
    }

    /// We read "How Bea sees you", so what would call her "you" names her:
    /// together at a place, met, and on our way to her.
    #[test]
    fn how_they_see_us_names_them() {
        let (me, bea) = (a("me"), a("bea"));
        let mut m = on();
        m.add_place("Studio", PlaceKind::Custom, 37.77, -122.45, None, T0).unwrap();
        m.set_share(&bea, Share { mode: Some(ShareMode::Precise), place_names: true, ..Default::default() }, T0).unwrap();
        let mut last = T0;
        for i in 0..=20 {
            last = T0 + i * MIN;
            let out = m.fix(Fix { lat: 37.77, lon: -122.45, acc: 5.0, at: last, ..Default::default() }, last);
            for o in out {
                if let Out::Send { payload, .. } = o {
                    m.sent(&bea, &payload, last, true);
                }
            }
            hear(&mut m, "bea", last, 20.0, None);
            m.tick(last);
        }
        let seen = |m: &FriendMap, now: u64| m.seen_as(&bea, "Bea".into(), (me.clone(), "Me".into()), None, now);
        // Nothing we read calls her "you".
        let lines = |v: &crate::friend_map::shape::SeenAs| {
            let (pin, st) = (v.pin.clone().unwrap(), v.pin.clone().unwrap().status.unwrap());
            let mut all: Vec<String> = pin.facts.into_iter().map(|f| f.text).chain([st.line]).chain(st.short).collect();
            all.extend(v.story.items.iter().map(|i| i.line.clone()));
            all
        };
        let v = seen(&m, last);
        let all = lines(&v);
        for says in ["At Studio, with Bea", "At Studio with Bea", "With Bea now · together once", "Met Bea"] {
            assert!(all.iter().any(|l| l == says), "{says}: {all:?}");
        }
        assert!(all.iter().all(|l| !l.to_lowercase().contains("you")), "{all:?}");
        let met = v.story.items.iter().find(|i| i.kind == "met").unwrap();
        assert!(!met.with_us && met.with[0].aci == bea);
        // Icons go by the names a friend's card has.
        assert!(v.pin.unwrap().facts.iter().map(|f| f.icon).eq(["place", "distance", "updated", "together"]));
        // She's gone 2 km off, and we set out to see her.
        let now = last + MIN;
        hear(&mut m, "bea", now, 2_000.0, None);
        for o in m.start_trip(TripDest::Friend { aci: bea.clone(), name: "Bea".into() }, Default::default(), now).unwrap() {
            if let Out::Send { payload, .. } = o {
                m.sent(&bea, &payload, now, true);
            }
        }
        let all = lines(&seen(&m, now));
        assert!(all.iter().filter(|l| l.starts_with("On the way to Bea")).count() == 2, "the line and the card: {all:?}");
        assert!(all.iter().any(|l| l == "Set out to see Bea") && all.iter().all(|l| !l.to_lowercase().contains("you")), "{all:?}");
    }

    /// What the screens go by stays the same, however often they read it and
    /// whatever is learned since.
    #[test]
    fn a_storys_items_keep_their_ids() {
        let mut m = on();
        hear(&mut m, "ada", T0, 0.0, None);
        hear(&mut m, "bea", T0, 10.0, None);
        m.tick(T0 + 15 * MIN);
        let ids = |m: &FriendMap, now: u64| m.story(Some(&a("ada")), now, &name).items.into_iter().map(|i| i.id).collect::<Vec<_>>();
        let first = ids(&m, T0 + 15 * MIN);
        assert_eq!(first.len(), 2, "there, and with Bea");
        assert_eq!(ids(&m, T0 + 16 * MIN), first);
        m.story_seen(&a("ada"), None, T0 + 16 * MIN);
        // Its name comes; and a day and an hour on, she's there still.
        for h in 1..=25u64 {
            hear(&mut m, "ada", T0 + h * 60 * MIN, 0.0, Some("Home"));
            hear(&mut m, "bea", T0 + h * 60 * MIN, 10.0, None);
        }
        let now = T0 + 25 * 60 * MIN;
        let st = m.story(Some(&a("ada")), now, &name);
        assert_eq!((&st.items[0].id, st.items[0].line.as_str(), st.items[0].seen), (&first[0], "At home", true));
        assert_eq!(st.items[0].at, now - super::super::life::KEPT_MS);
    }

    /// A phone that slept gets hours of locations at once: all of them make
    /// the day, and the newest makes the pin.
    #[test]
    fn a_nights_locations_at_once() {
        let mut m = on();
        for i in 0..200u64 {
            m.take_in(&a("ada"), 1, loc(T0 + i * MIN, i as f64 * 100.0, WireMode::Precise, None), T0 + 300 * MIN, true).unwrap();
        }
        assert_eq!(m.state.heard[&a("ada")].loc.as_ref().unwrap().at, T0 + 199 * MIN);
        let st = m.story(Some(&a("ada")), T0 + 300 * MIN, &name);
        assert!(st.items.iter().any(|i| i.kind == "walking" && i.path.len() > 5), "{:?}", st.items);
        // New ones still have their limit.
        let now = T0 + 301 * MIN;
        let took = (0..100).filter(|i| m.take_in(&a("ada"), 1, loc(now + i, 0.0, WireMode::Precise, None), now, true).is_ok()).count();
        assert_eq!(took, Timings::default().inbound_per_minute);
    }
}
