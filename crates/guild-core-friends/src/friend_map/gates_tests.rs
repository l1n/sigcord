use super::super::places::PlaceKind;
use super::super::trip::TripDest;
use super::super::wire::{self, Loc};
use super::super::{MapEvent, MapState, Timings};
use super::*;
use proptest::prelude::*;

const S: u64 = 1_000;
const MIN: u64 = 60 * S;
const HOUR: u64 = 60 * MIN;
const T0: u64 = 1_765_000_000_000;
/// The demo's: by the Palace of Fine Arts' lagoon.
const HOME: (f64, f64) = (37.80195, -122.44770);
const LISBON: (f64, f64) = (38.7139, -9.1394);

fn a(s: &str) -> Aci {
    Aci::new(s)
}
fn on() -> FriendMap {
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.set_enabled(true, T0);
    m
}
fn share(mode: ShareMode) -> Share {
    Share { mode: Some(mode), place_names: true, weather: true, ..Default::default() }
}
/// `n` and `e` metres from home.
fn off(n: f64, e: f64) -> (f64, f64) {
    (HOME.0 + n / 111_195.0, HOME.1 + e / 111_195.0 / HOME.0.to_radians().cos())
}
fn fix(p: (f64, f64), at: u64) -> Fix {
    Fix { lat: p.0, lon: p.1, acc: 8.0, at, speed: Some(1.2), heading: Some(90.0), battery: Some(77), charging: true }
}
fn heard(p: (f64, f64), at: u64, m: WireMode) -> Payload {
    Payload::Loc(Loc { m, la: p.0, lo: p.1, ac: 8, at, bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false })
}
fn home(show: Instead, m: &mut FriendMap, now: u64) -> Vec<Out> {
    m.set_area(&Spot::New { name: "Home".into(), lat: HOME.0, lon: HOME.1 }, None, Some(show), now).unwrap()
}
fn name(a: &Aci) -> String {
    a.0[..1].to_uppercase() + &a.0[1..]
}

/// Deliver what's sent, as the network would, and give what went to `to`.
fn go(m: &mut FriendMap, out: Vec<Out>, to: &Aci, now: u64) -> Vec<Payload> {
    let mut got = vec![];
    for o in out {
        if let Out::Send { to: t, payload, .. } = o {
            m.sent(&t, &payload, now, true);
            if &t == to {
                got.push(payload);
            }
        }
    }
    got
}
fn at(m: &mut FriendMap, p: (f64, f64), to: &Aci, now: u64) -> Vec<Payload> {
    let out = m.fix(fix(p, now), now);
    go(m, out, to, now)
}
fn modes(p: &[Payload]) -> Vec<&'static str> {
    p.iter()
        .map(|p| match p {
            Payload::Loc(l) if l.m == WireMode::Precise => "precise",
            Payload::Loc(l) if l.m == WireMode::Approximate => "rough",
            Payload::Loc(_) => "frozen",
            Payload::Stop => "stop",
            Payload::Ghost => "ghost",
            _ => "other",
        })
        .collect()
}
fn own(out: &[Out]) -> Vec<Payload> {
    out.iter().filter_map(|o| if let Out::Own(p) = o { Some(p.clone()) } else { None }).collect()
}
fn seen(m: &FriendMap, who: &Aci, now: u64) -> super::super::shape::SeenAs {
    m.seen_as(who, name(who), (a("me"), "Me".into()), None, now)
}

#[test]
fn nothing_changes_until_its_set_up() {
    let bea = a("bea");
    let mut m = on();
    let out = m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    assert!(own(&out).is_empty());
    assert_eq!(modes(&at(&mut m, HOME, &bea, T0 + S)), ["precise"]);
    let v = m.view(T0 + S, &name);
    assert!(v.shares[0].rule.is_none() && !v.shares[0].close && v.gates.close.is_empty() && v.gates.areas.is_empty() && v.gates.note.is_none());
    let s = m.state.gates.rules.clone();
    assert!(s.is_none() && serde_json::from_str::<Rules>("{}").unwrap() == s);
}

/// In an area someone who isn't close gets one rough spot, the same from
/// everywhere in it, with nothing that says we've settled; a close friend,
/// what we share.
#[test]
fn roughly_in_an_area() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m.set_share(&cy, share(ShareMode::Precise), T0).unwrap();
    m.set_close(&cy, true, T0);
    home(Instead::Approximate, &mut m, T0);
    assert_eq!(modes(&at(&mut m, off(3_000.0, 0.0), &bea, T0 + S)), ["precise"]);
    // Coming home: nothing at once, so the moment doesn't show.
    let t = T0 + MIN;
    assert!(at(&mut m, HOME, &bea, t).is_empty());
    let mut rough = vec![];
    for i in 1..60 {
        let t = t + i * MIN;
        rough.extend(at(&mut m, off((i % 9) as f64 * 40.0 - 160.0, (i % 5) as f64 * 40.0 - 80.0), &bea, t));
    }
    assert!(rough.len() >= 5, "{rough:?}");
    let spots: BTreeSet<String> = rough
        .iter()
        .map(|p| {
            let Payload::Loc(l) = p else { panic!("{p:?}") };
            assert!(l.m == WireMode::Approximate && l.bt.is_none() && !l.ch && l.wx.is_none() && l.pl.is_none() && l.sp.is_none() && l.tr.is_none());
            format!("{} {} {}", l.la, l.lo, l.ac)
        })
        .collect();
    assert_eq!(spots.len(), 1);
    let t = t + HOUR;
    assert_eq!(m.view(t, &name).shares.iter().map(|s| s.rule.as_deref()).collect::<Vec<_>>(), [Some("Only roughly for now: you're in a protected area"), None]);
    assert_eq!(m.given_mode(&cy, t), Some(ShareMode::Precise));
    // Out again: exactly, but only well out of it.
    assert_eq!(modes(&at(&mut m, off(3_000.0, 0.0), &bea, t)), ["precise"]);
}

/// Driving through one leaves a gap of a minute or two, as any phone does.
#[test]
fn passing_through_doesnt_show() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    home(Instead::Approximate, &mut m, T0);
    let mut got = vec![];
    for i in 0..30u64 {
        got.extend(at(&mut m, off(-6_000.0 + i as f64 * 400.0, 0.0), &bea, T0 + (i + 1) * 20 * S));
    }
    assert!(got.len() > 5 && modes(&got).iter().all(|x| *x == "precise"), "{:?}", modes(&got));
}

/// A phone lying at an area's edge, its fixes wandering, doesn't go in and out.
#[test]
fn the_edge_doesnt_flap() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    home(Instead::Approximate, &mut m, T0);
    let area = m.state.gates.rules.areas.values().next().unwrap().clone();
    let edge = |more: f64| {
        let c = area.middle();
        (c.0 + (area.reach_m() + more) / 111_195.0, c.1)
    };
    at(&mut m, edge(500.0), &bea, T0 + S);
    let mut got = vec![];
    for i in 1..200u64 {
        got.extend(at(&mut m, edge(if i % 2 == 0 { -60.0 } else { 60.0 }), &bea, T0 + i * MIN));
    }
    let changes = modes(&got).windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes <= 1, "{:?}", modes(&got));
    // A fix that may be inside counts as inside.
    let mut m2 = on();
    m2.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m2.state.gates.rules = m.state.gates.rules.clone();
    let out = m2.fix(Fix { acc: 900.0, ..fix(edge(800.0), T0 + S) }, T0 + S);
    assert_eq!(modes(&go(&mut m2, out, &bea, T0 + S)), ["rough"]);
}

