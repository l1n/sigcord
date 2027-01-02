//! Rules that lower what a share gives, by place and by closeness (see
//! docs/design/friend-map.md, Protected areas and close friends): people we
//! marked as close, areas where the others get less, and sharing only while
//! we're in the same city.
//!
//! All of it is judged here, on the device that sends, before anything goes
//! out ([`Held`]). A rule only ever lowers what a share says, and whatever
//! isn't known counts against sharing. What friends get under one is what a
//! phone gives anyway: a rough location, or none, as when it's out of reach.

use super::wire::{Payload, WireMode};
use super::{geo, words, Aci, Fix, FriendMap, Out, Person, Share, ShareMode};
use crate::lang::Word;
use crate::{lang, tr, tr_n, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// An area reaches this much further than was asked: fixes are rough.
const MARGIN_M: f64 = 150.0;
/// And its middle is moved by up to this much, once and for good, so that
/// where our exact locations stop, day after day, doesn't circle the spot.
const SPREAD_M: f64 = 600.0;
/// Out of it only once this much further away, so its edge isn't crossed
/// back and forth.
const LEAVE_M: f64 = 150.0;
pub const RADIUS_M: (u32, u32) = (100, 1000);
/// The sizes offered.
pub const SIZES: [u32; 3] = [100, 400, 1000];
pub const MAX_AREAS: usize = 50;
/// The same city: near from this close, until this far, at the least that
/// both locations allow for.
const CITY_IN_M: f64 = 25_000.0;
const CITY_OUT_M: f64 = 30_000.0;
/// Unheard for this long, a friend's location doesn't say which city they're
/// in. Longer than a night: an iPhone that lies still with us closed says
/// nothing.
const CITY_HEARD_MS: u64 = 12 * 3_600_000;
/// Nor does one their phone took this long ago, however often it's said: a
/// phone whose location was switched off repeats its last.
const CITY_TAKEN_MS: u64 = 24 * 3_600_000;
/// Rules our sending device hasn't confirmed are sent again this often.
const AGAIN_MS: u64 = 6 * 3_600_000;

/// What someone gets instead of what we share with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Instead {
    /// At most Approximate.
    Approximate,
    Nothing,
}

impl Instead {
    /// By name; "off" (or anything else) is None.
    pub fn parse(s: &str) -> Option<Instead> {
        match s {
            "approximate" => Some(Instead::Approximate),
            "nothing" => Some(Instead::Nothing),
            _ => None,
        }
    }
    fn id(s: Option<Instead>) -> &'static str {
        match s {
            None => "off",
            Some(Instead::Approximate) => "approximate",
            Some(Instead::Nothing) => "nothing",
        }
    }
}

/// What one person gets while we aren't in the same city.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum City {
    /// As anyone: close friends all of it, the others by the default.
    #[default]
    Usual,
    /// What their share says, wherever we are.
    Off,
    Approximate,
    Nothing,
}

impl City {
    pub fn parse(s: &str) -> Option<City> {
        Some(match s {
            "usual" => City::Usual,
            "off" => City::Off,
            "approximate" => City::Approximate,
            "nothing" => City::Nothing,
            _ => return None,
        })
    }
    fn id(self) -> &'static str {
        match self {
            City::Usual => "usual",
            City::Off => "off",
            City::Approximate => "approximate",
            City::Nothing => "nothing",
        }
    }
    fn strict(self) -> u8 {
        match self {
            City::Off => 0,
            City::Usual => 1,
            City::Approximate => 2,
            City::Nothing => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: u32,
    /// None: it's no longer protected (kept, so our other devices hear of
    /// it, and so the same spot gets the same edge again).
    #[serde(default)]
    pub show: Option<Instead>,
    /// Where its middle is moved to, as parts of [`SPREAD_M`] east and north.
    pub off: (f64, f64),
    /// When it was last changed.
    pub at: u64,
}

impl Area {
    fn middle(&self) -> (f64, f64) {
        let deg = SPREAD_M / 111_195.0;
        let lon = self.lon + self.off.0 * deg / self.lat.to_radians().cos().max(0.01);
        ((self.lat + self.off.1 * deg).clamp(-90.0, 90.0), if lon > 180.0 { lon - 360.0 } else if lon < -180.0 { lon + 360.0 } else { lon })
    }
    fn reach_m(&self) -> f64 {
        f64::from(self.radius_m) + MARGIN_M + SPREAD_M
    }
    fn covers(&self, p: (f64, f64), more_m: f64) -> bool {
        geo::distance_m(self.middle(), p) <= self.reach_m() + more_m
    }
    fn sound(&self) -> bool {
        geo::valid(self.lat, self.lon) && (RADIUS_M.0..=RADIUS_M.1).contains(&self.radius_m) && self.off.0.hypot(self.off.1) <= 1.001
    }
}

/// Every entry has the time it was last changed, and the newest wins one by
/// one: two devices changing different things lose neither.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// Who is close (false: no longer). Never sent to anyone but ourselves.
    #[serde(default, rename = "c", skip_serializing_if = "BTreeMap::is_empty")]
    pub close: BTreeMap<Aci, (bool, u64)>,
    #[serde(default, rename = "a", skip_serializing_if = "BTreeMap::is_empty")]
    pub areas: BTreeMap<String, Area>,
    /// In another city: for everyone who isn't close.
    #[serde(default, rename = "n")]
    pub city: (Option<Instead>, u64),
    #[serde(default, rename = "p", skip_serializing_if = "BTreeMap::is_empty")]
    pub people: BTreeMap<Aci, (City, u64)>,
}

