use super::*;

const YOU: (f64, f64) = (37.8019, -122.4477);

fn view(now: f64) -> View {
    View { w: 400.0, h: 800.0, top: 60.0, bottom: 200.0, now, ..Default::default() }
}

fn pin(key: &str, lat: f64, lon: f64) -> Pin {
    Pin { key: key.into(), lat, lon, ..Default::default() }
}

/// Run until nothing moves; the frames it took.
fn settle(s: &mut Stage, pins: &[Pin], mut v: View) -> (Frame, usize, f64) {
    for n in 0..2000 {
        let f = s.frame(&[], pins, &v);
        match f.next {
            None => return (f, n, v.now),
            Some(ms) => v.now += ms.max(16.0),
        }
    }
    panic!("never settles");
}

fn spot<'a>(f: &'a Frame, key: &str) -> &'a Spot {
    f.spots.iter().find(|s| s.keys.iter().any(|k| k == key)).unwrap_or_else(|| panic!("{key} in {:?}", f.spots))
}

#[test]
fn it_opens_at_us_or_at_everyone() {
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", 37.81, -122.44)];
    let mut s = Stage::opening(&pins, &view(0.0));
    let f = s.frame(&[], &pins, &view(0.0));
    let me = spot(&f, ME);
    // The middle of what the sheet leaves free, not of the screen.
    assert!((me.x - 200.0).abs() < 0.01 && (me.y - 330.0).abs() < 0.01, "{me:?}");
    assert_eq!(f.next, None, "nothing moves");
    let far = [pin("ada", 37.81, -122.44), pin("grace", 40.7, -74.0)];
    let mut s = Stage::opening(&far, &view(0.0));
    let f = s.frame(&[], &far, &view(0.0));
    assert!(f.edges.is_empty() && f.spots.len() == 2, "{f:?}");
    assert_eq!(Stage::opening(&[], &view(0.0)).camera.zoom, MIN_ZOOM);
}

#[test]
fn pins_glide_and_live_ones_walk() {
    let v = view(0.0);
    let mut s = Stage::new(Camera::new(YOU.0, YOU.1, 15.0));
    s.frame(&[], &[pin("ada", YOU.0, YOU.1)], &v);
    // Sixty seconds later, 220 m north: she glides there and rests.
    let moved = [pin("ada", YOU.0 + 0.002, YOU.1)];
    let f = s.frame(&[], &moved, &view(60_000.0));
    assert!((spot(&f, "ada").y - 400.0).abs() < 0.01, "sets off from where she's shown");
    assert_eq!(f.next, Some(0.0));
    let f = s.frame(&[], &moved, &view(60_300.0));
    let on_the_way = spot(&f, "ada").y;
    let (f, _, at) = settle(&mut s, &moved, view(60_301.0));
    assert!(spot(&f, "ada").y < on_the_way && on_the_way < 400.0);
    assert!(at < 61_100.0, "within a second: {at}");
    // Live, a step every five seconds: one even walk, with few frames.
    let step = |i: f64| [pin("ada", YOU.0 + 0.002 + i * 0.00005, YOU.1)];
    s.frame(&[], &step(1.0), &view(65_000.0));
    let f = s.frame(&[], &step(2.0), &view(70_000.0));
    assert_eq!(spot(&f, "ada").heading.map(f64::round), Some(0.0), "north");
    assert!(f.next.unwrap() > 300.0, "a walker needs few frames: {:?}", f.next);
    let (_, frames, at) = settle(&mut s, &step(2.0), view(70_000.0));
    assert!((at - 75_000.0).abs() < 1_000.0 && frames < 20, "{at} {frames}");
    // Less motion: at once.
    let f = s.frame(&[], &[pin("ada", YOU.0, YOU.1)], &View { still: true, ..view(90_000.0) });
    assert!((spot(&f, "ada").y - 400.0).abs() < 0.01 && f.next.is_none());
}

