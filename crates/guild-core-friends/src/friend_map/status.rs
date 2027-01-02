//! What someone is doing, in one line and how long, from their [`Life`] and
//! what they last sent. Worked out by whoever reads it: nobody sends a
//! status.

use super::life::{Go, Life, Part, PlaceIs, What};
use super::places::{Place, PlaceKind};
use super::shape::StatusView;
use super::wire::TripWire;
use super::{geo, words};
use crate::ids::Aci;
use crate::lang::{self, Line, Word};
use crate::{tr, tr_n, word};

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
    /// What the lines call whoever they're for, when someone else reads
    /// them ("How Ada sees you"); none for "you".
    pub named: Option<&'a str>,
}

/// What they last sent, apart from where.
pub struct Said<'a> {
    pub mode: &'a str,
    pub received: u64,
    pub trip: Option<&'a TripWire>,
}

/// A place in words: its icon, being there, just having got there, and
/// having been there when last heard of (none for nowhere to name). Each a
/// phrase of its own: no language makes one of them from another.
pub struct There {
    pub icon: &'static str,
    pub at: String,
    pub got: String,
    pub last: Option<String>,
}

impl Reader<'_> {
    /// Who the lines are for, among others in a list of names.
    fn you(&self) -> &str {
        self.named.unwrap_or_else(|| tr!("you", in "one of the people somebody is with, in a list of names: With you and Ada"))
    }

    /// Where a stay is: what they call it, else what we do, else whose home
    /// it is.
    pub fn there(&self, who: Option<&Aci>, stay: &Part) -> There {
        let t = |icon, at: String, got: String, last: String| There { icon, at, got, last: Some(last) };
        let named = |icon, place: &str| t(icon, tr!("At {place}", in "where a friend is: At the lake"), tr!("Just got to {place}"), tr!("Last seen at {place}"));
        let work = || t("work", tr!("At work", in "a friend on the map").into(), tr!("Just got to work").into(), tr!("Last seen at work").into());
        if let What::Stay { place: Some((n, kind)) } = &stay.what {
            return match kind {
                PlaceIs::Home => t("home", tr!("At home", in "a friend on the map").into(), tr!("Just got home").into(), tr!("Last seen at home").into()),
                // What a friend's app calls it, in English whatever they
                // read: sent so (languages-lists.md).
                PlaceIs::Work if n.eq_ignore_ascii_case("work") => work(),
                PlaceIs::Work => named("work", n),
                PlaceIs::Other => named("place", n),
            };
        }
        if who.is_some() {
            if let Some(p) = super::places::place_at(self.places, stay.at.0, stay.at.1) {
                return match p.kind {
                    PlaceKind::Home => t("friend_home", tr!("At your place").into(), tr!("Just got to your place").into(), tr!("Last seen at your place").into()),
                    PlaceKind::Work => t("work", tr!("At your work").into(), tr!("Just got to your work").into(), tr!("Last seen at your work").into()),
                    PlaceKind::Custom => named("place", &p.name),
                };
            }
        }
        if let Some((a, _)) = self.homes.iter().find(|(a, p)| Some(a) != who && geo::distance_m(*p, stay.at) <= super::places::VISIT_RADIUS_M) {
            let name = (self.name)(a);
            // English writes a name that ends in "s" its own way.
            return if name.ends_with('s') {
                t("friend_home", tr!("At {name}' home"), tr!("Just got to {name}' home"), tr!("Last seen at {name}' home"))
            } else {
                t("friend_home", tr!("At {name}'s home"), tr!("Just got to {name}'s home"), tr!("Last seen at {name}'s home"))
            };
        }
        There { icon: "spot", at: tr!("Staying put", in "a friend on the map: at a spot with no name").into(), got: tr!("Just stopped somewhere").into(), last: None }
    }
}