impl Rules {
    pub fn is_close(&self, who: &Aci) -> bool {
        self.close.get(who).is_some_and(|c| c.0)
    }
    pub fn city_of(&self, who: &Aci) -> City {
        self.people.get(who).map_or(City::Usual, |p| p.0)
    }
    /// Nothing was ever set.
    pub fn is_none(&self) -> bool {
        self.stamp() == 0
    }
    fn city_for(&self, who: &Aci) -> Option<Instead> {
        match self.city_of(who) {
            City::Off => None,
            City::Approximate => Some(Instead::Approximate),
            City::Nothing => Some(Instead::Nothing),
            City::Usual if self.is_close(who) => None,
            City::Usual => self.city.0,
        }
    }
    /// The areas that hold for someone.
    fn areas_for<'a>(&'a self, who: &Aci) -> impl Iterator<Item = (&'a String, &'a Area, Instead)> {
        let close = self.is_close(who);
        self.areas.iter().filter(move |_| !close).filter_map(|(id, a)| Some((id, a, a.show?)))
    }
    /// The least they could ever get by these; None: no rule is for them.
    fn least_for(&self, who: &Aci) -> Option<Instead> {
        self.areas_for(who).map(|a| a.2).chain(self.city_for(who)).max()
    }
    pub fn stamp(&self) -> u64 {
        let close = self.close.values().map(|c| c.1);
        close.chain(self.areas.values().map(|a| a.at)).chain(self.people.values().map(|p| p.1)).fold(self.city.1, u64::max)
    }

    /// Take what's newer in `o`; of two as old, the stricter. Whether
    /// anything changed.
    fn take(&mut self, o: &Rules) -> bool {
        let before = self.clone();
        for (k, v) in &o.close {
            if self.close.get(k).is_none_or(|m| (v.1, !v.0) > (m.1, !m.0)) {
                self.close.insert(k.clone(), *v);
            }
        }
        for (k, v) in o.areas.iter().filter(|(_, v)| v.sound()) {
            if self.areas.get(k).is_none_or(|m| (v.at, v.show) > (m.at, m.show)) {
                self.areas.insert(k.clone(), v.clone());
            }
        }
        if (o.city.1, o.city.0) > (self.city.1, self.city.0) {
            self.city = o.city;
        }
        for (k, v) in &o.people {
            if self.people.get(k).is_none_or(|m| (v.1, v.0.strict()) > (m.1, m.0.strict())) {
                self.people.insert(k.clone(), *v);
            }
        }
        *self != before
    }

    /// Something here is newer than in `o`. By its time alone: a number
    /// loses a little on its way through JSON.
    fn newer_than(&self, o: &Rules) -> bool {
        self.close.iter().any(|(k, v)| o.close.get(k).is_none_or(|x| v.1 > x.1))
            || self.areas.iter().any(|(k, v)| o.areas.get(k).is_none_or(|x| v.at > x.at))
            || self.city.1 > o.city.1
            || self.people.iter().any(|(k, v)| o.people.get(k).is_none_or(|x| v.1 > x.1))
    }
}

/// What the rules make of a share now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// Nothing: it goes as chosen.
    No,
    /// At most Approximate; in an area, always as from its middle, so it
    /// says no more than that we're about.
    Rough(Option<(f64, f64)>),
    /// Nothing goes out. What they have stays, and gets old.
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Area,
    FrozenArea,
    Elsewhere,
    /// We can't tell which city they're in.
    Unknown,
}

/// What's kept beside the rules.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Gates {
    #[serde(default)]
    pub rules: Rules,
    /// The areas we're in, and the friends whose city we're in, as last judged.
    #[serde(default)]
    pub within: BTreeSet<String>,
    #[serde(default)]
    pub near: BTreeSet<Aci>,
    /// The last location each friend got from us, and when: under a rule
    /// that's what they still see.
    #[serde(default)]
    pub had: BTreeMap<Aci, (u64, super::wire::Loc)>,
    /// Who has one that a rule made since wouldn't have let them, or that a
    /// Stop which didn't get through left them with: owed a Stop, or one
    /// they may have.
    #[serde(default)]
    pub take_back: BTreeSet<Aci>,
    /// Another of our devices sends our location, and hasn't said it keeps
    /// these rules: it may be too old to.
    #[serde(default)]
    pub unkept: bool,
    /// What we shared, and what we handed to a device too old for rules
    /// instead: should it come back as it was, ours counts.
    #[serde(default)]
    pub lowered: BTreeMap<Aci, (Share, Option<Share>)>,
    #[serde(default)]
    pub told_at: u64,
}

