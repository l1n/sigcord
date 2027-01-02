use super::super::listening::{Playing, Track, GAP_MS, GAP_WATCHED_MS, MAX_TEXT, QUIET_MS, RENEW_MS, SETTLE_MS, SHOWN_MS};
use super::super::*;
use super::*;
use crate::friend_map::explored::{month_of, Totals, COMPARE_MS};

const S: u64 = 1_000;
const MIN: u64 = 60 * S;
const DAY: u64 = 24 * 60 * MIN;
/// 2025-12-06 05:46 UTC.
const T0: u64 = 1_765_000_000_000;

fn a(s: &str) -> Aci {
    Aci::new(s)
}

fn fix(lat: f64, lon: f64, at: u64) -> Fix {
    Fix { lat, lon, acc: 8.0, at, ..Default::default() }
}

/// On, and sharing with `with`.
fn on(with: &[&Aci]) -> FriendMap {
    let mut m = FriendMap::new(MapState::default(), Timings::default());
    m.set_enabled(true, T0);
    for f in with {
        m.set_share(f, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0).unwrap();
    }
    m
}

fn ours(out: &[Out]) -> Vec<Payload> {
    out.iter()
        .filter_map(|o| match o {
            Out::Send { payload: p @ (Payload::Music { .. } | Payload::Explored { .. }), .. } => Some(p.clone()),
            _ => None,
        })
        .collect()
}

fn song(t: &str) -> Option<Playing> {
    Some(Playing { app: "com.spotify.music".into(), audio: false, title: t.into(), artist: "Owls".into() })
}

