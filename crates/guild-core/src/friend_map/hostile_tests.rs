//! What an app that keeps none of our limits gets out of us, and someone
//! we've muted, stopped sharing with or turned to a ghost for.

use super::burst::Wire as BurstWire;
use super::shape::{Answer, AskKind, BurstArt};
use super::wire::{Loc, Payload, TripWire, WireMode};
use super::*;

const S: u64 = 1_000;
const MIN: u64 = 60 * S;
const T0: u64 = 1_765_000_000_000;

fn a(n: &str) -> Aci {
    Aci(n.into())
}

fn at(when: u64, north_m: f64) -> Loc {
    Loc { m: WireMode::Precise, la: 37.77 + north_m / 111_195.0, lo: -122.45, ac: 5, at: when, bt: Some(40), ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false }
}

fn on(mode: Option<ShareMode>) -> FriendMap {
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.set_enabled(true, T0);
    m.fix(Fix { lat: 37.77, lon: -122.45, acc: 5.0, at: T0, ..Default::default() }, T0);
    if mode.is_some() {
        m.set_share(&a("ex"), Share { mode, ..Default::default() }, T0).unwrap();
    }
    m
}

/// Moments that make a notification or a buzz.
fn notices(out: &[Out]) -> usize {
    out.iter().filter(|o| matches!(o, Out::Event(MapEvent::Buzz { .. } | MapEvent::Burst { first: true, .. } | MapEvent::Ask { .. } | MapEvent::FriendArrived { .. }))).count()
}

fn to_ex(out: &[Out]) -> Vec<Payload> {
    out.iter().filter_map(|o| if let Out::Send { payload, .. } = o { Some(payload.clone()) } else { None }).collect()
}

/// Everything an app could throw at us in `minutes`, as fast as it's taken.
fn pestered(m: &mut FriendMap, minutes: u64) -> usize {
    let mut n = 0;
    for s in 0..minutes * 60 {
        let (now, id) = (T0 + s * S, s as u32);
        let trip = TripWire { id, n: "Your door".into(), d: None, you: true, dm: None, eta: None, end: true, arr: true };
        for p in [
            Payload::Buzz,
            Payload::Burst(BurstWire { id, n: 200, e: "👋".into(), k: None, x: true }),
            Payload::Ask { k: AskKind::Hang, id },
            Payload::Ask { k: AskKind::Location, id },
            Payload::Loc(Loc { tr: Some(trip), ..at(now, 0.0) }),
        ] {
            n += notices(&m.receive(&a("ex"), 1, p, now, true));
        }
    }
    n
}

#[test]
fn pestering_has_an_end() {
    let mut m = on(None);
    // Someone who only shares with us, unasked.
    m.receive(&a("ex"), 1, Payload::Ghost, T0, true);
    let n = pestered(&mut m, 60);
    // 20 buzzes, 20 bursts, 6 arrivals and an ask of each kind.
    assert!((20..=48).contains(&n), "{n} in an hour");
    assert!(m.state.lives[&a("ex")].parts.len() <= 201);
    m.mute(&a("ex"), true);
    let mut quiet = on(Some(ShareMode::Precise));
    quiet.mute(&a("ex"), true);
    assert_eq!(pestered(&mut quiet, 60), 0, "muted");
}

/// Whatever a muted person does, we answer nothing, so they can't tell.
#[test]
fn a_muted_friend_gets_what_any_would() {
    let run = |muted: bool| {
        let mut m = on(Some(ShareMode::Precise));
        m.mute(&a("ex"), muted);
        let mut sent = vec![];
        for (i, p) in [Payload::Loc(at(T0, 0.0)), Payload::Buzz, Payload::Burst(BurstWire { id: 1, n: 3, e: String::new(), k: None, x: false }), Payload::Ask { k: AskKind::Hang, id: 1 }, Payload::Watch { on: true }].into_iter().enumerate() {
            sent.extend(to_ex(&m.receive(&a("ex"), 1, p, T0 + i as u64 * S, true)));
        }
        sent.extend(to_ex(&m.tick(T0 + 10 * S)));
        sent
    };
    assert_eq!(run(true), run(false));
}