#[test]
fn friends_at_one_spot_gather_and_open_out() {
    let v = view(0.0);
    let here = [pin("ada", YOU.0, YOU.1), pin("bea", YOU.0 + 0.00002, YOU.1), pin("cal", YOU.0, YOU.1 + 0.00002), pin("dan", YOU.0 + 0.004, YOU.1)];
    let mut s = Stage::new(Camera::new(YOU.0, YOU.1, 15.0));
    let f = s.frame(&[], &here, &v);
    assert_eq!(f.spots.len(), 2);
    assert_eq!(spot(&f, "bea").keys, ["ada", "bea", "cal"]);
    // Two metres apart, no zoom parts them: they open out, clear of each
    // other, each with where they are.
    let keys = spot(&f, "ada").keys.clone();
    s.frame(&[Act::Open { keys: keys.clone() }], &here, &v);
    let (f, _, _) = settle(&mut s, &here, view(16.0));
    assert_eq!(f.spots.len(), 4);
    for (i, a) in f.spots.iter().enumerate() {
        assert!(f.spots[i + 1..].iter().all(|b| (a.x - b.x).hypot(a.y - b.y) > 60.0), "{:?}", f.spots);
    }
    assert!(spot(&f, "cal").from.is_some());
    let f = s.frame(&[Act::Close], &here, &view(900.0));
    assert_eq!(f.spots.len(), 2);
    // Following one takes them out of the gathering.
    s.frame(&[Act::Follow { key: Some("bea".into()) }], &here, &view(1000.0));
    let (f, _, _) = settle(&mut s, &here, view(1016.0));
    assert_eq!((spot(&f, "bea").keys.len(), spot(&f, "ada").keys.len()), (1, 2));
    assert_eq!(f.spots.last().unwrap().keys, ["bea"], "drawn over the rest");
    // A street apart from far away: nearer parts them.
    let street = [pin("ada", YOU.0, YOU.1), pin("bea", YOU.0 + 0.002, YOU.1)];
    let mut s = Stage::new(Camera::new(YOU.0, YOU.1, 11.0));
    assert_eq!(s.frame(&[], &street, &v).spots.len(), 1);
    s.frame(&[Act::Open { keys: vec!["ada".into(), "bea".into()] }], &street, &v);
    let (f, _, _) = settle(&mut s, &street, view(16.0));
    assert!(f.spots.len() == 2 && f.camera.zoom > 14.0, "{:?}", f.camera);
    // Many: in rings, none on another.
    let crowd: Vec<Pin> = (0..30).map(|i| pin(&format!("p{i:02}"), YOU.0, YOU.1)).collect();
    let mut s = Stage::new(Camera::new(YOU.0, YOU.1, 15.0));
    s.frame(&[Act::Open { keys: vec!["p00".into()] }], &crowd, &View { still: true, ..v });
    let f = s.frame(&[], &crowd, &View { w: 3000.0, h: 3000.0, still: true, ..v });
    assert_eq!(f.spots.len(), 30);
    for (i, a) in f.spots.iter().enumerate() {
        assert!(f.spots[i + 1..].iter().all(|b| (a.x - b.x).hypot(a.y - b.y) > 55.0));
    }
}

#[test]
fn a_gathering_doesnt_flicker_on_its_border() {
    let mut s = Stage::new(Camera::new(0.0, 0.0, 15.0));
    let apart = |px: f64| [pin("ada", 0.0, 0.0), pin("bea", 0.0, px * 360.0 / 256.0 / 2f64.powi(15))];
    let still = View { still: true, ..view(0.0) };
    assert_eq!(s.frame(&[], &apart(50.0), &still).spots.len(), 2);
    assert_eq!(s.frame(&[], &apart(44.0), &still).spots.len(), 1);
    assert_eq!(s.frame(&[], &apart(50.0), &still).spots.len(), 1, "still one");
    assert_eq!(s.frame(&[], &apart(60.0), &still).spots.len(), 2);
}

#[test]
fn whoever_is_off_screen_is_at_its_edge() {
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0, YOU.1 + 0.2), pin("bea", YOU.0 + 0.0001, YOU.1 + 0.3), pin("cal", YOU.0 + 1.0, YOU.1)];
    let v = view(0.0);
    let mut s = Stage::opening(&pins, &v);
    let f = s.frame(&[], &pins, &v);
    assert_eq!(f.edges.len(), 2, "{:?}", f.edges);
    let east = &f.edges[0];
    assert_eq!((east.keys.as_slice(), east.away.as_str()), (["ada".to_string(), "bea".to_string()].as_slice(), "18 km"));
    assert!((east.turn - 90.0).abs() < 1.0 && east.x == 370.0);
    // Clear of what covers the map's top and bottom.
    assert!((f.edges[1].y - 90.0).abs() < 0.01 && f.edges[1].keys == ["cal"]);
    s.frame(&[Act::Fit { keys: vec!["ada".into(), "bea".into()] }], &pins, &v);
    let (f, _, _) = settle(&mut s, &pins, view(16.0));
    assert!(f.edges.iter().all(|e| !e.keys.contains(&"ada".to_string())) && f.spots.iter().any(|s| s.keys.contains(&"ada".to_string())), "{f:?}");
}