/// A change to one person's rules, with their share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRules {
    #[serde(default)]
    pub close: bool,
    #[serde(default)]
    pub city: City,
}

/// Which spot an area is at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// One there is.
    Area(String),
    /// A saved place's, by its id.
    Place(String),
    New { name: String, lat: f64, lon: f64 },
}

fn random() -> [u8; 24] {
    let mut b = [0; 24];
    // Without randomness an area's middle stays where it is: still protected.
    let _ = getrandom::fill(&mut b);
    b
}

/// Evenly over a disc.
fn offset(b: &[u8]) -> (f64, f64) {
    let part = |b: &[u8]| f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])) / 4_294_967_296.0;
    let (r, turn) = (part(&b[..4]).sqrt(), part(&b[4..8]) * std::f64::consts::TAU);
    (geo::round_to(r * turn.cos(), 4), geo::round_to(r * turn.sin(), 4))
}

impl FriendMap {
    // ----------------------------------------------------------- judging

    /// Where we are against the areas, and friends against us. Done before
    /// anything's sent.
    pub(super) fn judge(&mut self, now: u64) {
        let Some(me) = self.state.me else { return };
        let g = &self.state.gates;
        let acc = f64::from(me.acc).max(0.0);
        let inside = |id: &String, a: &Area| !acc.is_finite() || a.covers((me.lat, me.lon), acc + if g.within.contains(id) { LEAVE_M } else { 0.0 });
        let within: BTreeSet<String> = g.rules.areas.iter().filter(|(id, a)| a.show.is_some() && inside(id, a)).map(|(id, _)| id.clone()).collect();
        let near: BTreeSet<Aci> = if g.rules.is_none() {
            BTreeSet::new()
        } else {
            let limit = |a: &Aci| if g.near.contains(a) { CITY_OUT_M } else { CITY_IN_M };
            self.state.heard.keys().filter(|a| self.city_distance(a, &me, now).is_some_and(|d| d <= limit(a))).cloned().collect()
        };
        if within != self.state.gates.within || near != self.state.gates.near {
            self.state.gates.within = within;
            self.state.gates.near = near;
            self.dirty = true;
        }
    }

    /// How far a friend may be from us at most (m), by what they share;
    /// None: nothing says where they are now.
    fn city_distance(&self, who: &Aci, me: &Fix, now: u64) -> Option<f64> {
        let h = self.state.heard.get(who)?;
        // A frozen spot isn't where they are.
        let l = h.loc.as_ref().filter(|l| !h.ghost && l.m != WireMode::Frozen)?;
        // Mostly by when they said it, not the time in it: a phone that lies
        // still repeats an old one, and is where it says.
        let current = now.saturating_sub(h.said().min(h.received)) <= CITY_HEARD_MS && now.saturating_sub(l.at) <= CITY_TAKEN_MS;
        current.then(|| geo::distance_m((me.lat, me.lon), (l.la, l.lo)) + f64::from(l.ac) + f64::from(me.acc).max(0.0))
    }

    /// Whether a friend is in our city, as last judged. With no rules
    /// nobody is judged, so for the first one, being chosen: as of now.
    fn is_near(&self, who: &Aci, now: u64) -> bool {
        if self.state.gates.rules.is_none() {
            return self.state.me.is_some_and(|me| self.city_distance(who, &me, now).is_some_and(|d| d <= CITY_IN_M));
        }
        self.state.gates.near.contains(who)
    }

