//! What someone's been doing, worked out from the locations they shared:
//! where they stayed, how they travelled, whom they met. The status line
//! (status.rs) and the story (story.rs) are both read from it.
//!
//! One [`Life`] per person, fed only precise locations: one for each friend
//! (from what they send us), one for ourselves (from our own fixes), and one
//! for each friend we share with, from what went to them, which is what "How
//! Ada sees you" shows. All three are the same code, so they can't disagree
//! about what a friend can tell.
//!
//! Nothing here is sent. It's kept for 24 hours, and dropped at once when
//! someone stops sharing or shares less exactly.
//!
//! So that a line doesn't flicker: a stay ends only [`LEFT_M`] from its
//! middle, a stop counts only after [`STOP_MS`], and how someone travels
//! changes only once several locations in a row say so.

use super::geo::distance_m;
use super::wire::{Loc, WireMode};
use crate::ids::Aci;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How long a day is kept.
pub const KEPT_MS: u64 = 24 * 3_600_000;
/// This far from where they stayed, they've left.
pub const LEFT_M: f64 = 120.0;
/// On the move, and in one spot this long: they've stopped.
pub const STOP_MS: u64 = 5 * 60_000;
/// Nothing at all for this long while on the move is a stop too. Longer than
/// [`STOP_MS`]: an iPhone in a pocket says so only every few hundred metres.
pub const QUIET_MS: u64 = 8 * 60_000;
/// Two locations further apart than this in time say nothing about how the
/// way between went, but for one no car could do.
const GAP_MS: u64 = 12 * 60_000;
/// Met again this soon, it's the same meeting.
const AGAIN_MS: u64 = 10 * 60_000;
/// Parts kept, the newest.
const MOST: usize = 100;
/// Points of a journey kept.
const PATH: usize = 24;

/// How someone travels, by speed. What a speed can't tell isn't said: a car,
/// a bus and a slow train are all "wheels".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Go {
    Walk,
    Cycle,
    Wheels,
    Train,
    Plane,
}

impl Go {
    /// In m/s: a run is about 9 km/h, a bicycle 27, no road goes much past
    /// 160, and no train past 340.
    pub fn of(speed: f64) -> Go {
        match speed {
            v if v < 2.6 => Go::Walk,
            v if v < 7.5 => Go::Cycle,
            v if v < 45.0 => Go::Wheels,
            v if v < 95.0 => Go::Train,
            _ => Go::Plane,
        }
    }
}

/// What kind of place it is: ours as we named it, a friend's going by its
/// name alone (they send no more than that).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceIs {
    Home,
    Work,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Stay {
        /// The place's name, and its kind, as they sent it.
        #[serde(default)]
        place: Option<(String, PlaceIs)>,
    },
    Go {
        how: Go,
    },
    /// Set out on an On My Way: where to (empty: to whoever reads this).
    Trip {
        to: String,
    },
    Arrived {
        to: String,
    },
    /// Met someone: the reader (None), or another friend.
    Met {
        who: Option<Aci>,
    },
}

/// A part of someone's day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub what: What,
    /// When it began, as first known: which part it is, for good. `start`
    /// moves up once that's over a day ago.
    #[serde(default)]
    pub id: u64,
    pub start: u64,
    /// None: still going on.
    #[serde(default)]
    pub end: Option<u64>,
    /// It had begun before we could tell.
    #[serde(default)]
    pub cut: bool,
    pub at: (f64, f64),
    #[serde(default)]
    pub path: Vec<(f64, f64)>,
    #[serde(default)]
    pub metres: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Seen {
    at: u64,
    p: (f64, f64),
    acc: f64,
}

