//! The friend map in words, said once for every app
//! (docs/design/shared-logic.md): distances, times, a friend's card facts,
//! and the moments worth a notification.

use super::{weather, FriendView, MapEvent};
use crate::backend::BackendError;
use crate::{lang, tr, tr_n};
use serde::Serialize;

/// Until this old, something was just now (ms).
pub const JUST_NOW_MS: u64 = 45_000;

/// "just now", "5 min ago", "3 h ago", "2 d ago".
pub fn ago(ms: u64, now: u64) -> String {
    let s = now.saturating_sub(ms) / 1000;
    match s {
        _ if now.saturating_sub(ms) < JUST_NOW_MS => tr!("just now", in "when something was, on the friend map").into(),
        ..=3599 => tr_n!(n = ((s + 30) / 60).min(59), "{n} min ago"),
        3600..=86_399 => tr_n!(n = s / 3600, "{n} h ago", in "hours"),
        _ => tr_n!(n = s / 86_400, "{n} d ago", in "days"),
    }
}

/// "40 m", "1.3 km", "12 km": to the nearest 10 m, then a tenth of a km,
/// then a km, halves rounded up.
pub fn distance(m: f64) -> String {
    let m = m.max(0.0);
    let tens = (m / 10.0).round() * 10.0;
    if tens < 1000.0 {
        return tr!("{n} m", in "metres", n = tens as u64);
    }
    let tenths = (m / 100.0).round() as u128;
    if tenths < 100 {
        return tr!("{n} km", n = lang::tenths(tenths));
    }
    tr!("{n} km", n = (m / 1000.0).round() as u64)
}

/// "about a minute", "about 10 min", "about 1 h 5 min".
pub fn eta(s: u32) -> String {
    if s < 90 {
        tr!("about a minute", in "how long a way still takes").into()
    } else if s < 3600 {
        tr_n!(n = ((s + 30) / 60).min(59), "about {n} min", in "how long a way still takes")
    } else {
        tr!("about {h} h {min} min", in "how long a way still takes: about 1 h 5 min", h = s / 3600, min = (s % 3600) / 60)
    }
}

/// "13°C", "0°C" (never "-0°C"), halves rounded away from zero.
pub fn temperature(c: f32) -> String {
    tr!("{degrees}°C", in "the weather", degrees = c.round() as i32)
}

/// "80%"; `n`: a whole number, or one of `lang::tenths`.
pub fn percent(n: impl std::fmt::Display) -> String {
    tr!("{n}%", in "so much of a hundred: a battery, or how much of the map")
}

/// A sharing mode's name: "Precise", "Approximate", "Frozen", "Ghost", or
/// "Off".
pub fn mode_name(mode: &str) -> &'static str {
    match mode {
        "precise" => tr!("Precise", in "how somebody's location is shared"),
        "approximate" => tr!("Approximate", in "how somebody's location is shared"),
        "frozen" => tr!("Frozen", in "how somebody's location is shared: they stay at one spot on the map"),
        // For translators: somebody who's on the map, but not where: nobody
        // sees their place.
        "ghost" => tr!("Ghost", in "how somebody's location is shared"),
        _ => tr!("Off", in "how somebody's location is shared: it isn't"),
    }
}

/// What a rule shows someone instead (gates.rs); None: what we share.
pub fn instead(i: Option<super::gates::Instead>) -> &'static str {
    match i {
        None => tr!("As shared", in "what a friend sees of you, under a rule: as you share it otherwise"),
        Some(super::gates::Instead::Approximate) => tr!("Roughly", in "what a friend sees of you, under a rule: about where you are"),
        Some(super::gates::Instead::Nothing) => tr!("Nothing", in "what a friend sees of you, under a rule"),
    }
}

/// How long a share lasts: "always", "for 30 more min", "for 5 more h".
pub fn until(until: Option<u64>, now: u64) -> String {
    match until {
        None => tr!("always", in "for how long a location is shared").into(),
        Some(u) => {
            let left = u.saturating_sub(now) / 60_000;
            if left < 60 {
                tr_n!(n = left, "for {n} more min", in "for how long a location is shared")
            } else {
                tr_n!(n = left / 60, "for {n} more h", in "for how long a location is shared, in hours")
            }
        }
    }
}