    /// What `rules` make of sharing in `mode` with someone, and why.
    pub(super) fn held_by(&self, rules: &Rules, who: &Aci, mode: ShareMode, share: &Share, now: u64) -> (Held, Option<Why>) {
        // For this trip, they said, never mind the rules.
        if mode == ShareMode::Precise && self.state.trip.as_ref().is_some_and(|t| t.open && t.to.contains(who)) {
            return (Held::No, None);
        }
        let area = |inside: &dyn Fn(&String, &Area) -> bool| {
            let mut all: Vec<_> = rules.areas_for(who).filter(|(id, a, _)| inside(id, a)).collect();
            // Of several, the strictest, and always the same one.
            all.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(b.0)));
            all.first().map(|(_, a, show)| if *show == Instead::Nothing { Held::Quiet } else { Held::Rough(Some(a.middle())) })
        };
        match mode {
            // It says nothing of where we are.
            ShareMode::Ghost => (Held::No, None),
            // It doesn't say where we are, but it may be a spot to protect.
            ShareMode::Frozen => match share.frozen.or(self.state.me.map(|m| (m.lat, m.lon))).and_then(|p| area(&|_, a| a.covers(p, 0.0))) {
                Some(h) => (h, Some(Why::FrozenArea)),
                None => (Held::No, None),
            },
            ShareMode::Precise | ShareMode::Approximate => {
                let area = area(&|id, _| self.state.gates.within.contains(id));
                let city = rules.city_for(who).filter(|_| !self.is_near(who, now));
                let why = || if self.state.me.is_some_and(|me| self.city_distance(who, &me, now).is_some()) { Why::Elsewhere } else { Why::Unknown };
                match (area, city) {
                    (Some(Held::Quiet), _) => (Held::Quiet, Some(Why::Area)),
                    (_, Some(Instead::Nothing)) => (Held::Quiet, Some(why())),
                    (Some(h), _) => (h, Some(Why::Area)),
                    (None, Some(Instead::Approximate)) => (Held::Rough(None), Some(why())),
                    (None, None) => (Held::No, None),
                }
            }
        }
    }

    pub(super) fn held_to(&self, who: &Aci, mode: ShareMode, share: &Share, now: u64) -> Held {
        self.held_by(&self.state.gates.rules, who, mode, share, now).0
    }

    /// What someone's share is held to now, if we share with them from here.
    pub(super) fn held_now(&self, who: &Aci, now: u64) -> Option<Held> {
        let share = self.state.shares.get(who).cloned().unwrap_or_default();
        Some(self.held_to(who, self.mode_for(who, now)?, &share, now))
    }

    /// What goes to someone now, the rules applied (None: nothing).
    pub(super) fn given_mode(&self, who: &Aci, now: u64) -> Option<ShareMode> {
        let mode = self.mode_for(who, now)?;
        match self.held_now(who, now)? {
            Held::No => Some(mode),
            Held::Quiet => None,
            Held::Rough(_) if mode == ShareMode::Frozen => Some(mode),
            Held::Rough(_) => Some(ShareMode::Approximate),
        }
    }

    /// A rule keeps everything from them now, and nothing may show it.
    pub(super) fn quiet_to(&self, who: &Aci, now: u64) -> bool {
        self.held_now(who, now) == Some(Held::Quiet)
    }

    /// Whether a spot is one we keep from someone.
    pub(super) fn keeps_from(&self, rules: &Rules, who: &Aci, p: (f64, f64)) -> bool {
        rules.areas_for(who).any(|(_, a, _)| a.covers(p, 0.0))
    }

    /// They still have an exact spot that's kept from them now.
    pub fn has_kept(&self, rules: &Rules, who: &Aci) -> bool {
        let exact = |l: &super::wire::Loc| l.m == WireMode::Precise || (l.m == WireMode::Frozen && l.ac == 0);
        self.state.gates.had.get(who).is_some_and(|(_, l)| exact(l) && self.keeps_from(rules, who, (l.la, l.lo)))
    }

    /// What they have from us that a rule, or a lesser share, no longer lets
    /// them: with nothing going out, only a Stop takes it back.
    pub(super) fn take_back(&mut self, now: u64, out: &mut Vec<Out>) {
        // Nothing will replace it: a rule sees to that, or we don't know where
        // we are.
        let silent = |m: &FriendMap, a: &Aci| m.quiet_to(a, now) || (m.state.me.is_none() && matches!(m.mode_for(a, now), Some(ShareMode::Precise | ShareMode::Approximate)));
        let told: Vec<Aci> = self.state.told.iter().filter(|a| silent(self, a)).cloned().collect();
        for a in told {
            let exact = self.state.gates.had.get(&a).is_some_and(|(_, l)| l.m == WireMode::Precise);
            if self.has_kept(&self.state.gates.rules, &a) || (exact && self.quiet_to(&a, now) && self.mode_for(&a, now) != Some(ShareMode::Precise)) {
                self.state.gates.take_back.insert(a);
            }
        }
        let owed = std::mem::take(&mut self.state.gates.take_back);
        for a in owed.clone() {
            if !silent(self, &a) {
                // Whatever goes out next takes its place, or the Stop for
                // sharing nothing: owed still if that doesn't get through.
                if self.state.told.contains(&a) {
                    self.state.gates.take_back.insert(a);
                }
                continue;
            }
            if self.failing.get(&a).is_some_and(|x| x.stop && now < x.next) {
                self.state.gates.take_back.insert(a);
                continue;
            }
            self.say_stop(a, now, out);
        }
        self.dirty |= owed != self.state.gates.take_back;
    }

    // ---------------------------------------------------------- changing

    pub(super) fn helds(&self, now: u64) -> BTreeMap<Aci, Held> {
        let trip = self.state.trip.iter().flat_map(|t| t.to.iter());
        self.state.shares.keys().chain(trip).filter_map(|a| Some((a.clone(), self.held_now(a, now)?))).collect()
    }

    /// The rules changed: whoever they hold differently hears it now, not on
    /// their next turn.
    pub(super) fn held_anew(&mut self, before: &BTreeMap<Aci, Held>, now: u64) {
        self.judge(now);
        for (a, h) in self.helds(now) {
            // What they have may be at a spot that's protected now, though we've
            // moved on.
            if !self.has_kept(&self.state.gates.rules, &a) && before.get(&a).is_none_or(|b| *b == h) {
                continue;
            }
            if h != Held::Quiet {
                self.sent.remove(&a);
            } else if self.state.told.contains(&a) {
                self.state.gates.take_back.insert(a);
            }
        }
    }

    /// Change the rules; our other devices hear of it. Whether anything
    /// changed. The caller runs what's due.
    pub(super) fn edit_rules(&mut self, now: u64, out: &mut Vec<Out>, f: impl FnOnce(&mut Rules, u64)) -> bool {
        let r = &mut self.state.gates.rules;
        // A clock set back mustn't lose to what was said before.
        let at = now.max(r.stamp() + 1);
        let was = r.clone();
        f(r, at);
        if *r == was {
            return false;
        }
        self.tell_rules(now, out);
        self.changed(out);
        true
    }

    fn tell_rules(&mut self, now: u64, out: &mut Vec<Out>) {
        self.state.gates.unkept = !self.is_source();
        self.state.gates.told_at = now;
        out.push(Out::Own(Payload::Rules { r: self.state.gates.rules.clone() }));
    }

    fn change_rules(&mut self, now: u64, f: impl FnOnce(&mut Rules, u64)) -> Vec<Out> {
        let mut out = vec![];
        let before = self.helds(now);
        if self.edit_rules(now, &mut out, f) {
            self.held_anew(&before, now);
            self.run(now, &mut out);
        }
        out
    }

    pub fn set_close(&mut self, who: &Aci, on: bool, now: u64) -> Vec<Out> {
        self.change_rules(now, |r, at| set_close(r, who, on, at))
    }

    /// What people who aren't close get while we aren't in the same city.
    pub fn set_city(&mut self, show: Option<Instead>, now: u64) -> Vec<Out> {
        self.change_rules(now, |r, at| {
            if r.city.0 != show {
                r.city = (show, at);
            }
        })
    }

    /// Protect a spot, change how, or stop (`show` None).
    pub fn set_area(&mut self, spot: &Spot, radius_m: Option<u32>, show: Option<Instead>, now: u64) -> Result<Vec<Out>, String> {
        let rules = &self.state.gates.rules;
        let (id, name, lat, lon) = match spot {
            Spot::Area(id) => {
                let a = rules.areas.get(id).ok_or(tr!("That area is gone.", in "a protected one"))?;
                (Some(id.clone()), a.name.clone(), a.lat, a.lon)
            }
            Spot::Place(p) => {
                let p = self.state.places.iter().find(|x| &x.id == p).ok_or(tr!("That place is gone.", in "one somebody saved on the map"))?;
                (area_at(rules, p.lat, p.lon), p.name.clone(), p.lat, p.lon)
            }
            Spot::New { name, lat, lon } => {
                if !geo::valid(*lat, *lon) {
                    return Err(tr!("That isn't a place on Earth.").into());
                }
                let name = super::wire::clip(name.trim());
                (area_at(rules, *lat, *lon), if name.is_empty() { super::places::A_SPOT.into() } else { name }, *lat, *lon)
            }
        };
        let was = id.as_ref().and_then(|id| rules.areas.get(id));
        if show.is_some() && was.is_none_or(|a| a.show.is_none()) && rules.areas.values().filter(|a| a.show.is_some()).count() >= MAX_AREAS {
            return Err(tr_n!(n = MAX_AREAS, "You have {n} protected areas: take one away first."));
        }
        if was.is_none() && show.is_none() {
            return Ok(vec![]);
        }
        let b = random();
        let off = was.map_or_else(|| offset(&b), |a| a.off);
        let radius_m = radius_m.or(was.map(|a| a.radius_m)).unwrap_or(SIZES[0]).clamp(RADIUS_M.0, RADIUS_M.1);
        let id = id.unwrap_or_else(|| b[8..].iter().map(|x| format!("{x:02x}")).collect());
        Ok(self.change_rules(now, |r, at| {
            let a = Area { name, lat, lon, radius_m, show, off, at };
            if r.areas.get(&id).is_none_or(|w| Area { at, ..w.clone() } != a) {
                r.areas.insert(id, a);
            }
        }))
    }

    /// Home moved, and it was protected: the new one is too. The old one
    /// stays so until it's taken away.
    pub(super) fn area_follows(&mut self, old: &[super::places::Place], id: &str, now: u64) -> Vec<Out> {
        let r = &self.state.gates.rules;
        let was = old.iter().filter_map(|p| r.areas.get(&area_at(r, p.lat, p.lon)?)).find(|a| a.show.is_some());
        let Some((radius, show)) = was.map(|a| (a.radius_m, a.show)) else { return vec![] };
        self.set_area(&Spot::Place(id.into()), Some(radius), show, now).unwrap_or_default()
    }

    // ------------------------------------------------ our other devices

    /// Another of our devices changed the rules, or answers with its own.
    pub(super) fn receive_rules(&mut self, r: &Rules, now: u64, out: &mut Vec<Out>) {
        let before = self.helds(now);
        if self.state.gates.rules.take(r) {
            self.held_anew(&before, now);
            self.changed(out);
            self.run(now, out);
        }
        if self.state.gates.rules.newer_than(r) {
            self.tell_rules(now, out);
        }
        if self.is_source() && !self.state.gates.rules.is_none() {
            out.push(Out::Own(Payload::Kept { at: self.state.gates.rules.stamp() }));
        }
    }

    /// The device that sends our location keeps the rules as of `at`.
    pub(super) fn receive_kept(&mut self, at: u64, out: &mut Vec<Out>) {
        if self.state.gates.unkept && at >= self.state.gates.rules.stamp() {
            self.state.gates.unkept = false;
            self.changed(out);
        }
    }

    /// Someone claims our location: they learn the rules, if they can.
    pub(super) fn rules_for_claim(&mut self, now: u64, out: &mut Vec<Out>) {
        if !self.state.gates.rules.is_none() {
            self.tell_rules(now, out);
        }
    }

    /// The sending device may have been updated since it dropped our rules.
    pub(super) fn rules_due(&mut self, now: u64, out: &mut Vec<Out>) {
        if self.state.gates.unkept && !self.is_source() && now.abs_diff(self.state.gates.told_at) >= AGAIN_MS {
            self.tell_rules(now, out);
            self.dirty = true;
        }
    }

    /// For a device too old to keep the rules: each share as low as they
    /// could ever make it, so that nothing it sends breaks one.
    pub(super) fn lower_for_old(&mut self, trip: Option<super::trip::Trip>) -> (BTreeMap<Aci, Share>, Option<super::trip::Trip>) {
        let rules = self.state.gates.rules.clone();
        let mut lowered = BTreeMap::new();
        let mut shares = BTreeMap::new();
        for (a, s) in &self.state.shares {
            let low = match (s.mode, rules.least_for(a)) {
                (_, None) | (None | Some(ShareMode::Ghost), _) => Some(s.clone()),
                (Some(ShareMode::Frozen), _) if !s.frozen.is_some_and(|p| self.keeps_from(&rules, a, p)) => Some(s.clone()),
                (Some(ShareMode::Frozen), _) | (_, Some(Instead::Nothing)) => None,
                (_, Some(Instead::Approximate)) => Some(Share { mode: Some(ShareMode::Approximate), place_names: false, ..s.clone() }),
            };
            if low.as_ref() != Some(s) {
                lowered.insert(a.clone(), (s.clone(), low.clone()));
            }
            shares.extend(low.map(|l| (a.clone(), l)));
        }
        self.state.gates.lowered = lowered;
        let trip = trip.and_then(|mut t| {
            if !t.open {
                t.to.retain(|a| rules.least_for(a).is_none());
            }
            (!t.to.is_empty()).then_some(t)
        });
        (shares, trip)
    }

    /// Shares come back from a device we lowered them for: those it left
    /// alone are as they were before.
    pub(super) fn raise_again(&mut self, shares: &mut BTreeMap<Aci, Share>, now: u64) {
        for (a, (was, low)) in std::mem::take(&mut self.state.gates.lowered) {
            let same = match (shares.get(&a), &low) {
                (None, None) => true,
                (Some(x), Some(l)) => (x.mode, x.until) == (l.mode, l.until) && super::still::same_spot(x.frozen, l.frozen),
                _ => false,
            };
            if same && was.until.is_none_or(|u| now < u) {
                shares.insert(a, was);
            }
        }
    }

    // ------------------------------------------------------------ asking

    /// Before setting out: someone going to see the trip would see less of it
    /// by our rules. Whose, and what to choose between; None: nothing to ask.
    pub fn trip_ask(&self, dest: &super::trip::TripDest, to: &BTreeSet<Aci>, now: u64, name: &dyn Fn(&Aci) -> String) -> Option<TripAsk> {
        let rules = &self.state.gates.rules;
        let mut to = to.clone();
        let spot = match dest {
            super::trip::TripDest::Place { lat, lon, .. } => Some((*lat, *lon)),
            super::trip::TripDest::Friend { aci, .. } => {
                to.insert(aci.clone());
                None
            }
        };
        let there: Vec<&Aci> = to.iter().filter(|a| spot.is_some_and(|p| self.keeps_from(rules, a, p))).collect();
        let here: Vec<(&Aci, Why)> = to.iter().filter_map(|a| Some((a, self.held_by(rules, a, ShareMode::Precise, &Share::default(), now).1?))).collect();
        let whom: BTreeSet<&Aci> = there.iter().copied().chain(here.iter().map(|h| h.0)).collect();
        if whom.is_empty() {
            return None;
        }
        let names = crate::lang::list(&whom.iter().map(|a| name(a)).collect::<Vec<_>>());
        let why = match here.iter().map(|h| h.1).find(|w| *w == Why::Area).or(here.first().map(|h| h.1)) {
            Some(Why::Area | Why::FrozenArea) => tr!("You're in a protected area.", in "before: Ada would see less of this trip than usual"),
            Some(Why::Elsewhere) => tr!("You're not in the same city.", in "before: Ada would see less of this trip than usual"),
            Some(Why::Unknown) => tr!("sigcord can't tell if you're in the same city.", in "before: Ada would see less of this trip than usual"),
            None => tr!("You're going to a protected area.", in "before: Ada would see less of this trip than usual"),
        };
        Some(TripAsk {
            title: tr!("Show {names} the whole way?", in "where you are, on your way there"),
            text: lang::sentences([why, &tr!("{names} would see less of this trip than usual, or none of it, while your rules apply. Showing the whole way includes where you start and arrive.")]),
            keep: tr!("Keep to my rules", in "a button: friends see less of this trip"),
            open: tr!("Show the whole way", in "a button: friends see all of this trip"),
            cancel: tr!("Cancel", in "a button: don't set out"),
        })
    }

    /// Whether a spot may be shown to all of `to`; why not, if not.
    pub(super) fn may_show_spot(&self, p: (f64, f64), to: &BTreeSet<Aci>) -> Result<(), String> {
        if to.iter().any(|a| self.keeps_from(&self.state.gates.rules, a, p)) {
            return Err(tr!("That spot is in one of your protected areas: choose another, or only close friends.").into());
        }
        Ok(())
    }

    // ------------------------------------------------------------- views

    /// What a rule makes of someone's share now, said to us; None: nothing.
    pub(super) fn rule_line(&self, rules: &Rules, who: &Aci, mode: ShareMode, share: &Share, now: u64) -> Option<String> {
        let (held, why) = self.held_by(rules, who, mode, share, now);
        let what = match held {
            Held::No => return None,
            // They'd get that by the share itself.
            Held::Rough(_) if mode == ShareMode::Approximate => return None,
            Held::Rough(_) => tr!("Only roughly for now", in "what a friend sees of where you are, before why"),
            Held::Quiet => tr!("Nothing new for now", in "what a friend sees of where you are, before why"),
        };
        let why = match why? {
            Why::Area => tr!("you're in a protected area", in "after: Only roughly for now"),
            Why::FrozenArea => tr!("the spot is in a protected area", in "after: Only roughly for now"),
            Why::Elsewhere => tr!("you're not in the same city", in "after: Only roughly for now"),
            Why::Unknown => tr!("no telling if you're in the same city", in "after: Only roughly for now"),
        };
        Some(lang::because(what, why))
    }

    /// The rules, with those chosen for someone in their editor.
    pub(super) fn rules_with(&self, who: &Aci, chosen: Option<PersonRules>) -> Rules {
        let mut rules = self.state.gates.rules.clone();
        if let Some(c) = chosen {
            let at = rules.stamp() + 1;
            set_person(&mut rules, who, c, at);
        }
        rules
    }

    /// The rules in someone's share editor, with these chosen there.
    pub fn person_rules(&self, who: &Aci, share: &Share, chosen: Option<PersonRules>, now: u64) -> PersonRulesView {
        let rules = self.rules_with(who, chosen);
        let (close, city) = (rules.is_close(who), rules.city_of(who));
        let mode = share.mode.filter(|_| share.until.is_none_or(|u| now < u));
        let usual = if close { None } else { rules.city.0 };
        let as_usual = match usual {
            None => tr!("Usual: as shared", in "what this friend sees of you in another city: what everyone does by your rules"),
            Some(Instead::Approximate) => tr!("Usual: roughly", in "what this friend sees of you in another city: what everyone does by your rules"),
            Some(Instead::Nothing) => tr!("Usual: nothing", in "what this friend sees of you in another city: what everyone does by your rules"),
        };
        let choice = |c: City, label: &str| Choice { id: c.id(), label: label.into(), chosen: c == city };
        PersonRulesView {
            shown: mode.is_some_and(|m| m != ShareMode::Ghost),
            close: Switch { label: tr!("Close friend", in "a switch: whether this friend is one"), note: CLOSE_NOTE.text(), on: close },
            city: Choices {
                label: tr!("In another city", in "over what somebody sees of you while you're in different cities"),
                note: CITY_NOTE.text(),
                choices: vec![choice(City::Usual, as_usual), choice(City::Off, words::instead(None)), choice(City::Approximate, words::instead(Some(Instead::Approximate))), choice(City::Nothing, words::instead(Some(Instead::Nothing)))],
            },
            city_shown: matches!(mode, Some(ShareMode::Precise | ShareMode::Approximate)),
            now: mode.and_then(|m| self.rule_line(&rules, who, m, share, now)),
        }
    }

    pub(super) fn gates_view(&self, name: &dyn Fn(&Aci) -> String) -> GatesView {
        let r = &self.state.gates.rules;
        let mut close: Vec<Person> = r.close.iter().filter(|(_, c)| c.0).map(|(a, _)| Person { aci: a.clone(), name: name(a) }).collect();
        close.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.aci.cmp(&b.aci)));
        let row = |id: Option<&String>, place: Option<String>, kind, name: &str, lat, lon| {
            let a = id.and_then(|id| r.areas.get(id));
            let show = a.and_then(|a| a.show);
            let radius = a.map_or(SIZES[0], |a| a.radius_m);
            AreaView {
                id: id.cloned(),
                place,
                name: super::places::said(name).into_owned(),
                kind,
                lat,
                lon,
                radius_m: radius,
                show: Instead::id(show),
                choices: instead_choices(show),
                sizes: if show.is_some() { SIZES.iter().map(|s| Size { radius_m: *s, label: words::distance(f64::from(*s)), chosen: *s == radius }).collect() } else { vec![] },
            }
        };
        let mut areas = vec![];
        let mut listed = BTreeSet::new();
        for p in &self.state.places {
            let id = area_at(r, p.lat, p.lon);
            areas.push(row(id.as_ref(), Some(p.id.clone()), p.kind, &p.name, p.lat, p.lon));
            listed.extend(id);
        }
        for (id, a) in r.areas.iter().filter(|(id, a)| a.show.is_some() && !listed.contains(*id)) {
            areas.push(row(Some(id), None, Default::default(), &a.name, a.lat, a.lon));
        }
        GatesView {
            title: tr!("Protected areas and close friends"),
            intro: tr!("Nothing here is told to anyone. A rule only ever shows people less than you share with them."),
            close_title: tr!("Close friends", in "a heading over who they are"),
            close_note: tr!("They see what you share with them, wherever you are."),
            close_add: tr!("Choose close friends…"),
            close_nobody: tr!("Nobody yet: every area and rule here is for everyone.", in "where your close friends would stand"),
            close,
            areas_title: tr!("Protected areas", in "a heading: where friends see less of you than you share"),
            areas_note: tr!("While you're there, everyone else sees this instead. Each reaches up to about 1.5 km further than its size, moved to one side, so where it begins doesn't point at the place.", in "over your places and what friends who aren't close see while you're at each"),
            areas_empty: tr!("Save a place first: home, work, or any spot on the map."),
            areas,
            size_label: tr!("Size", in "how far a protected area reaches"),
            city: Choices { label: tr!("In another city", in "over what somebody sees of you while you're in different cities"), note: CITY_NOTE.text(), choices: instead_choices(r.city.0) },
            city_for: tr!("For everyone who isn't a close friend"),
            note: (!self.is_source() && self.state.gates.unkept && !r.is_none()).then(|| tr!("Another of your devices sends your location, and hasn't confirmed these rules. It may be asleep, or its sigcord too old to keep them: until it's updated, it may share as before.")),
        }
    }
}

