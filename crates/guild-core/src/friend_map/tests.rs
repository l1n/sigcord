use super::*;
use proptest::prelude::*;

const S: u64 = 1_000;
const MIN: u64 = 60 * S;
const T0: u64 = 1_765_000_000_000;

fn a(s: &str) -> Aci {
    Aci::new(s)
}

fn on() -> FriendMap {
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.set_enabled(true, T0);
    m
}

fn share(mode: ShareMode) -> Share {
    Share { mode: Some(mode), ..Default::default() }
}

fn fix(lat: f64, lon: f64, at: u64) -> Fix {
    Fix { lat, lon, acc: 8.0, at, speed: Some(1.2), heading: Some(90.0), battery: Some(77), charging: false }
}

/// The payloads sent to `to`.
fn sent_to(out: &[Out], to: &Aci) -> Vec<Payload> {
    out.iter()
        .filter_map(|o| match o {
            Out::Send { to: t, payload, .. } if t == to => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn locs(out: &[Out], to: &Aci) -> Vec<Loc> {
    sent_to(out, to)
        .into_iter()
        .filter_map(|p| match p {
            Payload::Loc(l) => Some(l),
            _ => None,
        })
        .collect()
}

fn events(out: &[Out]) -> Vec<MapEvent> {
    out.iter()
        .filter_map(|o| match o {
            Out::Event(e) if *e != MapEvent::Changed => Some(e.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn off_by_default_and_silent() {
    let bea = a("bea");
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    assert_eq!(m.capture(T0), Capture::Off);
    assert!(m.fix(fix(37.77, -122.45, T0), T0).is_empty(), "nothing captured while off");
    assert!(m.state.me.is_none() && m.state.footprint.is_empty());
    let loc = Payload::Loc(Loc { m: WireMode::Precise, la: 1.0, lo: 1.0, ac: 1, at: T0, bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false });
    assert!(m.receive(&bea, 1, loc.clone(), T0, true).is_empty(), "nothing shown while off");
    assert!(m.state.heard.is_empty());
    // On, but sharing with nobody: still nothing goes out.
    m.set_enabled(true, T0);
    assert_eq!(m.capture(T0), Capture::Foreground);
    let out = m.fix(fix(37.77, -122.45, T0), T0);
    assert!(out.iter().all(|o| !matches!(o, Out::Send { .. })), "{out:?}");
    // Strangers' payloads are dropped.
    assert!(m.receive(&bea, 1, loc.clone(), T0, false).is_empty());
    m.receive(&bea, 1, loc, T0, true);
    assert!(m.state.heard.contains_key(&bea));
}

#[test]
fn heartbeat_moves_and_renewals() {
    let bea = a("bea");
    let mut m = on();
    m.fix(fix(37.7700, -122.4500, T0), T0);
    let out = m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    let l = locs(&out, &bea);
    assert_eq!(l.len(), 1, "sent at once when sharing starts");
    assert_eq!((l[0].la, l[0].lo, l[0].bt, l[0].sp, l[0].hd), (37.77, -122.45, Some(77), Some(1.2), Some(90)));
    assert_eq!(m.capture(T0), Capture::Background);
    // Small moves aren't news.
    assert!(locs(&m.fix(fix(37.7705, -122.4500, T0 + 70 * S), T0 + 70 * S), &bea).is_empty());
    // 250 m is, but not within half a minute of the last.
    let mut m2 = on();
    m2.fix(fix(37.7700, -122.4500, T0), T0);
    m2.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    assert!(locs(&m2.fix(fix(37.7723, -122.4500, T0 + 20 * S), T0 + 20 * S), &bea).is_empty(), "too soon");
    assert_eq!(locs(&m2.tick(T0 + 31 * S), &bea).len(), 1, "then the move goes");
    // Nothing more until the heartbeat, which renews even standing still.
    assert!(locs(&m2.tick(T0 + 9 * MIN), &bea).is_empty());
    assert_eq!(locs(&m2.tick(T0 + 31 * S + 10 * MIN), &bea).len(), 1);
    // A settings change goes at once.
    let out = m2.set_share(&bea, Share { place_names: true, ..share(ShareMode::Precise) }, T0 + 17 * MIN).unwrap();
    assert_eq!(locs(&out, &bea).len(), 1);
}

proptest! {
    /// Approximate never leaks more than its cell: every point in a cell
    /// gives byte-identical payloads, the reported point is the cell's
    /// centre, and nothing precise (speed, heading, accuracy, place) rides
    /// along.
    #[test]
    fn approximate_never_leaks_precision(lat in -80.0f64..80.0, lon in -179.9f64..179.9, fx in 0.0f64..1.0, fy in 0.0f64..1.0) {
        let cell = geo::grid_cell(lat, lon);
        let (clat, clon, radius) = geo::approximate(lat, lon);
        prop_assert!(geo::distance_m((lat, lon), (clat, clon)) <= radius as f64 + 1.0);
        prop_assert!(radius >= 1500 && radius <= 3500, "{}", radius);
        // Another point in the same cell, anywhere in it.
        let ((lat0, lon0), (lat1, lon1)) = geo::cell_bounds(cell);
        let lat2 = lat0 + (lat1 - lat0) * (0.0005 + fy * 0.999);
        let lon2 = lon0 + (lon1 - lon0) * (0.0005 + fx * 0.999);
        prop_assume!(geo::grid_cell(lat2, lon2) == cell);
        prop_assert_eq!(geo::approximate(lat2, lon2), (clat, clon, radius));

        let bea = a("bea");
        let mut m = on();
        m.set_share(&bea, share(ShareMode::Approximate), T0).unwrap();
        let p1 = m.payload_for(&bea, ShareMode::Approximate, &share(ShareMode::Approximate), T0, false, None);
        prop_assert!(p1.is_none(), "no fix, nothing to say");
        // Fixes from any time in the same minute.
        let minute = T0 / MIN * MIN;
        let mut f = fix(lat, lon, minute + 1_234);
        f.acc = 3.0;
        m.state.me = Some(f);
        let p1 = m.payload_for(&bea, ShareMode::Approximate, &share(ShareMode::Approximate), T0, false, None).unwrap();
        m.state.me = Some(Fix { lat: lat2, lon: lon2, acc: 40.0, at: minute + 59_000, speed: Some(9.0), heading: Some(10.0), ..f });
        let p2 = m.payload_for(&bea, ShareMode::Approximate, &share(ShareMode::Approximate), T0, false, None).unwrap();
        prop_assert_eq!(wire::encode(&p1).unwrap(), wire::encode(&p2).unwrap());
        let Payload::Loc(l) = p1 else { panic!() };
        prop_assert_eq!((l.la, l.lo, l.ac), (clat, clon, radius));
        prop_assert!(l.sp.is_none() && l.hd.is_none() && l.pl.is_none() && l.tr.is_none() && !l.lv);
    }
}

#[test]
fn approximate_is_sent_on_its_own_schedule() {
    let bea = a("bea");
    let mut m = on();
    m.fix(fix(37.7700, -122.4500, T0), T0);
    m.add_place("Home", PlaceKind::Home, 37.7700, -122.4500, None, T0).unwrap();
    let out = m.set_share(&bea, Share { place_names: true, weather: true, ..share(ShareMode::Approximate) }, T0).unwrap();
    let first = locs(&out, &bea);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].pl, None, "place names would undo approximate");
    // Walking around inside the cell says nothing; crossing into the next
    // one waits for the five-minute slot.
    for i in 1..10u64 {
        let out = m.fix(fix(37.7700 + i as f64 * 0.0001, -122.4500, T0 + i * 20 * S), T0 + i * 20 * S);
        assert!(locs(&out, &bea).is_empty());
    }
    let far = fix(37.8100, -122.4500, T0 + 4 * MIN);
    assert!(locs(&m.fix(far, T0 + 4 * MIN), &bea).is_empty(), "new cell, but not yet");
    let l = locs(&m.tick(T0 + 5 * MIN), &bea);
    assert_eq!(l.len(), 1);
    assert_ne!((l[0].la, l[0].lo), (first[0].la, first[0].lo));
    // Approximate and watched: we see who looks, and still aren't live.
    m.receive(&bea, 1, Payload::Watch { on: true }, T0 + 5 * MIN, true);
    assert!(m.watchers.contains_key(&bea));
    assert_ne!(m.capture(T0 + 5 * MIN), Capture::Live, "only precise sharing goes live");
    for i in 1..10u64 {
        let now = T0 + 5 * MIN + i * 5 * S;
        assert!(locs(&m.fix(fix(37.8100 + i as f64 * 0.0001, -122.4500, now), now), &bea).is_empty());
    }
}

#[test]
fn frozen_and_ghost() {
    let bea = a("bea");
    let mut m = on();
    assert!(m.set_share(&bea, share(ShareMode::Frozen), T0).is_err(), "nowhere to freeze yet");
    m.fix(fix(37.7700, -122.4500, T0), T0);
    let out = m.set_share(&bea, Share { weather: true, place_names: true, ..share(ShareMode::Frozen) }, T0).unwrap();
    let l = locs(&out, &bea);
    assert_eq!((l[0].m, l[0].la, l[0].lo), (WireMode::Frozen, 37.77, -122.45));
    assert!(l[0].sp.is_none() && l[0].wx.is_none() && l[0].pl.is_none());
    assert_eq!(m.capture(T0), Capture::Foreground, "a frozen share needs no location");
    // Moving changes nothing for them.
    assert!(locs(&m.fix(fix(37.80, -122.40, T0 + 5 * MIN), T0 + 5 * MIN), &bea).is_empty());
    assert!(locs(&m.tick(T0 + 16 * MIN), &bea).is_empty(), "once is all");
    // For longer: no news to them. Another spot is, with its own time.
    let longer = Share { until: Some(T0 + 600 * MIN), frozen: Some((37.77, -122.45)), ..share(ShareMode::Frozen) };
    assert!(sent_to(&m.set_share(&bea, longer, T0 + 16 * MIN).unwrap(), &bea).is_empty());
    let l = locs(&m.set_share(&bea, Share { frozen: Some((37.78, -122.45)), ..share(ShareMode::Frozen) }, T0 + 16 * MIN).unwrap(), &bea);
    assert_eq!((l[0].la, l[0].at), (37.78, T0 + 16 * MIN));
    let out = m.set_share(&bea, share(ShareMode::Ghost), T0 + 17 * MIN).unwrap();
    assert_eq!(sent_to(&out, &bea), vec![Payload::Ghost]);
}

#[test]
fn expiry_and_turning_off_tell_the_friend() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, Share { until: Some(T0 + 60 * MIN), ..share(ShareMode::Precise) }, T0).unwrap();
    m.set_share(&cy, share(ShareMode::Precise), T0).unwrap();
    assert!(sent_to(&m.tick(T0 + 59 * MIN), &bea).iter().all(|p| *p != Payload::Stop));
    let out = m.tick(T0 + 60 * MIN);
    assert_eq!(sent_to(&out, &bea), vec![Payload::Stop]);
    let v = m.view(T0 + 60 * MIN, &|a| a.0.clone());
    assert_eq!(v.shares.iter().find(|s| s.aci == bea).unwrap().mode, "off");
    assert!(sent_to(&m.tick(T0 + 61 * MIN), &bea).is_empty(), "said once");
    // Expired while the app was closed: the stop goes out on the next start.
    let mut saved = m.state.clone();
    saved.shares.insert(cy.clone(), Share { until: Some(T0 + 62 * MIN), ..share(ShareMode::Precise) });
    let mut m2 = FriendMap::new(saved, Timings::default());
    assert_eq!(sent_to(&m2.tick(T0 + 90 * MIN), &cy), vec![Payload::Stop]);
    // Turning the map off tells everyone.
    let mut m3 = on();
    m3.fix(fix(37.77, -122.45, T0), T0);
    m3.set_share(&bea, share(ShareMode::Approximate), T0).unwrap();
    m3.set_share(&cy, share(ShareMode::Ghost), T0).unwrap();
    let out = m3.set_enabled(false, T0 + MIN);
    assert_eq!(sent_to(&out, &bea), vec![Payload::Stop]);
    assert_eq!(sent_to(&out, &cy), vec![Payload::Stop]);
    assert_eq!(m3.capture(T0 + MIN), Capture::Off);
}

#[test]
fn watchers_go_live_and_lapse() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    // Someone we don't share with can't make us go live.
    assert!(m.receive(&cy, 1, Payload::Watch { on: true }, T0, true).is_empty());
    let out = m.receive(&bea, 1, Payload::Watch { on: true }, T0 + S, true);
    assert_eq!(events(&out), vec![MapEvent::Watching { by: bea.clone() }]);
    assert_eq!(m.capture(T0 + S), Capture::Live);
    // Every fresh fix goes, no more than every 5 s.
    let mut sent = 0;
    for i in 1..=20u64 {
        let t = T0 + S + i * S;
        let out = m.fix(fix(37.77 + i as f64 * 0.00001, -122.45, t), t);
        let l = locs(&out, &bea);
        if !l.is_empty() {
            assert!(l[0].lv);
            sent += 1;
        }
    }
    assert!((4..=5).contains(&sent), "{sent} in 20 s");
    // Renewed, it stays; unrenewed, it lapses after 60 s.
    m.receive(&bea, 1, Payload::Watch { on: true }, T0 + 30 * S, true);
    assert_eq!(m.view(T0 + 80 * S, &|a| a.0.clone()).watchers.len(), 1);
    m.tick(T0 + 91 * S);
    assert_eq!(m.capture(T0 + 91 * S), Capture::Background);
    assert!(m.view(T0 + 91 * S, &|a| a.0.clone()).watchers.is_empty());
    let out = m.fix(fix(37.7701, -122.45, T0 + 95 * S), T0 + 95 * S);
    assert!(locs(&out, &bea).is_empty(), "back to heartbeats");
    // Explicitly stopping ends it at once.
    m.receive(&bea, 1, Payload::Watch { on: true }, T0 + 100 * S, true);
    m.receive(&bea, 1, Payload::Watch { on: false }, T0 + 101 * S, true);
    assert_eq!(m.capture(T0 + 101 * S), Capture::Background);
}

#[test]
fn watching_a_friend_renews_until_stopped() {
    let bea = a("bea");
    let mut m = on();
    assert!(m.watch(&bea, true, T0).is_empty(), "not on our map");
    let loc = Loc { m: WireMode::Precise, la: 37.77, lo: -122.45, ac: 5, at: T0, bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false };
    m.receive(&bea, 1, Payload::Loc(loc), T0, true);
    assert_eq!(sent_to(&m.watch(&bea, true, T0), &bea), vec![Payload::Watch { on: true }]);
    assert!(sent_to(&m.tick(T0 + 20 * S), &bea).is_empty());
    assert_eq!(sent_to(&m.tick(T0 + 31 * S), &bea), vec![Payload::Watch { on: true }]);
    assert_eq!(sent_to(&m.watch(&bea, false, T0 + 40 * S), &bea), vec![Payload::Watch { on: false }]);
    assert!(sent_to(&m.tick(T0 + 90 * S), &bea).is_empty());
}

#[test]
fn caps_hold_whatever_the_load() {
    let mut m = on();
    let friends: Vec<Aci> = (0..12).map(|i| a(&format!("f{i}"))).collect();
    m.fix(fix(37.77, -122.45, T0), T0);
    for f in &friends {
        m.set_share(f, share(ShareMode::Precise), T0).unwrap();
    }
    let caps = m.timings.caps;
    let mut log: Vec<(u64, Aci, bool)> = vec![];
    // Ten minutes of everyone watching, a fix every second, and buzzing.
    for s in 1..=600u64 {
        let t = T0 + s * S;
        let mut out = vec![];
        if s % 20 == 1 {
            for f in &friends {
                out.extend(m.receive(f, 1, Payload::Watch { on: true }, t, true));
            }
        }
        out.extend(m.fix(fix(37.77 + s as f64 * 0.0001, -122.45, t), t));
        if let Ok(o) = m.buzz(&friends[0], t) {
            out.extend(o);
        }
        for o in out {
            if let Out::Send { to, payload, .. } = o {
                log.push((t, to, payload == Payload::Buzz));
            }
        }
    }
    // Hard in all, buzzes and all; a friend's holds what goes by itself.
    assert!(log.iter().filter(|(.., buzz)| *buzz).count() >= 20, "buzzes go regardless");
    for (i, (t, ..)) in log.iter().enumerate() {
        let minute = log[..=i].iter().filter(|(x, ..)| t - x < MIN).count();
        assert!(minute <= caps.all_minute, "{minute} in a minute");
    }
    for f in &friends {
        let mine: Vec<u64> = log.iter().filter(|(_, to, buzz)| to == f && !buzz).map(|(t, ..)| *t).collect();
        for (i, t) in mine.iter().enumerate() {
            assert!(mine[..=i].iter().filter(|x| t - **x < MIN).count() <= caps.per_friend_minute);
        }
    }
    assert!(log.len() <= caps.all_minute * 10 + friends.len());
}

#[test]
fn buzzing_is_rate_limited_both_ways() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    assert!(m.buzz(&bea, T0).is_err(), "not on our map");
    m.set_share(&bea, share(ShareMode::Ghost), T0).unwrap();
    assert_eq!(sent_to(&m.buzz(&bea, T0).unwrap(), &bea), vec![Payload::Buzz]);
    assert!(m.buzz(&bea, T0 + 5 * S).is_err());
    assert!(m.buzz(&bea, T0 + 11 * S).is_ok());
    // Incoming: friends only, one per gap.
    assert!(events(&m.receive(&cy, 1, Payload::Buzz, T0, true)).is_empty(), "cy isn't a friend");
    assert_eq!(events(&m.receive(&bea, 1, Payload::Buzz, T0, true)), vec![MapEvent::Buzz { from: bea.clone() }]);
    assert!(events(&m.receive(&bea, 2, Payload::Buzz, T0 + S, true)).is_empty(), "their other device, a second later");
    assert_eq!(events(&m.receive(&bea, 1, Payload::Buzz, T0 + 11 * S, true)).len(), 1);
}

/// Everyone core lets us buzz has one place to do it from: their card in
/// `friends`, or, if they don't share back, their row in `shares`.
#[test]
fn whoever_we_may_buzz_has_a_button() {
    let (bea, cy, dot, eve) = (a("bea"), a("cy"), a("dot"), a("eve"));
    let ghost = Payload::Ghost;
    let rows = |m: &FriendMap, t: u64| m.view(t, &|a| a.0.clone()).shares.into_iter().filter(|s| s.can_buzz).map(|s| s.aci).collect::<Vec<_>>();
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m.set_share(&cy, Share { until: Some(T0 + MIN), ..share(ShareMode::Ghost) }, T0).unwrap();
    m.set_share(&dot, share(ShareMode::Precise), T0).unwrap();
    m.receive(&dot, 1, ghost.clone(), T0, true);
    m.receive(&eve, 1, ghost.clone(), T0, true);
    assert_eq!(rows(&m, T0), [bea.clone(), cy.clone()], "dot and eve have cards");
    assert_eq!(rows(&m, T0 + 2 * MIN), [bea.clone()], "cy's share ran out");
    // Once they share back it's on their card, and back here when they stop.
    m.receive(&bea, 1, ghost, T0 + S, true);
    assert_eq!(rows(&m, T0 + S), [cy.clone()]);
    m.receive(&bea, 1, Payload::Stop, T0 + 2 * S, true);
    assert_eq!(rows(&m, T0 + 2 * S), [bea.clone(), cy.clone()]);
    // A trip shares with someone we've no share with.
    let fay = a("fay");
    m.start_trip(TripDest::Place { lat: 37.9, lon: -122.4, name: "Cafe".into() }, [fay.clone()].into(), T0 + 3 * S).unwrap();
    assert_eq!(rows(&m, T0 + 3 * S), [bea.clone(), cy, fay.clone()]);
    m.end_trip(T0 + 4 * S);
    assert!(m.view(T0 + 4 * S, &|a| a.0.clone()).shares.iter().all(|s| s.aci != fay));
    // Each says what `buzz` would.
    for f in [&bea, &dot, &eve, &fay, &a("gus")] {
        let v = m.view(T0 + 5 * S, &|a| a.0.clone());
        let button = v.friends.iter().any(|x| &x.aci == f) || v.shares.iter().any(|x| &x.aci == f && x.can_buzz);
        assert_eq!(button, m.buzz(f, T0 + 5 * S).is_ok(), "{f:?}");
    }
    m.set_enabled(false, T0 + 6 * S);
    assert!(rows(&m, T0 + 6 * S).is_empty(), "the map is off");
}

/// A friend looking at our pin has us send live, while we look at theirs
/// (as we do to press Buzz): minutes of it, a fix a second. `each` acts
/// after each second. What went out, by when.
fn watched(m: &mut FriendMap, bea: &Aci, minutes: u64, mut each: impl FnMut(&mut FriendMap, u64, u64) -> Vec<Out>) -> Vec<(u64, Payload)> {
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(bea, share(ShareMode::Precise), T0).unwrap();
    m.receive(bea, 1, Payload::Ghost, T0, true);
    m.watch(bea, true, T0);
    let mut log = vec![];
    for s in 1..=minutes * 60 {
        let t = T0 + s * S;
        let mut out = vec![];
        if s % 30 == 1 {
            out.extend(m.receive(bea, 1, Payload::Watch { on: true }, t, true));
        }
        out.extend(m.fix(fix(37.77 + s as f64 * 0.00001, -122.45, t), t));
        out.extend(each(m, s, t));
        log.extend(sent_to(&out, bea).into_iter().map(|p| (s, p)));
    }
    log
}

/// They couldn't buzz a friend who had their pin open: the locations sent
/// live, and our own "watching", had used the caps up.
#[test]
fn a_buzz_never_waits_behind_locations() {
    let bea = a("bea");
    let mut m = on();
    let mut refused = vec![];
    let mut tries = 0;
    watched(&mut m, &bea, 60, |m, s, t| {
        // A few in the first minutes, then now and then, to an hour.
        if !(s < 60 && s % 12 == 0 || s % 300 == 59) {
            return vec![];
        }
        tries += 1;
        m.buzz(&bea, t).unwrap_or_else(|e| {
            refused.push((s, e));
            vec![]
        })
    });
    assert!(refused.is_empty(), "{} of {tries} refused: {refused:?}", refused.len());
}

/// Nor does a trip setting out, a change of what we share, or its end.
#[test]
fn a_trip_never_waits_behind_locations() {
    let bea = a("bea");
    let mut m = on();
    let cafe = || TripDest::Place { name: "Cafe".into(), lat: 38.5, lon: -122.45 };
    let log = watched(&mut m, &bea, 45, |m, s, t| match s {
        2400 => m.start_trip(cafe(), [bea.clone()].into(), t).unwrap(),
        2460 => m.end_trip(t),
        2520 => m.set_share(&bea, share(ShareMode::Ghost), t).unwrap(),
        2580 => m.set_share(&bea, Share::default(), t).unwrap(),
        _ => vec![],
    });
    let at = |s: u64| log.iter().filter(|(x, _)| *x == s).map(|(_, p)| p.clone()).collect::<Vec<_>>();
    assert!(at(2400).iter().any(|p| matches!(p, Payload::Loc(l) if l.tr.is_some())), "its start: {:?}", at(2400));
    assert!(at(2460).iter().any(|p| matches!(p, Payload::Loc(l) if l.tr.as_ref().is_some_and(|t| t.end))), "its end: {:?}", at(2460));
    assert!(at(2520).iter().any(|p| matches!(p, Payload::Ghost)), "a ghost now: {:?}", at(2520));
    assert!(at(2580).contains(&Payload::Stop), "stopped: {:?}", at(2580));
}

fn went(m: &FriendMap, t: u64) -> Option<String> {
    m.view(t, &|a| a.0.clone()).shares[0].went.clone()
}

/// The first location that failed counted as sent: the next went out 15
/// minutes later, and nothing said so.
#[test]
fn a_location_that_failed_is_tried_again() {
    let bea = a("bea");
    for mode in [ShareMode::Precise, ShareMode::Approximate, ShareMode::Frozen, ShareMode::Ghost] {
        let mut m = on();
        m.fix(fix(37.77, -122.45, T0), T0);
        let p = sent_to(&m.set_share(&bea, share(mode), T0).unwrap(), &bea).pop().unwrap();
        m.sent(&bea, &p, T0, false);
        assert_eq!(went(&m, T0).as_deref(), Some("Hasn't gone through yet: trying again"));
        // Failing on for an hour: 15 s, 30 s, a minute... to 15 minutes.
        let mut tries = vec![];
        for s in 1..=3600 {
            for p in sent_to(&m.tick(T0 + s * S), &bea) {
                m.sent(&bea, &p, T0 + s * S, false);
                tries.push(s);
            }
        }
        assert_eq!(tries, [15, 45, 105, 225, 465, 945, 1845, 2745], "{mode:?}");
        if still::stands(mode) {
            // One that stands waits for its next try, and once it's gone that's all.
            let same = Share { weather: true, frozen: Some((37.77, -122.45)).filter(|_| mode == ShareMode::Frozen), ..share(mode) };
            assert!(sent_to(&m.set_share(&bea, same, T0 + 3601 * S).unwrap(), &bea).is_empty());
            let t = T0 + 3645 * S;
            assert_eq!(sent_to(&m.tick(t), &bea), [p.clone()], "the same, by its time too");
            m.sent(&bea, &p, t, true);
            assert!(sent_to(&m.tick(t + 24 * 60 * MIN), &bea).is_empty());
            continue;
        }
        // A change is the person's, so it goes at once; and this one arrives.
        let t = T0 + 3601 * S;
        let p = sent_to(&m.set_share(&bea, Share { weather: true, ..share(mode) }, t).unwrap(), &bea).pop().unwrap();
        m.sent(&bea, &p, t, true);
        assert_eq!(went(&m, t).as_deref(), Some("Sent just now"));
        assert!(sent_to(&m.tick(t + MIN), &bea).is_empty(), "back to heartbeats");
        assert_eq!(sent_to(&m.tick(t + 15 * MIN), &bea).len(), 1);
    }
}

/// A stop that failed would have left us on their map for good.
#[test]
fn a_stop_that_failed_is_tried_again() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Ghost), T0).unwrap();
    assert_eq!(sent_to(&m.set_enabled(false, T0), &bea), [Payload::Stop]);
    m.sent(&bea, &Payload::Stop, T0, false);
    assert!(sent_to(&m.tick(T0 + 14 * S), &bea).is_empty());
    assert_eq!(sent_to(&m.tick(T0 + 15 * S), &bea), [Payload::Stop]);
    m.sent(&bea, &Payload::Stop, T0 + 15 * S, true);
    assert!(m.tick(T0 + MIN).is_empty());
}

