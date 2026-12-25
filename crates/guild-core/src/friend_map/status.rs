//! What someone is doing, in one line and how long, from their [`Life`] and
//! what they last sent. Worked out by whoever reads it: nobody sends a
//! status.

use super::life::{Go, Life, Part, PlaceIs, What};
use super::places::{Place, PlaceKind};
use super::shape::StatusView;
use super::wire::TripWire;
use super::{geo, words};
use crate::ids::Aci;
use crate::report::{and_list, possessive};

/// Newly there: this long.
const JUST_MS: u64 = 5 * 60_000;
/// This near the end of a trip, they're arriving.
const NEARLY_M: u32 = 300;
const NEARLY_S: u32 = 120;

/// About what fits under a face, in letters.
const BRIEF: usize = 22;

/// Who reads it, and what they know.
pub struct Reader<'a> {
    pub now: u64,
    /// The reader's own places (never sent): someone at our home is at ours.
    pub places: &'a [Place],
    /// Where friends said their homes are, today.
    pub homes: Vec<(Aci, (f64, f64))>,
    pub name: &'a dyn Fn(&Aci) -> String,
    /// What the lines call whoever they're for: "you", or by name when
    /// someone else reads them ("How Ada sees you").
    pub you: &'a str,
}

/// What they last sent, apart from where.
pub struct Said<'a> {
    pub mode: &'a str,
    pub received: u64,
    pub trip: Option<&'a TripWire>,
}

/// A place in words: its icon, being there, and just having got there.
pub struct There {
    pub icon: &'static str,
    pub at: String,
    pub got: String,
}

impl Reader<'_> {
    /// Where a stay is: what they call it, else what we do, else whose home
    /// it is.
    pub fn there(&self, who: Option<&Aci>, stay: &Part) -> There {
        let t = |icon, at: String, got: String| There { icon, at, got };
        let named = |icon, n: &str| t(icon, format!("At {n}"), format!("Just got to {n}"));
        if let What::Stay { place: Some((n, kind)) } = &stay.what {
            return match kind {
                PlaceIs::Home => t("home", "At home".into(), "Just got home".into()),
                PlaceIs::Work if n.eq_ignore_ascii_case("work") => named("work", "work"),
                PlaceIs::Work => named("work", n),
                PlaceIs::Other => named("place", n),
            };
        }
        if who.is_some() {
            if let Some(p) = super::places::place_at(self.places, stay.at.0, stay.at.1) {
                return match p.kind {
                    PlaceKind::Home => named("friend_home", "your place"),
                    PlaceKind::Work => named("work", "your work"),
                    PlaceKind::Custom => named("place", &p.name),
                };
            }
        }
        if let Some((a, _)) = self.homes.iter().find(|(a, p)| Some(a) != who && geo::distance_m(*p, stay.at) <= super::places::VISIT_RADIUS_M) {
            return named("friend_home", &format!("{} home", possessive(&(self.name)(a))));
        }
        t("spot", "Staying put".into(), "Just stopped somewhere".into())
    }
}

/// "just now", "for 5 min", "for 2 h"; `cut`: since before we could tell.
pub fn lasting(since: u64, cut: bool, now: u64) -> String {
    let min = now.saturating_sub(since) / 60_000;
    let more = if cut { " or more" } else { "" };
    match min {
        0 => "just now".into(),
        1..=59 => format!("for {min} min{more}"),
        _ => format!("for {} h{more}", min / 60),
    }
}

fn going(how: Go) -> (&'static str, &'static str) {
    match how {
        Go::Walk => ("walking", "Walking"),
        Go::Cycle => ("cycling", "Cycling, probably"),
        Go::Wheels => ("driving", "On wheels"),
        Go::Train => ("train", "On a fast train"),
        Go::Plane => ("plane", "In the air"),
    }
}

