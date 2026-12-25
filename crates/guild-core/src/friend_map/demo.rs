//! The demo's friend map: Ada and Grace share made-up locations with You
//! around San Francisco's Marina and Presidio (the area the map crate's
//! test tiles cover). Nothing here ever reads a real location.

use super::places::PlaceKind;
use super::stickers::{Art, At};
use super::trip::TripDest;
use super::{Fix, Share, ShareMode, Timings};
use crate::client::Client;
use crate::ids::now_ms;
use std::time::Duration;

/// Where You are: by the Palace of Fine Arts' lagoon.
pub const YOU: (f64, f64) = (37.80195, -122.44770);

/// Ada's walk: a loop round the lagoon, past You.
pub const ADA_PATH: &[(f64, f64)] = &[
    (37.80210, -122.44790),
    (37.80300, -122.44960),
    (37.80420, -122.44900),
    (37.80450, -122.44680),
    (37.80330, -122.44520),
    (37.80180, -122.44600),
];

/// Grace's way over from Pacific Heights.
pub const GRACE_PATH: &[(f64, f64)] = &[(37.79310, -122.43620), (37.79560, -122.43900), (37.79820, -122.44250), (37.80050, -122.44560)];

/// Where You went earlier (the footprint and a visit come from it).
const YOUR_DAY: &[(f64, f64)] = &[
    (37.79080, -122.46300),
    (37.79300, -122.45800),
    (37.79600, -122.45400),
    (37.79900, -122.45100),
    (37.80100, -122.44900),
    (37.80195, -122.44770),
];

/// A point `t` of the way round a path (0..1), along straight legs.
pub fn along(path: &[(f64, f64)], t: f64, closed: bool) -> (f64, f64) {
    let legs = if closed { path.len() } else { path.len() - 1 };
    let t = if closed { t.rem_euclid(1.0) } else { t.clamp(0.0, 1.0) };
    let x = t * legs as f64;
    let i = (x.floor() as usize).min(legs - 1);
    let f = x - i as f64;
    let (a, b) = (path[i], path[(i + 1) % path.len()]);
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

fn fix(p: (f64, f64), at: u64, speed: Option<f32>, battery: u8, charging: bool) -> Fix {
    Fix { lat: p.0, lon: p.1, acc: 6.0, at, speed, heading: None, battery: Some(battery), charging }
}

/// Weather the demo's (mock) web answers with.
pub const WEATHER_JSON: &str = r#"{"current":{"temperature_2m":13.4,"weather_code":3}}"#;

/// Set the demo's map up. With `live`, Ada walks and Grace keeps coming.
pub async fn populate(you: &Client, ada: &Client, grace: &Client, network: &crate::mock::MockNetwork, live: bool) {
    network.set_http("https://api.open-meteo.com/", WEATHER_JSON.as_bytes().to_vec());
    // The bots renew often, so You turning the map off and on again sees
    // them back within seconds; "together" takes seconds, not minutes.
    let quick = Timings { heartbeat_ms: 10_000, ..Timings::default() };
    ada.map_set_timings(quick);
    grace.map_set_timings(quick);
    you.map_set_timings(Timings { bump_ms: 2_000, ..Timings::default() });
    let now = now_ms();

    you.map_enable(true).await;
    // Your day so far, made up: a stroll from the Presidio, with a
    // half-hour stop at the start (a visit).
    let start = now - 90 * 60_000;
    you.map_fix(fix(YOUR_DAY[0], start, None, 64, false)).await;
    you.map_fix(fix(YOUR_DAY[0], start + 30 * 60_000, None, 62, false)).await;
    for (i, p) in YOUR_DAY.iter().enumerate().skip(1) {
        you.map_fix(fix(*p, start + 30 * 60_000 + i as u64 * 4 * 60_000, Some(1.3), 60 - i as u8, false)).await;
    }
    let _ = you.map_add_place("Studio", PlaceKind::Work, YOU.0, YOU.1);
    let _ = you.map_add_place("Mountain Lake", PlaceKind::Custom, YOUR_DAY[0].0, YOUR_DAY[0].1);
    you.map_fix(fix(YOU, now, None, 58, false)).await;
    let _ = you.map_share(&ada.me(), Share { mode: Some(ShareMode::Precise), place_names: true, ..Default::default() }).await;
    let _ = you.map_share(&grace.me(), Share { mode: Some(ShareMode::Approximate), until: Some(now + 3_600_000), ..Default::default() }).await;

    ada.map_enable(true).await;
    ada.map_fix(fix(along(ADA_PATH, 0.0, true), now, Some(1.2), 81, false)).await;
    let _ = ada.map_share(&you.me(), Share { mode: Some(ShareMode::Precise), weather: true, place_names: true, ..Default::default() }).await;
    let _ = ada.map_share(&grace.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await;

    grace.map_enable(true).await;
    grace.map_fix(fix(GRACE_PATH[0], now - 40_000, Some(1.5), 23, true)).await;
    grace.map_fix(fix(along(GRACE_PATH, 0.05, false), now, Some(1.5), 23, true)).await;
    let _ = grace.map_share(&you.me(), Share { mode: Some(ShareMode::Approximate), ..Default::default() }).await;
    let _ = grace.map_start_trip(palace(), [you.me()].into()).await;

    // Stickers: Ada's by Your pin, Grace's near the shore, and one of Yours
    // for them both.
    let emoji = |e: &str| Art::Emoji(e.into());
    let _ = ada.map_place_sticker(At::Friend(you.me()), emoji("🎉"), [].into(), 100).await;
    let _ = grace.map_place_sticker(At::Spot(37.80480, -122.45150), emoji("🦢"), [you.me()].into(), 160).await;
    let _ = you.map_place_sticker(At::Spot(37.80090, -122.44560), emoji("🥐"), [ada.me(), grace.me()].into(), 100).await;

    if !live {
        return;
    }
    let (ada, grace, you) = (ada.clone(), grace.clone(), you.me());
    tokio::spawn(async move {
        let mut step = 0u64;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            step += 1;
            let at = now_ms();
            // A lap of the lagoon in about four minutes.
            ada.map_fix(fix(along(ADA_PATH, step as f64 / 120.0, true), at, Some(1.2), 81 - (step / 60).min(60) as u8, false)).await;
            // Grace arrives after about five minutes, then sets out again.
            let t = (step % 180) as f64 / 150.0;
            if step % 180 == 0 {
                grace.map_fix(fix(GRACE_PATH[0], at, Some(1.5), 23, true)).await;
                let _ = grace.map_start_trip(palace(), [you.clone()].into()).await;
            } else {
                grace.map_fix(fix(along(GRACE_PATH, t, false), at, Some(1.5), 23, true)).await;
            }
        }
    });
}

/// Where Grace is heading.
fn palace() -> TripDest {
    TripDest::Place { name: "Palace of Fine Arts".into(), lat: 37.80270, lon: -122.44850 }
}