/// Someone who turns their map on (or off and on) has nothing of ours.
#[test]
fn a_friend_just_on_the_map_gets_our_location() {
    let bea = a("bea");
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    let ghost = Payload::Ghost;
    assert_eq!(locs(&m.receive(&bea, 1, ghost.clone(), T0 + MIN, true), &bea).len(), 1);
    assert!(locs(&m.receive(&bea, 1, ghost.clone(), T0 + 2 * MIN, true), &bea).is_empty(), "only the first");
    m.receive(&bea, 1, Payload::Stop, T0 + 3 * MIN, true);
    assert_eq!(locs(&m.receive(&bea, 1, ghost, T0 + 4 * MIN, true), &bea).len(), 1);
}

/// Approximate and frozen locations say only the minute, so one after a
/// precise one looked older and was dropped: the precise one stayed.
#[test]
fn coarser_after_precise_counts() {
    let (ada, bea) = (a("ada"), a("bea"));
    let t = T0 + 30 * S;
    let (mut m, mut b) = (on(), on());
    m.fix(fix(37.77123, -122.45678, t), t);
    for (i, mode) in [ShareMode::Precise, ShareMode::Approximate, ShareMode::Precise, ShareMode::Frozen].into_iter().enumerate() {
        let now = t + i as u64;
        for p in sent_to(&m.set_share(&bea, share(mode), now).unwrap(), &bea) {
            b.receive(&ada, 1, p, now, true);
        }
        assert_eq!(b.view(now, &|a| a.0.clone()).friends[0].mode, mode.as_str());
    }
}