/// Refused for good looks like "maybe later", then like nobody's there.
#[test]
fn a_refusal_doesnt_show() {
    let said = |x: Answer| {
        let mut m = on(None);
        m.receive(&a("ex"), 1, Payload::Ask { k: AskKind::Location, id: 1 }, T0, true);
        let first = to_ex(&m.answer(&a("ex"), AskKind::Location, x, "Ex", T0 + S).unwrap().1);
        let again = to_ex(&m.receive(&a("ex"), 1, Payload::Ask { k: AskKind::Location, id: 2 }, T0 + 8 * 24 * 60 * MIN, true));
        (first, again)
    };
    assert_eq!(said(Answer::Never), said(Answer::Later));
    assert!(said(Answer::Never).1.is_empty());
}

/// After we stop, or turn to a ghost: no place, no day, and nothing they
/// send brings any back.
#[test]
fn stopped_or_a_ghost_gives_nothing_away() {
    for mode in [None, Some(ShareMode::Ghost)] {
        let mut m = on(Some(ShareMode::Precise));
        m.receive(&a("ex"), 1, Payload::Loc(at(T0, 0.0)), T0, true);
        m.receive(&a("ex"), 1, Payload::Watch { on: true }, T0 + S, true);
        assert_eq!(m.capture(T0 + S), Capture::Live);
        let mut sent = to_ex(&m.set_share(&a("ex"), Share { mode, ..Default::default() }, T0 + 2 * S).unwrap());
        assert!(!m.state.given.contains_key(&a("ex")) && m.view(T0 + 2 * S, &|x| x.0.clone()).looking.is_none());
        for (i, p) in [Payload::Watch { on: true }, Payload::Shake, Payload::Buzz, Payload::Loc(at(T0 + 3 * S, 0.0))].into_iter().enumerate() {
            sent.extend(to_ex(&m.receive(&a("ex"), 1, p, T0 + (3 + i as u64) * S, true)));
        }
        let _ = m.shake(T0 + 8 * S, &|x| x.0.clone()).unwrap();
        m.fix(Fix { lat: 37.79, lon: -122.45, acc: 5.0, at: T0 + MIN, ..Default::default() }, T0 + MIN);
        for min in 1..=60 {
            sent.extend(to_ex(&m.tick(T0 + min * MIN)));
        }
        assert!(sent.iter().all(|p| matches!(p, Payload::Stop | Payload::Ghost)), "{sent:?}");
        assert_eq!(sent.contains(&Payload::Stop), mode.is_none());
        assert_ne!(m.capture(T0 + 61 * MIN), Capture::Live);
        assert!(m.burst(&a("ex"), BurstArt::Buzz, 1, &Default::default(), T0 + 61 * MIN).is_ok(), "what we do ourselves still goes, as they share with us");
    }
}

/// Someone who's stopped sharing with us, but still sees our pin, is seen
/// looking at it, exact or rough; our own look at theirs ended with it.
#[test]
fn looking_shows_whatever_they_share() {
    for mode in [ShareMode::Precise, ShareMode::Approximate, ShareMode::Frozen] {
        let mut m = on(Some(mode));
        m.receive(&a("ex"), 1, Payload::Loc(at(T0, 0.0)), T0, true);
        assert_eq!(to_ex(&m.watch(&a("ex"), true, T0 + S)), [Payload::Watch { on: true }]);
        m.receive(&a("ex"), 1, Payload::Stop, T0 + 2 * S, true);
        assert!(!to_ex(&m.tick(T0 + 5 * MIN)).contains(&Payload::Watch { on: true }), "nothing to look at");
        m.receive(&a("ex"), 1, Payload::Watch { on: true }, T0 + 6 * MIN, true);
        assert_eq!(m.view(T0 + 6 * MIN, &|x| x.0.clone()).looking.as_deref(), Some("ex is looking"), "{mode:?}");
        assert_eq!(m.capture(T0 + 6 * MIN) == Capture::Live, mode == ShareMode::Precise);
    }
}