/// Nothing goes out: no Stop either, so it's a phone that isn't heard from.
#[test]
fn nothing_in_an_area() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    home(Instead::Nothing, &mut m, T0);
    assert_eq!(modes(&at(&mut m, off(3_000.0, 0.0), &bea, T0 + S)), ["precise"]);
    let mut got = vec![];
    for i in 1..120 {
        got.extend(at(&mut m, HOME, &bea, T0 + i * MIN));
    }
    // Neither their map coming on, nor their looking, brings anything.
    let t = T0 + 2 * HOUR;
    for p in [heard(HOME, t, WireMode::Precise), Payload::Watch { on: true }] {
        let out = m.receive(&bea, 1, p, t, true);
        got.extend(go(&mut m, out, &bea, t));
    }
    assert!(got.is_empty(), "{got:?}");
    assert_eq!(m.capture(t), super::super::Capture::Background, "not live for someone who gets nothing");
    let s = seen(&m, &bea, t);
    assert_eq!((s.line.as_str(), s.pin.as_ref().unwrap().at), ("Bea sees where you were 1 h ago, and nothing newer.", T0 + S));
    assert_eq!(s.pin.unwrap().status.unwrap().line, "Out of reach");
    // Stopping still reaches them.
    let out = m.set_share(&bea, Share::default(), t).unwrap();
    assert_eq!(modes(&go(&mut m, out, &bea, t)), ["stop"]);
}

/// Protecting home while there takes back what they've got of it.
#[test]
fn a_new_rule_takes_back_what_it_forbids() {
    let bea = a("bea");
    for show in [Instead::Approximate, Instead::Nothing] {
        let mut m = on();
        m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
        at(&mut m, HOME, &bea, T0 + S);
        let out = home(show, &mut m, T0 + 2 * S);
        let got = go(&mut m, out, &bea, T0 + 2 * S);
        assert_eq!(modes(&got), [if show == Instead::Nothing { "stop" } else { "rough" }]);
        // Once: another rule that changes nothing for them says nothing.
        let out = m.set_city(Some(show), T0 + 3 * S);
        assert!(go(&mut m, out, &bea, T0 + 3 * S).is_empty());
        // No longer protected: at once as shared.
        m.set_city(None, T0 + 4 * S);
        let id = m.state.gates.rules.areas.keys().next().unwrap().clone();
        let out = m.set_area(&Spot::Area(id), None, None, T0 + 5 * S).unwrap();
        assert_eq!(modes(&go(&mut m, out, &bea, T0 + 5 * S)), ["precise"]);
    }
    // One that doesn't go is tried again.
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    at(&mut m, HOME, &bea, T0 + S);
    let out = home(Instead::Nothing, &mut m, T0 + 2 * S);
    assert!(out.iter().any(|o| matches!(o, Out::Send { payload: Payload::Stop, .. })));
    m.sent(&bea, &Payload::Stop, T0 + 2 * S, false);
    let json = serde_json::to_string(&m.state).unwrap();
    let mut m = FriendMap::new(serde_json::from_str(&json).unwrap(), Timings::default());
    let out = m.tick(T0 + MIN);
    assert_eq!(modes(&go(&mut m, out, &bea, T0 + MIN)), ["stop"]);
    let out = m.tick(T0 + 2 * MIN);
    assert!(go(&mut m, out, &bea, T0 + 2 * MIN).is_empty());
}

/// Where exact locations stop, whichever way we come, circles a point that
/// isn't the place; and the place is always well within.
#[test]
fn the_edge_doesnt_point_at_the_place() {
    let mut far = 0;
    for _ in 0..200 {
        let mut m = on();
        home(Instead::Approximate, &mut m, T0);
        let x = m.state.gates.rules.areas.values().next().unwrap();
        let d = geo::distance_m(x.middle(), HOME);
        assert!(d + f64::from(x.radius_m) + MARGIN_M <= x.reach_m() + 1.0, "{d}");
        far += usize::from(d > 200.0);
        // The same spot protected again has the same edge.
        let was = x.off;
        let id = m.state.gates.rules.areas.keys().next().unwrap().clone();
        m.set_area(&Spot::Area(id), None, None, T0 + S).unwrap();
        home(Instead::Nothing, &mut m, T0 + 2 * S);
        assert_eq!(m.state.gates.rules.areas.len(), 1);
        assert_eq!(m.state.gates.rules.areas.values().next().unwrap().off, was);
    }
    assert!(far > 150, "{far}");
}

#[test]
fn only_in_the_same_city() {
    let bea = a("bea");
    let with = |city: City| {
        let mut m = on();
        m.set_share_as(&bea, share(ShareMode::Precise), Some(PersonRules { close: false, city }), T0).unwrap();
        m
    };
    let mut m = with(City::Nothing);
    // Nothing from them: no telling, so nothing goes.
    assert!(at(&mut m, HOME, &bea, T0 + S).is_empty());
    assert_eq!(m.view(T0 + S, &name).shares[0].rule.as_deref(), Some("Nothing new for now: no telling if you're in the same city"));
    assert_eq!(seen(&m, &bea, T0 + S).line, "Bea doesn't see you on their map.");
    let hears = |m: &mut FriendMap, p: Payload, t: u64| {
        let out = m.receive(&bea, 1, p, t, true);
        modes(&go(m, out, &bea, t))
    };
    assert!(hears(&mut m, Payload::Ghost, T0 + 2 * S).is_empty(), "a ghost doesn't say");
    assert!(hears(&mut m, heard(HOME, T0, WireMode::Frozen), T0 + 3 * S).is_empty(), "nor does a frozen spot");
    assert!(hears(&mut m, heard(LISBON, T0, WireMode::Precise), T0 + 4 * S).is_empty());
    assert_eq!(m.view(T0 + 4 * S, &name).shares[0].rule.as_deref(), Some("Nothing new for now: you're not in the same city"));
    assert_eq!(hears(&mut m, heard(off(9_000.0, 0.0), T0 + 5 * S, WireMode::Precise), T0 + 5 * S), ["precise"]);
    // At home all evening and night, their phone repeats what it said, and we
    // both stay.
    for i in 1..=9 * 6 {
        let now = T0 + 6 * S + i * 10 * MIN;
        assert_eq!(hears(&mut m, heard(off(9_000.0, 0.0), T0 + 5 * S, WireMode::Precise), now).iter().filter(|x| **x != "precise").count(), 0);
        assert!(m.is_near(&bea, now), "after {} min", i * 10);
    }
    // The same one for longer than a day isn't where they are.
    {
        let mut m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
        let day = |m: &mut FriendMap, from: u64, to: u64| (from..=to).step_by(10).map(|i| hears(m, heard(off(9_000.0, 0.0), T0 + 5 * S, WireMode::Precise), T0 + 6 * S + i * MIN)).collect::<Vec<_>>();
        day(&mut m, 550, 24 * 60 - 10);
        assert!(m.is_near(&bea, T0 + 6 * S + (24 * 60 - 10) * MIN));
        assert!(day(&mut m, 24 * 60 + 10, 25 * 60).iter().all(|got| got.is_empty()));
        assert!(!m.is_near(&bea, T0 + 6 * S + 25 * 60 * MIN));
    }
    let last_word = T0 + 6 * S + 540 * MIN;
    // Half a day of silence, and we can't tell again.
    let got: Vec<Payload> = (541..1400).flat_map(|i| at(&mut m, off(0.0, (i % 2) as f64 * 300.0), &bea, T0 + i * MIN)).collect();
    let Some(Payload::Loc(last)) = got.last() else { panic!() };
    assert!((last_word + 700 * MIN..=last_word + 721 * MIN).contains(&last.at), "{}", (last.at - last_word) / MIN);
    // A rough one counts, by how far off it may be.
    let (la, lo, ac) = geo::approximate(HOME.0, HOME.1);
    let Payload::Loc(l) = heard((la, lo), T0 + 1401 * MIN, WireMode::Approximate) else { panic!() };
    assert_eq!(hears(&mut m, Payload::Loc(Loc { ac, ..l }), T0 + 1401 * MIN), ["precise"]);

    let mut m = with(City::Approximate);
    assert_eq!(modes(&at(&mut m, HOME, &bea, T0 + S)), ["rough"]);
    // By default for everyone but close friends, and off for one.
    let mut m = with(City::Usual);
    m.set_city(Some(Instead::Nothing), T0);
    assert!(at(&mut m, HOME, &bea, T0 + S).is_empty());
    let out = m.set_close(&bea, true, T0 + 2 * S);
    assert_eq!(modes(&go(&mut m, out, &bea, T0 + 2 * S)), ["precise"]);
    let mut m = with(City::Off);
    m.set_city(Some(Instead::Nothing), T0);
    assert_eq!(modes(&at(&mut m, HOME, &bea, T0 + S)), ["precise"]);
}