/// One fix from a clock ahead of ours stopped every later one.
#[test]
fn a_clock_that_was_ahead_doesnt_stop_us() {
    let bea = a("bea");
    let mut m = on();
    m.state.me = Some(fix(1.0, 1.0, T0 + 1000 * MIN));
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m.fix(fix(37.77, -122.45, T0 + 5000 * MIN), T0);
    assert_eq!(m.state.me.map(|f| (f.lat, f.at)), Some((37.77, T0)));
    m.fix(fix(37.78, -122.45, T0 + S), T0 + S);
    assert_eq!(m.state.me.map(|f| f.lat), Some(37.78));
}

/// The old source, asleep since, hands over late: what was chosen here
/// meanwhile stands (it was wiped, and those friends told we'd stopped).
#[test]
fn a_late_handoff_undoes_nothing() {
    let (bea, cy, dot) = (a("bea"), a("cy"), a("dot"));
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.state.shares.insert(dot.clone(), share(ShareMode::Precise));
    m.set_enabled(true, T0);
    m.set_share(&bea, share(ShareMode::Ghost), T0 + S).unwrap();
    m.set_share(&cy, Share::default(), T0 + S).unwrap();
    let old = [(cy.clone(), share(ShareMode::Precise)), (a("eve"), share(ShareMode::Ghost))];
    m.receive_own(Payload::Handoff { at: T0, shares: old.into(), trip: None, frozen_at: Default::default(), rules: None }, T0 + MIN);
    assert_eq!(m.state.shares.keys().cloned().collect::<Vec<_>>(), [bea, a("eve")], "Dot's was from before, so the old source's word counts");
    // Stopping before we sent Eve anything still tells her: the old source did.
    assert!(sent_to(&m.set_enabled(false, T0 + MIN), &a("eve")).contains(&Payload::Stop));
}

