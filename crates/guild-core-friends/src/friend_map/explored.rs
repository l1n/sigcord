//! Explored: the footprint made worth looking at. Finer squares where our
//! location was exact enough, the countries, regions and cities they're in
//! ([`super::atlas`]), a month to look back on, and a comparison of totals
//! with friends who chose the same. Squares and names never leave the
//! device; a comparison sends five numbers.

use super::atlas::atlas;
use super::{footprint, geo, words, Aci, Fix, FriendMap, Out, Payload, ShareMode};
use crate::when::{self, Local};
use crate::lang::{self, Grouped, Word};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Fine squares: zoom 17, a footprint square's sixteenth (about 250 m
/// across in San Francisco, 300 m at the equator).
pub const FINE: u8 = 17;
/// A fix less exact than this says nothing about a fine square. In the
/// background a phone's fixes are 100 m or more apart, and about this good.
const FINE_ACC_M: f32 = 100.0;
/// Fine squares are joined over less ground than the footprint's: a
/// straight line across town isn't the way we went.
const FINE_JOIN_M: f64 = 1_000.0;
const MAX_FINE: usize = 400_000;
/// Months kept.
const MONTHS: usize = 24;
/// Footprint squares named at a time, for one from before there were names.
const BACKFILL: usize = 400;
/// The most squares a view asks for.
const MAX_VIEW: usize = 20_000;
/// Totals go to a friend at most this often.
pub const COMPARE_MS: u64 = 24 * 3_600_000;
/// One that didn't send waits this long.
const RETRY_MS: u64 = 5 * 60_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Month {
    /// The days we were anywhere, bit by bit.
    #[serde(default)]
    pub days: u32,
    /// Footprint squares that were new.
    #[serde(default)]
    pub cells: Vec<u64>,
}

/// Kept on disk; never sent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Explored {
    #[serde(default)]
    pub fine: BTreeSet<u64>,
    /// By year × 100 + month.
    #[serde(default)]
    pub months: BTreeMap<u32, Month>,
    /// When we were first there (0: before we kept it).
    #[serde(default)]
    pub countries: BTreeMap<String, u64>,
    #[serde(default)]
    pub regions: BTreeMap<u32, u64>,
    #[serde(default)]
    pub cities: BTreeMap<u32, u64>,
    /// Naming the footprint from before: the last square done; None once
    /// they all are, and before it starts.
    #[serde(default)]
    pub named: Option<u64>,
    #[serde(default)]
    pub naming_done: bool,
    /// The phone's UTC offset (seconds), so a month is ours.
    #[serde(default)]
    pub offset: i32,
    #[serde(default)]
    pub compare: Compare,
}

/// What's compared: numbers, and no more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    /// Squares, and km².
    pub sq: u32,
    pub km: u32,
    pub co: u32,
    pub re: u32,
    pub ci: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Compare {
    /// Friends we chose.
    #[serde(default)]
    pub with: BTreeSet<Aci>,
    /// Friends to tell that we no longer do.
    #[serde(default)]
    pub over: BTreeSet<Aci>,
    /// Friends who chose us, with their totals once we both have.
    #[serde(default)]
    pub theirs: BTreeMap<Aci, Option<Totals>>,
    /// What each was last sent, and when.
    #[serde(default)]
    pub sent: BTreeMap<Aci, (u64, Option<Totals>)>,
    /// Not before, after one that didn't go.
    #[serde(skip)]
    pub wait: BTreeMap<Aci, u64>,
}

pub fn month_of(ms: u64, offset: i32) -> (u32, u32) {
    let (y, m, d) = Local::new(ms, offset).date();
    (y.max(0) as u32 * 100 + m, d)
}

pub fn month_name(month: u32) -> String {
    when::month_of_year(month % 100, (month / 100).into())
}