fn titles(out: &[Out]) -> Vec<Option<String>> {
    ours(out)
        .into_iter()
        .filter_map(|p| match p {
            Payload::Music { m } => Some(m.map(|t| t.t)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_song_goes_to_whom_we_picked_and_seldom() {
    let bea = a("bea");
    let cy = a("cy");
    let mut m = on(&[&bea, &cy]);
    assert!(titles(&m.playing(song("One"), T0)).is_empty() && !m.listening_wanted());
    assert!(titles(&m.tick(T0 + MIN)).is_empty(), "nobody picked");
    m.listen_with(&bea, true, T0);
    m.playing(song("One"), T0);
    assert!(titles(&m.tick(T0 + SETTLE_MS - 1)).is_empty(), "skipped songs aren't said");
    let out = m.tick(T0 + SETTLE_MS);
    assert_eq!(titles(&out), [Some("One".to_string())]);
    assert!(out.iter().all(|o| !matches!(o, Out::Send { to, payload: Payload::Music { .. }, .. } if *to == cy)));
    // The next song waits its turn, and only the one on then goes.
    let first = T0 + SETTLE_MS;
    m.playing(song("Two"), first + MIN);
    m.playing(song("Three"), first + 4 * MIN);
    assert!(titles(&m.tick(first + GAP_MS - 1)).is_empty());
    assert_eq!(titles(&m.tick(first + GAP_MS)), [Some("Three".to_string())]);
    // The same one is said again before it lapses.
    assert!(titles(&m.tick(first + GAP_MS + RENEW_MS - 1)).is_empty());
    assert_eq!(titles(&m.tick(first + GAP_MS + RENEW_MS)).len(), 1);
    assert!(RENEW_MS < SHOWN_MS);
    // A pause isn't the end; quiet is.
    let t = first + GAP_MS + RENEW_MS + MIN;
    m.playing(None, t);
    m.playing(song("Three"), t + MIN);
    assert!(titles(&m.tick(t + MIN)).is_empty());
    m.playing(None, t + 2 * MIN);
    assert_eq!(titles(&m.tick(t + 2 * MIN + QUIET_MS)), [None]);
    assert!(titles(&m.tick(t + 2 * MIN + 2 * QUIET_MS)).is_empty(), "said once");
}

#[test]
fn a_friend_looking_hears_of_changes_sooner() {
    let bea = a("bea");
    let mut m = on(&[&bea]);
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0).unwrap();
    m.listen_with(&bea, true, T0);
    m.playing(song("One"), T0);
    assert_eq!(titles(&m.tick(T0 + SETTLE_MS)).len(), 1);
    m.receive(&bea, 1, Payload::Watch { on: true }, T0 + MIN, true);
    m.playing(song("Two"), T0 + MIN);
    assert_eq!(titles(&m.tick(T0 + MIN + GAP_WATCHED_MS)), [Some("Two".to_string())]);
}

#[test]
fn unpicked_or_off_takes_the_song_back() {
    let bea = a("bea");
    for how in 0..2 {
        let mut m = on(&[&bea]);
        m.listen_with(&bea, true, T0);
        m.playing(song("One"), T0);
        m.tick(T0 + SETTLE_MS);
        let out = if how == 0 { m.listen_with(&bea, false, T0 + MIN) } else { m.set_enabled(false, T0 + MIN) };
        assert_eq!(titles(&out), [None], "{how}");
        // One that didn't go is tried again.
        m.sent(&bea, &Payload::Music { m: None }, T0 + MIN, false);
        if how == 0 {
            assert!(titles(&m.tick(T0 + MIN + S)).is_empty());
            assert_eq!(titles(&m.tick(T0 + 3 * MIN)), [None]);
        }
    }
    // Blocked: they're off the list for good.
    let mut m = on(&[&bea]);
    m.listen_with(&bea, true, T0);
    m.drop_blocked(&[bea.clone()], T0);
    assert!(m.state.extras.listening.with.is_empty());
}

/// A song says what we're doing: only where our exact place goes too, and
/// taken back once it doesn't.
#[test]
fn a_song_never_goes_where_our_place_doesnt() {
    let bea = a("bea");
    let share = |mode, until| Share { mode, until, ..Default::default() };
    let muted = |m: &mut FriendMap| {
        m.state.muted.insert(bea.clone());
    };
    let shares = [
        share(Some(ShareMode::Ghost), None),
        share(Some(ShareMode::Frozen), None),
        share(Some(ShareMode::Approximate), None),
        share(None, None),
        share(Some(ShareMode::Precise), Some(T0 + 2 * MIN)),
    ];
    for how in 0..=shares.len() {
        let hide = |m: &mut FriendMap| match shares.get(how) {
            Some(s) => {
                m.set_share(&bea, s.clone(), T0 + MIN).unwrap();
            }
            None => muted(m),
        };
        let set = || {
            let mut m = on(&[&bea]);
            m.fix(fix(37.77, -122.45, T0), T0);
            m.listen_with(&bea, true, T0);
            m
        };
        // Hidden from the start.
        let mut m = set();
        hide(&mut m);
        let late = T0 + 3 * MIN;
        m.playing(song("One"), late);
        assert!(titles(&m.tick(late + SETTLE_MS)).is_empty() && titles(&m.tick(late + GAP_MS)).is_empty(), "{how}");
        assert!(m.listening_view(late, &|a| a.0.clone()).rows[0].held.is_some(), "{how}");
        // Hidden after: taken back, once, though it's still playing.
        let mut m = set();
        m.playing(song("One"), T0);
        assert_eq!(titles(&m.tick(T0 + SETTLE_MS)).len(), 1);
        let mut said = match shares.get(how) {
            Some(s) => titles(&m.set_share(&bea, s.clone(), T0 + MIN).unwrap()),
            None => {
                muted(&mut m);
                vec![]
            }
        };
        said.extend(titles(&m.tick(late)));
        assert_eq!(said, [None], "{how}");
        assert!(titles(&m.tick(late + GAP_MS + RENEW_MS)).is_empty(), "{how}");
    }
    // A trip shown to someone we ghost doesn't bring the music.
    let mut m = on(&[&bea]);
    m.fix(fix(37.77, -122.45, T0), T0);
    m.set_share(&bea, share(Some(ShareMode::Ghost), None), T0).unwrap();
    m.listen_with(&bea, true, T0);
    m.start_trip(trip::TripDest::Place { name: "Studio".into(), lat: 37.8, lon: -122.4 }, [bea.clone()].into(), T0).unwrap();
    m.playing(song("One"), T0);
    assert!(titles(&m.tick(T0 + SETTLE_MS)).is_empty());
}

#[test]
fn a_ghosts_totals_are_taken_back() {
    let bea = a("bea");
    let mut m = on(&[&bea]);
    m.fix(fix(37.77, -122.45, T0), T0);
    assert_eq!(ours(&m.compare_with(&bea, true, T0)).len(), 1);
    let ghost = Share { mode: Some(ShareMode::Ghost), ..Default::default() };
    let mut out = m.set_share(&bea, ghost, T0 + MIN).unwrap();
    out.extend(m.tick(T0 + 2 * MIN));
    assert!(matches!(ours(&out)[..], [Payload::Explored { on: false, n: None }]));
    assert!(ours(&m.tick(T0 + 3 * COMPARE_MS)).is_empty());
}

#[test]
fn only_music_apps_count() {
    let p = |app: &str, audio| Playing { app: app.into(), audio, title: "x".into(), artist: String::new() };
    assert!(p("com.spotify.music", false).is_music() && p("some.player", true).is_music());
    assert!(!p("com.android.chrome", false).is_music() && !p("com.google.android.youtube", false).is_music());
    assert!(!Playing { title: " ".into(), ..p("com.spotify.music", true) }.is_music());
}

#[test]
fn a_friends_song_shows_and_lapses() {
    let bea = a("bea");
    let mut m = on(&[&bea]);
    let hear = |m: &mut FriendMap, t: &str, at| m.receive(&bea, 1, Payload::Music { m: Some(Track { t: t.into(), a: "Owls".into(), at }) }, T0, true);
    hear(&mut m, "Nig\nht \u{202E}Bus", T0 + DAY);
    assert_eq!(m.listening_line(&bea, T0).as_deref(), Some("Listening to Nig ht Bus by Owls"));
    assert_eq!(m.listening_line(&bea, T0 + 8 * MIN).as_deref(), Some("Listening to Nig ht Bus by Owls · 8 min ago"));
    assert_eq!(m.listening_line(&bea, T0 + SHOWN_MS), None);
    hear(&mut m, &"x".repeat(500), T0);
    assert_eq!(m.listening_line(&bea, T0).unwrap().len(), "Listening to  by Owls".len() + MAX_TEXT);
    // One that waited for our phone to wake is as old as it says.
    hear(&mut m, "Old", T0 - 40 * MIN);
    assert!(!m.listening_line(&bea, T0).unwrap().contains("Old"));
    m.receive(&bea, 1, Payload::Music { m: None }, T0, true);
    hear(&mut m, "Old", T0 - 40 * MIN);
    assert_eq!(m.listening_line(&bea, T0), None);
    assert_eq!(m.listening_line(&bea, T0), None);
    // Not from someone who isn't on our map.
    let cy = a("cy");
    m.receive(&cy, 1, Payload::Music { m: Some(Track { t: "Hi".into(), a: String::new(), at: T0 }) }, T0, true);
    assert_eq!(m.listening_line(&cy, T0), None);
}

#[test]
fn the_longest_song_fits_a_friends_payload() {
    for c in ["🎵", "\"", "é"] {
        let t = Track { t: c.repeat(MAX_TEXT), a: c.repeat(MAX_TEXT), at: u64::MAX };
        assert!(wire::encode(&Payload::Music { m: Some(t) }).unwrap().len() <= wire::FRIEND_MAX, "{c}");
    }
    let most = Totals { sq: u32::MAX, km: u32::MAX, co: u32::MAX, re: u32::MAX, ci: u32::MAX };
    assert_eq!(wire::encode(&Payload::Explored { on: true, n: Some(most) }).unwrap().len(), 512);
}

#[test]
fn totals_go_only_when_both_choose_and_once_a_day() {
    let (ann, bea) = (a("ann"), a("bea"));
    let (mut m, mut n) = (on(&[&bea]), on(&[&ann]));
    m.fix(fix(37.8020, -122.4477, T0), T0);
    // Ann chooses: Bea hears that, and no number.
    let out = m.compare_with(&bea, true, T0);
    assert_eq!(ours(&out), [Payload::Explored { on: true, n: None }]);
    let deliver = |to: &mut FriendMap, from: &Aci, out: &[Out], at: u64| ours(out).into_iter().flat_map(|p| to.receive(from, 1, p, at, true)).collect::<Vec<_>>();
    deliver(&mut n, &ann, &out, T0);
    let name = |x: &Aci| x.0.clone();
    let row = |m: &FriendMap, who: &Aci| m.explored_view(T0, &name).compare.rows.into_iter().find(|r| r.aci.as_ref() == Some(who)).unwrap();
    assert_eq!(row(&n, &ann).line, "Wants to compare with you");
    assert_eq!(row(&m, &bea).line, "Shows once they choose you too");
    // Bea does too: her totals go at once, and Ann's once she hears.
    let out = n.compare_with(&ann, true, T0 + S);
    assert!(matches!(ours(&out)[..], [Payload::Explored { on: true, n: Some(_) }]), "{out:?}");
    deliver(&mut m, &bea, &out, T0 + S);
    let out = m.tick(T0 + 2 * S);
    assert_eq!(ours(&out), [Payload::Explored { on: true, n: Some(Totals { sq: 1, km: 1, co: 1, re: 1, ci: 1 }) }]);
    deliver(&mut n, &ann, &out, T0 + 2 * S);
    assert_eq!((row(&n, &ann).rank, row(&n, &ann).line.as_str()), (Some(1), "1 square · 1 country · 1 city"));
    // New squares wait for the day to pass, and no news is no message.
    assert!(ours(&n.tick(T0 + 3 * DAY)).is_empty());
    m.fix(fix(37.8590, -122.4852, T0 + DAY / 2), T0 + DAY / 2);
    assert!(ours(&m.tick(T0 + DAY / 2)).is_empty());
    assert_eq!(ours(&m.tick(T0 + 2 * S + COMPARE_MS)).len(), 1);
    // Bea stops: Ann's numbers for her go no further, nor Bea's stay.
    let out = n.compare_with(&ann, false, T0 + 4 * DAY);
    assert_eq!(ours(&out), [Payload::Explored { on: false, n: None }]);
    deliver(&mut m, &bea, &out, T0 + 4 * DAY);
    assert_eq!(row(&m, &bea).line, "Shows once they choose you too");
    m.fix(fix(37.90, -122.50, T0 + 6 * DAY), T0 + 6 * DAY);
    assert!(ours(&m.tick(T0 + 8 * DAY)).is_empty());
}

#[test]
fn finer_squares_places_and_months() {
    let mut m = on(&[]);
    m.set_offset(-8 * 3600);
    // The palace to the bridge on foot, a fix a minute: 2025-12-05 there.
    for i in 0..30u64 {
        let t = i as f64 / 30.0;
        m.fix(fix(37.8020 + 0.006 * t, -122.4477 - 0.027 * t, T0 + i * MIN), T0 + i * MIN);
    }
    let e = &m.state.extras.explored;
    assert!(e.fine.len() > m.state.footprint.len() && e.fine.len() < 16 * m.state.footprint.len());
    assert!(e.fine.iter().all(|k| {
        let (x, y) = footprint::unkey(*k);
        m.state.footprint.contains(&footprint::key(x >> 2, y >> 2))
    }));
    // A rough fix across town is a footprint square, and no finer.
    let fine = e.fine.len();
    m.fix(Fix { acc: 900.0, ..fix(37.75, -122.40, T0 + 90 * MIN) }, T0 + 90 * MIN);
    assert_eq!(m.state.extras.explored.fine.len(), fine);
    let v = m.explored_view(T0 + DAY, &|_| String::new());
    assert_eq!((v.countries[0].name.as_str(), v.countries[0].line.as_str(), v.countries[0].icon.as_str()), ("United States of America", "1 of 51 regions", "🇺🇸"));
    assert_eq!((v.regions[0].name.as_str(), v.cities[0].name.as_str()), ("California", "San Francisco"));
    assert_eq!((v.months.len(), v.months[0].name.as_str(), v.empty), (1, "December 2025", None));
    let r = m.recap(v.months[0].id).unwrap();
    assert_eq!(v.stats[0].label, format!("in {} squares", m.state.footprint.len()));
    assert!(r.stats[0].value.ends_with(" km²"));
    assert_eq!(r.stats[1..].iter().map(|s| format!("{} {}", s.value, s.label)).collect::<Vec<_>>(), ["1 day on the map", "1 new country"]);
    assert_eq!(r.names.as_deref(), Some("New: 🇺🇸 United States of America, San Francisco"));
    assert!(!r.shape.is_empty() && r.quilt.len() == 64);
    // In another language the number still stands alone, big, over what it
    // counts, and the picture's pattern is the same.
    let theirs = crate::lang::with(crate::lang::MADE_UP, || m.recap(v.months[0].id)).unwrap();
    for (ours, theirs) in r.stats[1..].iter().zip(&theirs.stats[1..]) {
        assert!(theirs.value == ours.value && theirs.label != ours.label && !theirs.label.contains(&ours.value), "{theirs:?}");
        assert!(!theirs.label.contains('\u{2068}'), "{theirs:?}");
    }
    assert_eq!(theirs.quilt, r.quilt);
    assert!(m.recap(202001).is_none());
    // Drawn: fine squares near, grouped far out, whole ones where rough.
    let at = |lat, lon, z| {
        let (x, y) = geo::tile_xy(lat, lon, z);
        (x as u32, y as u32)
    };
    let (x, y) = at(37.8020, -122.4477, 17);
    let near = m.explored_cells(17, x - 200, y - 200, x + 400, y + 400);
    assert_eq!((near.z, near.cells.len(), near.coarse.len()), (17, fine, 1));
    let far = m.explored_cells(5, 0, 0, 31, 31);
    assert_eq!(far.cells, [at(37.8020, -122.4477, 5)]);
    // Forgotten, all of it.
    m.clear_footprint();
    let v = m.explored_view(T0 + DAY, &|_| String::new());
    assert!(v.empty.is_some() && v.countries.is_empty() && v.months.is_empty() && m.state.extras.explored.fine.is_empty());
}

#[test]
fn a_footprint_from_before_gets_its_names() {
    let mut old = MapState { enabled: true, ..Default::default() };
    for (lat, lon) in [(48.8584, 2.2945), (35.6586, 139.7454)] {
        footprint::add(&mut old.footprint, None, lat, lon, 0);
    }
    let json = serde_json::to_value(&old).map(|mut v| {
        v.as_object_mut().unwrap().remove("extras");
        v
    });
    let mut m = FriendMap::new(serde_json::from_value(json.unwrap()).unwrap(), Timings::default());
    m.tick(T0);
    let e = &m.state.extras.explored;
    assert!(e.naming_done && e.countries.keys().eq(["FRA", "JPN"]) && e.countries.values().all(|at| *at == 0));
    let v = m.explored_view(T0, &|_| String::new());
    assert!(v.months.is_empty() && v.stats[1].value == "2" && v.stats[2].value == "2");
}

/// The map opens on where we've been most, not where we happen to be.
#[test]
fn explored_opens_where_weve_been_most() {
    let mut m = on(&[]);
    assert_eq!(m.explored_view(T0, &|_| String::new()).most, None);
    // A town's worth in San Francisco, and a square in Paris since.
    for i in 0..60u64 {
        let t = (i % 10) as f64;
        m.fix(fix(37.75 + 0.01 * (i / 10) as f64, -122.50 + 0.01 * t, T0 + i * 20 * MIN), T0 + i * 20 * MIN);
    }
    m.fix(fix(48.8584, 2.2945, T0 + 5 * DAY), T0 + 5 * DAY);
    let (lat, lon, zoom) = m.explored_view(T0 + 5 * DAY, &|_| String::new()).most.unwrap();
    assert!(geo::distance_m((lat, lon), (37.775, -122.455)) < 4_000.0, "{lat} {lon}");
    assert!((10.0..=14.0).contains(&zoom));
}

#[test]
fn a_widget_says_cycling_and_no_more() {
    let bea = a("bea");
    let mut m = on(&[&bea]);
    m.receive(&bea, 1, Payload::Ghost, T0, true);
    let mut v = m.view(T0, &|_| "Bea".to_string());
    let f = &mut v.friends[0];
    f.status = Some(shape::StatusView { icon: "cycling", line: "Cycling, or something like it".into(), short: Some("Cycling".into()), full: Default::default(), since: None, just: false, aside: None, place: None });
    let w = m.widget(&v, T0);
    assert_eq!((w.friends[0].line.as_str(), w.friends[0].short.as_str()), ("Cycling", "Cycling"));
    v.friends[0].status = Some(shape::StatusView { icon: "place", line: "At Dolores Park, with Theo".into(), short: Some("At Dolores Park".into()), full: Default::default(), since: None, just: false, aside: None, place: None });
    let w = m.widget(&v, T0);
    assert_eq!((w.friends[0].line.as_str(), w.friends[0].short.as_str()), ("At Dolores Park, with Theo", "At Dolores Park"));
}

#[test]
fn months_are_the_phones_own() {
    // 2026-01-01 03:00 UTC is still December in San Francisco.
    let ms = 1_767_236_400_000;
    assert_eq!(month_of(ms, 0), (202601, 1));
    assert_eq!(month_of(ms, -8 * 3600), (202512, 31));
}

#[test]
fn closest_by_days_not_by_messages() {
    use crate::friend_map::closeness::{day, Days};
    let (bea, cy, di) = (a("bea"), a("cy"), a("di"));
    let mut m = on(&[&bea, &cy, &di]);
    let today = day(T0);
    let wrote = |days: &[u64]| Days { they_wrote: days.iter().map(|d| today - d).collect(), we_wrote: days.iter().map(|d| today - d).collect(), ..Default::default() };
    let days = [(bea.clone(), wrote(&[0, 1, 2, 3, 4])), (cy.clone(), wrote(&[80, 81, 82, 83])), (di.clone(), Days::default())].into();
    assert!(m.closest_due(T0));
    m.set_days(&days, T0);
    assert!(!m.closest_due(T0 + MIN));
    assert_eq!(m.closest(), [bea.clone()], "long ago isn't close");
    // Meeting counts most.
    for d in 0..4 {
        m.met(&di, T0 - d * DAY);
    }
    m.set_days(&days, T0);
    assert_eq!(m.closest(), [di.clone(), bea.clone()]);
    let mut list = vec![a("bea"), a("cy"), a("di")];
    m.by_closeness(&mut list, |x| x);
    assert_eq!(list, [di, bea, cy]);
    m.set_closest(false);
    assert!(m.closest().is_empty());
}

#[test]
fn a_widget_says_whats_up_and_how_old() {
    let bea = a("bea");
    let mut m = on(&[&bea]);
    let name = |_: &Aci| "Bea".to_string();
    let widget = |m: &FriendMap, now| {
        let mut v = m.view(now, &name);
        m.dress(&mut v, now);
        m.widget(&v, now)
    };
    assert_eq!(widget(&m, T0).state, "empty");
    m.fix(fix(37.8020, -122.4477, T0), T0);
    let loc = wire::Loc { m: WireMode::Precise, la: 37.81, lo: -122.4477, ac: 5, at: T0, bt: None, ch: false, sp: None, hd: None, wx: None, pl: Some("Studio".into()), tr: None, lv: false };
    m.receive(&bea, 1, Payload::Loc(loc), T0, true);
    let w = widget(&m, T0 + MIN);
    let f = &w.friends[0];
    assert_eq!((w.state, f.line.is_empty(), f.distance.as_deref(), f.at, f.can_buzz), ("friends", false, Some("890 m away"), T0, true));
    m.receive(&bea, 1, Payload::Music { m: Some(Track { t: "Night".into(), a: "Owls".into(), at: T0 }) }, T0, true);
    assert_eq!(widget(&m, T0 + MIN).friends[0].aside.as_deref(), Some("Listening to Night by Owls"));
    // Its line is the map's own status, without how long: that goes stale.
    let mut v = m.view(T0 + 20 * MIN, &name);
    let s = v.friends[0].status.clone().unwrap();
    assert!(s.full.plain().starts_with(&format!("{} ", s.line)), "{s:?}");
    assert_eq!(m.widget(&v, T0 + 20 * MIN).friends[0].line, s.line);
    // Out of reach, it's where they were last.
    v.friends[0].status = Some(shape::StatusView { icon: "offline", line: "Out of reach".into(), aside: Some("Last seen at home".into()), ..s });
    assert_eq!(m.widget(&v, T0 + 20 * MIN).friends[0].line, "Last seen at home");
    // A rough location's map is drawn from further off.
    m.receive(&bea, 1, Payload::Ghost, T0 + MIN, true);
    let w = widget(&m, T0 + 2 * MIN);
    assert_eq!((w.friends[0].lat, w.friends[0].distance.as_deref()), (None, None));
    m.set_enabled(false, T0 + 3 * MIN);
    let w = widget(&m, T0 + 3 * MIN);
    assert!(w.state == "off" && w.friends.is_empty());
}
