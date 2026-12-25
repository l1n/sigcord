//! Closest friends: who we meet, write and call most, worked out here from
//! what the app already knows. It puts them first in lists and the widget,
//! for us alone: it's sent to nobody, and nobody is told where they come.

use super::{Aci, FriendMap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const DAY_MS: u64 = 86_400_000;
/// How far back counts, and how long until a day counts half.
pub const DAYS: u64 = 90;
const HALF_LIFE: f64 = 30.0;
/// Closest means at least about three fresh days of writing...
const CLOSE: f64 = 3.0;
/// ...and there are only so many.
pub const MOST: usize = 5;

/// The days (since 1970) we had to do with someone, however much on each:
/// a hundred messages in a night aren't a hundred nights.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Days {
    pub they_wrote: BTreeSet<u64>,
    pub we_wrote: BTreeSet<u64>,
    pub called: BTreeSet<u64>,
}

pub fn day(ms: u64) -> u64 {
    ms / DAY_MS
}

/// Kept on disk; never sent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Closeness {
    /// Days we were together ([`super::MapEvent::Bump`]).
    #[serde(default)]
    pub met: BTreeMap<Aci, BTreeSet<u64>>,
    /// The person turned it off: lists go by name.
    #[serde(default)]
    pub off: bool,
}

/// Not kept: worked out again now and then.
#[derive(Default)]
pub struct Memory {
    pub scores: HashMap<Aci, f64>,
    pub at: Option<u64>,
}

pub fn score(days: &Days, met: &BTreeSet<u64>, times_met: u32, today: u64) -> f64 {
    let sum = |on: &mut dyn Iterator<Item = &u64>, each: f64| -> f64 { on.filter(|d| today.saturating_sub(**d) <= DAYS).map(|d| each * 0.5f64.powf(today.saturating_sub(*d) as f64 / HALF_LIFE)).sum() };
    let both = sum(&mut days.they_wrote.intersection(&days.we_wrote), 1.0);
    let either = sum(&mut days.they_wrote.symmetric_difference(&days.we_wrote), 0.25);
    // Meetings from before we kept their days count a little.
    let before = f64::from(times_met).min(10.0) * 0.2;
    sum(&mut met.iter(), 4.0) + sum(&mut days.called.iter(), 2.0) + both + either + before
}

impl FriendMap {
    pub(crate) fn met(&mut self, who: &Aci, now: u64) {
        let d = self.state.extras.closeness.met.entry(who.clone()).or_default();
        d.insert(day(now));
        d.retain(|x| day(now).saturating_sub(*x) <= DAYS);
        self.extras.closeness.at = None;
        self.dirty = true;
    }

    /// Whether [`Self::set_days`] is wanted (every ten minutes will do).
    pub(crate) fn closest_due(&self, now: u64) -> bool {
        self.extras.closeness.at.is_none_or(|t| now.abs_diff(t) >= 10 * 60_000)
    }

    pub(crate) fn set_days(&mut self, days: &HashMap<Aci, Days>, now: u64) {
        let none = Default::default();
        let c = &self.state.extras.closeness;
        self.extras.closeness.scores = days
            .iter()
            .map(|(a, d)| (a.clone(), score(d, c.met.get(a).unwrap_or(&none), self.state.bumps.get(a).copied().unwrap_or(0), day(now))))
            .collect();
        self.extras.closeness.at = Some(now);
    }

    /// Our closest, closest first.
    pub fn closest(&self) -> Vec<Aci> {
        if self.state.extras.closeness.off {
            return vec![];
        }
        let mut all: Vec<(&Aci, f64)> = self.extras.closeness.scores.iter().map(|(a, s)| (a, *s)).filter(|(_, s)| *s >= CLOSE).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter().take(MOST).map(|(a, _)| a.clone()).collect()
    }

    /// A list's order: the closest first, the rest as they were.
    pub fn by_closeness<T>(&self, list: &mut [T], who: impl Fn(&T) -> &Aci) {
        let order = self.closest();
        list.sort_by_key(|x| order.iter().position(|a| a == who(x)).unwrap_or(usize::MAX));
    }

    pub fn set_closest(&mut self, on: bool) {
        self.state.extras.closeness.off = !on;
        self.dirty = true;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClosestView {
    pub title: &'static str,
    pub intro: &'static str,
    pub on: bool,
    pub switch: &'static str,
    pub empty: &'static str,
    pub friends: Vec<super::Person>,
}

impl FriendMap {
    pub fn closest_view(&self, name: &dyn Fn(&Aci) -> String) -> ClosestView {
        ClosestView {
            title: "Closest friends",
            intro: "Worked out on this device from how often you meet on the map, write to each other and call. Only you see it, and nobody is told.",
            on: !self.state.extras.closeness.off,
            switch: "Put closest friends first",
            empty: "Nobody yet. It takes a few days of meeting, writing or calling.",
            friends: self.closest().into_iter().map(|a| super::Person { name: name(&a), aci: a }).collect(),
        }
    }
}