impl Explored {
    /// A new fix, once the footprint has it: `new` are the squares it
    /// added there.
    pub fn on_fix(&mut self, prev: Option<Fix>, f: &Fix, new: &[u64]) {
        if f.acc <= FINE_ACC_M && self.fine.len() < MAX_FINE {
            let mut mark = |la: f64, lo: f64| {
                let (x, y) = geo::tile_xy(la, lo, FINE);
                self.fine.insert(footprint::key(x as u32, y as u32));
            };
            mark(f.lat, f.lon);
            if let Some(p) = prev.filter(|p| p.acc <= FINE_ACC_M && f.at.abs_diff(p.at) <= 10 * 60_000) {
                let d = geo::distance_m((p.lat, p.lon), (f.lat, f.lon));
                if d <= FINE_JOIN_M {
                    let steps = (d / 50.0).ceil() as usize;
                    for i in 1..steps {
                        let t = i as f64 / steps as f64;
                        mark(p.lat + (f.lat - p.lat) * t, p.lon + (f.lon - p.lon) * t);
                    }
                }
            }
        }
        let (month, day) = month_of(f.at, self.offset);
        let m = self.months.entry(month).or_default();
        m.days |= 1 << (day - 1);
        m.cells.extend(new);
        while self.months.len() > MONTHS {
            self.months.pop_first();
        }
        for k in new {
            self.name(*k, f.at);
        }
    }

    fn name(&mut self, cell: u64, at: u64) {
        let (x, y) = footprint::unkey(cell);
        let (lat, lon) = geo::tile_lat_lon(f64::from(x) + 0.5, f64::from(y) + 0.5, footprint::ZOOM);
        let a = atlas();
        let spot = a.at(lat, lon);
        fn first<K: Ord>(m: &mut BTreeMap<K, u64>, k: K, at: u64) {
            let was = m.entry(k).or_insert(at);
            *was = (*was).min(at);
        }
        if let Some(r) = spot.region.map(|i| &a.regions[i]) {
            first(&mut self.regions, r.id, at);
            first(&mut self.countries, a.countries[r.country].code.clone(), at);
        }
        if let Some(c) = spot.city {
            first(&mut self.cities, a.cities[c].id, at);
        }
    }

    /// Name some of a footprint from before there were names. Whether
    /// there was anything to do.
    pub fn backfill(&mut self, cells: &BTreeSet<u64>) -> bool {
        if self.naming_done {
            return false;
        }
        use std::ops::Bound::{Excluded, Unbounded};
        let some: Vec<u64> = match self.named {
            Some(k) => cells.range((Excluded(k), Unbounded)).take(BACKFILL).copied().collect(),
            None => cells.iter().take(BACKFILL).copied().collect(),
        };
        // First seen before we kept when, unless it's from a month we have.
        let known: BTreeSet<u64> = self.months.values().flat_map(|m| m.cells.iter().copied()).collect();
        for k in &some {
            if !known.contains(k) {
                self.name(*k, 0);
            }
        }
        self.named = some.last().copied();
        if some.len() < BACKFILL {
            self.named = None;
            self.naming_done = true;
        }
        true
    }

    /// Forget where we've been (choices stay).
    pub fn clear(&mut self) {
        *self = Explored { offset: self.offset, naming_done: true, compare: std::mem::take(&mut self.compare), ..Default::default() };
    }

    pub fn totals(&self, cells: &BTreeSet<u64>) -> Totals {
        Totals { sq: cells.len() as u32, km: footprint::area_km2(cells).round() as u32, co: self.countries.len() as u32, re: self.regions.len() as u32, ci: self.cities.len() as u32 }
    }
}

// --------------------------------------------------------------- comparing

impl FriendMap {
    /// Compare with a friend, or stop.
    pub fn compare_with(&mut self, who: &Aci, on: bool, now: u64) -> Vec<Out> {
        let mut out = vec![];
        let c = &mut self.state.extras.explored.compare;
        if on {
            c.over.remove(who);
            c.with.insert(who.clone());
        } else if c.with.remove(who) && c.sent.remove(who).is_some() {
            c.over.insert(who.clone());
        }
        self.changed(&mut out);
        self.run(now, &mut out);
        out
    }