/// "just now", "for 5 min", "for 2 h"; `cut`: since before we could tell.
pub fn lasting(since: u64, cut: bool, now: u64) -> String {
    let min = now.saturating_sub(since) / 60_000;
    match (min, cut) {
        (0, _) => tr!("just now", in "since when somebody is somewhere, by itself").into(),
        (1..=59, false) => tr_n!(n = min, "for {n} min", in "how long somebody has been somewhere"),
        (1..=59, true) => tr_n!(n = min, "for {n} min or more", in "how long somebody has been somewhere"),
        (_, false) => tr_n!(n = min / 60, "for {n} h", in "how long somebody has been somewhere, in hours"),
        (_, true) => tr_n!(n = min / 60, "for {n} h or more", in "how long somebody has been somewhere, in hours"),
    }
}

/// The same after what they're doing, whose words are the bold ones. Whole
/// phrases: a language may have the time first.
fn doing_for(doing: &str, since: u64, cut: bool, now: u64) -> Line {
    let (min, doing) = (now.saturating_sub(since) / 60_000, lang::bold(doing));
    Line::marked(&match (min, cut) {
        (0, _) => tr!("{doing} just now", in "what a friend is doing, and since when: Walking just now"),
        (1..=59, false) => tr_n!(n = min, "{doing} for {n} min", in "what a friend is doing, and how long: At home for 5 min"),
        (1..=59, true) => tr_n!(n = min, "{doing} for {n} min or more", in "what a friend is doing, and how long: At home for 5 min or more"),
        (_, false) => tr_n!(n = min / 60, "{doing} for {n} h", in "what a friend is doing, and how many hours: At home for 2 h"),
        (_, true) => tr_n!(n = min / 60, "{doing} for {n} h or more", in "what a friend is doing, and how many hours: At home for 2 h or more"),
    })
}

/// Its icon, the words for it now, and for when they were last heard of.
fn going(how: Go) -> (&'static str, Word, Word) {
    match how {
        Go::Walk => ("walking", word!("Walking", in "what a friend is doing"), word!("Last seen walking")),
        Go::Cycle => ("cycling", word!("Cycling, probably", in "what a friend is doing"), word!("Last seen cycling, probably")),
        Go::Wheels => ("driving", word!("On wheels", in "what a friend is doing: in a car or a bus"), word!("Last seen on wheels")),
        Go::Train => ("train", word!("On a fast train"), word!("Last seen on a fast train")),
        Go::Plane => ("plane", word!("In the air"), word!("Last seen in the air")),
    }
}