/// A device whose map was off when another became the source took our
/// location back once turned on, though nobody chose it.
#[test]
fn a_claim_counts_while_the_map_is_off() {
    let mut mac = on();
    mac.set_enabled(false, T0 + S);
    assert!(mac.receive_own(Payload::Claim { at: T0 + MIN, rules: true }, T0 + MIN).is_empty());
    assert!(own(&mac.set_enabled(true, T0 + 2 * MIN)).is_empty() && !mac.is_source());
}

#[test]
fn a_buzz_that_failed_doesnt_hold_up_the_next() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Ghost), T0).unwrap();
    m.buzz(&bea, T0).unwrap();
    m.buzz_failed(&bea, T0);
    m.buzz(&bea, T0 + S).unwrap();
    assert!(m.buzz(&bea, T0 + 2 * S).is_err(), "that one went");
}

/// A phone that slept hears hours of a friend's locations at once: past
/// the inbound limit, the buzz among them still shows.
#[test]
fn a_buzz_shows_after_a_long_sleep() {
    let bea = a("bea");
    let mut m = on();
    for _ in 0..m.timings.inbound_per_minute + 5 {
        m.receive(&bea, 1, Payload::Ghost, T0, true);
    }
    assert_eq!(events(&m.receive(&bea, 1, Payload::Buzz, T0, true)), vec![MapEvent::Buzz { from: bea.clone() }]);
    assert!(events(&m.receive(&bea, 1, Payload::Buzz, T0 + S, true)).is_empty(), "still one per gap");
    m.receive(&bea, 1, Payload::Stop, T0 + S, true);
    assert!(m.view(T0 + S, &|a| a.0.clone()).friends.is_empty(), "and a stop counts");
}

