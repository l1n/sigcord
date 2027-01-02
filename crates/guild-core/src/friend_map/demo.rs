//! The demo's friend map: made-up friends share made-up locations with You.
//! Ada and Grace run the app and move about around San Francisco's Marina and
//! Presidio (the area the map crate's test tiles cover); the others only send
//! what an app would: two together, one far away, one approximate and one
//! out of reach. Nothing here ever reads a real location.
//!
//! Not translated: the demo's own places and people.

use super::places::PlaceKind;
use super::shape::{Answer, AskKind, BurstArt};
use super::stickers::{Art, At};
use super::trip::TripDest;
use super::wire::{Loc, Payload, WireMode};
use super::{Fix, Share, ShareMode, Timings};
use crate::client::Client;
use crate::backend::Backend;
use crate::ids::{now_ms, Aci};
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

/// Part of a day: from and until how many minutes ago, from where to where
/// (one spot twice is a stay), and the place's name, if they share it.
type Leg = (u64, u64, (f64, f64), (f64, f64), Option<&'static str>);

const ADA_HOME: (f64, f64) = (37.79700, -122.43000);
const CAFE: (f64, f64) = (37.80020, -122.44050);
const ADA_DAY: &[Leg] = &[
    (300, 130, ADA_HOME, ADA_HOME, Some("Home")),
    (130, 105, ADA_HOME, CAFE, None),
    (105, 40, CAFE, CAFE, Some("the café")),
    (40, 32, CAFE, ADA_PATH[0], None),
    (32, 2, ADA_PATH[0], ADA_PATH[0], None),
];
const POOL: (f64, f64) = (37.78750, -122.43300);
const GRACE_DAY: &[Leg] = &[
    (420, 72, GRACE_PATH[0], GRACE_PATH[0], Some("Home")),
    (72, 62, GRACE_PATH[0], POOL, None),
    (62, 14, POOL, POOL, Some("the pool")),
    (14, 3, POOL, GRACE_PATH[0], None),
];
/// Linus is in Lisbon.
const LISBON: [(f64, f64); 3] = [(38.71390, -9.13940), (38.73690, -9.14270), (38.71550, -9.14450)];
const LINUS_DAY: &[Leg] = &[
    (600, 400, LISBON[0], LISBON[0], Some("Home")),
    (400, 390, LISBON[0], LISBON[1], None),
    (390, 150, LISBON[1], LISBON[1], Some("Work")),
    (150, 122, LISBON[1], LISBON[2], None),
    (122, 0, LISBON[2], LISBON[2], Some("the viewpoint")),
];
/// Mara and Theo are in the park together.
const PARK: (f64, f64) = (37.75960, -122.42690);
const MARA_HOME: (f64, f64) = (37.75200, -122.41800);
const MARA_DAY: &[Leg] = &[(500, 95, MARA_HOME, MARA_HOME, Some("Home")), (95, 82, MARA_HOME, PARK, None), (82, 0, PARK, PARK, Some("Dolores Park"))];
const THEO_HOME: (f64, f64) = (37.77000, -122.44700);
const THEO_DAY: &[Leg] = &[(480, 110, THEO_HOME, THEO_HOME, None), (110, 78, THEO_HOME, PARK, None), (78, 0, (37.75975, -122.42675), (37.75975, -122.42675), None)];
/// Kofi drove home and hasn't been heard from since.
const KOFI_HOME: (f64, f64) = (37.44430, -122.16500);
const WORKSHOP: (f64, f64) = (37.77490, -122.21000);
const KOFI_DAY: &[Leg] = &[(700, 300, WORKSHOP, WORKSHOP, Some("the workshop")), (300, 250, WORKSHOP, KOFI_HOME, None), (250, KOFI_AGO, KOFI_HOME, KOFI_HOME, Some("Home"))];
const KOFI_AGO: u64 = 140;
/// Ines shares only roughly, in Oakland.
const INES: (f64, f64) = (37.80440, -122.27120);

fn loc(p: (f64, f64), at: u64, speed: f64, place: Option<&str>, battery: u8) -> Payload {
    Payload::Loc(Loc { m: WireMode::Precise, la: p.0, lo: p.1, ac: 8, at, bt: Some(battery), ch: false, sp: Some(speed as f32), hd: None, wx: None, pl: place.map(Into::into), tr: None, lv: false })
}

/// What an app would have sent on such a day.
fn day(legs: &[Leg], now: u64) -> Vec<Payload> {
    let mut out = vec![];
    for (from, to, a, b, place) in legs {
        let still = a == b;
        let speed = super::geo::distance_m(*a, *b) / ((from - to) * 60) as f64;
        for min in (*to..*from).rev().step_by(if still { 8 } else { 2 }).chain([*to]) {
            let t = (from - min) as f64 / (from - to) as f64;
            out.push(loc(along(&[*a, *b], t, false), now - min * 60_000, speed, *place, 40 + (min / 15) as u8));
        }
    }
    out.dedup();
    out
}

async fn tell(from: &dyn Backend, to: &Aci, payloads: Vec<Payload>) {
    for p in payloads {
        if let Ok(b) = super::wire::encode(&p) {
            let _ = from.send_app_payload(to, b).await;
        }
    }
}

/// Where those who only send are now, so they stay on the map.
async fn still_there(cast: &[(crate::mock::MockBackend, &'static [Leg])], ines: &crate::mock::MockBackend, you: &Aci) {
    let now = now_ms();
    for (b, legs) in cast {
        let (_, _, _, at, place) = legs[legs.len() - 1];
        tell(b, you, vec![loc(at, now, 0.0, place, 40)]).await;
    }
    let (la, lo, ac) = super::geo::approximate(INES.0, INES.1);
    let rough = Loc { m: WireMode::Approximate, la, lo, ac, at: now / 60_000 * 60_000, bt: Some(66), ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false };
    tell(ines, you, vec![Payload::Loc(rough)]).await;
}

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
pub async fn populate(you: &Client, ada: &Client, grace: &Client, linus: &crate::mock::MockBackend, network: &crate::mock::MockNetwork, live: bool) {
    network.set_http("https://api.open-meteo.com/", WEATHER_JSON.as_bytes().to_vec());
    // The bots renew often, so You turning the map off and on again sees
    // them back within seconds; "together" takes seconds, not minutes.
    let quick = Timings { heartbeat_ms: 10_000, ..Timings::default() };
    ada.map_set_timings(quick);
    grace.map_set_timings(quick);
    you.map_set_timings(Timings { bump_ms: 2_000, ..Timings::default() });
    let now = now_ms();

    // Theirs first: a map that's off drops what You share, and it isn't sent
    // again for a quarter of an hour.
    for c in [ada, grace, you] {
        c.map_enable(true).await;
    }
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

    // The others, and everyone's day so far. You share with those You've no
    // chat with, or their locations would be a stranger's.
    let me = you.me();
    let (mara, theo, kofi, ines) = (network.account("Mara"), network.account("Theo"), network.account("Kofi"), network.account("Ines"));
    for (b, name) in [(&mara, "Mara"), (&theo, "Theo"), (&kofi, "Kofi"), (&ines, "Ines")] {
        network.set_profile(b, None, None, Some(crate::demo::faces::portrait(name)));
    }
    for (b, mode) in [(linus, ShareMode::Ghost), (&mara, ShareMode::Precise), (&theo, ShareMode::Ghost), (&kofi, ShareMode::Approximate), (&ines, ShareMode::Approximate)] {
        let _ = you.map_share(&b.me(), Share { mode: Some(mode), ..Default::default() }).await;
    }
    tell(ada.backend().as_ref(), &me, day(ADA_DAY, now)).await;
    tell(grace.backend().as_ref(), &me, day(GRACE_DAY, now)).await;
    let cast = [(linus.clone(), LINUS_DAY), (mara, MARA_DAY), (theo, THEO_DAY)];
    for (b, legs) in &cast {
        tell(b, &me, day(legs, now)).await;
    }
    tell(&kofi, &me, day(KOFI_DAY, now)).await;
    still_there(&cast, &ines, &me).await;
    let on = |who: Aci, at: u64| move || you.map_view().friends.iter().any(|f| f.aci == who && f.at >= at);
    if crate::demo::wait_until(on(kofi.me(), now - (KOFI_AGO + 1) * 60_000), Duration::from_secs(5)).await {
        you.map_heard_at(&kofi.me(), now - KOFI_AGO * 60_000);
    }
    // Linus isn't shared with any more, and would like to see You.
    crate::demo::wait_until(on(linus.me(), now), Duration::from_secs(5)).await;
    let _ = you.map_share(&linus.me(), Share::default()).await;
    tell(linus, &me, vec![Payload::Ask { k: AskKind::Location, id: 1 }]).await;

    ada.map_fix(fix(along(ADA_PATH, 0.0, true), now, Some(1.2), 81, false)).await;
    let _ = ada.map_share(&you.me(), Share { mode: Some(ShareMode::Precise), weather: true, place_names: true, ..Default::default() }).await;
    let _ = ada.map_share(&grace.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await;

    grace.map_fix(fix(GRACE_PATH[0], now - 40_000, Some(1.5), 23, true)).await;
    grace.map_fix(fix(along(GRACE_PATH, 0.05, false), now, Some(1.5), 23, true)).await;
    let _ = grace.map_share(&you.me(), Share { mode: Some(ShareMode::Precise), ..Default::default() }).await;
    let _ = grace.map_start_trip(palace(), [you.me()].into()).await;

    // Stickers: Ada's by Your pin, Grace's near the shore, and one of Yours
    // for them both.
    let emoji = |e: &str| Art::Emoji(e.into());
    let _ = ada.map_place_sticker(At::Friend(you.me()), emoji("🎉"), [].into(), 100).await;
    let _ = grace.map_place_sticker(At::Spot(37.80480, -122.45150), emoji("🦢"), [you.me()].into(), 160).await;
    let _ = you.map_place_sticker(At::Spot(37.80090, -122.44560), emoji("🥐"), [ada.me(), grace.me()].into(), 100).await;

    super::extras_demo::populate(you, ada, grace).await;
    // Ada waves a dozen times, and Grace asks You out.
    let _ = ada.map_burst(&you.me(), BurstArt::Emoji("👋".into()), 12).await;
    let _ = grace.map_ask(&you.me(), AskKind::Hang).await;

    // Each has the other's location, so a shake is answered from the start.
    let has = |c: &Client, who: &Aci| c.map_view().friends.iter().any(|f| &f.aci == who && f.lat.is_some());
    crate::demo::wait_until(|| [ada, grace].iter().all(|c| has(c, &me) && has(you, &c.me())), Duration::from_secs(5)).await;

    if !live {
        return;
    }
    let (ada, grace, you) = (ada.clone(), grace.clone(), you.me());
    tokio::spawn(async move {
        let mut step = 0u64;
        let mut answered = None;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            step += 1;
            let at = now_ms();
            if step % 10 == 0 {
                still_there(&cast, &ines, &you).await;
            }
            // They answer what You ask, and Ada sends a burst back.
            for f in [&ada, &grace] {
                for a in f.map_view().asks.iter().filter(|a| !a.answers.is_empty()) {
                    let _ = f.map_answer(&a.aci, a.kind, if a.kind == AskKind::Hang { Answer::Yes } else { Answer::Later }).await;
                }
            }
            let yours = ada.map_view().bursts.into_iter().find(|b| !b.mine && !b.going).map(|b| b.id);
            if yours.is_some() && yours != answered {
                answered = yours;
                let _ = ada.map_burst(&you, BurstArt::Emoji("🎉".into()), 8).await;
            }
            // She's always ready to bump, when You're near.
            if step % 2 == 0 {
                let _ = ada.map_shake().await;
            }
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

#[cfg(test)]
mod tests {
    use crate::map_stage::{look, search};

    #[tokio::test]
    async fn the_demos_friends_read_well_and_are_found() {
        crate::ids::steady_clock();
        let demo = crate::demo::start(None, false).await.unwrap();
        let start = std::time::Instant::now();
        let v = loop {
            let v = demo.you.map_view();
            let named = |n: &str| v.friends.iter().find(|f| f.name == n && f.lat.is_some());
            if named("Ada").is_some() && named("Grace").is_some_and(|f| f.trip.is_some()) {
                break v;
            }
            assert!(start.elapsed().as_secs() < 60, "{:?}", v.friends);
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        };
        let now = crate::ids::now_ms();
        let look = |name: &str| look::friend(v.friends.iter().find(|f| f.name == name).unwrap(), now);
        assert_eq!(look("Ada").battery, None, "81% is nobody's news");
        let grace = look("Grace");
        assert!(grace.battery.as_ref().unwrap().charging);
        assert_eq!(Some(&grace.line), v.friends.iter().find(|f| f.name == "Grace").and_then(|f| f.status.as_ref()).map(|s| &s.line));
        let doing = grace.doing.as_ref().unwrap();
        assert!(doing.0[0].bold && doing.0[0].text == grace.line, "{grace:?}");
        assert!(["On the way", "Nearly there"].contains(&grace.pin.as_deref().unwrap()), "{grace:?}");
        assert!(grace.near.ends_with("just now") && grace.near.contains(" away · "), "{}", grace.near);
        // Under all that, a card has only what's left to say.
        let icons = |name: &str| {
            let f = v.friends.iter().find(|f| f.name == name).unwrap();
            look::rest(f, &look::friend(f, now)).into_iter().map(|x| x.icon).collect::<Vec<_>>()
        };
        let (ada, grace) = (icons("Ada"), icons("Grace"));
        assert!(ada.contains(&"battery"), "hers isn't said above: {ada:?}");
        for said in ["distance", "updated", "charging", "trip"] {
            assert!(!grace.contains(&said) && (said == "charging" || !ada.contains(&said)), "{said}: {ada:?} {grace:?}");
        }
        let found = |q: &str| search::search(&v, q, now).into_iter().map(|f| f.name).collect::<Vec<_>>();
        let all = found("");
        for n in ["Ada", "Grace", "Studio", "Mountain Lake"] {
            assert!(all.iter().any(|f| f == n), "{n} in {all:?}");
        }
        assert_eq!(found(" GR"), ["Grace"]);
        assert_eq!(found("lake"), ["Mountain Lake"]);
        assert_eq!(found("palace"), ["Grace"], "by where she's going");
        assert!(found("zzz").is_empty());
    }
}