/// A ghost and a frozen spot say nothing of where we are, so no rule moves
/// them, which would; but a spot that's protected isn't frozen at.
#[test]
fn ghosts_and_frozen_spots() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    at(&mut m, off(4_000.0, 0.0), &bea, T0);
    let out = m.set_share(&bea, share(ShareMode::Ghost), T0).unwrap();
    assert_eq!(modes(&go(&mut m, out, &bea, T0)), ["ghost"]);
    let out = m.set_share(&cy, share(ShareMode::Frozen), T0).unwrap();
    assert_eq!(modes(&go(&mut m, out, &cy, T0)), ["frozen"]);
    m.set_city(Some(Instead::Nothing), T0);
    let mut out = home(Instead::Nothing, &mut m, T0);
    out.extend(m.fix(fix(HOME, T0 + S), T0 + S));
    out.extend(m.tick(T0 + HOUR));
    assert!(out.iter().all(|o| !matches!(o, Out::Send { .. })), "{out:?}");
    let e = m.set_share(&bea, share(ShareMode::Frozen), T0 + HOUR).unwrap_err();
    assert!(e.contains("protected"), "{e}");
    assert_eq!(m.state.shares[&bea].mode, Some(ShareMode::Ghost), "as it was");
    m.set_share_as(&bea, share(ShareMode::Frozen), Some(PersonRules { close: true, city: City::Usual }), T0 + HOUR).unwrap();
    // Frozen there before it was protected: taken back.
    let mut m = on();
    at(&mut m, HOME, &bea, T0);
    let out = m.set_share(&bea, share(ShareMode::Frozen), T0).unwrap();
    go(&mut m, out, &bea, T0);
    let out = home(Instead::Approximate, &mut m, T0 + S);
    let got = go(&mut m, out, &bea, T0 + S);
    let Some(Payload::Loc(l)) = got.last() else { panic!("{got:?}") };
    assert!(l.m == WireMode::Frozen && l.ac > 1_000 && geo::distance_m((l.la, l.lo), HOME) > 1.0);
}

/// Setting out where a rule holds is asked about; kept to, the trip hides
/// what the rule does, its end too.
#[test]
fn a_trip_keeps_to_the_rules_unless_told() {
    let (bea, cy) = (a("bea"), a("cy"));
    let place = |p: (f64, f64)| TripDest::Place { name: "Home".into(), lat: p.0, lon: p.1 };
    let mut m = on();
    m.set_close(&cy, true, T0);
    at(&mut m, off(5_000.0, 0.0), &bea, T0);
    let to: BTreeSet<Aci> = [bea.clone(), cy.clone()].into();
    assert!(m.trip_ask(&place(HOME), &to, T0, &name).is_none());
    home(Instead::Approximate, &mut m, T0);
    assert!(m.trip_ask(&place(off(9_000.0, 0.0)), &to, T0, &name).is_none(), "nothing in the way");
    assert!(m.trip_ask(&place(HOME), &[cy.clone()].into(), T0, &name).is_none());
    let ask = m.trip_ask(&place(HOME), &to, T0, &name).unwrap();
    assert_eq!(ask.title, "Show Bea the whole way?");
    assert!(ask.text.starts_with("You're going to a protected area."), "{}", ask.text);

    let run = |open: bool| {
        let mut m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
        let out = m.start_trip_as(place(HOME), to.clone(), open, T0 + S).unwrap();
        let mut got = go(&mut m, out, &bea, T0 + S);
        let mut arrived = false;
        for i in 1..=50u64 {
            let t = T0 + i * 40 * S;
            let out = m.fix(fix(off(5_000.0 - i as f64 * 100.0, 0.0), t), t);
            arrived |= out.iter().any(|o| matches!(o, Out::Event(MapEvent::Arrived { .. })));
            got.extend(go(&mut m, out, &bea, t));
        }
        assert!(arrived);
        got
    };
    let kept = run(false);
    for p in &kept {
        let json = serde_json::to_string(p).unwrap();
        assert!(!json.contains("Home") && !json.contains("\"d\"") && !json.contains("eta") && !json.contains("arr"), "{json}");
        if let Payload::Loc(l) = p {
            assert!(l.m != WireMode::Precise || geo::distance_m((l.la, l.lo), HOME) > 250.0);
        }
    }
    assert!(kept.iter().any(|p| matches!(p, Payload::Loc(l) if l.tr.as_ref().is_some_and(|t| t.n == "somewhere"))));
    let open = run(true);
    assert!(open.iter().any(|p| matches!(p, Payload::Loc(l) if l.tr.as_ref().is_some_and(|t| t.arr && t.n == "Home"))));
}