#[test]
fn following_stays_with_them_until_the_map_is_dragged() {
    let v = view(0.0);
    let mut pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 + 0.05, YOU.1)];
    let mut s = Stage::opening(&pins, &v);
    s.frame(&[], &pins, &v);
    s.frame(&[Act::Follow { key: Some("ada".into()) }], &pins, &v);
    let (f, frames, _) = settle(&mut s, &pins, view(16.0));
    assert!(frames > 10, "a flight, not a jump");
    let at = |f: &Frame| (spot(f, "ada").x.round(), spot(f, "ada").y.round());
    assert_eq!(at(&f), (200.0, 330.0));
    // She walks on: still in the middle.
    pins[1].lat += 0.0005;
    s.frame(&[], &pins, &view(20_000.0));
    let (f, _, _) = settle(&mut s, &pins, view(20_016.0));
    assert_eq!(at(&f), (200.0, 330.0));
    // A pinch keeps her there; a taller card moves her up, smoothly.
    let f = s.frame(&[Act::Hold, Act::Pinch { scale: 2.0, turn: 0.0, x: 10.0, y: 10.0 }], &pins, &view(30_000.0));
    assert_eq!(at(&f), (200.0, 330.0));
    s.frame(&[Act::Release { vx: 0.0, vy: 0.0, vz: 0.0, x: 0.0, y: 0.0 }], &pins, &view(30_016.0));
    let tall = |now| View { bottom: 400.0, ..view(now) };
    assert!(s.frame(&[], &pins, &tall(31_000.0)).moving);
    let (f, _, _) = settle(&mut s, &pins, tall(31_016.0));
    assert_eq!(at(&f), (200.0, 230.0));
    let f = s.frame(&[Act::Hold, Act::Pan { dx: 50.0, dy: 0.0 }], &pins, &tall(40_000.0));
    assert_eq!((s.follow.clone(), at(&f)), (None, (250.0, 230.0)));
}

#[test]
fn fingers_flick_pinch_and_turn() {
    let v = view(0.0);
    let mut s = Stage::new(Camera::new(YOU.0, YOU.1, 15.0));
    s.frame(&[Act::Hold, Act::Pan { dx: 10.0, dy: 0.0 }, Act::Release { vx: 1000.0, vy: 0.0, vz: 0.0, x: 0.0, y: 0.0 }], &[], &v);
    let before = s.camera;
    let (f, frames, at) = settle(&mut s, &[], view(16.0));
    let (x, _) = f.camera.to_screen(before.lat, before.lon, v.w, v.h);
    assert!((200.0 + 200.0..200.0 + 320.0).contains(&x) && frames > 30 && at < 2_500.0, "{x} {frames} {at}");
    // A small turn while pinching isn't one; a meant one is, from there.
    let pinch = |turn: f64| Act::Pinch { scale: 1.0, turn, x: 100.0, y: 100.0 };
    assert_eq!(s.frame(&[Act::Hold, pinch(8.0)], &[], &v).camera.bearing, 0.0);
    assert_eq!(s.frame(&[pinch(15.0)], &[], &v).camera.bearing, -3.0);
    assert_eq!(s.frame(&[pinch(42.0)], &[], &v).camera.bearing, -30.0);
    let up = Act::Release { vx: 0.0, vy: 0.0, vz: 0.0, x: 0.0, y: 0.0 };
    assert_eq!(s.frame(&[up.clone()], &[], &v).camera.bearing, -30.0);
    s.frame(&[Act::North], &[], &v);
    assert_eq!(settle(&mut s, &[], v).0.camera.bearing, 0.0);
    // Let go nearly north: north.
    s.frame(&[Act::Hold, pinch(17.0), up], &[], &v);
    assert_eq!(settle(&mut s, &[], v).0.camera.bearing, 0.0);
    // Zooming twice in a row goes two levels.
    let z = s.camera.zoom;
    let tap = Act::Zoom { by: 1.0, x: 200.0, y: 200.0, glide: true };
    s.frame(&[tap.clone()], &[], &v);
    s.frame(&[tap], &[], &view(50.0));
    assert!((settle(&mut s, &[], view(66.0)).0.camera.zoom - z - 2.0).abs() < 1e-6);
}