/// Locations made up to look as from while we slept end too.
#[test]
fn a_flood_of_old_locations_ends() {
    let mut m = on(None);
    m.receive(&a("ex"), 1, Payload::Ghost, T0, true);
    let taken = (0..20_000u64).filter(|i| m.take_in(&a("ex"), 1, Payload::Loc(at(T0 - 30 * 24 * 60 * MIN + i * 20 * S, 0.0)), T0, true).is_ok()).count();
    assert!(taken <= LATE_PER_HOUR + m.timings.inbound_per_minute, "{taken}");
}

/// A friend's clock ahead, behind, and set back.
#[test]
fn a_friends_wrong_clock() {
    let line = |m: &FriendMap, now: u64| {
        let v = m.view(now, &|x| x.0.clone());
        (v.friends[0].status.clone().unwrap(), v.friends[0].story.count)
    };
    for off in [3_i64 * 60, -3 * 60] {
        let mut m = on(None);
        for i in 0..=20 {
            let now = T0 + i * MIN;
            m.receive(&a("ex"), 1, Payload::Loc(at((now as i64 + off * MIN as i64) as u64, 0.0)), now, true);
            m.tick(now);
        }
        let (s, count) = line(&m, T0 + 20 * MIN);
        assert_ne!(s.line, "Out of reach", "{off}");
        assert_eq!(count, 1, "{off}");
        assert!(m.story(Some(&a("ex")), T0 + 20 * MIN, &|x| x.0.clone()).items.iter().all(|i| i.at <= T0 + 20 * MIN), "nothing yet to come");
        // Then it's put right, and they walk off.
        let mut last = 0;
        for i in 21..=30 {
            let now = T0 + i * MIN;
            m.receive(&a("ex"), 1, Payload::Loc(Loc { sp: Some(1.4), ..at(now, (i - 20) as f64 * 84.0) }), now, true);
            last = now;
        }
        assert_eq!(line(&m, last).0.line, "Walking", "{off}");
    }
    // Set back three hours: their day begins again, and goes on.
    let mut m = on(None);
    for i in 0..=30u64 {
        let now = T0 + i * MIN;
        let (clock, far) = if i < 15 { (now, 0.0) } else { (now - 180 * MIN, (i - 15) as f64 * 84.0) };
        m.receive(&a("ex"), 1, Payload::Loc(Loc { sp: (i > 15).then_some(1.4), ..at(clock, far) }), now, true);
    }
    assert_eq!(m.state.lives[&a("ex")].last_at(), Some(T0 - 150 * MIN));
}

/// Being a ghost, or frozen, says one thing, once: the same bytes, at the same moment,
/// whether the phone lies in a drawer or is used all day.
#[test]
fn what_stands_doesnt_show_when_the_phone_is_used() {
    let day = |mode: ShareMode, used: bool| {
        let chosen = |until| Share { mode: Some(mode), frozen: Some((37.7712, -122.4512)).filter(|_| mode == ShareMode::Frozen), until, ..Default::default() };
        let mut m = on(Some(ShareMode::Precise));
        let mut sent: Vec<(u64, Vec<u8>)> = vec![];
        let go = |m: &mut FriendMap, out: Vec<Out>, now: u64, sent: &mut Vec<(u64, Vec<u8>)>| {
            for o in out {
                if let Out::Send { to, payload, .. } = o {
                    sent.push((now, wire::encode(&payload).unwrap()));
                    m.sent(&to, &payload, now, true);
                }
            }
        };
        let out = m.set_share(&a("ex"), chosen(None), T0 + S).unwrap();
        go(&mut m, out, T0 + S, &mut sent);
        for i in 1..=24 * 12u64 {
            let now = T0 + i * 5 * MIN;
            if used {
                let f = Fix { lat: 37.77 + i as f64 * 0.001, lon: -122.45, acc: 5.0, at: now, battery: Some((i % 100) as u8), charging: i % 40 < 9, speed: Some(3.0), ..Default::default() };
                let out = m.fix(f, now);
                go(&mut m, out, now, &mut sent);
            }
            // The app is started again, now and then.
            if used && i % 30 == 0 {
                m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
            }
            // How long for is changed; that isn't their business either.
            if used && i == 50 {
                let out = m.set_share(&a("ex"), chosen(Some(T0 + 48 * 60 * MIN)), now).unwrap();
                go(&mut m, out, now, &mut sent);
            }
            // They turn their map off and on, or look, to see who answers.
            for p in [Payload::Stop, Payload::Ghost, Payload::Watch { on: true }, Payload::Loc(at(now, 0.0)), Payload::Buzz] {
                let out = m.receive(&a("ex"), 1, p, now, true);
                go(&mut m, out, now, &mut sent);
            }
            if used {
                let out = m.tick(now + S);
                go(&mut m, out, now + S, &mut sent);
            }
        }
        sent
    };
    let spot = Loc { m: WireMode::Frozen, la: 37.7712, lo: -122.4512, ac: 0, bt: None, ..at(T0 + S, 0.0) };
    for (mode, says) in [(ShareMode::Ghost, Payload::Ghost), (ShareMode::Frozen, Payload::Loc(spot))] {
        let (drawer, used) = (day(mode, false), day(mode, true));
        assert_eq!(used, drawer, "{mode:?}");
        assert_eq!(used, [(T0 + S, wire::encode(&says).unwrap())]);
    }
}

