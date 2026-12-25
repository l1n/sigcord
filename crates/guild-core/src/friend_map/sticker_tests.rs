//! Stickers in the state machine (stickers.rs).

use super::stickers::*;
use super::*;
use proptest::prelude::*;

const S: u64 = 1_000;
const HOUR: u64 = 3_600 * S;
const T0: u64 = 1_765_000_000_000;

fn a(s: &str) -> Aci {
    Aci::new(s)
}

/// A map with the given friends sharing with us (as ghosts).
fn with(friends: &[&str]) -> FriendMap {
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.set_enabled(true, T0);
    for f in friends {
        m.receive(&a(f), 1, Payload::Ghost { bt: None }, T0, true);
    }
    m
}

fn party() -> Art {
    Art::Emoji("🎉".into())
}

fn to(who: &[&str]) -> BTreeSet<Aci> {
    who.iter().map(|w| a(w)).collect()
}

fn sent(out: &[Out]) -> Vec<(String, Payload)> {
    out.iter()
        .filter_map(|o| match o {
            Out::Send { to, payload } => Some((to.0.clone(), payload.clone())),
            _ => None,
        })
        .collect()
}

fn told(out: &[Out]) -> usize {
    out.iter().filter(|o| matches!(o, Out::Event(MapEvent::Sticker { .. }))).count()
}

fn wire(id: u32, v: u32, at: u64) -> Wire {
    Wire { id, v, at, p: Some((37.8, -122.4)), z: 100, e: "🎉".into(), k: None }
}

fn names(m: &FriendMap, now: u64) -> Vec<StickerView> {
    m.view(now, &|a| a.0.clone()).stickers
}

#[test]
fn only_for_friends_on_the_map_and_only_those_chosen() {
    let mut off = FriendMap::new(MapState::default(), Timings::default());
    assert!(off.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0).is_err(), "off");
    assert!(off.receive(&a("bea"), 1, Payload::Sticker(wire(1, 1, T0)), T0, true).is_empty() && off.state.stickers.theirs.is_empty());

    let mut m = with(&["bea", "cy"]);
    let spot = At::Spot(37.8, -122.4);
    assert!(m.place_sticker(spot.clone(), party(), to(&["dee"]), 100, T0).is_err(), "Dee isn't on the map");
    assert!(m.place_sticker(At::Friend(a("dee")), party(), to(&["bea"]), 100, T0).is_err());
    assert!(m.place_sticker(spot.clone(), party(), BTreeSet::new(), 100, T0).is_err(), "for nobody");
    assert!(m.place_sticker(At::Spot(91.0, 0.0), party(), to(&["bea"]), 100, T0).is_err());
    assert!(m.place_sticker(spot.clone(), Art::Emoji("hi".into()), to(&["bea"]), 100, T0).is_err());
    let (_, out) = m.place_sticker(spot, party(), to(&["bea"]), 100, T0).unwrap();
    assert_eq!(sent(&out).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["bea"]);
    // By a pin: that friend's alone, whoever else was ticked.
    let (_, out) = m.place_sticker(At::Friend(a("cy")), party(), to(&["bea"]), 100, T0).unwrap();
    assert_eq!(sent(&out).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["cy"]);
    assert_eq!(names(&m, T0).iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["For bea", "For cy"]);

    // Someone not on ours can't put one up, trusted chat or not.
    m.receive(&a("dee"), 1, Payload::Sticker(wire(1, 1, T0)), T0, true);
    m.receive(&a("bea"), 1, Payload::Sticker(wire(1, 1, T0)), T0, false);
    assert!(m.state.stickers.theirs.is_empty());
}