/// A trip to where we already are ends as it begins (a phone's fix can be
/// a little ahead of its clock). Whoever has a frozen spot or a ghost from
/// us gets that again after it, and isn't left with where we are.
#[test]
fn a_trip_over_at_once_leaves_no_exact_spot() {
    let bea = a("bea");
    for mode in [ShareMode::Frozen, ShareMode::Ghost, ShareMode::Approximate] {
        let mut m = on();
        at(&mut m, HOME, &bea, T0 + MIN);
        let share = Share { frozen: (mode == ShareMode::Frozen).then(|| off(2_500.0, 0.0)), ..share(mode) };
        let out = m.set_share(&bea, share, T0).unwrap();
        go(&mut m, out, &bea, T0);
        let dest = TripDest::Place { name: "Home".into(), lat: HOME.0, lon: HOME.1 };
        let out = m.start_trip(dest, [bea.clone()].into(), T0 + S).unwrap();
        let got = go(&mut m, out, &bea, T0 + S);
        assert!(matches!(&got[0], Payload::Loc(l) if l.tr.as_ref().is_some_and(|t| t.arr)), "{got:?}");
        let last = got.last().unwrap();
        assert!(!matches!(last, Payload::Loc(l) if l.m == WireMode::Precise), "{mode:?}: left with {last:?}");
        // Once is enough.
        assert!(at(&mut m, HOME, &bea, T0 + 2 * MIN).is_empty());
    }
}

/// A Stop that didn't get through is owed until something does, though we
/// start sharing with them again before its next try, and whether the app
/// was closed in between or not.
#[test]
fn a_stop_that_failed_is_still_owed() {
    let (bea, cy) = (a("bea"), a("cy"));
    for restart in [false, true] {
        let mut m = on();
        let trip = |m: &mut FriendMap, to: &Aci, now| m.start_trip(TripDest::Place { name: "Far".into(), lat: 38.9, lon: -122.4 }, [to.clone()].into(), now).unwrap();
        let out = trip(&mut m, &bea, T0);
        go(&mut m, out, &bea, T0);
        assert_eq!(modes(&at(&mut m, HOME, &bea, T0 + S)), ["precise"]);
        // Nothing while we're in different cities, and that fails to go.
        let out = m.set_city(Some(Instead::Nothing), T0 + 2 * S);
        assert!(out.iter().any(|o| matches!(o, Out::Send { to, payload: Payload::Stop, .. } if *to == bea)));
        m.sent(&bea, &Payload::Stop, T0 + 2 * S, false);
        // Off the trip, and shared with by choice, which the rule holds.
        let out = trip(&mut m, &cy, T0 + 3 * S);
        assert!(go(&mut m, out, &bea, T0 + 3 * S).is_empty(), "its next try isn't due");
        let out = m.set_share(&bea, share(ShareMode::Precise), T0 + 4 * S).unwrap();
        assert!(go(&mut m, out, &bea, T0 + 4 * S).is_empty());
        if restart {
            m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
        }
        let out = m.tick(T0 + HOUR);
        assert_eq!(modes(&go(&mut m, out, &bea, T0 + HOUR)), ["stop"], "restart: {restart}");
        // Once is enough.
        let out = m.tick(T0 + 2 * HOUR);
        assert!(go(&mut m, out, &bea, T0 + 2 * HOUR).is_empty());
    }
}

/// The app closed for good with a Stop on its way (offline, say): it goes
/// once we're open again, whether we share nothing now or a rule holds it.
#[test]
fn a_stop_the_app_died_on_still_goes() {
    let bea = a("bea");
    for rule in [false, true] {
        let mut m = on();
        let out = m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
        go(&mut m, out, &bea, T0);
        assert_eq!(modes(&at(&mut m, HOME, &bea, T0 + S)), ["precise"]);
        let out = if rule { m.set_city(Some(Instead::Nothing), T0 + MIN) } else { m.set_share(&bea, Share { mode: None, ..share(ShareMode::Precise) }, T0 + MIN).unwrap() };
        assert!(out.iter().any(|o| matches!(o, Out::Send { to, payload: Payload::Stop, .. } if *to == bea)), "rule: {rule}");
        // Saved as it left, and never heard how it went.
        let again = |m: &FriendMap| FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
        m = again(&m);
        // Twice, even.
        let out = m.tick(T0 + 2 * MIN);
        assert!(out.iter().any(|o| matches!(o, Out::Send { payload: Payload::Stop, .. })));
        m = again(&m);
        let out = m.tick(T0 + 3 * MIN);
        assert_eq!(modes(&go(&mut m, out, &bea, T0 + 3 * MIN)), ["stop"], "rule: {rule}");
        // It went: that's all.
        m = again(&m);
        let out = m.tick(T0 + HOUR);
        assert!(go(&mut m, out, &bea, T0 + HOUR).is_empty(), "rule: {rule}");
    }
}

/// The app closed for good with an exact location on its way: they may have
/// it, so should we share nothing by the next start, or a rule hold it, a Stop
/// goes, once.
#[test]
fn a_location_the_app_died_on_is_taken_back() {
    let bea = a("bea");
    for rule in [false, true] {
        let mut m = on();
        let out = m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
        go(&mut m, out, &bea, T0);
        let out = m.fix(fix(HOME, T0 + S), T0 + S);
        assert!(m.leave(&out, T0 + S));
        assert!(out.iter().any(|o| matches!(o, Out::Send { to, payload: Payload::Loc(_), .. } if *to == bea)));
        // Saved as it left, and never heard how it went.
        let again = |m: &FriendMap| FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
        m = again(&m);
        let out = if rule { m.set_city(Some(Instead::Nothing), T0 + MIN) } else { m.set_share(&bea, Share { mode: None, ..share(ShareMode::Precise) }, T0 + MIN).unwrap() };
        assert_eq!(modes(&go(&mut m, out, &bea, T0 + MIN)), ["stop"], "rule: {rule}");
        assert!(m.state.leaving.is_empty());
        m = again(&m);
        let out = m.tick(T0 + HOUR);
        assert!(go(&mut m, out, &bea, T0 + HOUR).is_empty(), "rule: {rule}");
    }
    // One that went, or failed to, isn't on its way any more.
    for ok in [true, false] {
        let mut m = on();
        let out = m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
        go(&mut m, out, &bea, T0);
        let out = m.fix(fix(HOME, T0 + S), T0 + S);
        m.leave(&out, T0 + S);
        assert!(m.state.leaving.contains_key(&bea));
        for o in out {
            if let Out::Send { to, payload, .. } = o {
                m.sent(&to, &payload, T0 + S, ok);
            }
        }
        assert!(m.state.leaving.is_empty(), "ok: {ok}");
    }
}

#[test]
fn other_things_that_would_tell() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut m = on();
    let (id, _) = m.add_place("Home", PlaceKind::Home, HOME.0, HOME.1, Some(1_000), T0).unwrap();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    m.set_share(&cy, share(ShareMode::Precise), T0).unwrap();
    m.set_close(&cy, true, T0);
    m.set_area(&Spot::Place(id.clone()), Some(100), Some(Instead::Approximate), T0).unwrap();
    // A sticker on the spot.
    let art = || super::super::stickers::Art::Emoji("🎉".into());
    let there = super::super::stickers::At::Spot(HOME.0, HOME.1);
    assert!(m.place_sticker(there.clone(), art(), [bea.clone(), cy.clone()].into(), 100, T0).unwrap_err().contains("protected"));
    assert!(m.place_sticker(there, art(), [cy.clone()].into(), 100, T0).is_ok());
    let (moved, _) = m.place_sticker(super::super::stickers::At::Spot(37.75, -122.40), art(), [bea.clone()].into(), 100, T0).unwrap();
    assert!(m.move_sticker(moved, HOME.0, HOME.1, T0 + S).is_err());
    // The place's own circle is wider than what's protected: its name stays.
    let area = m.state.gates.rules.areas.values().next().unwrap().clone();
    let away = (HOME.0 - area.off.1.signum() * 950.0 / 111_195.0, HOME.1);
    if !area.covers(away, 20.0) {
        let got = at(&mut m, away, &bea, T0 + MIN);
        let Some(Payload::Loc(l)) = got.last() else { panic!("{got:?}") };
        assert!(l.m == WireMode::Precise && l.pl.is_none());
    }
    // Home moves: both are protected, the old one until it's taken away.
    m.add_place("Home", PlaceKind::Home, HOME.0 + 0.1, HOME.1, None, T0 + 2 * MIN).unwrap();
    let v = m.view(T0 + 2 * MIN, &name).gates;
    assert_eq!(v.areas.iter().map(|a| (a.place.is_some(), a.show)).collect::<Vec<_>>(), [(true, "approximate"), (false, "approximate")]);
    // Blocked: no longer close, should they ever be let back.
    m.drop_blocked(&[cy.clone()], T0 + 3 * MIN);
    assert!(!m.state.gates.rules.is_close(&cy));
}