/// The phone's stage goes out and back as JSON each frame.
#[test]
fn a_stage_survives_json() {
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 + 0.01, YOU.1)];
    let mut a = Stage::opening(&pins, &view(0.0));
    let mut b = a.clone();
    let acts = [Act::Follow { key: Some("ada".into()) }];
    a.frame(&acts, &pins, &view(1.0));
    b.frame(&serde_json::from_str::<Vec<Act>>(&serde_json::to_string(&acts).unwrap()).unwrap(), &pins, &view(1.0));
    for i in 0..80 {
        b = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        let (x, y) = (a.frame(&[], &pins, &view(i as f64 * 16.0)), b.frame(&[], &pins, &view(i as f64 * 16.0)));
        assert!((x.camera.zoom - y.camera.zoom).abs() < 1e-6 && (x.camera.lat - y.camera.lat).abs() < 1e-9);
    }
}

#[tokio::test]
async fn the_demos_friends_read_well_and_are_found() {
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
    assert_eq!(grace.doing.as_deref(), v.friends.iter().find(|f| f.name == "Grace").and_then(|f| f.status.as_ref()).map(|s| s.line.as_str()));
    assert!(grace.doing.is_some() && grace.line == grace.doing.clone().unwrap(), "{grace:?}");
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

/// With a friend, our face is part of the pin; looking at one, it stands
/// beside them, and nobody's shown twice.
#[test]
fn we_gather_too_and_stand_beside_whoever_we_look_at() {
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 + 0.00005, YOU.1), pin("bea", YOU.0 - 0.02, YOU.1 + 0.2)];
    let v = View { corner: 100.0, ..view(0.0) };
    let mut s = Stage::opening(&pins, &v);
    let f = s.frame(&[], &pins, &v);
    assert_eq!(f.spots.iter().map(|s| s.keys.clone()).collect::<Vec<_>>(), [vec![ME.to_string(), "ada".into()]]);
    assert_eq!(f.edges[0].keys, ["bea"]);
    let (f, ..) = {
        s.frame(&[Act::Follow { key: Some("ada".into()) }], &pins, &v);
        settle(&mut s, &pins, v)
    };
    let (me, ada) = (spot(&f, ME), spot(&f, "ada"));
    assert!(((me.x - ada.x).hypot(me.y - ada.y) - 60.0).abs() < 1.0, "{me:?} {ada:?}");
}

/// The buttons in the lower corners don't cover anyone at the edge.
#[test]
fn an_edge_keeps_clear_of_the_corners() {
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 - 0.3, YOU.1 + 0.2)];
    for corner in [0.0, 150.0] {
        let v = View { corner, ..view(0.0) };
        let e = Stage::opening(&pins, &v).frame(&[], &pins, &v).edges[0].clone();
        assert!(e.y <= v.h - v.bottom - corner - 29.0, "{corner}: {e:?}");
    }
    // Between the corners there's nothing to keep clear of.
    let v = View { corner: 150.0, corner_left: 150.0, corner_right: 90.0, ..view(0.0) };
    for east in [0.0, 0.2, -0.2] {
        let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 - 0.3, YOU.1 + east)];
        let e = Stage::opening(&pins, &v).frame(&[], &pins, &v).edges[0].clone();
        assert!(e.y > v.h - v.bottom - 32.0 && (150.0..=310.0).contains(&e.x), "{east}: {e:?}");
    }
}

/// Wherever a friend is off to, and whichever faces are near it, their
/// marker is on the edge itself, off the buttons and off the faces.
#[test]
fn a_marker_is_always_at_the_very_edge() {
    let v = View { corner: 116.0, corner_left: 168.0, corner_right: 92.0, ..view(0.0) };
    let me = pin(ME, YOU.0, YOU.1);
    let s = Stage::opening(&[me.clone()], &v);
    let (l, r, t, b) = (30.0, 370.0, 90.0, 570.0);
    for turn in 0..72 {
        let a = (turn as f64 * 5.0).to_radians();
        let far = pin("ada", YOU.0 + 0.3 * a.cos(), YOU.1 + 0.3 * a.sin());
        let e = s.clone().frame(&[], &[me.clone(), far.clone()], &v).edges[0].clone();
        // Someone stands right there.
        let there = s.camera.from_screen(e.x, e.y, v.w, v.h);
        let f = s.clone().frame(&[], &[me.clone(), far, pin("bea", there.0, there.1)], &v);
        for (e, faces) in [(&e, vec![]), (&f.edges[0], vec![(200.0, 330.0), (e.x, e.y)])] {
            let on = |a: f64, b: f64| (a - b).abs() < 0.01;
            assert!(on(e.x, l) || on(e.x, r) || on(e.y, t) || on(e.y, b), "{turn}: {e:?}");
            assert!((l - 0.01..=r + 0.01).contains(&e.x) && (t - 0.01..=b + 0.01).contains(&e.y), "{turn}: {e:?}");
            assert!(e.y < 600.0 - 116.0 - 29.0 || (167.9..=308.1).contains(&e.x), "{turn}: under a button {e:?}");
            for (x, y) in faces {
                assert!((e.x - x as f64).hypot(e.y - y as f64) > 61.9, "{turn}: {e:?} on a face");
            }
        }
    }
}

