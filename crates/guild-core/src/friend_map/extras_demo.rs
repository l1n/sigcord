//! The demo's past, for what's around the map: months of walks and trips,
//! days with Ada and Grace, and what they're listening to. All made up.
//!
//! Not translated: the demo's own.

use super::listening::Playing;
use super::{footprint, Fix, FriendMap};
use crate::client::Client;
use crate::ids::now_ms;
use crate::Aci;

const DAY: u64 = 86_400_000;

/// Where You went, and how many days ago.
const PAST: &[(u64, &[(f64, f64)])] = &[
    // Round the Marina, the Presidio and over the bridge.
    (3, &[(37.8060, -122.4750), (37.8079, -122.4748), (37.8199, -122.4786), (37.8325, -122.4795), (37.8590, -122.4852)]),
    (6, &[(37.8020, -122.4477), (37.8000, -122.4376), (37.7989, -122.4270), (37.7955, -122.3937), (37.7880, -122.3880)]),
    (9, &[(37.7694, -122.4862), (37.7690, -122.4700), (37.7680, -122.4540), (37.7599, -122.4350), (37.7540, -122.4190)]),
    // Muir Woods and the coast; Yosemite; Santa Cruz.
    (17, &[(37.8590, -122.4852), (37.8800, -122.5200), (37.8950, -122.5800), (37.8980, -122.6400)]),
    (38, &[(37.7456, -119.5936), (37.7400, -119.5700), (37.7340, -119.5600), (37.7270, -119.5500)]),
    (45, &[(36.9640, -122.0180), (36.9520, -122.0260), (36.9510, -122.0600)]),
    // A week in Paris, with a day in Brussels.
    (72, &[(48.8584, 2.2945), (48.8606, 2.3376), (48.8530, 2.3499), (48.8462, 2.3460), (48.8867, 2.3431)]),
    (74, &[(50.8467, 4.3525), (50.8450, 4.3600), (50.8950, 4.3415)]),
    // Tokyo and Kyoto.
    (130, &[(35.6595, 139.7005), (35.6702, 139.7027), (35.6852, 139.7528), (35.7148, 139.7967)]),
    (133, &[(35.0036, 135.7780), (34.9671, 135.7727), (35.0394, 135.7292)]),
];

/// Someone's past: `share` of it, so each has explored a different amount.
fn past(m: &mut FriendMap, now: u64, share: usize) {
    for (ago, path) in PAST.iter().take(share) {
        let mut prev: Option<Fix> = None;
        // Dense enough that fine squares join up.
        for (i, leg) in path.windows(2).enumerate() {
            for s in 0..40u32 {
                let t = f64::from(s) / 40.0;
                let at = now.saturating_sub(ago * DAY) + (i as u64 * 40 + u64::from(s)) * 60_000;
                let (lat, lon) = (leg[0].0 + (leg[1].0 - leg[0].0) * t, leg[0].1 + (leg[1].1 - leg[0].1) * t);
                let f = Fix { lat, lon, acc: 8.0, at, ..Default::default() };
                let new = footprint::add(&mut m.state.footprint, prev.map(|p| (p.lat, p.lon, p.at)), lat, lon, at);
                m.state.extras.explored.on_fix(prev, &f, &new);
                prev = Some(f);
            }
        }
    }
}

fn met(m: &mut FriendMap, who: &Aci, days: &[u64], now: u64) {
    for d in days {
        m.met(who, now.saturating_sub(d * DAY));
    }
}

pub async fn populate(you: &Client, ada: &Client, grace: &Client) {
    let now = now_ms();
    let (a, g) = (ada.me(), grace.me());
    you.map_past(|m| {
        past(m, now, PAST.len());
        met(m, &a, &[24, 16, 9, 5, 1], now);
        met(m, &g, &[20, 11, 2], now);
    });
    ada.map_past(|m| past(m, now, 6));
    grace.map_past(|m| past(m, now, PAST.len()));
    // Ada compares with You already; Grace would like to.
    you.map_compare(&a, true).await;
    ada.map_compare(&you.me(), true).await;
    grace.map_compare(&you.me(), true).await;
    ada.map_listen_with(&you.me(), true).await;
    let song = Playing { app: "com.spotify.music".into(), audio: true, title: "Night Bus to the Lagoon".into(), artist: "The Paper Owls".into() };
    ada.map_past(|m| m.playing_since(&song, now.saturating_sub(60_000)));
    ada.map_playing(Some(song)).await;
}