/// `who`: None for ourselves. `quiet_ms`: unheard for this long is out of reach.
pub fn of(who: Option<&Aci>, life: Option<&Life>, said: &Said, r: &Reader, quiet_ms: u64) -> StatusView {
    let view = |icon, line: String| StatusView { icon, full: Line::marked(&lang::bold(&line)), line, short: None, since: None, just: false, aside: None, place: None };
    // The same, and since when.
    let since = |v: StatusView, at: u64, cut: bool| StatusView { full: doing_for(&v.line, at, cut, r.now), since: Some(at), just: r.now.saturating_sub(at) < 60_000, ..v };
    // They say so once: silence since says nothing.
    if said.mode == "ghost" {
        return StatusView { short: Some(tr!("Place hidden", in "under a friend's face on the map").into()), ..view("ghost", tr!("On the map, place hidden", in "a friend").into()) };
    }
    if who.is_some() && r.now.saturating_sub(said.received) >= quiet_ms {
        let aside = life.and_then(Life::now).filter(|_| said.mode == "precise").and_then(|p| match &p.what {
            What::Go { how } => Some(going(*how).2.text().into()),
            _ => r.there(who, p).last,
        });
        return StatusView { aside, ..since(view("offline", tr!("Out of reach", in "a friend on the map: nothing has come from them for a while").into()), said.received, false) };
    }
    match said.mode {
        "frozen" => return StatusView { short: Some(tr!("Frozen", in "a friend on the map: they stay at one spot").into()), ..view("frozen", tr!("Frozen at one spot", in "a friend on the map").into()) },
        "approximate" => return StatusView { short: Some(tr!("Around here", in "a friend on the map: only roughly there").into()), ..view("approximate", tr!("Somewhere around here", in "a friend on the map: only roughly there").into()) },
        _ => {}
    }
    if let Some(t) = said.trip.filter(|t| !t.end) {
        let near = t.dm.is_some_and(|d| d <= NEARLY_M) || t.eta.is_some_and(|e| e <= NEARLY_S);
        let line = match (near, t.you, r.named) {
            (true, true, None) => tr!("Nearly with you", in "a friend on their way").into(),
            (true, true, Some(name)) => tr!("Nearly with {name}", in "somebody on their way to a friend"),
            (true, false, _) => tr!("Nearly at {place}", in "a friend on their way", place = super::places::said(&t.n)),
            (false, true, None) => tr!("On the way to you").into(),
            (false, true, Some(name)) => tr!("On the way to {name}", in "a person or a place"),
            (false, false, _) => tr!("On the way to {name}", in "a person or a place", name = super::places::said(&t.n)),
        };
        let short = Some(if near { tr!("Nearly there", in "a friend on their way, where there's little room") } else { tr!("On the way", in "a friend on their way, where there's little room") }.into()).filter(|_| !t.you || r.named.is_some());
        let mut v = StatusView { short, place: (!t.you).then(|| t.n.clone()), ..view(if near { "arriving" } else { "on_my_way" }, line) };
        if let Some(e) = t.eta.filter(|_| !near) {
            let left = tr!("{time} to go", in "how long a friend's way still takes: about 10 min to go", time = words::eta(e));
            v.full = Line::marked(&lang::facts([lang::bold(&v.line), left]));
        }
        return v;
    }
    let Some(part) = life.and_then(Life::now) else { return view("spot", tr!("On the map", in "a friend, when that's all we know").into()) };
    // With whom: the reader first.
    let life = life.unwrap();
    let with_reader = life.parts.iter().any(|p| p.end.is_none() && p.what == What::Met { who: None });
    let mut names: Vec<String> = with_reader.then(|| r.you().to_string()).into_iter().collect();
    names.extend(life.company().iter().map(|a| (r.name)(a)));
    let with = lang::list(&names);
    let place = match &part.what {
        What::Stay { place } => place.as_ref().map(|(n, _)| n.clone()),
        _ => None,
    };
    let (icon, line, cut) = match &part.what {
        What::Go { how } => {
            let (icon, line, _) = going(*how);
            (icon, line.text().to_string(), false)
        }
        _ => {
            let there = r.there(who, part);
            let just = !part.cut && r.now.saturating_sub(part.start) < JUST_MS;
            (there.icon, if just { there.got } else { there.at }, part.cut)
        }
    };
    let base = match &part.what {
        What::Go { how: Go::Cycle } => tr!("Cycling", in "what a friend is doing, where there's little room").into(),
        _ => line.clone(),
    };
    let (icon, line) = match (with.is_empty(), icon) {
        (true, _) => (icon, line),
        // Nowhere to name: who with says more.
        (false, "spot") => ("with", tr!("With {names}", in "a friend on the map, and who they're with: With Ada and you", names = with)),
        (false, _) => (icon, tr!("{doing}, with {names}", in "a friend on the map: At home, with Ada and you", doing = base, names = with)),
    };
    // Under a face there's room for a few words: with whom, if it fits.
    let brief = match with.is_empty() || icon == "with" {
        true if icon == "with" => line.clone(),
        true => base,
        false => Some(tr!("{doing} with {names}", in "a friend on the map, where there's little room: At home with you", doing = base, names = with)).filter(|s| s.chars().count() <= BRIEF).unwrap_or(base),
    };
    let short = Some(brief).filter(|s| *s != line);
    let aside = aside(who, part, icon, r.now).filter(|_| with.is_empty()).map(Word::text);
    // Only just heard of: how long they've been there, we can't tell.
    let known = !cut || r.now.saturating_sub(part.start) >= 60_000;
    let v = StatusView { short, aside: aside.map(Into::into), place, ..view(icon, line) };
    if known { since(v, part.start, cut) } else { v }
}

