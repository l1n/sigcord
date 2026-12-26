//! "On my way": a live trip to a place or a friend, with an arrival time
//! from straight-line distance and recent speed. There's no routing
//! service, so the apps say "as the crow flies".

use super::geo::distance_m;
use crate::ids::Aci;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

/// Within this many metres of the destination, we've arrived.
pub const ARRIVE_M: f64 = 100.0;
/// Speed is measured over this much of the recent track.
pub const SPEED_WINDOW_MS: u64 = 5 * 60_000;
/// Slower than this (m/s) is standing still: no arrival time.
pub const STILL: f64 = 0.3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TripDest {
    Place { name: String, lat: f64, lon: f64 },
    /// `name`: how we name them (other friends on the trip see it).
    Friend {
        aci: Aci,
        #[serde(default)]
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    pub id: u32,
    pub dest: TripDest,
    /// Who sees it (a friend we're going to always does).
    pub to: BTreeSet<Aci>,
    pub started: u64,
    /// When it ended, and whether by arriving.
    #[serde(default)]
    pub ended: Option<(u64, bool)>,
    /// Shown the whole way, whatever our rules keep from those it's for
    /// (gates.rs): asked as we set out.
    #[serde(default)]
    pub open: bool,
}

/// A recent fix of ours: (lat, lon, at, reported speed).
pub type TrackPoint = (f64, f64, u64, Option<f32>);

/// Our speed lately (m/s): the distance covered over the recent track,
/// or what the last fix reported if the track is too short to tell.
pub fn recent_speed(track: &VecDeque<TrackPoint>, now: u64) -> Option<f64> {
    let recent: Vec<&TrackPoint> = track.iter().filter(|p| now.saturating_sub(p.2) <= SPEED_WINDOW_MS).collect();
    if recent.len() >= 2 {
        let span = recent.last().unwrap().2.saturating_sub(recent[0].2);
        if span >= 30_000 {
            let path: f64 = recent.windows(2).map(|w| distance_m((w[0].0, w[0].1), (w[1].0, w[1].1))).sum();
            return Some(path / (span as f64 / 1000.0));
        }
    }
    recent.last().and_then(|p| p.3).map(f64::from)
}

/// Seconds to cover `dist` at `speed`, if we're moving at all.
pub fn eta_s(dist_m: f64, speed: Option<f64>) -> Option<u32> {
    let v = speed.filter(|v| *v >= STILL)?;
    Some((dist_m / v).round().min(7.0 * 86_400.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta_from_recent_speed() {
        let mut track = VecDeque::new();
        // Walking north at about 1.4 m/s for two minutes.
        for i in 0..=12u64 {
            track.push_back((37.77 + i as f64 * 0.000126, -122.45, i * 10_000, None));
        }
        let v = recent_speed(&track, 120_000).unwrap();
        assert!((v - 1.4).abs() < 0.05, "{v}");
        let s = eta_s(1400.0, Some(v)).unwrap();
        assert!((990..=1010).contains(&s), "about 1000 s: {s}");
        assert_eq!(eta_s(1400.0, Some(0.1)), None, "standing still");
        // Old fixes don't count; a lone fresh one uses its own speed.
        assert_eq!(recent_speed(&track, 120_000 + SPEED_WINDOW_MS + 1), None);
        let lone: VecDeque<TrackPoint> = [(1.0, 1.0, 0, Some(12.0))].into();
        assert_eq!(recent_speed(&lone, 1), Some(12.0));
    }
}