/// However many buttons stand in the right corner, and however low the
/// map is, neither a marker nor a friend's face is under one.
#[test]
fn nobody_is_under_a_button() {
    for (h, n) in [(700.0, 2), (700.0, 4), (700.0, 5), (420.0, 2), (420.0, 4), (420.0, 5)] {
        let v = View { h, corner: 4.0 + 56.0 * n as f64, corner_left: 168.0, corner_right: 92.0, corner_left_up: Some(116.0), ..view(0.0) };
        let me = pin(ME, YOU.0, YOU.1);
        let s = Stage::opening(&[me.clone()], &v);
        let under = |x: f64, y: f64| v.buttons().iter().any(|b| x > b[0] && x < b[2] && y > b[1] && y < b[3]);
        for i in 0..=20 {
            for j in 0..=20 {
                let to = s.camera.from_screen(v.w * (i as f64 * 0.075 - 0.25), h * (j as f64 * 0.075 - 0.25), v.w, h);
                let f = s.clone().frame(&[], &[me.clone(), pin("ada", to.0, to.1)], &v);
                let face = f.spots.iter().filter(|s| s.keys == ["ada"]);
                let seen: Vec<_> = face.map(|s| (s.x, s.y)).chain(f.edges.iter().map(|e| (e.x, e.y))).collect();
                let with_us = f.spots.iter().any(|s| s.keys.len() > 1);
                assert!(with_us || seen.len() == 1, "{h} {n} {i},{j}: {seen:?}");
                assert!(seen.iter().all(|p| !under(p.0, p.1)), "{h} {n} {i},{j}: {seen:?} of {:?}", v.buttons());
            }
        }
    }
}

#[test]
fn an_edge_keeps_off_faces() {
    // Bea's at the bottom, Ada far off beneath her.
    let v = view(0.0);
    let mut s = Stage::opening(&[pin(ME, YOU.0, YOU.1)], &v);
    let low = s.frame(&[], &[pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 - 0.3, YOU.1)], &v).edges[0].clone();
    let there = s.camera.from_screen(low.x + 5.0, low.y - 10.0, v.w, v.h);
    let f = s.frame(&[], &[pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 - 0.3, YOU.1), pin("bea", there.0, there.1)], &v);
    let (e, b) = (&f.edges[0], f.spots.iter().find(|s| s.keys == ["bea"]).unwrap());
    assert!((e.x - b.x).hypot(e.y - b.y) >= 61.0, "{e:?} {b:?}");
}

#[test]
fn a_gathering_in_words() {
    assert_eq!(look::together(&["Ada", "Bea"]), "Ada and Bea");
    assert_eq!(look::together(&["Ada", "Bea", "Cal"]), "Ada, Bea and Cal");
    assert_eq!(look::together(&["Ada", "Bea", "Cal", "Dan", "Eve"]), "Ada, Bea and 3 more");
}

/// Ada a street away from us, as the demo opens: what she's doing is
/// written out, however large the phone's text.
#[test]
fn a_friend_near_us_keeps_their_words() {
    // 72 px apart at the opening zoom.
    let pins = [pin(ME, YOU.0, YOU.1), pin("ada", YOU.0 + 0.00194, YOU.1 - 0.0008)];
    for text in [0.0, 1.0, 1.3, 2.0] {
        let v = View { text, ..view(0.0) };
        let mut s = Stage::opening(&pins, &v);
        let f = s.frame(&[], &pins, &v);
        assert_eq!(f.spots.iter().map(|s| s.keys.join(" ")).collect::<Vec<_>>(), [ME, "ada"], "ours beneath");
        assert!((f.spots[0].x - f.spots[1].x).hypot(f.spots[0].y - f.spots[1].y) < 92.0);
        assert!(f.spots[1].line, "{text}: {:?}", f.spots);
    }
}