/// `who`: None for ourselves. `quiet_ms`: unheard for this long is out of reach.
pub fn of(who: Option<&Aci>, life: Option<&Life>, said: &Said, r: &Reader, quiet_ms: u64) -> StatusView {
    let view = |icon, line: String| StatusView { icon, line, short: None, since: None, lasting: None, aside: None };
    // They say so once: silence since says nothing.
    if said.mode == "ghost" {
        return StatusView { short: Some("Place hidden".into()), ..view("ghost", "On the map, place hidden".into()) };
    }
    if who.is_some() && r.now.saturating_sub(said.received) >= quiet_ms {
        let last = life.and_then(Life::now).filter(|_| said.mode == "precise").and_then(|p| match &p.what {
            What::Go { how } => Some(going(*how).1.to_string()),
            _ => Some(r.there(who, p)).filter(|t| t.icon != "spot").map(|t| t.at),
        });
        let aside = last.map(|l| format!("Last seen {}{}", l[..1].to_lowercase(), &l[1..]));
        return StatusView { since: Some(said.received), lasting: Some(lasting(said.received, false, r.now)), aside, ..view("offline", "Out of reach".into()) };
    }
    match said.mode {
        "frozen" => return StatusView { short: Some("Frozen".into()), ..view("frozen", "Frozen at one spot".into()) },
        "approximate" => return StatusView { short: Some("Around here".into()), ..view("approximate", "Somewhere around here".into()) },
        _ => {}
    }
    if let Some(t) = said.trip.filter(|t| !t.end) {
        let near = t.dm.is_some_and(|d| d <= NEARLY_M) || t.eta.is_some_and(|e| e <= NEARLY_S);
        let to = if t.you { r.you } else { &t.n };
        let line = match (near, t.you) {
            (true, true) => format!("Nearly with {to}"),
            (true, false) => format!("Nearly at {to}"),
            (false, _) => format!("On the way to {to}"),
        };
        let short = Some(if near { "Nearly there" } else { "On the way" }.into()).filter(|_| !t.you || r.you != "you");
        return StatusView { short, lasting: t.eta.filter(|_| !near).map(|e| format!("· {} to go", words::eta(e))), ..view(if near { "arriving" } else { "on_my_way" }, line) };
    }
    let Some(part) = life.and_then(Life::now) else { return view("spot", "On the map".into()) };
    // With whom: the reader first.
    let life = life.unwrap();
    let with_reader = life.parts.iter().any(|p| p.end.is_none() && p.what == What::Met { who: None });
    let mut names: Vec<String> = with_reader.then(|| r.you.to_string()).into_iter().collect();
    names.extend(life.company().iter().map(|a| (r.name)(a)));
    let with = and_list(&names);
    let (icon, line, cut) = match &part.what {
        What::Go { how } => {
            let (icon, line) = going(*how);
            (icon, line.to_string(), false)
        }
        _ => {
            let there = r.there(who, part);
            let just = !part.cut && r.now.saturating_sub(part.start) < JUST_MS;
            (there.icon, if just { there.got } else { there.at }, part.cut)
        }
    };
    let base = match &part.what {
        What::Go { how: Go::Cycle } => "Cycling".to_string(),
        _ => line.clone(),
    };
    let (icon, line) = match (with.is_empty(), icon) {
        (true, _) => (icon, line),
        // Nowhere to name: who with says more.
        (false, "spot") => ("with", format!("With {with}")),
        (false, _) => (icon, format!("{base}, with {with}")),
    };
    // Under a face there's room for a few words: with whom, if it fits.
    let brief = match with.is_empty() || icon == "with" {
        true if icon == "with" => line.clone(),
        true => base,
        false => Some(format!("{base} with {with}")).filter(|s| s.chars().count() <= BRIEF).unwrap_or(base),
    };
    let short = Some(brief).filter(|s| *s != line);
    let aside = aside(who, part, icon, r.now).filter(|_| with.is_empty());
    // Only just heard of: how long they've been there, we can't tell.
    let known = !cut || r.now.saturating_sub(part.start) >= 60_000;
    StatusView { icon, line, short, since: known.then_some(part.start), lasting: known.then(|| lasting(part.start, cut, r.now)), aside: aside.map(Into::into) }
}