/// What we share with someone, in a line: "Precise · for 30 more min", or
/// "Not sharing".
pub fn share_label(mode: &str, until_ms: Option<u64>, now: u64) -> String {
    if mode == "off" {
        return tr!("Not sharing", in "where you are, with a friend").into();
    }
    lang::facts([mode_name(mode).to_string(), until(until_ms, now)])
}

/// A moment worth a notification, in words; None for the rest. `name`
/// gives a friend's name.
pub fn moment(e: &MapEvent, name: impl Fn(&crate::Aci) -> String) -> Option<(String, String)> {
    Some(match e {
        MapEvent::Buzz { from } => (tr!("{name} buzzed you", name = name(from)), tr!("On the friend map").into()),
        MapEvent::Bump { with, count, .. } => (tr!("You're with {name}", name = name(with)), tr_n!(n = count, "The first time on the map", "{n} times now", in "under: You're with Ada")),
        MapEvent::Arrived { name } => (tr!("You've arrived", in "where you said you were going").into(), tr!("Your On My Way to {name} has ended", in "a person or a place", name = super::places::said(name))),
        // A trip to a place names it; one to us has no name.
        MapEvent::FriendArrived { who, name: place } => (tr!("{name} has arrived", name = name(who)), if place.is_empty() { tr!("They're with you").into() } else { super::places::said(place).into_owned() }),
        MapEvent::Sticker { from, emoji, by_pin } => {
            let line = match (*by_pin, emoji.is_empty()) {
                (true, true) => tr!("By your pin").into(),
                (true, false) => tr!("{emoji} By your pin", in "a sticker a friend put on the map"),
                (false, true) => tr!("At a spot on the friend map").into(),
                (false, false) => tr!("{emoji} At a spot on the friend map", in "a sticker a friend put on the map"),
            };
            (tr!("{name} put up a sticker for you", name = name(from)), line)
        }
        MapEvent::Burst { from, kind, emoji, first: true, .. } => {
            let title = if *kind == "buzz" { tr!("{name} is buzzing you", name = name(from)) } else { tr!("{name} is sending you a burst", in "of emoji, over the map", name = name(from)) };
            (title, if emoji.is_empty() { tr!("On the friend map").into() } else { emoji.clone() })
        },
        MapEvent::Ask { from, kind } => super::ask::notice(*kind, &name(from)),
        MapEvent::Answered { by, kind, yes } => super::ask::answered_notice(*kind, *yes, &name(by)),
        MapEvent::Watching { .. } | MapEvent::Changed | MapEvent::Burst { .. } => return None,
    })
}

/// Whether our location gets to someone we share with, under their name:
/// when one last went (None: never yet), whether the newest failed, and
/// whether there is one to send.
pub fn went(last: Option<u64>, failing: bool, located: bool, now: u64) -> String {
    match last {
        _ if !located => tr!("Not sent yet: waiting for this device's location").into(),
        None if failing => tr!("Hasn't gone through yet: trying again", in "our location, to a friend").into(),
        None => tr!("Not sent yet", in "our location, to a friend").into(),
        Some(at) if failing => tr!("Last went through {ago}: trying again", in "our location, to a friend: Last went through 5 min ago: trying again", ago = ago(at, now)),
        Some(at) => tr!("Sent {ago}", in "our location, to a friend: Sent 5 min ago", ago = ago(at, now)),
    }
}

/// Over a trip of ours that's being picked; `name` as `places::said` has it.
pub fn way_to(name: &str) -> String {
    tr!("On my way to {name}", in "you, to a friend or a place")
}