/// Two devices, and what each says to the other until neither has more.
fn talk(x: &mut FriendMap, y: &mut FriendMap, first: Vec<Out>, now: u64) -> usize {
    let mut q: Vec<(bool, Payload)> = own(&first).into_iter().map(|p| (true, p)).collect();
    let mut n = 0;
    while !q.is_empty() {
        let (to_y, p) = q.remove(0);
        n += 1;
        assert!(n < 20, "they never stop");
        let p = wire::decode(&wire::encode(&p).unwrap()).unwrap();
        let out = if to_y { y.receive_own(p, now) } else { x.receive_own(p, now) };
        q.extend(own(&out).into_iter().map(|p| (!to_y, p)));
    }
    n
}

#[test]
fn our_devices_keep_the_same_rules() {
    let (bea, cy) = (a("bea"), a("cy"));
    let mut phone = on();
    let mut mac = FriendMap::new(MapState::default(), Timings::default());
    mac.default_source = false;
    mac.set_enabled(true, T0);
    phone.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    let out = phone.fix(fix(HOME, T0), T0);
    go(&mut phone, out, &bea, T0);
    // Set on the Mac, kept by the phone, at once.
    let out = home(Instead::Nothing, &mut mac, T0 + S);
    assert!(mac.view(T0 + S, &name).gates.note.is_some());
    talk(&mut mac, &mut phone, out, T0 + S);
    assert!(mac.view(T0 + S, &name).gates.note.is_none(), "the phone said it keeps them");
    assert!(phone.quiet_to(&bea, T0 + S));
    // Different things changed on each at once: both stand.
    let (p, q) = (phone.set_close(&bea, true, T0 + 2 * S), mac.set_close(&cy, true, T0 + 2 * S));
    talk(&mut phone, &mut mac, p, T0 + 3 * S);
    talk(&mut mac, &mut phone, q, T0 + 3 * S);
    for m in [&phone, &mac] {
        assert!(m.state.gates.rules.is_close(&bea) && m.state.gates.rules.is_close(&cy));
    }
    // The same thing at the same moment: the stricter.
    let (p, q) = (phone.set_city(Some(Instead::Approximate), T0 + 4 * S), mac.set_city(Some(Instead::Nothing), T0 + 4 * S));
    talk(&mut phone, &mut mac, p, T0 + 4 * S);
    talk(&mut mac, &mut phone, q, T0 + 4 * S);
    assert!([&phone, &mac].iter().all(|m| m.state.gates.rules.city.0 == Some(Instead::Nothing)));
    phone.set_close(&bea, false, T0 + 5 * S);
    // The Mac takes over: it has the rules before it shares.
    mac.fix(fix(HOME, T0 + MIN), T0 + MIN);
    let out = mac.set_source(true, T0 + MIN);
    let mut to_bea = go(&mut mac, out.clone(), &bea, T0 + MIN);
    for p in own(&out) {
        for p in own(&phone.receive_own(p, T0 + MIN)) {
            let out = mac.receive_own(p, T0 + MIN);
            to_bea.extend(go(&mut mac, out, &bea, T0 + MIN));
        }
    }
    to_bea.extend(at(&mut mac, HOME, &bea, T0 + 2 * MIN));
    assert!(mac.state.shares.contains_key(&bea) && to_bea.is_empty(), "{to_bea:?}");
}