#[test]
fn together_for_two_minutes_is_a_bump() {
    let bea = a("bea");
    let mut m = on();
    m.fix(fix(37.7700, -122.4500, T0), T0);
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    let bea_at = |t: u64| {
        Payload::Loc(Loc { m: WireMode::Precise, la: 37.7702, lo: -122.4500, ac: 5, at: t, bt: Some(40), ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false })
    };
    m.receive(&bea, 1, bea_at(T0), T0, true);
    assert!(events(&m.tick(T0 + MIN)).is_empty(), "only a minute");
    let out = m.tick(T0 + 2 * MIN);
    assert_eq!(events(&out), vec![MapEvent::Bump { with: bea.clone(), count: 1, shaken: false }]);
    assert!(m.view(T0 + 2 * MIN, &|a| a.0.clone()).friends[0].together);
    assert!(events(&m.tick(T0 + 5 * MIN)).is_empty(), "once per meeting");
    // 100 m apart isn't parting; 300 m is.
    m.fix(fix(37.7711, -122.4500, T0 + 6 * MIN), T0 + 6 * MIN);
    assert!(m.view(T0 + 6 * MIN, &|a| a.0.clone()).friends[0].together);
    m.fix(fix(37.7730, -122.4500, T0 + 7 * MIN), T0 + 7 * MIN);
    assert!(!m.view(T0 + 7 * MIN, &|a| a.0.clone()).friends[0].together);
    // Back together: a second bump.
    m.fix(fix(37.7700, -122.4500, T0 + 8 * MIN), T0 + 8 * MIN);
    m.receive(&bea, 1, bea_at(T0 + 8 * MIN), T0 + 8 * MIN, true);
    let out = m.tick(T0 + 10 * MIN);
    assert_eq!(events(&out), vec![MapEvent::Bump { with: bea.clone(), count: 2, shaken: false }]);
    // Not if we share only approximately with them.
    let mut m2 = on();
    m2.fix(fix(37.7700, -122.4500, T0), T0);
    m2.set_share(&bea, share(ShareMode::Approximate), T0).unwrap();
    m2.receive(&bea, 1, bea_at(T0), T0, true);
    assert!(events(&m2.tick(T0 + 3 * MIN)).is_empty());
}