/// A smaller line under a long stay, on about half of them: always the same
/// one for the same stay and stretch of it.
fn aside(who: Option<&Aci>, part: &Part, icon: &str, now: u64) -> Option<Word> {
    // Half an hour, two hours, six.
    let min = now.saturating_sub(part.start) / 60_000;
    let stretch = match min {
        0..=29 => return None,
        30..=119 => 0,
        120..=359 => 1,
        _ => 2,
    };
    // For translators: jokes of a few words under somebody's "At home for
    // 3 h": made up, so any that fits and is kind does.
    let lines: [[Word; 2]; 3] = match icon {
        "home" => [
            [word!("Shoes off, kettle on", in "a joke about a friend who's at home"), word!("Reading the post", in "a joke about a friend who's at home")],
            [word!("The sofa has them", in "a joke about a friend who's at home"), word!("Asking the fridge again", in "a joke about a friend who's at home")],
            [word!("The plants are pleased", in "a joke about a friend who's at home"), word!("Has met every chair", in "a joke about a friend who's at home")],
        ],
        "work" => [
            [word!("Coat still warm", in "a joke about a friend who's at work"), word!("Opening the first tab", in "a joke about a friend who's at work")],
            [word!("Up to their elbows", in "a joke about a friend who's at work"), word!("The tea went cold", in "a joke about a friend who's at work")],
            [word!("The lights know them by now", in "a joke about a friend who's at work"), word!("Someone save them a biscuit", in "a joke about a friend who's at work")],
        ],
        "friend_home" => [
            [word!("Hasn't sat down yet", in "a joke about a friend who's visiting another"), word!("Getting the tour", in "a joke about a friend who's visiting another")],
            [word!("Second cup by now", in "a joke about a friend who's visiting another"), word!("Said goodbye once already", in "a joke about a friend who's visiting another")],
            [word!("Has a favourite mug there", in "a joke about a friend who's visiting another"), word!("Knows where the towels are", in "a joke about a friend who's visiting another")],
        ],
        "place" | "spot" => [
            [word!("Taking it in", in "a joke about a friend who's staying somewhere"), word!("Found a seat", in "a joke about a friend who's staying somewhere")],
            [word!("In no hurry", in "a joke about a friend who's staying somewhere"), word!("Watching the light move", in "a joke about a friend who's staying somewhere")],
            [word!("Part of the scenery", in "a joke about a friend who's staying somewhere"), word!("The pigeons know them", in "a joke about a friend who's staying somewhere")],
        ],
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
        // What comes after the line.
        let how_long = s.full.plain().strip_prefix(&s.line).map(str::trim).filter(|x| !x.is_empty()).map(Into::into);
        (s.line, how_long)
    }
    fn reader(places: &[Place], min: u64) -> Reader<'_> {
        Reader { now: T0 + min * MIN, places, homes: vec![], name: &name, named: None }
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
        assert_eq!((off.icon, off.line.as_str(), off.full.plain(), off.since), ("offline", "Out of reach", "Out of reach for 45 min".into(), Some(r.now - 45 * MIN)));
        let mut l = Life::default();
        l.feed(Point { place: Some(("Home".into(), PlaceIs::Home)), ..at(0, 0.0) });
        let gone = |mode| of(Some(&ada), Some(&l), &Said { mode, received: T0, trip: None }, &r, 40 * MIN).aside;
        assert_eq!((gone("precise").as_deref(), gone("approximate")), (Some("Last seen at home"), None));
        let trip = |you, dm, eta| Some(TripWire { id: 1, n: if you { "" } else { "Café" }.into(), d: None, you, dm, eta, end: false, arr: false });
        let t = say("precise", trip(false, Some(2_000), Some(600)), 1);
        assert_eq!((t.icon, t.line.as_str(), t.full.plain()), ("on_my_way", "On the way to Café", "On the way to Café · about 10 min to go".into()));
        assert_eq!(say("precise", trip(true, Some(2_000), None), 1).line, "On the way to you");
        let t = say("precise", trip(true, Some(120), Some(90)), 1);
        assert_eq!((t.icon, t.line.as_str(), t.full.plain()), ("arriving", "Nearly with you", "Nearly with you".into()));
    }

    /// "Last seen …" was the other line with its first letter made small,
    /// which took a byte for a letter: whole phrases, in any script.
    #[test]
    fn last_seen_in_another_language() {
        let ada = Aci("ada".into());
        let out = |feed: &[Point], r: &Reader| {
            let mut l = Life::default();
            for p in feed {
                l.feed(p.clone());
            }
            crate::lang::with(crate::lang::MADE_UP, || of(Some(&ada), Some(&l), &Said { mode: "precise", received: T0, trip: None }, r, 40 * MIN).aside)
        };
        let r = reader(&[], 600);
        let stay = |n: &str, kind| out(&[Point { place: Some((n.into(), kind)), ..at(0, 0.0) }], &r).unwrap();
        for said in [stay("Work", PlaceIs::Work), stay("Casa", PlaceIs::Home), stay("Ørsted", PlaceIs::Other)] {
            assert!(said.starts_with('[') && said.ends_with(']') && said.matches('[').count() == 1, "one phrase: {said}");
        }
        assert!(stay("Ørsted", PlaceIs::Other).contains("Ørsted"));
        let homes = Reader { homes: vec![(Aci("åsa".into()), (37.77, -122.45))], name: &|a| a.0.clone(), ..reader(&[], 600) };
        assert!(out(&[at(0, 0.0)], &homes).unwrap().contains("åsa"));
        for speed in [1.5, 11.0, 60.0, 220.0] {
            let moved = [at(0, 0.0), Point { speed: Some(speed), ..at(3, speed * 180.0) }, Point { speed: Some(speed), ..at(6, speed * 360.0) }];
            assert!(out(&moved, &r).is_some_and(|said| said.starts_with('[') && said.ends_with(']')), "{speed}");
        }
        // Nothing to say of a spot with no name.
        assert_eq!(out(&[at(0, 0.0)], &r), None);
    }

    /// What they're doing and how long is one phrase, wherever a language has
    /// the two; what they're doing is the bold of it, as the line has it.
    #[test]
    fn how_long_in_another_language() {
        let ada = Aci("ada".into());
        let whole = |l: &Life, mode, trip: Option<&TripWire>, min: u64| {
            let r = reader(&[], min);
            crate::lang::with(crate::lang::MADE_UP, || of(Some(&ada), Some(l), &Said { mode, received: r.now, trip }, &r, 40 * MIN))
        };
        let mut home = Life::default();
        home.feed(Point { place: Some(("Casa".into(), PlaceIs::Home)), ..at(0, 0.0) });
        home.feed(Point { place: Some(("Casa".into(), PlaceIs::Home)), ..at(300, 0.0) });
        let trip = TripWire { id: 1, n: super::super::places::PICKED.into(), d: None, you: false, dm: Some(2_000), eta: Some(600), end: false, arr: false };
        for (s, has) in [(whole(&home, "precise", None, 45), "45"), (whole(&home, "precise", None, 300), "5"), (whole(&home, "precise", Some(&trip), 1), "10")] {
            let said = s.full.plain();
            // (A trip's is two facts: where to, and how long still.)
            assert!((s.icon == "on_my_way" || said.starts_with('[')) && said.ends_with(']') && said.contains(has), "{said}");
            assert_eq!(s.full.0.iter().filter(|x| x.bold).map(|x| x.text.as_str()).collect::<String>(), s.line, "{said}");
            assert!(!said.contains("a spot"), "our name for a place, in their language: {said}");
        }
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