/// A device whose sigcord knows nothing of rules takes over: it's given only
/// what they could never object to, and gives it back as it was.
#[test]
fn an_older_device_cant_undo_them() {
    let (bea, cy, dot) = (a("bea"), a("cy"), a("dot"));
    let mut m = on();
    for f in [&bea, &cy, &dot] {
        m.set_share(f, share(ShareMode::Precise), T0).unwrap();
    }
    m.set_close(&cy, true, T0);
    m.set_share_as(&dot, share(ShareMode::Precise), Some(PersonRules { close: false, city: City::Nothing }), T0).unwrap();
    home(Instead::Approximate, &mut m, T0);
    m.start_trip(TripDest::Place { name: "Café".into(), lat: 37.75, lon: -122.4 }, [bea.clone(), cy.clone()].into(), T0).unwrap();
    // What an older build says and reads.
    let claim = |at| -> Payload { serde_json::from_str(&format!(r#"{{"t":"c","at":{at}}}"#)).unwrap() };
    let out = m.receive_own(claim(T0 + MIN), T0 + MIN);
    let Some(Payload::Handoff { shares, trip, .. }) = own(&out).pop() else { panic!("{out:?}") };
    assert_eq!(shares.iter().map(|(a, s)| (a.clone(), s.mode.unwrap(), s.place_names)).collect::<Vec<_>>(), [(bea.clone(), ShareMode::Approximate, false), (cy.clone(), ShareMode::Precise, true)]);
    assert_eq!(trip.unwrap().to, [cy.clone()].into());
    assert!(m.view(T0 + MIN, &name).gates.note.unwrap().contains("too old"));
    assert_eq!(m.state.shares[&bea].mode, Some(ShareMode::Precise), "ours are as chosen");
    // It's told again now and then, for when it's updated.
    assert!(own(&m.tick(T0 + 2 * MIN)).is_empty());
    assert!(matches!(own(&m.tick(T0 + 7 * HOUR))[..], [Payload::Rules { .. }]));
    // Taken back here: as it was, but for what was changed there.
    let mut shares = shares;
    shares.insert(cy.clone(), share(ShareMode::Ghost));
    let t = T0 + 8 * HOUR;
    m.set_source(true, t);
    let back: Payload = serde_json::from_value(serde_json::json!({"t": "h", "at": t, "shares": shares})).unwrap();
    m.receive_own(back, t);
    let modes: Vec<_> = m.state.shares.values().map(|s| s.mode.unwrap()).collect();
    assert_eq!(modes, [ShareMode::Precise, ShareMode::Ghost, ShareMode::Precise]);
    assert!(m.view(t, &name).gates.note.is_none());
}

/// As many as anyone has still fit in what our devices say to each other.
#[test]
fn a_handover_with_rules_fits() {
    let who = |i: u32| Aci::new(&format!("00000000-0000-4000-8000-{i:012}"));
    let mut m = on();
    for i in 0..150 {
        m.state.shares.insert(who(i), share(ShareMode::Precise));
        m.state.gates.rules.close.insert(who(i), (true, T0));
        m.state.gates.rules.people.insert(who(i), (City::Approximate, T0));
    }
    for i in 0..MAX_AREAS {
        m.set_area(&Spot::New { name: "A place with a name as long as they get".into(), lat: 10.0 + i as f64, lon: 20.123_456_789 }, None, Some(Instead::Nothing), T0).unwrap();
    }
    assert!(m.set_area(&Spot::New { name: String::new(), lat: 1.0, lon: 1.0 }, None, Some(Instead::Nothing), T0).is_err());
    let out = m.receive_own(Payload::Claim { at: T0 + S, rules: true }, T0 + S);
    let p = own(&out).pop().unwrap();
    assert!(wire::encode(&p).is_ok());
}

/// "How Bea sees you" is what Bea's own app shows, at every step.
#[test]
fn seen_as_they_see_it() {
    let (me, bea) = (a("me"), a("bea"));
    for show in [Instead::Approximate, Instead::Nothing] {
        let mut m = on();
        let mut hers = on();
        m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
        home(show, &mut m, T0);
        for i in 0..300u64 {
            let t = T0 + i * MIN;
            // Out, home for two hours, and out again.
            let p = off(match i { 0..60 => 7_800.0 - i as f64 * 130.0, 60..200 => 0.0, _ => (i - 200) as f64 * 130.0 }, 0.0);
            for p in at(&mut m, p, &bea, t) {
                hers.receive(&me, 1, p, t, true);
            }
            hers.tick(t);
            let (ours, theirs) = (seen(&m, &bea, t).pin, hers.view(t, &name).friends.into_iter().next());
            // (How old a rough one is, they hear at its next turn.)
            let of = |f: super::super::FriendView| (f.lat, f.lon, Some(f.at).filter(|_| show == Instead::Nothing && f.mode == "precise"), f.mode, f.battery, f.place, f.status.map(|s| (s.icon, s.line)));
            assert_eq!(ours.map(of), theirs.map(of), "{show:?} at {i}");
        }
    }
}

/// The editor shows a choice of rules as they'd get it, before it's kept.
/// The first rule of all, seen before it's kept: whoever is near is near.
#[test]
fn the_first_rule_knows_who_is_near() {
    let bea = a("bea");
    let mut m = on();
    at(&mut m, HOME, &bea, T0);
    let nothing = Some(PersonRules { close: false, city: City::Nothing });
    for (d, said) in [(1_000.0, None), (60_000.0, Some("Nothing new for now: you're not in the same city"))] {
        m.receive(&bea, 1, heard(off(0.0, d), T0 + S, WireMode::Precise), T0 + S, true);
        assert_eq!(m.person_rules(&bea, &share(ShareMode::Precise), nothing, T0 + S).now.as_deref(), said, "{d}");
        let seen = m.seen_as(&bea, name(&bea), (a("me"), "Me".into()), Some((&share(ShareMode::Precise), nothing)), T0 + S);
        assert_eq!(seen.pin.is_some(), said.is_none(), "{d}");
        m = on();
        at(&mut m, HOME, &bea, T0);
    }
}

#[test]
fn a_choice_is_seen_before_its_kept() {
    let bea = a("bea");
    let mut m = on();
    m.set_share(&bea, share(ShareMode::Precise), T0).unwrap();
    home(Instead::Nothing, &mut m, T0);
    m.set_close(&bea, true, T0);
    at(&mut m, HOME, &bea, T0 + S);
    let was = serde_json::to_string(&m.state).unwrap();
    let precise = share(ShareMode::Precise);
    for city in [City::Usual, City::Nothing, City::Approximate] {
        for close in [true, false] {
            let p = PersonRules { close, city };
            let v = m.seen_as(&bea, name(&bea), (a("me"), "Me".into()), Some((&precise, Some(p))), T0 + 2 * S);
            let said = m.person_rules(&bea, &precise, Some(p), T0 + 2 * S);
            assert_eq!(v.rule, said.now);
            assert_eq!(serde_json::to_string(&m.state).unwrap(), was);
            // And kept, it's what they have.
            let mut m = FriendMap::new(serde_json::from_str(&was).unwrap(), Timings::default());
            let mut hers = on();
            at(&mut m, HOME, &bea, T0 + S).into_iter().for_each(|p| drop(hers.receive(&a("me"), 1, p, T0 + S, true)));
            let out = m.set_share_as(&bea, precise.clone(), Some(p), T0 + 2 * S).unwrap();
            go(&mut m, out, &bea, T0 + 2 * S).into_iter().for_each(|p| drop(hers.receive(&a("me"), 1, p, T0 + 2 * S, true)));
            let theirs = hers.view(T0 + 2 * S, &name).friends.into_iter().next();
            let of = |f: super::super::FriendView| (f.mode, f.lat, f.lon, f.battery);
            assert_eq!(v.pin.map(of), theirs.map(of), "{p:?}");
        }
    }
}

// ---------------------------------------------------------------- always

#[derive(Clone, Debug)]
enum Op {
    Move(f64, f64, f32),
    Fly(bool),
    Wait(u64),
    Back(u64),
    Hear(usize, u8, f64),
    Share(usize, u8, usize),
    Close(usize, bool),
    Area(usize, u8, u32),
    City(u8),
    Person(usize, u8),
    Trip(usize, usize),
    EndTrip,
    Watch(usize),
    Sticker(usize, usize),
    Restart,
    /// Closed for good while what the last change sends is on its way.
    Die,
    Fail(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (-4_000.0..4_000.0f64, -4_000.0..4_000.0f64, 1.0..300.0f32).prop_map(|(n, e, acc)| Op::Move(n, e, acc)),
        8 => (-300.0..300.0f64, -300.0..300.0f64, 1.0..60.0f32).prop_map(|(n, e, acc)| Op::Move(n, e, acc)),
        1 => any::<bool>().prop_map(Op::Fly),
        5 => (0u64..40 * MIN).prop_map(Op::Wait),
        1 => (0u64..5 * HOUR).prop_map(Op::Back),
        4 => (0usize..3, 0u8..5, 0.0..60_000.0f64).prop_map(|(f, m, d)| Op::Hear(f, m, d)),
        3 => (0usize..3, 0u8..5, 0usize..3).prop_map(|(f, m, s)| Op::Share(f, m, s)),
        2 => (0usize..3, any::<bool>()).prop_map(|(f, on)| Op::Close(f, on)),
        3 => (0usize..3, 0u8..3, 100u32..1_000).prop_map(|(s, x, r)| Op::Area(s, x, r)),
        1 => (0u8..3).prop_map(Op::City),
        1 => (0usize..3, 0u8..4).prop_map(|(f, c)| Op::Person(f, c)),
        1 => (0usize..3, 0usize..3).prop_map(|(f, s)| Op::Trip(f, s)),
        1 => Just(Op::EndTrip),
        1 => (0usize..3).prop_map(Op::Watch),
        1 => (0usize..3, 0usize..3).prop_map(|(f, s)| Op::Sticker(f, s)),
        1 => Just(Op::Restart),
        1 => Just(Op::Die),
        1 => (0usize..3).prop_map(Op::Fail),
    ]
}

/// Spots to protect, go to, freeze at and put stickers on.
fn spots() -> [(f64, f64); 3] {
    [HOME, off(2_500.0, -1_000.0), off(-3_000.0, 2_000.0)]
}
fn instead(x: u8) -> Option<Instead> {
    [None, Some(Instead::Approximate), Some(Instead::Nothing)][x as usize]
}
fn mode(x: u8) -> Option<ShareMode> {
    [None, Some(ShareMode::Precise), Some(ShareMode::Approximate), Some(ShareMode::Frozen), Some(ShareMode::Ghost)][x as usize]
}

/// What the rules say someone may have, worked out apart from the code
/// that keeps them: nothing (0), rough (1) or exact (2).
fn may(m: &FriendMap, who: &Aci, now: u64) -> u8 {
    let r = &m.state.gates.rules;
    let Some(me) = m.state.me else { return 2 };
    let rank = |i: Instead| if i == Instead::Nothing { 0 } else { 1 };
    let mut least = 2;
    if !r.is_close(who) {
        for x in r.areas.values() {
            if let Some(show) = x.show.filter(|_| geo::distance_m((x.lat, x.lon), (me.lat, me.lon)) <= f64::from(x.radius_m) + f64::from(me.acc)) {
                least = least.min(rank(show));
            }
        }
    }
    let city = match r.city_of(who) {
        City::Off => None,
        City::Approximate => Some(Instead::Approximate),
        City::Nothing => Some(Instead::Nothing),
        City::Usual => r.city.0.filter(|_| !r.is_close(who)),
    };
    let near = m.state.heard.get(who).is_some_and(|h| now.abs_diff(h.received) <= 12 * HOUR + MIN && h.loc.as_ref().is_some_and(|l| l.m != WireMode::Frozen && now.saturating_sub(l.at) <= 24 * HOUR + MIN && geo::distance_m((l.la, l.lo), (me.lat, me.lon)) <= 30_000.0));
    if let Some(i) = city.filter(|_| !near) {
        least = least.min(rank(i));
    }
    least
}

/// A spot someone who isn't close may not be shown.
fn kept(m: &FriendMap, who: &Aci, p: (f64, f64)) -> bool {
    let r = &m.state.gates.rules;
    !r.is_close(who) && r.areas.values().any(|x| x.show.is_some() && geo::distance_m((x.lat, x.lon), p) <= f64::from(x.radius_m))
}

/// Everyone's own map, where no Stop of ours ever arrives. Cy's phone is
/// off, so what goes there waits.
struct Theirs {
    maps: BTreeMap<Aci, FriendMap>,
    waiting: Vec<(Payload, u64)>,
    latest: u64,
}

impl Theirs {
    fn new(friends: &[Aci], timings: Timings) -> Self {
        let on = |_: &Aci| {
            let mut m = FriendMap::new(MapState::default(), timings);
            m.set_enabled(true, T0);
            m
        };
        Theirs { maps: friends.iter().map(|f| (f.clone(), on(f))).collect(), waiting: vec![], latest: T0 }
    }

    fn get(&mut self, to: &Aci, p: &Payload, now: u64) {
        self.latest = self.latest.max(now);
        if !matches!(p, Payload::Loc(_) | Payload::Ghost) {
            return;
        }
        if to.0 == "cy" {
            self.waiting.push((p.clone(), now));
        } else {
            self.maps.get_mut(to).unwrap().take_in(&a("me"), 1, p.clone(), now, true).unwrap();
        }
    }

    /// We say nothing more, as when the app's taken off this phone: who
    /// still has where we were, a day later?
    fn a_day_later(mut self, now: u64) -> Vec<(Aci, MapState)> {
        let day = 24 * HOUR;
        let cy = self.maps.get_mut(&a("cy")).unwrap();
        for (p, sent) in self.waiting {
            let _ = cy.take_in_sent(&a("me"), 1, p, sent, self.latest + day, true);
        }
        for (n, m) in self.maps.values_mut().enumerate() {
            m.tick(now);
            if n == 0 {
                // Closed all that day.
                *m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), m.timings);
                m.forget_old(now + day);
            }
            m.tick(now + day);
        }
        let exact = |s: &MapState| !s.lives.is_empty() || s.heard.values().any(|h| h.loc.as_ref().is_some_and(|l| l.m != WireMode::Frozen));
        self.maps.into_iter().map(|(f, m)| (f, m.state)).filter(|(_, s)| exact(s)).collect()
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..Default::default() })]
    /// Whatever we do, wherever we go and whatever fails: nobody is sent
    /// more than the rules or their share allow, and once it's been sent,
    /// nobody is left with an exact location in an area kept from them. If
    /// every Stop is lost they are, but only for a day.
    #[test]
    fn no_rule_is_ever_broken(ops in proptest::collection::vec(op(), 1..80)) {
        let friends = ["ada", "bea", "cy"].map(a);
        // Whatever the caps hold back goes later; here nothing does.
        let caps = super::super::rate::Caps { per_friend_minute: 9_999, per_friend_hour: 99_999, all_minute: 9_999, all_hour: 99_999, acts_minute: 0, acts_hour: 0 };
        let timings = Timings { caps, inbound_per_minute: 9_999, ..Default::default() };
        let mut m = FriendMap::new(MapState::default(), timings);
        let mut now = T0;
        let mut out = m.set_enabled(true, now);
        let mut pins: BTreeMap<Aci, Loc> = BTreeMap::new();
        let mut theirs = Theirs::new(&friends, timings);
        let mut far = false;
        let mut fail: Option<usize> = None;
        let mut ops = ops.into_iter().peekable();
        while let Some(op) = ops.next() {
            now += 7 * S;
            out.extend(match op {
                Op::Move(n, e, acc) => {
                    let p = off(n, e);
                    let p = if far { (p.0 + 3.0, p.1) } else { p };
                    m.fix(Fix { acc, ..fix(p, now) }, now)
                }
                Op::Fly(x) => { far = x; vec![] }
                Op::Wait(ms) => { now += ms; m.tick(now) }
                Op::Back(ms) => { now -= ms; m.tick(now) }
                Op::Hear(f, k, d) => {
                    let p = off(0.0, d);
                    let p = match k { 0 => Payload::Ghost, 1 => heard(p, now, WireMode::Frozen), 2 => heard(p, now, WireMode::Approximate), 3 => heard(p, now.saturating_sub(HOUR), WireMode::Precise), _ => heard(p, now, WireMode::Precise) };
                    m.receive(&friends[f], 1, p, now, true)
                }
                Op::Share(f, x, s) => m.set_share(&friends[f], Share { mode: mode(x), frozen: (x == 3).then(|| spots()[s]), place_names: true, weather: true, until: None }, now).unwrap_or_default(),
                Op::Close(f, on) => m.set_close(&friends[f], on, now),
                Op::Area(s, x, r) => { let (lat, lon) = spots()[s]; m.set_area(&Spot::New { name: "Spot".into(), lat, lon }, Some(r), instead(x), now).unwrap() }
                Op::City(x) => m.set_city(instead(x), now),
                Op::Person(f, c) => {
                    let share = m.state.shares.get(&friends[f]).cloned().unwrap_or_default();
                    let close = m.state.gates.rules.is_close(&friends[f]);
                    m.set_share_as(&friends[f], share, Some(PersonRules { close, city: [City::Usual, City::Off, City::Approximate, City::Nothing][c as usize] }), now).unwrap_or_default()
                }
                Op::Trip(f, s) => { let (lat, lon) = spots()[s]; m.start_trip(TripDest::Place { name: "Secret".into(), lat, lon }, [friends[f].clone()].into(), now).unwrap() }
                Op::EndTrip => m.end_trip(now),
                Op::Watch(f) => m.receive(&friends[f], 1, Payload::Watch { on: true }, now, true),
                Op::Sticker(f, s) => { let (lat, lon) = spots()[s]; m.place_sticker(super::super::stickers::At::Spot(lat, lon), super::super::stickers::Art::Emoji("🎉".into()), [friends[f].clone()].into(), 100, now).map(|x| x.1).unwrap_or_default() }
                Op::Restart | Op::Die => {
                    let state = serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap();
                    m = FriendMap::new(state, timings);
                    m.tick(now)
                }
                Op::Fail(f) => { fail = Some(f); vec![] }
            });
            if matches!(ops.peek(), Some(Op::Die)) {
                // Never sent, and nothing heard of it.
                out.clear();
                continue;
            }
            for o in std::mem::take(&mut out) {
                let Out::Send { to, payload, .. } = o else { continue };
                let ok = fail != friends.iter().position(|f| *f == to);
                m.sent(&to, &payload, now, ok);
                if ok {
                    theirs.get(&to, &payload, now);
                }
                if !ok {
                    fail = None;
                    // Whether it got there or not, nothing it said was more
                    // than allowed; what they have is judged once it's gone.
                } else if let Payload::Loc(l) = &payload {
                    pins.insert(to.clone(), l.clone());
                } else if matches!(payload, Payload::Stop | Payload::Ghost) {
                    pins.remove(&to);
                }
                match &payload {
                    Payload::Loc(l) => {
                        // Someone just off the trip that ended here had it.
                        let chosen = m.mode_for(&to, now);
                        let most = may(&m, &to, now);
                        match l.m {
                            WireMode::Precise => {
                                prop_assert!(chosen == Some(ShareMode::Precise) || l.tr.as_ref().is_some_and(|t| t.end), "raised: {chosen:?} {l:?}");
                                prop_assert!(most == 2, "exact, but may have {most}: {l:?}");
                                prop_assert!(!kept(&m, &to, (l.la, l.lo)), "{l:?}");
                                prop_assert!(l.pl.is_none());
                                if let Some(t) = &l.tr {
                                    prop_assert!(t.d.is_none_or(|p| !kept(&m, &to, p)), "{t:?}");
                                    prop_assert!(t.d.is_some() == (t.n == "Secret") && (t.d.is_some() || (t.dm.is_none() && t.eta.is_none())), "{t:?}");
                                }
                            }
                            WireMode::Approximate => {
                                prop_assert!(matches!(chosen, Some(ShareMode::Precise | ShareMode::Approximate)), "raised: {chosen:?}");
                                prop_assert!(most >= 1, "rough, but may have nothing");
                                prop_assert!(geo::approximate(l.la, l.lo).0 == l.la, "a cell's middle");
                                prop_assert!(l.sp.is_none() && l.pl.is_none() && l.tr.is_none() && !l.lv);
                            }
                            WireMode::Frozen => {
                                prop_assert_eq!(chosen, Some(ShareMode::Frozen));
                                prop_assert!(l.ac > 0 || !kept(&m, &to, (l.la, l.lo)));
                            }
                        }
                    }
                    Payload::Sticker(s) => prop_assert!(!kept(&m, &to, s.p.unwrap())),
                    Payload::Music { .. } | Payload::Explored { .. } => prop_assert!(false, "never chosen"),
                    _ => {}
                }
            }
            // What went before this was sent may still be to take back.
            for o in m.tick(now) {
                if let Out::Send { to, payload, .. } = o {
                    m.sent(&to, &payload, now, true);
                    theirs.get(&to, &payload, now);
                    match payload {
                        Payload::Loc(l) => { pins.insert(to, l); }
                        Payload::Stop | Payload::Ghost => { pins.remove(&to); }
                        _ => {}
                    }
                }
            }
            for (to, l) in &pins {
                if m.failing.contains_key(to) {
                    continue;
                }
                prop_assert!(l.m == WireMode::Approximate || l.ac > 1_000 || !kept(&m, to, (l.la, l.lo)), "{} still has {l:?}", to.0);
            }
        }
        let left = theirs.a_day_later(now);
        prop_assert!(left.is_empty(), "a day later: {left:?}");
        // What failed is tried again, and then they don't have it either.
        for _ in 0..3 {
            now += 6 * HOUR;
            for o in m.tick(now) {
                if let Out::Send { to, payload, .. } = o {
                    m.sent(&to, &payload, now, true);
                    match payload {
                        Payload::Loc(l) => { pins.insert(to, l); }
                        Payload::Stop | Payload::Ghost => { pins.remove(&to); }
                        _ => {}
                    }
                }
            }
        }
        for (to, l) in &pins {
            prop_assert!(l.m == WireMode::Approximate || l.ac > 1_000 || !kept(&m, to, (l.la, l.lo)), "in the end {} still has {l:?}", to.0);
        }
    }

    /// Two devices that hear of each other's changes in any order end alike.
    #[test]
    fn rules_end_the_same_everywhere(ops in proptest::collection::vec((any::<bool>(), 0u8..4, 0usize..3, 0u8..3, 0u64..3), 1..20)) {
        let friends = ["ada", "bea", "cy"].map(a);
        let (mut x, mut y) = (on(), on());
        y.set_source(false, T0);
        let mut said: Vec<(bool, Payload)> = vec![];
        for (first, what, f, v, t) in ops {
            let m = if first { &mut x } else { &mut y };
            let now = T0 + t;
            let out = match what {
                0 => m.set_close(&friends[f], v > 0, now),
                1 => m.set_city(instead(v), now),
                2 => m.set_area(&Spot::New { name: "Spot".into(), lat: spots()[0].0, lon: spots()[0].1 }, None, instead(v), now).unwrap(),
                _ => m.set_share_as(&friends[f], share(ShareMode::Ghost), Some(PersonRules { close: false, city: [City::Off, City::Usual, City::Nothing][v as usize] }), now).unwrap(),
            };
            said.extend(own(&out).into_iter().filter(|p| matches!(p, Payload::Rules { .. })).map(|p| (first, p)));
        }
        let mut n = 0;
        while let Some((first, p)) = said.pop() {
            n += 1;
            prop_assert!(n < 500, "they never stop");
            let m = if first { &mut y } else { &mut x };
            let out = m.receive_own(p, T0 + MIN);
            said.extend(own(&out).into_iter().map(|p| (!first, p)));
        }
        let of = |m: &FriendMap| {
            let r = &m.state.gates.rules;
            (r.close.clone(), r.city, r.people.clone(), r.areas.iter().map(|(k, a)| (k.clone(), a.show, a.at)).collect::<Vec<_>>())
        };
        prop_assert_eq!(of(&x), of(&y));
    }
}