proptest! {
    /// What goes out holds the rounded spot or none, and nothing of where
    /// we are, however exactly it was picked.
    #[test]
    fn never_our_location_nor_a_finer_spot(lat in -89.0f64..89.0, lon in -179.0f64..179.0, la in -80.0f64..80.0) {
        let mut m = with(&["bea"]);
        m.fix(Fix { lat: la, lon: 12.345678, acc: 3.0, at: T0, ..Default::default() }, T0);
        let (_, out) = m.place_sticker(At::Spot(lat, lon), party(), to(&["bea"]), 100, T0).unwrap();
        let Some((_, Payload::Sticker(s))) = sent(&out).pop() else { panic!("{out:?}") };
        let p = s.p.unwrap();
        prop_assert_eq!(p, (geo::round_to(lat, 4), geo::round_to(lon, 4)));
        prop_assert!(geo::distance_m(p, (lat, lon)) < 9.0);
        // Drawn here where they'll see it.
        let v = names(&m, T0).remove(0);
        prop_assert_eq!((v.lat, v.lon), (Some(p.0), Some(p.1)));
        let (_, out) = m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + S).unwrap();
        let (_, by_pin) = sent(&out).pop().unwrap();
        let json = serde_json::to_string(&by_pin).unwrap();
        prop_assert!(!json.contains("12.3") && !json.contains("\"p\""), "{}", json);
    }

    /// Whatever a friend sends, what's kept is in bounds.
    #[test]
    fn hostile_stickers_stay_in_bounds(msgs in proptest::collection::vec((0u32..60, any::<u32>(), any::<u64>(), any::<u16>(), proptest::option::of((-1e9f64..1e9, -1e9f64..1e9)), ".{0,40}", proptest::option::of(("[0-9a-gA-F]{30,34}", "[0-9a-f]{64}", any::<u32>()))), 1..200)) {
        let mut m = with(&["bea"]);
        let mut now = T0;
        let mut said = 0;
        for (id, v, at, z, p, e, k) in msgs {
            now += S;
            let out = m.receive(&a("bea"), 1, Payload::Sticker(Wire { id, v, at, p, z, e, k }), now, true);
            said += told(&out);
            prop_assert!(sent(&out).is_empty(), "a sticker never makes us answer");
        }
        prop_assert!(m.state.stickers.theirs.len() <= MAX_UP && said <= 20);
        for t in &m.state.stickers.theirs {
            prop_assert!((50..=200).contains(&t.s.z) && t.s.at <= now && t.s.e.len() <= 64);
            prop_assert!(t.s.p.is_none_or(|(la, lo)| geo::valid(la, lo)));
            prop_assert!(t.s.k.is_some() || !t.s.e.is_empty());
        }
        prop_assert!(names(&m, now).iter().all(|s| s.px <= 112.0));
    }
}

#[test]
fn moves_resizes_and_comes_down() {
    let bea = a("bea");
    let mut m = with(&["bea"]);
    let (id, _) = m.place_sticker(At::Spot(37.8, -122.4), party(), to(&["bea"]), 100, T0).unwrap();
    // A drag's moves in quick succession: the last goes, once it's due.
    for i in 1..=5 {
        assert!(sent(&m.move_sticker(id, 37.8 + i as f64 / 1000.0, -122.4, T0 + i * 100).unwrap()).is_empty());
    }
    assert!(m.move_sticker(id, 200.0, 0.0, T0 + S).is_err());
    m.size_sticker(id, 9999, T0 + S).unwrap();
    let out = m.tick(T0 + 4 * S);
    let [(_, Payload::Sticker(s))] = &sent(&out)[..] else { panic!("{out:?}") };
    assert_eq!((s.p, s.z), (Some((37.805, -122.4)), 200));
    assert!(sent(&m.tick(T0 + 9 * S)).is_empty(), "once");

    // Bea's side: a move changes it without another notice, an old one late
    // changes nothing, and it can't come back once down.
    let mut b = with(&["ada"]);
    let ada = a("ada");
    assert_eq!(told(&b.receive(&ada, 1, Payload::Sticker(wire(7, 1, T0)), T0, true)), 1);
    let out = b.receive(&ada, 1, Payload::Sticker(Wire { p: Some((1.0, 2.0)), at: T0 + HOUR, ..wire(7, 3, T0) }), T0 + HOUR, true);
    assert_eq!((told(&out), b.state.stickers.theirs[0].s.p), (0, Some((1.0, 2.0))));
    assert_eq!(b.state.stickers.theirs[0].s.at, T0, "a move buys no time");
    b.receive(&ada, 1, Payload::Sticker(wire(7, 2, T0)), T0 + HOUR, true);
    assert_eq!(b.state.stickers.theirs[0].s.v, 3);
    // Hidden stays hidden when it moves.
    b.hide_sticker(&ada, 7);
    b.receive(&ada, 1, Payload::Sticker(wire(7, 4, T0)), T0 + HOUR, true);
    assert!(names(&b, T0 + HOUR).is_empty());
    b.receive(&ada, 1, Payload::Unstick { id: 7 }, T0 + HOUR, true);
    b.receive(&ada, 1, Payload::Sticker(wire(7, 9, T0)), T0 + HOUR, true);
    assert!(b.state.stickers.theirs.is_empty());

    // Down at once, whatever was sent a moment ago.
    m.move_sticker(id, 1.0, 1.0, T0 + 10 * S).unwrap();
    let out = m.remove_sticker(id, T0 + 10 * S + 1).unwrap();
    assert_eq!(sent(&out), [(bea.0.clone(), Payload::Unstick { id })]);
    assert!(m.state.stickers.mine.is_empty() && m.move_sticker(id, 1.0, 1.0, T0 + 11 * S).is_err());

    // One by a pin doesn't move.
    let (id, _) = m.place_sticker(At::Friend(bea), party(), BTreeSet::new(), 100, T0 + 12 * S).unwrap();
    assert!(m.move_sticker(id, 1.0, 1.0, T0 + 13 * S).is_err());
}