/// A change of how they travel, waiting to be sure.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Maybe {
    how: Go,
    /// From when and where, and how far since.
    since: u64,
    from: (f64, f64),
    metres: f64,
    n: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Life {
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    last: Option<Seen>,
    /// While on the move: where they may be stopping, and since when.
    #[serde(default)]
    pause: Option<(u64, (f64, f64))>,
    /// The stay going on is only our guess, as nothing came for a while.
    #[serde(default)]
    guessed: bool,
    #[serde(default)]
    maybe: Option<Maybe>,
    /// The trip last told of, and whether it arrived.
    #[serde(default)]
    trip: Option<(u32, bool)>,
}

/// A location, as a life takes it.
#[derive(Clone, Debug, Default)]
pub struct Point {
    pub at: u64,
    pub p: (f64, f64),
    pub acc: f64,
    pub speed: Option<f64>,
    pub place: Option<(String, PlaceIs)>,
    /// Id, where to, over, arrived.
    pub trip: Option<(u32, String, bool, bool)>,
}

impl Point {
    /// None unless it's a precise one: the others say too little, or what
    /// isn't so.
    pub fn of(l: &Loc, now: u64) -> Option<Point> {
        (l.m == WireMode::Precise).then(|| Point {
            at: l.at.min(now),
            p: (l.la, l.lo),
            acc: l.ac.into(),
            speed: l.sp.map(f64::from),
            place: l.pl.clone().map(|n| {
                let kind = match n.trim().to_lowercase().as_str() {
                    "home" => PlaceIs::Home,
                    "work" => PlaceIs::Work,
                    _ => PlaceIs::Other,
                };
                (n, kind)
            }),
            trip: l.tr.as_ref().map(|t| (t.id, t.n.clone(), t.end, t.arr)),
        })
    }
}

fn long(p: &Part) -> bool {
    matches!(p.what, What::Stay { .. } | What::Go { .. })
}

impl Life {
    /// The stay or journey going on now.
    pub fn now(&self) -> Option<&Part> {
        self.parts.iter().rev().find(|p| long(p) && p.end.is_none())
    }

    fn now_mut(&mut self) -> Option<&mut Part> {
        self.parts.iter_mut().rev().find(|p| long(p) && p.end.is_none())
    }

    pub fn last_at(&self) -> Option<u64> {
        self.last.map(|l| l.at)
    }

    fn close(&mut self, at: u64) {
        if let Some(p) = self.now_mut() {
            p.end = Some(at.max(p.start));
        }
        self.maybe = None;
        self.pause = None;
    }

    fn stay(&mut self, since: u64, at: (f64, f64), place: Option<(String, PlaceIs)>, cut: bool) {
        self.parts.push(Part { what: What::Stay { place }, id: since, start: since, end: None, cut, at, path: vec![], metres: 0.0 });
    }

    fn go(&mut self, since: u64, how: Go, path: Vec<(f64, f64)>) {
        let metres = path.windows(2).map(|w| distance_m(w[0], w[1])).sum();
        self.parts.push(Part { what: What::Go { how }, id: since, start: since, end: None, cut: false, at: *path.last().unwrap(), path, metres });
    }