/// How a trip of ours goes: where to, how far it still is, and how long.
pub fn trip(name: &str, distance_m: Option<f64>, eta_s: Option<u32>) -> String {
    let far = distance_m.map(|m| tr!("{distance} as the crow flies", in "how far it still is: 1.3 km as the crow flies", distance = distance(m)));
    lang::facts([Some(way_to(name)), far, eta_s.map(eta)].into_iter().flatten())
}

/// Under it on the computer: who's been told.
pub fn can_follow(names: &[&str]) -> String {
    tr!("{names} can follow you precisely until you arrive.", in "on a trip of yours: friends", names = lang::list(names))
}

/// How much of the map we've been to, in squares.
pub fn squares(n: usize) -> String {
    tr_n!(n, "1 square of about 1 ha explored", "{n} squares of about 1 ha explored", in "the streets you've been to; ha: hectare")
}

/// And how much of the square around us; `percent`: "12%".
pub fn around_us(percent: &str) -> String {
    tr!("{percent} of the area around you explored", in "how much of the map somebody has been to")
}

/// A buzz that went, said to us.
pub fn buzzed(name: &str) -> String {
    tr!("Buzzed {name}", in "their phone buzzed because you pressed a button")
}

/// A buzz that didn't go, and why if Signal said.
pub fn buzz_failed(name: &str, e: &BackendError) -> String {
    not_sent(tr!("Couldn't buzz {name}"), e)
}

/// Something else that didn't go: `couldnt` is "Couldn't ask Ada".
pub fn not_sent(couldnt: String, e: &BackendError) -> String {
    match e {
        BackendError::Unsupported(_) | BackendError::RateLimited { .. } | BackendError::Challenge(_) => lang::because(&couldnt, &e.user_text()),
        _ => lang::sentences([lang::ended(&couldnt).as_str(), tr!("Check your connection and try again.")]),
    }
}

/// A line on a friend's card: what it says, and which icon goes with it
/// (each app draws its own): "place", "approximate", "frozen", "ghost",
/// "distance", "updated", "battery", "charging", "speed", "weather",
/// "trip", "together".
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fact {
    pub icon: &'static str,
    pub text: String,
    /// Whose data it is, to show as a link beside it: (words, URL).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<(&'static str, &'static str)>,
}

/// A friend's card, top to bottom.
pub fn facts(f: &FriendView, now: u64) -> Vec<Fact> {
    facts_for(None, f, now)
}