/// A smaller line under a long stay, on about half of them: always the same
/// one for the same stay and stretch of it.
fn aside(who: Option<&Aci>, part: &Part, icon: &str, now: u64) -> Option<&'static str> {
    // Half an hour, two hours, six.
    let min = now.saturating_sub(part.start) / 60_000;
    let stretch = match min {
        0..=29 => return None,
        30..=119 => 0,
        120..=359 => 1,
        _ => 2,
    };
    let lines: [&[&str]; 3] = match icon {
        "home" => [&["Shoes off, kettle on", "Reading the post"], &["The sofa has them", "Asking the fridge again"], &["The plants are pleased", "Has met every chair"]],
        "work" => [&["Coat still warm", "Opening the first tab"], &["Up to their elbows", "The tea went cold"], &["The lights know them by now", "Someone save them a biscuit"]],
        "friend_home" => [&["Hasn't sat down yet", "Getting the tour"], &["Second cup by now", "Said goodbye once already"], &["Has a favourite mug there", "Knows where the towels are"]],
        "place" | "spot" => [&["Taking it in", "Found a seat"], &["In no hurry", "Watching the light move"], &["Part of the scenery", "The pigeons know them"]],
        _ => return None,
    };
    let seed = who.map_or(7, |a| a.0.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()))) as u64 ^ (part.id / 60_000) ^ stretch as u64 * 5;
    let n = (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 60) as usize;
    lines[stretch].get(n / 4).copied()
}

#[cfg(test)]
mod tests {
    use super::super::life::{Point, QUIET_MS};
    use super::*;

    const MIN: u64 = 60_000;
    const T0: u64 = 1_765_000_000_000;