    /// Whether anything changed.
    pub fn feed(&mut self, x: Point) -> bool {
        // Two devices' may cross; an older one adds nothing.
        if self.last.is_some_and(|l| x.at < l.at) {
            return false;
        }
        // Pruning is every ten minutes, and an app can make up trips.
        if self.parts.len() > 2 * MOST {
            self.parts.drain(..MOST);
        }
        self.settle(x.at);
        if let Some(t) = &x.trip {
            self.trip_told(t, x.at, x.p);
        }
        let here = Seen { at: x.at, p: x.p, acc: x.acc };
        let Some(last) = self.last.replace(here) else {
            self.stay(x.at, x.p, x.place, true);
            return true;
        };
        let dt = x.at - last.at;
        let far = distance_m(last.p, x.p);
        // Rough fixes wander: what their accuracy covers is no move.
        let moved = if far <= (last.acc + x.acc).min(1_000.0) { 0.0 } else { far };
        let crossed = moved / (dt.max(1_000) as f64 / 1_000.0);
        self.guess_again(dt);
        let Some(now) = self.now().cloned() else {
            self.stay(x.at, x.p, x.place, false);
            return true;
        };
        match now.what {
            What::Stay { place } => {
                let slack = LEFT_M.max(x.acc.min(1_000.0));
                if distance_m(now.at, x.p) <= slack {
                    // A place is named at the edge of it one moment and not
                    // the next: it stays named.
                    if let (Some(new), Some(Part { what: What::Stay { place: p }, .. })) = (x.place, self.now_mut()) {
                        if place.as_ref() != Some(&new) {
                            *p = Some(new);
                        }
                    }
                    return true;
                }
                self.close(last.at);
                // With a long gap we know the way only if nothing but a fast
                // train or a plane could have made it.
                if dt <= GAP_MS || Go::of(crossed) >= Go::Train {
                    let how = Go::of(if dt <= GAP_MS { x.speed.unwrap_or(crossed).max(crossed) } else { crossed });
                    self.go(last.at, how, vec![last.p, x.p]);
                    self.pause = Some((x.at, x.p));
                } else {
                    self.stay(x.at, x.p, x.place, true);
                }
            }
            What::Go { how } => {
                let speed = x.speed.unwrap_or(crossed).max(if dt >= 20_000 { crossed } else { 0.0 });
                match self.pause {
                    Some((since, p)) if distance_m(p, x.p) <= 100.0 => {
                        if x.at - since >= STOP_MS {
                            self.close(since);
                            self.stay(since, x.p, x.place, false);
                            return true;
                        }
                    }
                    _ => self.pause = Some((x.at, x.p)),
                }
                if let Some(p) = self.now_mut() {
                    p.metres += moved;
                    p.at = x.p;
                    if moved >= 30.0 {
                        p.path.push(x.p);
                        if p.path.len() > PATH {
                            // Every other one goes, but for the ends.
                            let n = p.path.len();
                            let mut i = 0;
                            p.path.retain(|_| {
                                i += 1;
                                i == 1 || i == n || i % 2 == 0
                            });
                        }
                    }
                }
                self.travel(how, Go::of(speed), speed, x.at, last, moved);
            }
            _ => {}
        }
        true
    }

    /// We'd taken them for stopped as nothing came, and now something has,
    /// soon enough to tell: they were on their way all along, or did stop,
    /// which what follows here works out as if we'd never guessed.
    fn guess_again(&mut self, dt: u64) {
        if !std::mem::take(&mut self.guessed) || dt > GAP_MS {
            return;
        }
        let Some(i) = self.parts.iter().rposition(|p| matches!(p.what, What::Stay { .. }) && p.end.is_none()) else { return };
        let (start, at) = (self.parts[i].start, self.parts[i].at);
        if let Some(go) = self.parts.iter().rposition(|p| matches!(p.what, What::Go { .. }) && p.end == Some(start)) {
            self.parts[go].end = None;
            self.parts.remove(i);
            self.pause = Some((start, at));
        }
    }

    /// Whether they've changed how they travel: faster needs two in a row
    /// over half a minute, slower (a red light, a station) three over two
    /// minutes. Standing still says nothing.
    fn travel(&mut self, was: Go, is: Go, speed: f64, at: u64, last: Seen, moved: f64) {
        if is == was {
            self.maybe = None;
            return;
        }
        if speed < 0.5 {
            return;
        }
        let m = match self.maybe {
            Some(m) if m.how == is => Maybe { n: m.n + 1, metres: m.metres + moved, ..m },
            _ => Maybe { how: is, since: last.at, from: last.p, metres: moved, n: 1 },
        };
        let (n, ms) = if is > was { (2, 30_000) } else { (3, 120_000) };
        if m.n < n || at - m.since < ms {
            self.maybe = Some(m);
            return;
        }
        let pause = self.pause;
        // A change so soon after setting out is what it was all along.
        let whole = self.now().filter(|p| m.since.saturating_sub(p.start) < 3 * 60_000).is_some() && is > was;
        if whole {
            if let Some(Part { what: What::Go { how }, .. }) = self.now_mut() {
                *how = is;
            }
            self.maybe = None;
        } else if let Some(p) = self.now_mut() {
            p.metres -= m.metres;
            let at = p.at;
            self.close(m.since);
            self.go(m.since, is, vec![m.from, at]);
            self.now_mut().unwrap().metres = m.metres;
        }
        self.pause = pause;
    }