#[test]
fn gone_in_a_day_or_with_the_friend() {
    let mut m = with(&["bea"]);
    m.place_sticker(At::Spot(37.8, -122.4), party(), to(&["bea"]), 100, T0).unwrap();
    m.receive(&a("bea"), 1, Payload::Sticker(wire(1, 1, T0 + 99 * HOUR)), T0, true);
    assert_eq!(names(&m, T0 + 23 * HOUR + 1).len(), 2);
    assert!(names(&m, T0 + 23 * HOUR + 1)[1].detail.ends_with("gone in 1 h") || names(&m, T0 + 23 * HOUR + 1)[1].detail.ends_with("min"));
    m.tick(T0 + 24 * HOUR);
    assert_eq!(m.state.stickers, Stickers::default(), "a clock set ahead gives no longer");
    m.receive(&a("bea"), 1, Payload::Sticker(wire(2, 1, T0)), T0 + 25 * HOUR, true);
    assert!(m.state.stickers.theirs.is_empty(), "already over");

    // Bea leaves our map: hers go, and so does ours for her.
    let mut m = with(&["bea", "cy"]);
    m.receive(&a("bea"), 1, Payload::Sticker(wire(1, 1, T0)), T0, true);
    m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0).unwrap();
    m.place_sticker(At::Spot(1.0, 1.0), party(), to(&["bea", "cy"]), 100, T0).unwrap();
    m.receive(&a("bea"), 1, Payload::Stop, T0 + 5 * S, true);
    m.tick(T0 + 9 * S);
    assert_eq!(names(&m, T0 + 9 * S).iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["For cy"]);

    // Off takes ours down on their maps, and forgets the rest.
    let out = m.set_enabled(false, T0 + 20 * S);
    assert!(matches!(&sent(&out)[..], [(who, Payload::Unstick { .. })] if who == "cy"), "{out:?}");
    assert_eq!(m.state.stickers, Stickers::default());
}

#[test]
fn caps_on_what_goes_out() {
    let mut m = with(&["bea"]);
    for i in 0..MAX_UP as u64 {
        m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + i).unwrap();
    }
    assert!(m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + 100).unwrap_err().contains("take one down"));
    // Taking them down makes room, but not for a flood.
    for id in m.state.stickers.mine.iter().map(|x| x.s.id).collect::<Vec<_>>() {
        m.remove_sticker(id, T0 + 200).unwrap();
    }
    assert!(m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + 300).unwrap_err().contains("try again later"));
    m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + HOUR + S).unwrap();

    // What the caps hold back goes when they allow it, as it is by then.
    let mut m = with(&["bea"]);
    m.timings.caps.per_friend_minute = 1;
    let (first, _) = m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0).unwrap();
    let (second, out) = m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0 + S).unwrap();
    assert!(sent(&out).is_empty());
    m.size_sticker(second, 160, T0 + 2 * S).unwrap();
    let out = sent(&m.tick(T0 + 61 * S));
    assert!(matches!(&out[..], [(_, Payload::Sticker(s))] if s.id == second && s.z == 160), "{first} {out:?}");
}