/// It goes until it has gone, and again only once there's something else to
/// take back.
#[test]
fn a_ghost_is_told_once_and_for_all() {
    let is = |mode| Share { mode: Some(mode), ..Default::default() };
    let mut m = on(None);
    assert_eq!(to_ex(&m.set_share(&a("ex"), is(ShareMode::Ghost), T0).unwrap()), [Payload::Ghost]);
    m.sent(&a("ex"), &Payload::Ghost, T0, false);
    let mut m = FriendMap::new(m.state.clone(), Timings::default());
    assert_eq!(to_ex(&m.tick(T0 + MIN)), [Payload::Ghost], "it never went");
    m.sent(&a("ex"), &Payload::Ghost, T0 + MIN, true);
    assert!(to_ex(&m.tick(T0 + 60 * MIN)).is_empty());
    let now = T0 + 61 * MIN;
    m.fix(Fix { lat: 37.77, lon: -122.45, acc: 5.0, at: now, ..Default::default() }, now);
    assert!(matches!(to_ex(&m.set_share(&a("ex"), is(ShareMode::Precise), now).unwrap())[..], [Payload::Loc(_)]));
    assert_eq!(to_ex(&m.set_share(&a("ex"), is(ShareMode::Ghost), now + S).unwrap()), [Payload::Ghost]);
    m.sent(&a("ex"), &Payload::Ghost, now + S, true);
    assert_eq!(to_ex(&m.set_share(&a("ex"), Share::default(), now + 2 * S).unwrap()), [Payload::Stop]);
    assert_eq!(to_ex(&m.set_share(&a("ex"), is(ShareMode::Ghost), now + 3 * S).unwrap()), [Payload::Ghost]);
}

/// An older build's ghost says its battery, every ten minutes it's in use:
/// we show neither. And one who says it once isn't out of reach.
#[test]
fn a_ghost_on_our_map_shows_nothing_more() {
    let mut m = on(None);
    let mut b = wire::encode(&Payload::Ghost).unwrap();
    let json = br#"{"t":"g","bt":81}"#;
    b[6..8].copy_from_slice(&(json.len() as u16).to_be_bytes());
    b[8..8 + json.len()].copy_from_slice(json);
    let old = wire::decode(&b).unwrap();
    for now in [T0, T0 + 10 * MIN] {
        m.receive(&a("ex"), 1, old.clone(), now, true);
    }
    let f = m.view(T0 + 5 * 60 * MIN, &|x| x.0.clone()).friends.remove(0);
    assert_eq!((f.battery, f.at, f.received, f.stale), (None, T0, T0, false));
    assert_eq!(f.status.unwrap().line, "On the map, place hidden");
}