#[test]
fn on_my_way_to_a_place_until_arriving() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    m.set_share(&cy, share(ShareMode::Approximate), T0).unwrap();
    m.fix(fix(37.7700, -122.4500, T0), T0);
    let cafe = TripDest::Place { name: "Café".into(), lat: 37.7826, lon: -122.4500 };
    let out = m.start_trip(cafe, [bea.clone(), cy.clone()].into(), T0).unwrap();
    // Cy normally gets approximate; on the trip, precise.
    let l = locs(&out, &cy);
    assert_eq!((l[0].m, l[0].la), (WireMode::Precise, 37.77));
    assert_eq!(l[0].tr.as_ref().unwrap().n, "Café");
    assert_eq!(m.capture(T0), Capture::Live);
    // Walk north at 1.4 m/s: the arrival time comes from that.
    let mut last = None;
    for i in 1..=150u64 {
        let t = T0 + i * 10 * S;
        let out = m.fix(Fix { speed: None, ..fix(37.7700 + i as f64 * 0.000126, -122.4500, t) }, t);
        if let Some(l) = locs(&out, &bea).into_iter().filter(|l| !l.tr.as_ref().unwrap().end).last() {
            last = Some(l);
        }
        if !events(&out).is_empty() {
            assert_eq!(events(&out), vec![MapEvent::Arrived { name: "Café".into() }]);
            let fin = locs(&out, &bea).pop().unwrap();
            assert!(fin.tr.as_ref().unwrap().arr && fin.tr.as_ref().unwrap().end);
            assert!(m.state.trip.is_none());
            // Cy goes back to approximate at once; Bea had nothing but the
            // trip, so she's told it's over.
            assert_eq!(locs(&out, &cy).last().unwrap().m, WireMode::Approximate);
            let after = m.tick(t + S);
            assert_eq!(sent_to(&after, &bea), vec![Payload::Stop]);
            let tr = last.unwrap().tr.unwrap();
            assert!(tr.dm.unwrap() < 500 && tr.eta.is_some(), "{tr:?}");
            return;
        }
    }
    panic!("never arrived");
}

#[test]
fn on_my_way_to_a_friend_keeps_their_whereabouts_private() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    let bea_loc = Loc { m: WireMode::Precise, la: 37.7800, lo: -122.4500, ac: 5, at: T0, bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false };
    m.receive(&bea, 1, Payload::Loc(bea_loc), T0, true);
    m.fix(fix(37.7700, -122.4500, T0), T0);
    let out = m.start_trip(TripDest::Friend { aci: bea.clone(), name: "Bea".into() }, [cy.clone()].into(), T0).unwrap();
    let to_bea = locs(&out, &bea)[0].tr.clone().unwrap();
    assert!(to_bea.you && to_bea.dm.is_some() && to_bea.d.is_none());
    let to_cy = locs(&out, &cy)[0].tr.clone().unwrap();
    assert!(!to_cy.you && to_cy.dm.is_none() && to_cy.eta.is_none() && to_cy.d.is_none(), "{to_cy:?}");
    assert_eq!(to_cy.n, "Bea");
    let out = m.end_trip(T0 + MIN);
    assert!(locs(&out, &cy)[0].tr.as_ref().unwrap().end);
    assert!(m.view(T0 + MIN, &|a| a.0.clone()).trip.is_none());
}

