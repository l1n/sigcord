//! Places: ones the person names (home, work, anything), and visits found
//! on this device by staying put. Visits never leave the device.

use super::geo::distance_m;
use crate::tr;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Staying within this many metres...
pub const VISIT_RADIUS_M: f64 = 100.0;
/// ...for this long is a visit.
pub const DWELL_MS: u64 = 10 * 60_000;
/// Visits kept (newest).
pub const MAX_VISITS: usize = 1000;
pub const MAX_PLACES: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Home,
    Work,
    #[default]
    Custom,
}

impl PlaceKind {
    pub fn parse(s: &str) -> Option<PlaceKind> {
        Some(match s {
            "home" => PlaceKind::Home,
            "work" => PlaceKind::Work,
            "custom" => PlaceKind::Custom,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: PlaceKind,
    pub lat: f64,
    pub lon: f64,
    #[serde(default = "default_radius")]
    pub radius_m: u32,
}

/// What stands in a trip's place for a name that isn't told (gates.rs).
/// Not translated: it's sent, and read by friends ([`said`]).
pub(super) const SOMEWHERE: &str = "somewhere";
/// And a protected spot's name until somebody gives it one.
/// Not translated: our other devices get it, and draw it as [`said`].
pub(super) const A_SPOT: &str = "A spot";
/// What a trip to a spot that was only picked on the map goes by.
/// Not translated: it's sent, and read by friends ([`said`]).
pub const PICKED: &str = "a spot on the map";

/// A place's name as it's read here. Ours (for a home, for work, for a
/// spot nobody named, for a place that isn't told) are kept and sent in
/// English, whatever anyone reads (docs/design/languages-lists.md); the rest
/// are people's own.
pub fn said(name: &str) -> Cow<'_, str> {
    match name {
        "Home" => tr!("Home", in "a place on the friend map: where somebody lives").into(),
        "Work" => tr!("Work", in "a place on the friend map: where somebody works").into(),
        SOMEWHERE => tr!("somewhere", in "a friend's trip to a place they don't tell: On the way to somewhere").into(),
        PICKED => tr!("a spot on the map", in "where somebody is going: On the way to a spot on the map").into(),
        A_SPOT => tr!("A spot", in "the name of a protected area nobody named").into(),
        _ => name.into(),
    }
}

fn default_radius() -> u32 {
    VISIT_RADIUS_M as u32
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    pub lat: f64,
    pub lon: f64,
    pub start: u64,
    /// None while we're still there.
    #[serde(default)]
    pub end: Option<u64>,
    /// The named place it was at, if any.
    #[serde(default)]
    pub place: Option<String>,
}

/// The named place a point is in (the nearest, if several).
pub fn place_at<'a>(places: &'a [Place], lat: f64, lon: f64) -> Option<&'a Place> {
    places
        .iter()
        .map(|p| (p, distance_m((p.lat, p.lon), (lat, lon))))
        .filter(|(p, d)| *d <= p.radius_m as f64)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p)
}

/// Where we've been staying, before it counts as a visit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dwell {
    lat: f64,
    lon: f64,
    n: u32,
    start: u64,
    last: u64,
    /// Index of the visit it became, once it did.
    visit: Option<usize>,
}

/// Feed a fix (or, with `fix` None, just the time passing) to visit
/// detection. Returns the index of a visit that just started.
pub fn on_fix(dwell: &mut Option<Dwell>, visits: &mut Vec<Visit>, places: &[Place], fix: Option<(f64, f64, u64)>, now: u64) -> Option<usize> {
    if let Some((lat, lon, at)) = fix {
        match dwell {
            Some(d) if distance_m((d.lat, d.lon), (lat, lon)) <= VISIT_RADIUS_M => {
                // Still here: the centre follows the fixes.
                let n = d.n.min(50) as f64;
                d.lat = (d.lat * n + lat) / (n + 1.0);
                d.lon = (d.lon * n + lon) / (n + 1.0);
                d.n += 1;
                d.last = d.last.max(at);
            }
            _ => {
                if let Some(d) = dwell.take() {
                    if let Some(v) = d.visit.and_then(|i| visits.get_mut(i)) {
                        // With fixes far apart (a phone at rest reports
                        // little), we left somewhere between the two.
                        v.end = Some(if at.saturating_sub(d.last) <= 2 * 3_600_000 { at } else { d.last });
                    }
                }
                *dwell = Some(Dwell { lat, lon, n: 1, start: at, last: at, visit: None });
            }
        }
    }
    let d = dwell.as_mut()?;
    if d.visit.is_some() || now.max(d.last).saturating_sub(d.start) < DWELL_MS {
        return None;
    }
    let place = place_at(places, d.lat, d.lon).map(|p| p.id.clone());
    visits.push(Visit { lat: d.lat, lon: d.lon, start: d.start, end: None, place });
    if visits.len() > MAX_VISITS {
        let extra = visits.len() - MAX_VISITS;
        visits.drain(..extra);
    }
    d.visit = Some(visits.len() - 1);
    d.visit
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;

    #[test]
    fn ours_are_said_in_their_language() {
        for ours in ["Home", "Work", SOMEWHERE, A_SPOT, PICKED] {
            assert_eq!(said(ours), ours);
            assert_ne!(crate::lang::with(crate::lang::MADE_UP, || said(ours).into_owned()), ours);
        }
        assert_eq!(crate::lang::with(crate::lang::MADE_UP, || said("Café").into_owned()), "Café", "theirs are theirs");
    }

    #[test]
    fn staying_ten_minutes_is_a_visit() {
        let home = Place { id: "h".into(), name: "Home".into(), kind: PlaceKind::Home, lat: 37.7700, lon: -122.4500, radius_m: 100 };
        let places = vec![home];
        let (mut dwell, mut visits) = (None, vec![]);
        // Wander within ~30 m for nine minutes: not yet.
        for i in 0..10u64 {
            let wobble = if i % 2 == 0 { 0.0002 } else { -0.0002 };
            assert_eq!(on_fix(&mut dwell, &mut visits, &places, Some((37.7700 + wobble, -122.4500, i * MIN)), i * MIN), None);
        }
        assert!(visits.is_empty());
        // The tenth minute passes with no new fix (a phone at rest).
        assert_eq!(on_fix(&mut dwell, &mut visits, &places, None, 10 * MIN), Some(0));
        assert_eq!(visits[0].place.as_deref(), Some("h"), "matched to the named place");
        assert_eq!(visits[0].end, None);
        assert_eq!(on_fix(&mut dwell, &mut visits, &places, None, 11 * MIN), None, "counted once");
        // Leaving (500 m away) ends it.
        on_fix(&mut dwell, &mut visits, &places, Some((37.7745, -122.4500, 40 * MIN)), 40 * MIN);
        assert_eq!(visits[0].end, Some(40 * MIN));
        // Passing through somewhere for five minutes isn't a visit.
        for i in 0..5u64 {
            on_fix(&mut dwell, &mut visits, &places, Some((37.7745, -122.4500, (41 + i) * MIN)), (41 + i) * MIN);
        }
        on_fix(&mut dwell, &mut visits, &places, Some((37.79, -122.41, 47 * MIN)), 47 * MIN);
        assert_eq!(visits.len(), 1);
        assert!(place_at(&places, 37.80, -122.45).is_none());
    }
}