    /// Time passing: someone on the move who's gone quiet has stopped.
    pub fn settle(&mut self, now: u64) -> bool {
        let Some(last) = self.last else { return false };
        if now.saturating_sub(last.at) < QUIET_MS || !matches!(self.now(), Some(Part { what: What::Go { .. }, .. })) {
            return false;
        }
        let (since, at) = self.pause.unwrap_or((last.at, last.p));
        self.close(since);
        self.stay(since, at, None, false);
        self.guessed = true;
        true
    }

    /// A trip as they last told of it: (id, where to, over, arrived).
    pub fn trip_told(&mut self, (id, to, over, arrived): &(u32, String, bool, bool), at: u64, p: (f64, f64)) {
        let known = self.trip.filter(|t| t.0 == *id);
        let one = |what| Part { what, id: at, start: at, end: Some(at), cut: false, at: p, path: vec![], metres: 0.0 };
        if known.is_none() && !over {
            self.parts.push(one(What::Trip { to: to.clone() }));
        }
        if *arrived && known.is_none_or(|t| !t.1) {
            self.parts.push(one(What::Arrived { to: to.clone() }));
        }
        self.trip = Some((*id, *arrived));
    }

    /// Together with someone (None: whoever reads this), from now.
    pub fn met(&mut self, who: Option<Aci>, at: (f64, f64), now: u64) {
        if let Some(p) = self.parts.iter_mut().rev().find(|p| matches!(&p.what, What::Met { who: w } if w == &who)) {
            if p.end.is_none_or(|e| now.saturating_sub(e) < AGAIN_MS) {
                p.end = None;
                return;
            }
        }
        self.parts.push(Part { what: What::Met { who }, id: now, start: now, end: None, cut: false, at, path: vec![], metres: 0.0 });
    }

    pub fn parted(&mut self, who: Option<&Aci>, now: u64) {
        for p in &mut self.parts {
            if p.end.is_none() && matches!(&p.what, What::Met { who: w } if w.as_ref() == who) {
                p.end = Some(now.max(p.start));
            }
        }
    }

    /// The app was closed: whoever they were with, we saw it till then.
    pub fn resume(&mut self) {
        let at = self.last_at().unwrap_or(0);
        for p in self.parts.iter_mut().filter(|p| p.end.is_none() && matches!(p.what, What::Met { .. })) {
            p.end = Some(at.max(p.start));
        }
    }

    /// Where they said their home is.
    pub fn homes(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.parts.iter().filter(|p| matches!(&p.what, What::Stay { place: Some((_, PlaceIs::Home)) })).map(|p| p.at)
    }

    /// Whom they're with now, besides whoever reads this.
    pub fn company(&self) -> BTreeSet<Aci> {
        self.parts.iter().filter(|p| p.end.is_none()).filter_map(|p| if let What::Met { who } = &p.what { who.clone() } else { None }).collect()
    }

    /// Nobody they met is with them any more (they're off the map).
    pub fn forget(&mut self, who: &Aci) {
        self.parts.retain(|p| !matches!(&p.what, What::Met { who: Some(w) } if w == who));
    }