    pub fn set_offset(&mut self, offset: i32) {
        let e = &mut self.state.extras.explored;
        if e.offset != offset && offset.abs() <= 15 * 3600 {
            e.offset = offset;
            self.dirty = true;
        }
    }

    /// A ghost says nothing but that they're on the map.
    fn ghost_to(&self, who: &Aci) -> bool {
        self.state.shares.get(who).is_some_and(|s| s.mode == Some(ShareMode::Ghost))
    }

    pub(super) fn compare_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let gone: Vec<Aci> = self.state.extras.explored.compare.sent.keys().filter(|a| self.ghost_to(a)).cloned().collect();
        for a in gone {
            let c = &mut self.state.extras.explored.compare;
            c.sent.remove(&a);
            c.over.insert(a);
            self.dirty = true;
        }
        let c = &self.state.extras.explored.compare;
        if c.with.is_empty() && c.over.is_empty() {
            return;
        }
        let free = |a: &Aci| c.wait.get(a).is_none_or(|t| now >= *t);
        let over: Vec<Aci> = c.over.iter().filter(|a| free(a)).cloned().collect();
        let mut due = vec![];
        let mut same = vec![];
        let mut totals = None;
        for a in c.with.iter().filter(|a| free(a) && self.is_friend(a, now) && !self.ghost_to(a) && !self.quiet_to(a, now)) {
            // Numbers only once they chose us too; till then, that we did.
            let mutual = c.theirs.contains_key(a);
            let go = match c.sent.get(a) {
                None => true,
                Some((_, None)) => mutual,
                // They stopped, and started again.
                Some((_, Some(_))) if !mutual => false,
                Some((at, Some(t))) if now.saturating_sub(*at) >= COMPARE_MS => {
                    let news = *t != *totals.get_or_insert_with(|| self.state.extras.explored.totals(&self.state.footprint));
                    if !news {
                        same.push(a.clone());
                    }
                    news
                }
                Some(_) => false,
            };
            if go {
                let t = mutual.then(|| *totals.get_or_insert_with(|| self.state.extras.explored.totals(&self.state.footprint)));
                due.push((a.clone(), t));
            }
        }
        // Nothing new to say: looked at again in a day, not every second.
        for a in same {
            if let Some(s) = self.state.extras.explored.compare.sent.get_mut(&a) {
                s.0 = now;
                self.dirty = true;
            }
        }
        for a in over {
            self.limiter.note(&a, now);
            self.state.extras.explored.compare.over.remove(&a);
            self.dirty = true;
            out.push(Out::send(a, Payload::Explored { on: false, n: None }));
        }
        for (a, t) in due {
            if self.limiter.allow(&a, now, &self.timings.caps) {
                self.state.extras.explored.compare.sent.insert(a.clone(), (now, t));
                self.dirty = true;
                out.push(Out::send(a, Payload::Explored { on: true, n: t }));
            }
        }
    }

    pub(super) fn compare_heard(&mut self, from: &Aci, on: bool, t: Option<Totals>) {
        let c = &mut self.state.extras.explored.compare;
        if on {
            // Theirs without numbers doesn't undo ones we have: it's theirs
            // from before they heard that we chose them.
            let was = c.theirs.get(from).copied().flatten();
            c.theirs.insert(from.clone(), t.or(was));
        } else {
            c.theirs.remove(from);
            // Numbers again only if they choose us again.
            if let Some(s) = c.sent.get_mut(from) {
                s.1 = None;
            }
        }
    }

    pub(super) fn compare_failed(&mut self, to: &Aci, on: bool, now: u64) {
        let c = &mut self.state.extras.explored.compare;
        c.wait.insert(to.clone(), now + RETRY_MS);
        if on {
            c.sent.remove(to);
        } else if !c.with.contains(to) {
            c.over.insert(to.clone());
        }
    }
}