#[test]
fn friends_trips_arrive_and_stops_clear_their_pin() {
    let bea = a("bea");
    let mut m = on();
    let mut l = Loc { m: WireMode::Precise, la: 37.77, lo: -122.45, ac: 5, at: T0, bt: Some(9), ch: true, sp: None, hd: None, wx: None, pl: Some("Home".into()), tr: None, lv: false };
    m.receive(&bea, 1, Payload::Loc(l.clone()), T0, true);
    let v = m.view(T0, &|_| "Bea".into());
    assert_eq!((v.friends[0].battery, v.friends[0].charging, v.friends[0].place.as_deref()), (Some(9), true, Some("Home")));
    l.tr = Some(TripWire { id: 3, n: String::new(), d: None, you: true, dm: Some(100), eta: Some(60), end: true, arr: true });
    l.at = T0 + MIN;
    let out = m.receive(&bea, 1, Payload::Loc(l.clone()), T0 + MIN, true);
    assert_eq!(events(&out), vec![MapEvent::FriendArrived { who: bea.clone(), name: String::new() }]);
    // An older fix from another device doesn't replace a newer one.
    let mut old = l.clone();
    old.at = T0;
    old.la = 1.0;
    m.receive(&bea, 2, Payload::Loc(old), T0 + MIN, true);
    assert_eq!(m.view(T0, &|_| "Bea".into()).friends[0].lat, Some(37.77));
    m.receive(&bea, 1, Payload::Stop, T0 + 2 * MIN, true);
    assert!(m.view(T0, &|_| "Bea".into()).friends.is_empty());
}

#[test]
fn places_and_footprint_stay_local() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, Share { place_names: true, ..share(ShareMode::Precise) }, T0).unwrap();
    let (id, _) = m.add_place("Home", PlaceKind::Home, 37.7700, -122.4500, None, T0).unwrap();
    let mut all = vec![];
    for i in 0..=12u64 {
        all.extend(m.fix(fix(37.7700, -122.4500 + (i % 2) as f64 * 0.0002, T0 + i * MIN), T0 + i * MIN));
    }
    let l = locs(&all, &bea);
    assert_eq!(l[0].pl.as_deref(), Some("Home"));
    assert_eq!(m.visits(10).len(), 1);
    assert_eq!(m.visits(10)[0].place.as_deref(), Some("Home"));
    assert!(!m.state.footprint.is_empty());
    // Nothing about visits or the footprint ever goes out.
    for o in &all {
        if let Out::Send { payload, .. } = o {
            let json = serde_json::to_string(payload).unwrap();
            assert!(!json.contains("visit") && !json.contains("foot"), "{json}");
        }
    }
    m.add_place("Home", PlaceKind::Home, 37.80, -122.40, None, T0).unwrap();
    assert_eq!(m.state.places.len(), 1, "one home");
    assert!(m.remove_place(&id).is_empty(), "already replaced");
    assert!(m.add_place("", PlaceKind::Custom, 1.0, 1.0, None, T0).is_err());
}