fn set_close(r: &mut Rules, who: &Aci, on: bool, at: u64) {
    if r.is_close(who) != on {
        r.close.insert(who.clone(), (on, at));
    }
}

fn set_person_city(r: &mut Rules, who: &Aci, city: City, at: u64) {
    if r.city_of(who) != city {
        r.people.insert(who.clone(), (city, at));
    }
}

/// Set both at once, in one stamp.
pub(super) fn set_person(r: &mut Rules, who: &Aci, p: PersonRules, at: u64) {
    set_close(r, who, p.close, at);
    set_person_city(r, who, p.city, at);
}

/// The area at a spot, protected now or once.
fn area_at(r: &Rules, lat: f64, lon: f64) -> Option<String> {
    let near = |a: &Area| geo::distance_m((a.lat, a.lon), (lat, lon));
    r.areas.iter().filter(|(_, a)| near(a) <= 50.0).min_by(|a, b| near(a.1).total_cmp(&near(b.1))).map(|(id, _)| id.clone())
}

fn instead_choices(chosen: Option<Instead>) -> Vec<Choice> {
    [None, Some(Instead::Approximate), Some(Instead::Nothing)].into_iter().map(|i| Choice { id: Instead::id(i), label: words::instead(i).into(), chosen: i == chosen }).collect()
}