// ------------------------------------------------------------------- views

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub name: String,
    /// Under it: "3 of 51 regions", "California, United States".
    pub line: String,
    /// A flag, or "".
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MonthView {
    /// Year × 100 + month: what a recap is asked for by.
    pub id: u32,
    pub name: String,
}

/// A number, drawn big, over what it's of.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stat {
    pub value: String,
    pub label: String,
}

impl Stat {
    /// From a phrase that counts ("{n} countries", for a [`Big`]), which is
    /// whole: what stands beside a number goes by the number.
    fn counted(n: usize, said: &str) -> Stat {
        let (mut value, mut label) = (String::new(), String::new());
        for s in lang::Line::marked(said).0 {
            if s.bold { &mut value } else { &mut label }.push_str(&s.text);
        }
        // A language can say "two countries" in one word.
        if value.is_empty() {
            value = Grouped(n as u64).to_string();
        }
        // What marked the number as a name of its own is left with nothing in it.
        Stat { value, label: label.replace("\u{2068}\u{2069}", "").trim().into() }
    }
}

/// How many, marked for [`Stat::counted`] to find.
struct Big(usize);

impl std::fmt::Display for Big {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&lang::bold(&Grouped(self.0 as u64).to_string()))
    }
}

impl lang::Count for Big {
    fn count(&self) -> u64 {
        self.0 as u64
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExploredView {
    pub title: &'static str,
    pub intro: &'static str,
    /// Nothing yet: what to say instead of the rest.
    pub empty: Option<&'static str>,
    pub stats: Vec<Stat>,
    /// "12% of the 20 km around you".
    pub around: Option<String>,
    pub countries: Vec<Named>,
    pub regions: Vec<Named>,
    pub cities: Vec<Named>,
    /// Months to look back on, newest first.
    pub months: Vec<MonthView>,
    pub recap: &'static str,
    /// Where the map opens: lat, lon, zoom. Where we've been most.
    pub most: Option<(f64, f64, f64)>,
    /// The button that shows all of the map.
    pub world: &'static str,
    pub compare: CompareView,
    pub forget: &'static str,
    pub forget_ask: &'static str,
    /// Whose word the borders are.
    pub credit: (&'static str, &'static str),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CompareRow {
    /// None: us.
    pub aci: Option<Aci>,
    pub name: String,
    /// Our choice (ours: true).
    pub on: bool,
    /// Their place in the table, once we both chose it.
    pub rank: Option<u32>,
    pub line: String,
    /// They chose us, and wait for our choice: these come first of those
    /// not in the table.
    pub asks: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CompareView {
    pub title: &'static str,
    /// On one friend's own page.
    pub one: &'static str,
    pub intro: &'static str,
    pub nobody: &'static str,
    /// Us, for our own photo (the client fills it in).
    pub me: Option<Aci>,
    pub rows: Vec<CompareRow>,
}

/// A month to share as a picture: the apps draw it, the words are here.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Recap {
    pub id: u32,
    pub title: String,
    pub stats: Vec<Stat>,
    /// "New: 🇫🇷 France, Paris, Lyon": the names, which can be left off.
    pub names: Option<String>,
    /// The month's new squares (zoom 15), drawn only if asked for: the
    /// biggest patch alone, as trips apart would be two specks.
    pub shape: Vec<(u32, u32)>,
    /// What's drawn otherwise: [`QUILT`] pieces across and down, each what
    /// it is (0 to 2 a quarter of a circle, 3 a circle, 4 a soft square, 5 a
    /// dot, 6 nothing) and the corner it's turned to, clockwise from the
    /// upper left. Made of the numbers on the card alone.
    pub quilt: Vec<(u8, u8)>,
    pub words: RecapWords,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RecapWords {
    pub share: Word,
    /// Where there's nowhere to share it to but a file.
    pub save: Word,
    pub names: Word,
    pub squares: Word,
    pub note: Word,
}

/// The pieces of a month's quilt, across and down.
pub const QUILT: usize = 8;

pub const RECAP_WORDS: RecapWords = RecapWords {
    share: word!("Share picture", in "a button: of a month on the friend map"),
    save: word!("Save picture", in "a button: of a month on the friend map"),
    names: word!("Show place names", in "a switch: on a picture of a month on the friend map"),
    squares: word!("Show my squares", in "a switch: the parts of the map somebody has been to, on a picture to share"),
    note: word!("Whoever you share it with sees what's on it. Your squares show the shape of where you went, without a map or a scale. Off, the pattern is made from the numbers alone.", in "under the switches of a picture of a month on the friend map"),
};

/// The squares to draw in a view, at a level that suits its zoom.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cells {
    /// The zoom `cells` are at.
    pub z: u8,
    pub cells: Vec<(u32, u32)>,
    /// Footprint squares (zoom 15) with no finer ones in them.
    pub coarse: Vec<(u32, u32)>,
}

pub(super) fn km2(v: f64) -> String {
    if v < 10.0 {
        tr!("{n} km²", in "an area of the map somebody has been to", n = lang::tenths((v * 10.0).round() as u128))
    } else {
        tr!("{n} km²", in "an area of the map somebody has been to", n = Grouped(v.round() as u64))
    }
}

fn totals_line(t: &Totals) -> String {
    lang::facts([
        tr_n!(n = Grouped(t.sq.into()), "1 square", "{n} squares", in "of the map, that somebody has been to"),
        tr_n!(n = Grouped(t.co.into()), "1 country", "{n} countries"),
        tr_n!(n = Grouped(t.ci.into()), "1 city", "{n} cities"),
    ])
}

/// Where a map of `cells` opens: the middle of the patch (about 20 km
/// across) with the most of them, and a zoom that shows it.
fn most(cells: &BTreeSet<u64>) -> Option<(f64, f64, f64)> {
    const PATCH: u32 = 3;
    let mut bins: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for k in cells {
        let (x, y) = footprint::unkey(*k);
        *bins.entry((x >> PATCH, y >> PATCH)).or_default() += 1;
    }
    // With its neighbours: a town on a patch's edge isn't halved.
    let near = |&(x, y): &(u32, u32)| (x.saturating_sub(1)..=x + 1).flat_map(|i| (y.saturating_sub(1)..=y + 1).map(move |j| (i, j))).collect::<Vec<_>>();
    let weight = |b: &(u32, u32)| near(b).iter().filter_map(|n| bins.get(n)).sum::<u32>();
    let best = *bins.keys().max_by_key(|b| (weight(b), std::cmp::Reverse(**b)))?;
    let around = near(&best);
    let part: Vec<(u32, u32)> = cells.iter().map(|k| footprint::unkey(*k)).filter(|(x, y)| around.contains(&(x >> PATCH, y >> PATCH))).collect();
    let span = |v: &dyn Fn(&(u32, u32)) -> u32| {
        let (lo, hi) = (part.iter().map(v).min().unwrap_or(0), part.iter().map(v).max().unwrap_or(0));
        (f64::from(lo + hi + 1) / 2.0, f64::from(hi - lo + 1))
    };
    let ((x, w), (y, h)) = (span(&|c| c.0), span(&|c| c.1));
    let (lat, lon) = geo::tile_lat_lon(x, y, footprint::ZOOM);
    // On a phone some 360 wide, with room about it.
    let zoom = f64::from(footprint::ZOOM) + (360.0 / 256.0 / (w.max(h) * 1.5)).log2();
    Some((lat, lon, zoom.clamp(10.0, 14.0)))
}

impl FriendMap {
    pub fn explored_view(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> ExploredView {
        let e = &self.state.extras.explored;
        let cells = &self.state.footprint;
        let a = atlas();
        let mut countries: Vec<(&u64, Named)> = e
            .countries
            .iter()
            .filter_map(|(code, at)| {
                let c = a.country(code)?;
                let been = e.regions.keys().filter(|r| a.region(**r).is_some_and(|r| a.countries[r.country].code == *code)).count();
                let line = if c.regions > 1 { tr_n!(n = c.regions, "{been} of {n} regions", in "a country's, that somebody has been to: 3 of 51 regions") } else { String::new() };
                Some((at, Named { name: c.name.clone(), line, icon: c.flag() }))
            })
            .collect();
        let mut regions: Vec<(&u64, Named)> = e
            .regions
            .iter()
            .filter_map(|(id, at)| {
                let r = a.region(*id)?;
                Some((at, Named { name: r.name.clone(), line: a.countries[r.country].name.clone(), icon: a.countries[r.country].flag() }))
            })
            .collect();
        let mut cities: Vec<(&u64, Named)> = e
            .cities
            .iter()
            .filter_map(|(id, at)| {
                let c = a.city(*id)?;
                Some((at, Named { name: c.name.clone(), line: a.countries[c.country].name.clone(), icon: a.countries[c.country].flag() }))
            })
            .collect();
        // The newest first, then by name.
        for l in [&mut countries, &mut regions, &mut cities] {
            l.sort_by(|x, y| y.0.cmp(x.0).then_with(|| x.1.name.cmp(&y.1.name)));
        }
        let bare = |l: Vec<(&u64, Named)>| l.into_iter().map(|(_, n)| n).collect::<Vec<_>>();
        let around = self.state.me.map(|m| footprint::around(cells, m.lat, m.lon)).filter(|(n, _)| *n > 0);
        ExploredView {
            title: tr!("Explored", in "a page of the friend map: where you've been"),
            intro: tr!("Where you've been, uncovered square by square while the map can see your location. It stays on this device."),
            empty: cells.is_empty().then(|| tr!("Nothing yet. Go somewhere with the friend map on, and the map uncovers behind you.")),
            stats: vec![
                Stat { value: km2(footprint::area_km2(cells)), label: tr_n!(n = Grouped(cells.len() as u64), "in 1 square", "in {n} squares", in "of the map, under how many km² somebody explored") },
                Stat::counted(e.countries.len(), &tr_n!(n = Big(e.countries.len()), "{n} country", "{n} countries", in "that somebody has been to: the number big, over the rest")),
                Stat::counted(e.cities.len(), &tr_n!(n = Big(e.cities.len()), "{n} city", "{n} cities", in "that somebody has been to: the number big, over the rest")),
            ],
            around: around.map(|(n, all)| tr!("{percent} of the 20 km around you", in "how much of the map somebody has been to: 12% of the 20 km around you", percent = percent(n, all))),
            countries: bare(countries),
            regions: bare(regions),
            cities: bare(cities),
            months: e.months.iter().rev().filter(|(_, m)| m.days != 0).map(|(id, _)| MonthView { id: *id, name: month_name(*id) }).collect(),
            recap: tr!("Look back", in "a heading over months, each with what was new on the map in it"),
            most: most(cells),
            world: tr!("Whole world", in "a button that shows all of the map"),
            compare: self.compare_view(now, name),
            forget: tr!("Forget where I've been"),
            forget_ask: tr!("Your squares, places and months go from this device, for good.", in "asked before where somebody has been is forgotten"),
            credit: (tr!("Places made with Natural Earth", in "whose data it is: Natural Earth is a name"), "https://www.naturalearthdata.com/"),
        }
    }

    fn compare_view(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> CompareView {
        let e = &self.state.extras.explored;
        let c = &e.compare;
        let mut friends: BTreeSet<&Aci> = self.state.heard.keys().chain(self.state.shares.keys()).filter(|a| self.is_friend(a, now)).collect();
        friends.extend(&c.with);
        let mut ranked: Vec<(Totals, Option<&Aci>)> = vec![(e.totals(&self.state.footprint), None)];
        ranked.extend(friends.iter().filter(|a| c.with.contains(**a)).filter_map(|a| Some(((*c.theirs.get(*a)?)?, Some(*a)))));
        ranked.sort_by(|a, b| b.0.sq.cmp(&a.0.sq).then(a.1.cmp(&b.1)));
        let mut rows: Vec<CompareRow> = ranked
            .iter()
            .enumerate()
            .map(|(i, (t, a))| CompareRow { aci: a.cloned(), name: a.map_or_else(|| tr!("You", in "your own row among your friends").into(), name), on: true, rank: (ranked.len() > 1).then_some(i as u32 + 1), line: totals_line(t), asks: false })
            .collect();
        let mut rest: Vec<CompareRow> = friends
            .into_iter()
            .filter(|a| !ranked.iter().any(|(_, r)| *r == Some(*a)))
            .map(|a| {
                let (on, they) = (c.with.contains(a), c.theirs.contains_key(a));
                let line = match (on, they) {
                    (true, _) if self.ghost_to(a) => tr!("Not while you're a ghost to them", in "why how much you've each explored isn't compared"),
                    (true, true) => tr!("Their totals are on the way", in "how much of the map a friend explored"),
                    (true, false) => tr!("Shows once they choose you too", in "how much of the map a friend explored"),
                    (false, true) => tr!("Wants to compare with you", in "how much of the map you've each explored"),
                    (false, false) => "",
                };
                CompareRow { aci: Some(a.clone()), name: name(a), on, rank: None, line: line.into(), asks: they && !on }
            })
            .collect();
        rest.sort_by_key(|r| (!r.asks, !r.on, r.name.to_lowercase()));
        rows.extend(rest);
        CompareView {
            title: tr!("Compare with friends", in "a heading: how much of the map you've each explored"),
            one: tr!("Compare how much we've explored"),
            intro: tr!("Only with friends who choose you too. Each sees the other's totals, at most once a day: how many squares, km², countries, regions and cities. Never which ones, or where."),
            nobody: tr!("Friends on your map show here."),
            me: None,
            rows,
        }
    }

    /// One of the months the view lists.
    pub fn recap(&self, id: u32) -> Option<Recap> {
        let e = &self.state.extras.explored;
        let m = e.months.get(&id)?;
        let a = atlas();
        let then = |at: &u64| *at > 0 && month_of(*at, e.offset).0 == id;
        let countries: Vec<String> = e.countries.iter().filter(|(_, at)| then(at)).filter_map(|(c, _)| a.country(c)).map(|c| format!("{} {}", c.flag(), c.name).trim().to_string()).collect();
        let cities: Vec<String> = e.cities.iter().filter(|(_, at)| then(at)).filter_map(|(c, _)| a.city(*c)).map(|c| c.name.clone()).collect();
        let regions = e.regions.values().filter(|at| then(at)).count();
        let area: f64 = m.cells.iter().map(|k| footprint::unkey(*k)).map(|(x, y)| geo::tile_area_km2(x, y, footprint::ZOOM)).sum();
        let (days, co, ci, squares) = (m.days.count_ones() as usize, countries.len(), cities.len(), m.cells.len());
        let said = || {
            let mut stats = vec![
                Stat { value: km2(area), label: tr!("new ground", in "under how many km² somebody was on for the first time").into() },
                Stat::counted(days, &tr_n!(n = Big(days), "{n} day on the map", "{n} days on the map", in "in a month: the number big, over the rest")),
            ];
            // Three numbers: the third is the furthest there is to tell.
            let third = match () {
                _ if co > 0 => Some((co, tr_n!(n = Big(co), "{n} new country", "{n} new countries", in "in a month: the number big, over the rest"))),
                _ if ci > 0 => Some((ci, tr_n!(n = Big(ci), "{n} new city", "{n} new cities", in "in a month: the number big, over the rest"))),
                _ if regions > 0 => Some((regions, tr_n!(n = Big(regions), "{n} new region", "{n} new regions", in "in a month: the number big, over the rest"))),
                _ if squares > 0 => Some((squares, tr_n!(n = Big(squares), "{n} new square", "{n} new squares", in "of the map, in a month: the number big, over the rest"))),
                _ => None,
            };
            stats.extend(third.map(|(n, said)| Stat::counted(n, &said)));
            (month_name(id), stats)
        };
        let names: Vec<String> = countries.into_iter().chain(cities).collect();
        let line = if names.len() > 6 { lang::and_more(&names[..6], names.len() - 6) } else { lang::commas(&names) };
        let (title, stats) = said();
        // The same picture of the same month in every language.
        let (month, numbers) = lang::english(said);
        let seed = std::iter::once(month).chain(numbers.iter().map(|s| format!("{} {}", s.value, s.label))).collect::<Vec<_>>().join(" ");
        let cells: Vec<_> = m.cells.iter().map(|k| footprint::unkey(*k)).collect();
        Some(Recap { id, title, stats, names: (!line.is_empty()).then(|| tr!("New: {places}", in "the countries and cities somebody was in for the first time that month", places = line)), shape: super::recap_art::patch(&cells), quilt: super::recap_art::quilt(&seed), words: RECAP_WORDS })
    }

    /// Explored squares inside a box of zoom-`z` tiles, for a map at about
    /// that zoom: grouped further out, fine ones near.
    pub fn explored_cells(&self, z: u8, x0: u32, y0: u32, x1: u32, y1: u32) -> Cells {
        let z = z.min(FINE);
        let e = &self.state.extras.explored;
        let gather = |cells: &BTreeSet<u64>, at: u8, skip: &dyn Fn(u64) -> bool| {
            let mut got = BTreeSet::new();
            let up = at - z.min(at);
            let (hi, lo) = (|v: u32| ((u64::from(v) + 1) << up) as u32 - 1, |v: u32| v << up);
            let wide = u64::from(hi(x1) - lo(x0)) > cells.len() as u64;
            let mut take = |k: u64| {
                if got.len() < MAX_VIEW && !skip(k) {
                    let (x, y) = footprint::unkey(k);
                    got.insert((x >> up, y >> up));
                }
            };
            if wide {
                let (xs, ys) = (lo(x0)..=hi(x1), lo(y0)..=hi(y1));
                cells.iter().map(|k| (*k, footprint::unkey(*k))).filter(|(_, (x, y))| xs.contains(x) && ys.contains(y)).for_each(|(k, _)| take(k));
            } else {
                for x in lo(x0)..=hi(x1) {
                    cells.range(footprint::key(x, lo(y0))..=footprint::key(x, hi(y1))).for_each(|k| take(*k));
                }
            }
            got
        };
        let fine = gather(&e.fine, FINE, &|_| false);
        if z <= footprint::ZOOM {
            let mut all = gather(&self.state.footprint, footprint::ZOOM, &|_| false);
            all.extend(fine);
            return Cells { z, cells: all.into_iter().take(MAX_VIEW).collect(), coarse: vec![] };
        }
        // Whole squares only where nothing finer is known.
        let shift = FINE - footprint::ZOOM;
        let split = |k: u64| {
            let (x, y) = footprint::unkey(k);
            (x << shift..(x + 1) << shift).any(|fx| e.fine.range(footprint::key(fx, y << shift)..footprint::key(fx, (y + 1) << shift)).next().is_some())
        };
        let down = z - footprint::ZOOM;
        let mut coarse = vec![];
        for x in x0 >> down..=x1 >> down {
            for k in self.state.footprint.range(footprint::key(x, y0 >> down)..=footprint::key(x, y1 >> down)) {
                if coarse.len() < MAX_VIEW && !split(*k) {
                    coarse.push(footprint::unkey(*k));
                }
            }
        }
        Cells { z, cells: fine.into_iter().collect(), coarse }
    }
}

/// "3%", "0.4%", "less than 0.1%".
pub(super) fn percent(n: u32, all: u32) -> String {
    let p = f64::from(n) * 100.0 / f64::from(all.max(1));
    if p < 0.1 {
        tr!("less than {percent}", in "how much of the map somebody has been to: less than 0.1%", percent = words::percent(lang::tenths(1)))
    } else if p < 10.0 {
        words::percent(lang::tenths((p * 10.0).round() as u128))
    } else {
        words::percent(p.round() as u32)
    }
}