fn own(out: &[Out]) -> Vec<Payload> {
    out.iter()
        .filter_map(|o| match o {
            Out::Own(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn one_device_sends_our_location() {
    let bea = a("bea");
    // The phone: the source by default, claiming it when the map goes on.
    let mut phone = FriendMap::new(MapState::default(), Timings::default());
    assert_eq!(own(&phone.set_enabled(true, T0)), vec![Payload::Claim { at: T0, rules: true }]);
    phone.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    assert_eq!(locs(&phone.fix(fix(37.77, -122.45, T0), T0), &bea).len(), 1);
    // The Mac: not unless chosen. It captures nothing and sends nothing.
    let mut mac = FriendMap::new(MapState::default(), Timings::default());
    mac.default_source = false;
    assert!(own(&mac.set_enabled(true, T0)).is_empty());
    mac.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    assert_eq!(mac.capture(T0), Capture::Off);
    assert!(sent_to(&mac.fix(fix(37.70, -122.40, T0), T0 + S), &bea).is_empty());
    assert!(!mac.view(T0, &|_| String::new()).source);

    // The Mac opts in: it claims; the phone stops and hands over, without
    // telling Bea to forget us.
    let out = mac.set_source(true, T0 + MIN);
    let claim = own(&out);
    assert_eq!(claim, vec![Payload::Claim { at: T0 + MIN, rules: true }]);
    assert_eq!(locs(&out, &bea).len(), 1, "it shares as set here at once");
    let handed = phone.receive_own(claim[0].clone(), T0 + MIN);
    assert!(sent_to(&handed, &bea).is_empty(), "no stop to Bea");
    let Some(Payload::Handoff { at, shares, .. }) = own(&handed).pop() else { panic!("{handed:?}") };
    assert_eq!((at, shares.contains_key(&bea)), (T0 + MIN, true));
    assert!(!phone.is_source());
    assert_eq!(phone.capture(T0 + MIN), Capture::Off);
    assert!(sent_to(&phone.fix(fix(37.80, -122.41, T0 + 2 * MIN), T0 + 2 * MIN), &bea).is_empty());
    // A stale claim (older than ours) changes nothing.
    assert!(mac.receive_own(Payload::Claim { at: T0, rules: true }, T0 + MIN).is_empty());
    assert!(mac.is_source());
    // The handover: the Mac shares as the phone did.
    mac.state.shares.clear();
    mac.receive_own(own(&handed).pop().unwrap(), T0 + MIN);
    assert_eq!(mac.state.shares.get(&bea), Some(&share(ShareMode::Precise)));
    // An old handover (not for our claim) is ignored.
    assert!(mac.receive_own(Payload::Handoff { at: T0, shares: Default::default(), trip: None, frozen_at: Default::default(), rules: None }, T0 + MIN).is_empty());
    assert!(mac.state.shares.contains_key(&bea));

    // Stopping the source by hand tells friends, as stopping sharing does.
    let out = mac.set_source(false, T0 + 3 * MIN);
    assert_eq!(sent_to(&out, &bea), vec![Payload::Stop]);
}

/// A network that blocks the weather (an airplane's) isn't asked every
/// five minutes all flight: each failure doubles the wait, to an hour.
#[test]
fn weather_backs_off_while_it_fails() {
    let bea = a("bea");
    let mut m = on();
    m.fix(fix(37.7700, -122.4500, T0), T0);
    let asks = |out: &[Out]| out.iter().filter(|o| matches!(o, Out::Weather { .. })).count();
    let out = m.set_share(&bea, Share { weather: true, ..share(ShareMode::Approximate) }, T0).unwrap();
    let mut asked = vec![];
    if asks(&out) > 0 {
        asked.push(0);
        m.weather_failed();
    }
    let mut t = T0;
    for _ in 0..(5 * 60) {
        t += MIN;
        if asks(&m.tick(t)) > 0 {
            asked.push((t - T0) / MIN);
            m.weather_failed();
        }
    }
    let gaps: Vec<u64> = asked.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() >= 4, "{asked:?}");
    assert_eq!(&gaps[..4], &[10, 20, 40, 60], "{asked:?}");
    assert!(gaps.iter().all(|g| *g <= 60));
    // Once it comes, back to the usual.
    m.set_weather(crate::friend_map::wire::Weather { t: 12.0, c: 3 }, 37.8, -122.5, t);
    assert_eq!(m.weather_fails, 0);
}

#[test]
fn blocking_someone_ends_sharing_with_them() {
    let (bea, cal) = (a("bea"), a("cal"));
    let mut m = on();
    m.default_source = true;
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m.set_share(&cal, share(ShareMode::Precise), T0).unwrap();
    m.tick(T0 + S);
    assert!(m.drop_blocked(&[a("dee")], T0 + 2 * S).is_empty(), "nobody of ours: nothing to do");
    let out = m.drop_blocked(&[bea.clone()], T0 + 2 * S);
    assert_eq!(sent_to(&out, &bea), vec![Payload::Stop], "told once that we stopped, with no location");
    assert_eq!(m.mode_for(&bea, T0 + 2 * S), None);
    assert_eq!(m.mode_for(&cal, T0 + 2 * S), Some(ShareMode::Precise), "others keep theirs");
    let later = T0 + 30 * MIN;
    let mut out = m.fix(fix(37.80, -122.40, later), later);
    out.extend(m.drop_blocked(&[bea.clone()], later));
    out.extend(m.tick(later + S));
    assert!(sent_to(&out, &bea).is_empty(), "and nothing after: {out:?}");
    assert!(!locs(&out, &cal).is_empty());
}

#[test]
fn blocking_someone_takes_them_off_a_trip() {
    let (bea, cal) = (a("bea"), a("cal"));
    let mut m = on();
    m.default_source = true;
    m.fix(fix(37.77, -122.45, T0), T0);
    m.start_trip(TripDest::Place { name: "Park".into(), lat: 37.8, lon: -122.4 }, [bea.clone(), cal.clone()].into(), T0).unwrap();
    m.tick(T0 + S);
    let out = m.drop_blocked(&[bea.clone()], T0 + 2 * S);
    assert_eq!(sent_to(&out, &bea), vec![Payload::Stop]);
    assert!(m.state.trip.is_some(), "the trip goes on for the other");
    m.drop_blocked(&[cal.clone()], T0 + 3 * S);
    assert!(m.state.trip.is_none(), "nobody left to see it");
}

/// What may wake a friend's phones: what they'd want to know at once, and
/// nothing that goes by itself.
#[test]
fn only_moments_are_urgent() {
    use super::urgency::Carry;
    let bea = a("bea");
    let carries = |out: &[Out]| out.iter().filter_map(|o| if let Out::Send { carry, .. } = o { Some(*carry) } else { None }).collect::<Vec<_>>();
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    assert_eq!(carries(&m.set_share(&bea, share(ShareMode::Precise), T0).unwrap()), [Carry::Quiet]);
    assert_eq!(carries(&m.fix(fix(37.78, -122.45, T0 + MIN), T0 + MIN)), [Carry::Quiet], "a move");
    assert_eq!(carries(&m.tick(T0 + 12 * MIN)), [Carry::Quiet], "a heartbeat");
    assert_eq!(carries(&m.buzz(&bea, T0 + 12 * MIN).unwrap()), [Carry::Urgent]);
    // While she looks: for now or never. Then once, kept, where we ended up.
    let t = T0 + 13 * MIN;
    m.receive(&bea, 1, Payload::Watch { on: true }, t, true);
    assert_eq!(carries(&m.fix(fix(37.7801, -122.45, t + 6 * S), t + 6 * S)), [Carry::Now]);
    let out = m.receive(&bea, 1, Payload::Watch { on: false }, t + 8 * S, true);
    assert_eq!((carries(&out), locs(&out, &bea)[0].lv), (vec![Carry::Quiet], false));
    assert!(carries(&m.tick(t + 60 * S)).is_empty());
    // A trip: its start and its end, not the way.
    let t = T0 + 20 * MIN;
    let spot = TripDest::Place { name: "Café".into(), lat: 37.80, lon: -122.45 };
    assert_eq!(carries(&m.start_trip(spot, [bea.clone()].into(), t).unwrap()), [Carry::Urgent]);
    assert_eq!(carries(&m.fix(fix(37.785, -122.45, t + 5 * MIN), t + 5 * MIN)), [Carry::Quiet]);
    let out = m.fix(fix(37.80, -122.45, t + 9 * MIN), t + 9 * MIN);
    assert!(locs(&out, &bea)[0].tr.as_ref().unwrap().arr && carries(&out)[0] == Carry::Urgent, "{out:?}");
    assert_eq!(carries(&m.set_share(&bea, Share::default(), t + 10 * MIN).unwrap()), [Carry::Urgent], "a stop");
    // Looking at someone's is for now, too.
    let mut m = on();
    m.receive(&bea, 1, Payload::Ghost, T0, true);
    assert_eq!(carries(&m.watch(&bea, true, T0)), [Carry::Now]);
}

/// Two friends looking for two hours: each is live all the way.
#[test]
fn live_lasts() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    m.fix(fix(37.77, -122.45, T0), T0);
    for f in [&bea, &cy] {
        m.set_share(f, share(ShareMode::Precise), T0).unwrap();
    }
    let mut last = 0;
    for i in 1..=(2 * 3600 / 5) {
        let t = T0 + i * 5 * S;
        if i % 6 == 1 {
            for f in [&bea, &cy] {
                m.receive(f, 1, Payload::Watch { on: true }, t, true);
            }
        }
        let out = m.fix(fix(37.77 + (i % 7) as f64 * 0.00001, -122.45, t), t);
        if !locs(&out, &bea).is_empty() && !locs(&out, &cy).is_empty() {
            assert!(t - last <= 15 * S || last == 0, "a gap of {} s after {} min", (t - last) / S, (t - T0) / MIN);
            last = t;
        }
    }
    assert!(T0 + 2 * 60 * MIN - last <= 15 * S);
}