    fn name(a: &Aci) -> String {
        a.0[..1].to_uppercase() + &a.0[1..]
    }
    fn at(min: u64, m: f64) -> Point {
        Point { at: T0 + min * MIN, p: (37.77 + m / 111_195.0, -122.45), acc: 8.0, ..Default::default() }
    }
    fn place(kind: PlaceKind, n: &str) -> Place {
        Place { id: "p".into(), name: n.into(), kind, lat: 37.77, lon: -122.45, radius_m: 100 }
    }
    fn say(life: &Life, r: &Reader) -> (String, Option<String>) {
        let s = of(Some(&Aci("ada".into())), Some(life), &Said { mode: "precise", received: r.now, trip: None }, r, 40 * MIN);
        (s.line, s.lasting)
    }
    fn reader(places: &[Place], min: u64) -> Reader<'_> {
        Reader { now: T0 + min * MIN, places, homes: vec![], name: &name, you: "you" }
    }

    #[test]
    fn places_in_words() {
        let mut l = Life::default();
        l.feed(at(0, 5_000.0));
        l.feed(Point { speed: Some(11.0), ..at(3, 3_000.0) });
        l.feed(Point { speed: Some(11.0), ..at(6, 0.0) });
        assert_eq!(say(&l, &reader(&[], 7)), ("On wheels".into(), Some("for 7 min".into())));
        l.settle(T0 + 6 * MIN + QUIET_MS);
        let said = |places: &[Place], min| say(&l, &reader(places, min)).0;
        assert_eq!(said(&[], 11), "Staying put");
        assert_eq!(said(&[], 10), "Just stopped somewhere");
        assert_eq!(said(&[place(PlaceKind::Home, "Home")], 30), "At your place");
        assert_eq!(said(&[place(PlaceKind::Work, "Studio")], 30), "At your work");
        assert_eq!(said(&[place(PlaceKind::Custom, "the lake")], 30), "At the lake");
        // Bea said this is home; to Bea herself it's hers.
        let homes = Reader { homes: vec![(Aci("bea".into()), (37.77, -122.45))], ..reader(&[], 30) };
        assert_eq!(say(&l, &homes), ("At Bea's home".into(), Some("for 24 min".into())));
        // What they call it wins.
        let mut l = Life::default();
        for (kind, n, want) in [(PlaceIs::Home, "Casa", "At home"), (PlaceIs::Work, "Work", "At work"), (PlaceIs::Work, "Studio", "At Studio"), (PlaceIs::Other, "the gym", "At the gym")] {
            l = Life::default();
            l.feed(Point { place: Some((n.into(), kind)), ..at(0, 0.0) });
            assert_eq!(say(&l, &reader(&[place(PlaceKind::Home, "Home")], 180)), (want.into(), Some("for 3 h or more".into())));
        }
        assert_eq!(say(&l, &reader(&[], 0)), ("At the gym".into(), None), "since when, we can't tell");
        l.met(Some(Aci("bea".into())), (37.77, -122.45), T0);
        l.met(None, (37.77, -122.45), T0);
        assert_eq!(say(&l, &reader(&[], 1)).0, "At the gym, with you and Bea");
        let short = |l: &Life| of(Some(&Aci("ada".into())), Some(l), &Said { mode: "precise", received: T0, trip: None }, &reader(&[], 1), 40 * MIN).short;
        assert_eq!(short(&l), Some("At the gym".into()), "too long with them all");
        let mut l = Life::default();
        l.feed(Point { place: Some(("Work".into(), PlaceIs::Work)), ..at(0, 0.0) });
        assert_eq!(short(&l), None);
        l.met(None, (37.77, -122.45), T0);
        assert_eq!(short(&l), Some("At work with you".into()));
    }

    #[test]
    fn what_was_sent_comes_first() {
        let r = reader(&[], 60);
        let ada = Aci("ada".into());
        let say = |mode, trip: Option<TripWire>, ago: u64| of(Some(&ada), None, &Said { mode, received: r.now - ago * MIN, trip: trip.as_ref() }, &r, 40 * MIN);
        assert_eq!(say("ghost", None, 1).icon, "ghost");
        assert_eq!(say("approximate", None, 1).line, "Somewhere around here");
        let off = say("precise", None, 45);
        assert_eq!((off.icon, off.line.as_str(), off.lasting.as_deref(), off.since), ("offline", "Out of reach", Some("for 45 min"), Some(r.now - 45 * MIN)));
        let mut l = Life::default();
        l.feed(Point { place: Some(("Home".into(), PlaceIs::Home)), ..at(0, 0.0) });
        let gone = |mode| of(Some(&ada), Some(&l), &Said { mode, received: T0, trip: None }, &r, 40 * MIN).aside;
        assert_eq!((gone("precise").as_deref(), gone("approximate")), (Some("Last seen at home"), None));
        let trip = |you, dm, eta| Some(TripWire { id: 1, n: if you { "" } else { "Café" }.into(), d: None, you, dm, eta, end: false, arr: false });
        let t = say("precise", trip(false, Some(2_000), Some(600)), 1);
        assert_eq!((t.icon, t.line.as_str(), t.lasting.as_deref()), ("on_my_way", "On the way to Café", Some("· about 10 min to go")));
        assert_eq!(say("precise", trip(true, Some(2_000), None), 1).line, "On the way to you");
        let t = say("precise", trip(true, Some(120), Some(90)), 1);
        assert_eq!((t.icon, t.line.as_str(), t.lasting), ("arriving", "Nearly with you", None));
    }

    /// The same all through a stretch, there on some and not on others.
    #[test]
    fn asides_hold_still() {
        let mut some = 0;
        for i in 0..40u64 {
            let who = Aci(format!("f{i}"));
            let part = Part { what: What::Stay { place: None }, id: T0, start: T0, end: None, cut: false, at: (0.0, 0.0), path: vec![], metres: 0.0 };
            let line = |min: u64| aside(Some(&who), &part, "home", T0 + min * MIN);
            assert_eq!(line(29), None);
            assert!((30..120).all(|m| line(m) == line(30)));
            some += line(30).is_some() as u32;
        }
        assert!((10..=30).contains(&some), "{some} of 40");
    }
}