    /// What's a day old goes, and what runs over the edge is cut at it.
    pub fn prune(&mut self, now: u64) -> bool {
        let edge = now.saturating_sub(KEPT_MS);
        let before = self.parts.len();
        self.parts.retain(|p| p.end.is_none_or(|e| e > edge));
        let mut changed = self.parts.len() != before;
        for p in &mut self.parts {
            // By the minute, so it isn't a change every second.
            if p.start + 60_000 <= edge {
                p.start = edge;
                p.cut = true;
                changed = true;
            }
        }
        if self.parts.len() > MOST {
            let extra = self.parts.len() - MOST;
            self.parts.drain(..extra);
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const S: u64 = 1_000;
    const MIN: u64 = 60 * S;
    const T0: u64 = 1_765_000_000_000;
    /// Metres north of a spot.
    fn north(m: f64) -> (f64, f64) {
        (37.77 + m / 111_195.0, -122.45)
    }
    fn pt(at: u64, m: f64, speed: Option<f64>) -> Point {
        Point { at: T0 + at, p: north(m), acc: 8.0, speed, ..Default::default() }
    }
    fn kinds(l: &Life) -> Vec<String> {
        l.parts.iter().map(|p| match &p.what {
            What::Stay { .. } => "stay".into(),
            What::Go { how } => format!("{how:?}").to_lowercase(),
            What::Trip { .. } => "trip".into(),
            What::Arrived { .. } => "arrived".into(),
            What::Met { .. } => "met".into(),
        }).collect()
    }
    /// Going at `v` m/s for `secs`, a location every `every`, from (at, m).
    fn travel(l: &mut Life, at: &mut u64, m: &mut f64, v: f64, secs: u64, every: u64) {
        for _ in 0..secs / every {
            *at += every * S;
            *m += v * every as f64;
            l.feed(pt(*at, *m, Some(v)));
        }
    }

    #[test]
    fn a_morning() {
        let mut l = Life::default();
        let (mut at, mut m) = (0, 0.0);
        l.feed(pt(0, 0.0, Some(0.0)));
        l.feed(pt(10 * MIN, 20.0, Some(0.0)));
        at += 20 * MIN;
        travel(&mut l, &mut at, &mut m, 1.4, 10 * 60, 75);
        assert_eq!(kinds(&l), ["stay", "walk"]);
        // A bus, with stops shorter than a stop is.
        travel(&mut l, &mut at, &mut m, 11.0, 5 * 60, 30);
        travel(&mut l, &mut at, &mut m, 0.0, 60, 30);
        travel(&mut l, &mut at, &mut m, 11.0, 5 * 60, 30);
        assert_eq!(kinds(&l), ["stay", "walk", "wheels"]);
        // Off it, and quiet: eight minutes on, that's a stop, from when they were last heard.
        let off = at;
        assert!(!l.settle(T0 + off + 7 * MIN));
        assert!(l.settle(T0 + off + 8 * MIN));
        assert_eq!(kinds(&l), ["stay", "walk", "wheels", "stay"]);
        assert_eq!(l.now().unwrap().start, T0 + off);
        assert!((l.parts[2].metres - 6600.0).abs() < 400.0, "{}", l.parts[2].metres);
        assert!(l.parts[0].cut && !l.parts[3].cut, "only the first began before we knew");
        assert!(l.parts.iter().all(|p| p.path.len() <= PATH));
    }

    #[test]
    fn speeds_and_gaps() {
        for (v, want) in [(1.4, "walk"), (5.0, "cycle"), (15.0, "wheels"), (70.0, "train"), (230.0, "plane")] {
            let mut l = Life::default();
            l.feed(pt(0, 0.0, Some(0.0)));
            let (mut at, mut m) = (0, 0.0);
            travel(&mut l, &mut at, &mut m, v, 10 * 60, 120);
            assert_eq!(kinds(&l), ["stay", want], "{v}");
        }
        // Off the network for five hours, and 2000 km on: a flight. 40 km on: no telling.
        let mut l = Life::default();
        l.feed(pt(0, 0.0, None));
        l.feed(pt(5 * 60 * MIN, 2_000_000.0, None));
        assert_eq!(kinds(&l), ["stay", "plane"]);
        let mut l = Life::default();
        l.feed(pt(0, 0.0, None));
        l.feed(pt(5 * 60 * MIN, 40_000.0, None));
        assert_eq!(kinds(&l), ["stay", "stay"]);
        assert!(l.now().unwrap().cut, "since when, we don't know");
    }

    /// An iPhone in a pocket, walking: a location every nine minutes. The
    /// line says they stopped in between; the day says they walked.
    #[test]
    fn few_locations_are_still_one_walk() {
        let mut l = Life::default();
        l.feed(pt(0, 0.0, Some(0.0)));
        for i in 1..=6u64 {
            l.settle(T0 + i * 9 * MIN - S);
            l.feed(pt(i * 9 * MIN, i as f64 * 700.0, Some(1.3)));
        }
        assert_eq!(kinds(&l), ["stay", "walk"]);
        assert_eq!(l.parts[1].path.len(), 7);
        // Met, lost for a moment and met again: once.
        let bea = Some(Aci("bea".into()));
        l.met(bea.clone(), north(0.0), T0 + 60 * MIN);
        l.parted(bea.as_ref(), T0 + 70 * MIN);
        l.met(bea.clone(), north(0.0), T0 + 75 * MIN);
        assert_eq!(l.company().len(), 1);
        l.resume();
        assert!(l.company().is_empty());
        l.met(bea, north(0.0), T0 + 200 * MIN);
        assert_eq!(kinds(&l).iter().filter(|k| *k == "met").count(), 2);
    }

    #[test]
    fn a_place_stays_named_and_a_day_is_a_day() {
        let mut l = Life::default();
        let home = Some(("Home".to_string(), PlaceIs::Home));
        l.feed(Point { place: home.clone(), ..pt(0, 0.0, None) });
        l.feed(pt(10 * MIN, 90.0, None));
        assert_eq!(l.now().unwrap().what, What::Stay { place: home });
        l.met(None, north(0.0), T0 + 20 * MIN);
        l.parted(None, T0 + 30 * MIN);
        assert!(!l.prune(T0 + KEPT_MS));
        assert!(l.prune(T0 + KEPT_MS + 40 * MIN));
        assert_eq!(kinds(&l), ["stay"], "the meeting is over a day ago");
        assert_eq!((l.parts[0].start, l.parts[0].cut), (T0 + 40 * MIN, true));
        // An older location, from another of their devices, adds nothing.
        assert!(!l.feed(pt(5 * MIN, 5000.0, None)));
    }

    proptest! {
        /// Somewhere at rest, however the fixes wander inside their
        /// accuracy, is one stay: the line never flickers.
        #[test]
        fn standing_still_is_one_stay(wander in prop::collection::vec((-1.0f64..1.0, 5.0f64..60.0, 20u64..900), 1..80)) {
            let mut l = Life::default();
            l.feed(pt(0, 0.0, None));
            let mut at = 0;
            for (w, acc, secs) in wander {
                at += secs * S;
                l.feed(Point { acc, ..pt(at, w * acc.min(LEFT_M - 1.0), None) });
                l.settle(T0 + at);
            }
            prop_assert_eq!(kinds(&l), vec!["stay"]);
        }

        /// Whatever comes in: one thing goes on at a time, in order, and no
        /// more is kept than allowed.
        #[test]
        fn a_life_is_in_order(steps in prop::collection::vec((0u64..3_000, -20_000.0f64..20_000.0, prop::option::of(0.0f64..300.0)), 1..200)) {
            let mut l = Life::default();
            let mut at = 0;
            for (secs, m, v) in steps {
                at += secs * S;
                l.feed(pt(at, m, v));
                l.prune(T0 + at);
                prop_assert!(l.parts.iter().filter(|p| long(p) && p.end.is_none()).count() == 1);
                prop_assert!(l.parts.len() <= MOST);
                prop_assert!(l.parts.windows(2).all(|w| w[0].start <= w[1].start));
                prop_assert!(l.parts.iter().all(|p| p.end.is_none_or(|e| e >= p.start)));
            }
        }
    }
}