/// The same for someone else to read, who's `named` in them (see
/// `status::Reader`).
pub fn facts_for(named: Option<&str>, f: &FriendView, now: u64) -> Vec<Fact> {
    let mut out = vec![];
    let mut fact = |icon: &'static str, text: String| out.push(Fact { icon, text, credit: (icon == "weather").then_some(weather::CREDIT) });
    if let Some(p) = &f.place {
        fact("place", super::places::said(p).into_owned());
    }
    match f.mode.as_str() {
        "approximate" => fact("approximate", tr!("Roughly here (within {distance})", distance = distance(f.acc.into()))),
        "frozen" => fact("frozen", tr!("Frozen in place", in "a friend on the map").into()),
        "ghost" => fact("ghost", tr!("On the map, location hidden").into()),
        _ => {}
    }
    if let Some(d) = f.distance_m {
        fact("distance", tr!("{distance} away", in "how far off a friend is: 300 m away", distance = distance(d)));
    }
    if f.lat.is_some() {
        fact("updated", match f.mode.as_str() {
            _ if f.live => tr!("Live now", in "a friend on the map: where they are is known as they go").into(),
            "frozen" => tr!("Frozen {ago}", in "a friend on the map, who stays at one spot since: Frozen 5 min ago", ago = ago(f.at, now)),
            _ => tr!("Updated {ago}", in "where a friend is: Updated 5 min ago", ago = ago(f.at, now)),
        });
    }
    if let Some(b) = f.battery {
        fact(if f.charging { "charging" } else { "battery" }, if f.charging { tr!("{percent}%, charging", in "a friend's battery", percent = b) } else { percent(b) });
    }
    if let Some(s) = f.speed.filter(|s| *s > 0.5) {
        fact("speed", tr!("{n} km/h", in "how fast a friend is going", n = (s * 3.6).round() as u32));
    }
    if let Some(wx) = f.weather {
        fact("weather", wx.line());
    }
    if let Some(tr) = &f.trip {
        let trip = match named {
            _ if !tr.you => tr!("On the way to {name}", in "a person or a place", name = super::places::said(&tr.n)),
            None => tr!("On the way to you").into(),
            Some(name) => tr!("On the way to {name}", in "a person or a place"),
        };
        let trip = match tr.dm {
            Some(dm) => tr!("{trip}, {distance} as the crow flies", in "a friend's trip and how far is left: On the way to Ada, 3 km as the crow flies", distance = distance(dm.into())),
            None => trip,
        };
        fact("trip", match tr.eta {
            Some(e) => tr!("{trip} ({time})", in "a friend's trip and when it ends: On the way to Ada (12 min)", time = eta(e)),
            None => trip,
        });
    }
    if f.bumps > 0 {
        fact("together", if f.together {
            let with = match named {
                None => tr!("With you now", in "a friend on the map").into(),
                Some(name) => tr!("With {name} now", in "a friend on the map"),
            };
            lang::facts([with, tr_n!(n = f.bumps, "together once", "together {n} times", in "how often you two have met, after: With you now")])
        } else {
            tr_n!(n = f.bumps, "Together once", "Together {n} times", in "how often you two have met")
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friend_map::wire::{TripWire, Weather};
    use crate::Aci;

    #[test]
    fn words() {
        let now = 1_797_775_500_000;
        assert_eq!(ago(now, now), "just now");
        assert_eq!(ago(now - 5 * 60_000, now), "5 min ago");
        assert_eq!(ago(now - 3599_000, now), "59 min ago");
        assert_eq!(ago(now - 3 * 3_600_000, now), "3 h ago");
        assert_eq!(ago(now + 5000, now), "just now", "a clock a little ahead");
        assert_eq!(distance(42.0), "40 m");
        assert_eq!(distance(995.0), "1.0 km");
        assert_eq!(distance(1234.0), "1.2 km");
        assert_eq!(distance(1250.0), "1.3 km", "halves up, as the phone did");
        assert_eq!(distance(9960.0), "10 km");
        assert_eq!(eta(600), "about 10 min");
        assert_eq!(eta(3900), "about 1 h 5 min");
        assert_eq!(temperature(12.5), "13°C");
        assert_eq!(temperature(-0.4), "0°C");
        assert_eq!(temperature(-2.5), "-3°C");
        assert_eq!(share_label("off", None, now), "Not sharing");
        let at = now - 5 * 60_000;
        assert_eq!(went(None, false, false, now), "Not sent yet: waiting for this device's location");
        assert_eq!(went(None, true, true, now), "Hasn't gone through yet: trying again");
        assert_eq!(went(None, false, true, now), "Not sent yet");
        assert_eq!(went(Some(at), true, true, now), "Last went through 5 min ago: trying again");
        assert_eq!(went(Some(at), false, true, now), "Sent 5 min ago");
        assert_eq!(share_label("precise", None, now), "Precise · always");
        assert_eq!(share_label("approximate", Some(now + 30 * 60_000), now), "Approximate · for 30 more min");
        assert_eq!(share_label("ghost", Some(now + 5 * 3_600_000), now), "Ghost · for 5 more h");
    }

    #[test]
    fn moments() {
        let ada = Aci("ada".into());
        let name = |_: &Aci| "Ada".to_string();
        assert_eq!(moment(&MapEvent::Bump { with: ada.clone(), count: 3, shaken: false }, name), Some(("You're with Ada".into(), "3 times now".into())));
        assert_eq!(moment(&MapEvent::FriendArrived { who: ada.clone(), name: "Palace of Fine Arts".into() }, name).unwrap().1, "Palace of Fine Arts");
        assert_eq!(moment(&MapEvent::FriendArrived { who: ada.clone(), name: String::new() }, name).unwrap().1, "They're with you");
        assert_eq!(moment(&MapEvent::Sticker { from: ada.clone(), emoji: "🎉".into(), by_pin: true }, name), Some(("Ada put up a sticker for you".into(), "🎉 By your pin".into())));
        assert_eq!(moment(&MapEvent::Sticker { from: ada.clone(), emoji: String::new(), by_pin: false }, name).unwrap().1, "At a spot on the friend map");
        assert_eq!(moment(&MapEvent::Watching { by: ada }, name), None);
        assert_eq!(buzz_failed("Ada", &BackendError::Other("io".into())), "Couldn't buzz Ada. Check your connection and try again.");
        assert_eq!(buzz_failed("Ada", &BackendError::RateLimited { retry_after: None }), "Couldn't buzz Ada: Signal is limiting how fast this device sends.");
    }

    #[test]
    fn a_card_reads_top_to_bottom() {
        let now = 1_797_775_500_000;
        let f = FriendView {
            aci: Aci("ada".into()),
            name: "Ada".into(),
            mode: "approximate".into(),
            lat: Some(37.0),
            lon: Some(-122.0),
            acc: 2500,
            at: now - 10 * 60_000,
            received: now,
            battery: Some(80),
            charging: true,
            speed: Some(10.0),
            heading: None,
            weather: Some(Weather { t: 12.5, c: 3 }),
            place: Some("Home".into()),
            live: false,
            trip: Some(TripWire { id: 1, n: String::new(), d: None, you: true, dm: Some(1250), eta: Some(600), end: false, arr: false }),
            bumps: 2,
            together: true,
            watching: false,
            watching_you: false,
            distance_m: Some(1234.0),
            stale: false,
            facts: vec![],
            status: None,
            story: Default::default(),
            play: Default::default(),
            looking: None,
        };
        let said: Vec<(&str, String)> = facts(&f, now).into_iter().map(|f| (f.icon, f.text)).collect();
        let want = [
            ("place", "Home"),
            ("approximate", "Roughly here (within 2.5 km)"),
            ("distance", "1.2 km away"),
            ("updated", "Updated 10 min ago"),
            ("charging", "80%, charging"),
            ("speed", "36 km/h"),
            ("weather", "13°C, cloudy"),
            ("trip", "On the way to you, 1.3 km as the crow flies (about 10 min)"),
            ("together", "With you now · together 2 times"),
        ];
        assert_eq!(said, want.map(|(i, t)| (i, t.to_string())));
    }

    #[test]
    fn a_trip_of_ours() {
        assert_eq!(trip("Ada", Some(1290.), Some(600)), "On my way to Ada · 1.3 km as the crow flies · about 10 min");
        assert_eq!(trip("Ada", None, None), way_to("Ada"));
        assert_eq!(can_follow(&["Ada", "Grace"]), "Ada and Grace can follow you precisely until you arrive.");
        assert_eq!((squares(1), squares(40)), ("1 square of about 1 ha explored".into(), "40 squares of about 1 ha explored".into()));
        // Each whole, whatever the language.
        lang::with(lang::MADE_UP, || {
            let whole = |s: &str| assert!(s.starts_with('[') && s.ends_with(']') && s.matches('[').count() == 1, "{s}");
            let trip = trip("x", Some(1290.), Some(600));
            assert_eq!(trip.split(" · ").inspect(|s| assert!(s.starts_with('[') && s.ends_with(']'), "{s}")).count(), 3);
            [way_to("x"), can_follow(&["x"]), squares(3), around_us("12%")].iter().for_each(|s| whole(s));
        });
    }

    /// Said in two places, on its own and after the temperature: the same
    /// skies, in the same words.
    #[test]
    fn the_sky_after_the_temperature() {
        for c in 0..=120 {
            let w = Weather { t: 12.6, c };
            let small = w.sky().to_lowercase();
            assert_eq!(w.line(), if small.is_empty() { "13°C".into() } else { format!("13°C, {small}") }, "{c}");
        }
    }
}