/// A frozen friend's spot stands, never out of reach; an older build's
/// battery and "now" aren't shown.
#[test]
fn a_frozen_friend_shows_nothing_more() {
    let mut m = on(None);
    for i in 0..6 {
        let now = T0 + i * 10 * MIN;
        m.receive(&a("ex"), 1, Payload::Loc(Loc { m: WireMode::Frozen, ch: true, ..at(now, 0.0) }), now, true);
    }
    let now = T0 + 5 * 60 * MIN;
    let f = m.view(now, &|x| x.0.clone()).friends.remove(0);
    assert_eq!((f.battery, f.charging, f.at, f.received, f.stale), (None, false, T0, T0, false));
    assert_eq!(f.status.unwrap().icon, "frozen");
    assert!(f.facts.iter().any(|x| x.text == "Frozen 5 h ago"), "{:?}", f.facts);
}

/// With our map off, what stands with friends waits here for it to come on:
/// they aren't asked, and don't say it again. Nothing else is kept.
#[test]
fn what_stands_waits_for_the_map() {
    let spot = Payload::Loc(Loc { m: WireMode::Frozen, bt: None, ..at(T0, 0.0) });
    let names = |m: &FriendMap| m.view(T0 + 9 * MIN, &|x| x.0.clone()).friends.into_iter().map(|f| f.name).collect::<Vec<_>>();
    let take = |m: &mut FriendMap| {
        let who: Vec<Aci> = m.held().into_iter().map(|x| x.0).collect();
        to_ex(&m.take_held(&who, T0 + 9 * MIN))
    };
    let mut m = on(None);
    m.receive(&a("ada"), 1, spot.clone(), T0, true);
    m.receive(&a("bea"), 1, Payload::Loc(at(T0, 0.0)), T0, true);
    m.receive(&a("cy"), 1, Payload::Ghost, T0, true);
    m.set_enabled(false, T0 + MIN);
    // While it's off: one comes, one goes, one shares exactly instead.
    for (who, p) in [("dot", Payload::Ghost), ("eve", spot.clone()), ("eve", Payload::Stop), ("fay", spot.clone()), ("fay", Payload::Loc(at(T0, 0.0)))] {
        assert!(m.take_in(&a(who), 1, p.clone(), T0 + 2 * MIN, true).is_err());
        m.hold(&a(who), 1, &p);
    }
    assert!(m.held().is_empty(), "not while it's off");
    let mut m = FriendMap::new(serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap(), Timings::default());
    m.set_enabled(true, T0 + 9 * MIN);
    assert!(take(&mut m).is_empty(), "and nothing goes to them");
    assert_eq!(names(&m), ["ada", "cy", "dot"]);
    // Something newer than what waits wins.
    m.hold(&a("gus"), 1, &spot);
    m.receive(&a("gus"), 1, Payload::Stop, T0 + 9 * MIN, true);
    // Blocked: gone, held or not. And there's an end to what strangers leave.
    m.hold(&a("hal"), 1, &spot);
    m.drop_blocked(&[a("hal"), a("ada")], T0 + 9 * MIN);
    take(&mut m);
    assert_eq!(names(&m), ["cy", "dot"]);
    for i in 0..500 {
        m.hold(&a(&i.to_string()), 1, &spot);
    }
    assert_eq!(m.held().len(), 100);
}

/// A frozen spot keeps its time when another of our devices takes over.
#[test]
fn a_frozen_spots_time_moves_with_the_source() {
    let mut old = on(None);
    old.set_share(&a("ex"), Share { mode: Some(ShareMode::Frozen), frozen: Some((37.77, -122.45)), ..Default::default() }, T0 + S).unwrap();
    let own = |out: &[Out]| out.iter().find_map(|o| if let Out::Own(p) = o { Some(p.clone()) } else { None });
    let mut new = FriendMap::new(MapState { source: Some(false), ..Default::default() }, Timings::default());
    new.set_enabled(true, T0);
    let claim = own(&new.set_source(true, T0 + 60 * MIN)).unwrap();
    let handed = own(&old.receive_own(claim, T0 + 60 * MIN)).unwrap();
    let sent = to_ex(&new.receive_own(handed, T0 + 61 * MIN));
    assert!(matches!(&sent[..], [Payload::Loc(l)] if l.at == T0 + S), "{sent:?}");
}