#[test]
fn a_notice_for_a_new_one_no_oftener_than_a_buzz() {
    let mut m = with(&["ada"]);
    let ada = a("ada");
    assert_eq!(told(&m.receive(&ada, 1, Payload::Sticker(wire(1, 1, T0)), T0, true)), 1);
    assert_eq!(told(&m.receive(&ada, 1, Payload::Sticker(wire(2, 1, T0)), T0 + S, true)), 0, "within ten seconds");
    assert_eq!(m.state.stickers.theirs.len(), 2, "shown all the same");
    assert_eq!(told(&m.receive(&ada, 1, Payload::Sticker(wire(3, 1, T0)), T0 + 11 * S, true)), 1);
}

#[test]
fn our_devices_agree() {
    let (mut phone, mut mac) = (with(&["bea"]), with(&["bea"]));
    mac.default_source = false;
    let own = |out: &[Out]| {
        out.iter()
            .filter_map(|o| match o {
                Out::Own(p @ Payload::OwnSticker(_)) => wire::decode(&wire::encode(p).unwrap()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (id, out) = phone.place_sticker(At::Spot(1.0, 2.0), party(), to(&["bea"]), 100, T0).unwrap();
    for p in own(&out) {
        assert!(sent(&mac.receive_own(p, T0)).is_empty(), "the phone told Bea; the Mac doesn't again");
    }
    assert_eq!(names(&mac, T0), names(&phone, T0));
    // Moved on the Mac: told from there, and the phone follows.
    let out = mac.move_sticker(id, 3.0, 4.0, T0 + 4 * S).unwrap();
    assert_eq!(sent(&out).len(), 1);
    for p in own(&out) {
        phone.receive_own(p, T0 + 4 * S);
    }
    assert_eq!(names(&phone, T0 + 4 * S)[0].lat, Some(3.0));
    // The Mac's map off: only that one goes.
    let mut off = FriendMap::new(mac.state.clone(), Timings::default());
    off.default_source = false;
    let out = off.set_enabled(false, T0 + 4 * S);
    assert!(sent(&out).is_empty() && own(&out).is_empty() && off.state.stickers.mine.is_empty(), "{out:?}");
    // Down on the phone; a late copy of it doesn't bring it back.
    let late = own(&out);
    for p in own(&phone.remove_sticker(id, T0 + 5 * S).unwrap()).into_iter().chain(late) {
        mac.receive_own(p, T0 + 5 * S);
    }
    assert!(mac.state.stickers.mine.is_empty());
}

#[test]
fn drawn_by_the_pin_each_map_has() {
    let mut m = with(&["bea"]);
    m.place_sticker(At::Friend(a("bea")), party(), BTreeSet::new(), 100, T0).unwrap();
    m.receive(&a("bea"), 1, Payload::Sticker(Wire { p: None, ..wire(1, 1, T0) }), T0, true);
    m.receive(&a("bea"), 1, Payload::Sticker(Wire { p: None, ..wire(2, 1, T0) }), T0, true);
    let v = names(&m, T0);
    assert!(v.iter().all(|s| s.lat.is_none()), "a ghost has no pin, and we don't know where we are");
    assert_eq!((v[0].detail.as_str(), v[1].detail.as_str()), ("By bea's pin · gone in 24 h", "By your pin · gone in 24 h"));
    m.fix(Fix { lat: 5.0, lon: 6.0, at: T0, ..Default::default() }, T0);
    let v = names(&m, T0);
    assert_eq!((v[1].lat, v[1].lon), (Some(5.0), Some(6.0)));
    assert_ne!((v[1].dx, v[1].dy), (v[2].dx, v[2].dy), "side by side, not in a heap");
    assert!(v[0].sizes.iter().any(|s| s.chosen && s.label == "Medium") && v[1].sizes.is_empty());
}

#[test]
fn the_words_say_what_a_spot_gives_away() {
    let e = editor(None);
    assert!(e.note.contains("see this spot, to about 10 metres") && e.note.contains("Your own location isn't sent"));
    let e = editor(Some("Ada"));
    assert!(e.title == "A sticker by Ada's pin" && e.note.starts_with("Only Ada sees it") && e.note.contains("No location"));
}