const CLOSE_NOTE: Word = word!("Your rules for places and cities don't apply to them. They aren't told.", in "under the switch that makes a friend a close one");
const CITY_NOTE: Word = word!("The same city means within about 30 km, by the location they share with you. If they share none, or their phone hasn't said where they are for 12 hours, you count as apart.");

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub id: &'static str,
    pub label: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choices {
    pub label: &'static str,
    pub note: &'static str,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Switch {
    pub label: &'static str,
    pub note: &'static str,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PersonRulesView {
    /// Whether there's anything to choose in this mode at all.
    pub shown: bool,
    pub close: Switch,
    pub city: Choices,
    pub city_shown: bool,
    /// What they'd get now, if a rule holds it.
    pub now: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Size {
    pub radius_m: u32,
    pub label: String,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AreaView {
    /// None: a saved place that never was one.
    pub id: Option<String>,
    pub place: Option<String>,
    pub name: String,
    pub kind: super::places::PlaceKind,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: u32,
    /// "off", "approximate" or "nothing".
    pub show: &'static str,
    pub choices: Vec<Choice>,
    /// Empty while it isn't protected.
    pub sizes: Vec<Size>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GatesView {
    pub title: &'static str,
    pub intro: &'static str,
    pub close_title: &'static str,
    pub close_note: &'static str,
    pub close_add: &'static str,
    pub close_nobody: &'static str,
    pub close: Vec<Person>,
    pub areas_title: &'static str,
    pub areas_note: &'static str,
    pub areas_empty: &'static str,
    /// Our saved places, then protected spots that aren't one.
    pub areas: Vec<AreaView>,
    pub size_label: &'static str,
    pub city: Choices,
    pub city_for: &'static str,
    pub note: Option<&'static str>,
}

/// Before a trip some would see less of ([`FriendMap::trip_ask`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TripAsk {
    pub title: String,
    pub text: String,
    pub keep: &'static str,
    pub open: &'static str,
    pub cancel: &'static str,
}

#[cfg(test)]
#[path = "gates_tests.rs"]
mod tests;
