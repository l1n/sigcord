//! The last 24 hours of someone, as a story: made on this device from what
//! they shared precisely (life.rs), and gone after a day. Nothing of it is
//! sent, nor kept anywhere else.

use super::life::{Go, Life, Part, What};
use super::shape::{StoryBadge, StoryHead, StoryItem, StoryView};
use super::status::{lasting, Reader};
use super::{places, words, Person};
use crate::ids::Aci;
use crate::lang::Word;
use crate::{tr, tr_n, word};

pub const NOTE: Word = word!("Made on this device from what was shared, and gone after 24 hours.");
/// Stays shorter than this, and journeys, aren't told.
const STAY_MS: u64 = 10 * 60_000;
const WAY_M: f64 = 300.0;

/// Whose it is, for who reads it.
pub struct Whose<'a> {
    /// None: ours.
    pub who: Option<&'a Aci>,
    pub name: String,
    pub mode: &'a str,
    /// Opened up to here.
    pub seen: u64,
}

fn spent(ms: u64) -> String {
    let min = ms / 60_000;
    match min {
        0 => tr!("a minute", in "how long something took").into(),
        1..=59 => tr_n!(n = min, "{n} min", in "how long something took"),
        _ if min % 60 < 5 => tr_n!(n = min / 60, "{n} h", in "how long something took, in hours"),
        _ => tr!("{h} h {min} min", in "how long something took: 1 h 20 min", h = min / 60, min = min % 60),
    }
}

fn item(p: &Part, w: &Whose, r: &Reader) -> Option<StoryItem> {
    let until = p.end.unwrap_or(r.now);
    let took = until.saturating_sub(p.start);
    let person = |a: &Aci| Person { aci: a.clone(), name: (r.name)(a) };
    let mut with = vec![];
    let stayed = Some(match p.end {
        None => lasting(p.start, p.cut, r.now),
        Some(_) if p.cut => tr!("for {time} or more", in "how long somebody was somewhere: for 1 h 20 min or more", time = spent(took)),
        Some(_) => tr!("for {time}", in "how long somebody was somewhere: for 1 h 20 min", time = spent(took)),
    });
    let (kind, line, detail) = match &p.what {
        What::Stay { .. } => {
            if took < STAY_MS {
                return None;
            }
            let t = r.there(w.who, p);
            (t.icon, if t.icon == "spot" { tr!("At a spot", in "somewhere with no name, a while ago").into() } else { t.at }, stayed)
        }
        What::Go { how } => {
            if p.metres < WAY_M {
                return None;
            }
            let far = words::distance(p.metres);
            let (kind, line) = match how {
                Go::Walk => ("walking", tr!("Walked {distance}", in "what somebody did today", distance = far)),
                Go::Cycle => ("cycling", tr!("Cycled {distance}, or thereabouts", distance = far)),
                Go::Wheels => ("driving", tr!("{distance} on wheels", in "what somebody did: in a car or a bus", distance = far)),
                Go::Train => ("train", tr!("{distance} by fast train", distance = far)),
                Go::Plane => ("plane", tr!("Flew {distance}", in "what somebody did today", distance = far)),
            };
            (kind, line, Some(spent(took)))
        }
        What::Trip { to } => ("trip", match r.named {
            _ if !to.is_empty() => tr!("Set out for {place}", place = places::said(to)),
            None => tr!("Set out to see you").into(),
            Some(name) => tr!("Set out to see {name}"),
        }, None),
        What::Arrived { to } => ("arrived", match r.named {
            _ if !to.is_empty() => tr!("Got to {place}", in "somebody reached a place", place = places::said(to)),
            None => tr!("Got to you", in "somebody reached you").into(),
            Some(name) => tr!("Got to {name}", in "somebody reached a person"),
        }, None),
        What::Met { who } => {
            with.extend(who.as_ref().map(person));
            ("met", match (who, r.named) {
                (Some(a), _) => tr!("Met {name}", in "in somebody's last 24 hours", name = (r.name)(a)),
                (None, None) => tr!("Met you", in "in somebody's last 24 hours").into(),
                (None, Some(name)) => tr!("Met {name}", in "in somebody's last 24 hours"),
            }, stayed)
        }
    };
    // The same for as long as it's told, whatever is learned of it since (a
    // place's name, how they travelled, that it's over): screens go by it.
    let id = match &p.what {
        What::Stay { .. } => format!("{}-stay", p.id),
        What::Go { .. } => format!("{}-way", p.id),
        What::Met { who } => format!("{}-met-{}", p.id, who.as_ref().map_or("you", |a| &a.0)),
        _ => format!("{}-{kind}", p.id),
    };
    Some(StoryItem { id, kind, line, detail, at: p.start, until: p.end, when: words::ago(p.start, r.now), lat: p.at.0, lon: p.at.1, path: if matches!(p.what, What::Go { .. }) { p.path.clone() } else { vec![] }, with, with_us: matches!(p.what, What::Met { who: None }), seen: w.who.is_none() || p.id <= w.seen })
}

fn items(life: Option<&Life>, w: &Whose, r: &Reader) -> Vec<StoryItem> {
    let edge = r.now.saturating_sub(super::life::KEPT_MS);
    let mut v: Vec<StoryItem> = life.into_iter().flat_map(|l| &l.parts).filter(|p| p.end.is_none_or(|e| e > edge)).filter_map(|p| item(p, w, r)).collect();
    v.sort_by_key(|i| i.at);
    v
}

pub fn view(life: Option<&Life>, w: &Whose, r: &Reader) -> StoryView {
    let items = items(life, w, r);
    let empty = items.is_empty().then(|| match (w.who, w.mode) {
        (None, _) => tr!("Nothing yet. Your day shows up here as you move about.").into(),
        (_, "approximate") => tr!("{name} shares only roughly, and that makes no story.", in "in place of a friend's last 24 hours on the map", name = w.name),
        (_, "frozen" | "ghost") => tr!("{name} isn't sharing where they are, so there's no story.", in "in place of a friend's last 24 hours on the map", name = w.name),
        (_, "off") => tr!("Nothing's shared, so there's no story.", in "in place of a friend's last 24 hours on the map").into(),
        _ => tr!("Nothing yet. Come back later in the day.", in "in place of a friend's last 24 hours on the map").into(),
    });
    let title = match &w.name {
        _ if w.who.is_none() => tr!("Your last 24 hours").into(),
        // English writes a name that ends in "s" its own way.
        name if name.ends_with('s') => tr!("{name}' last 24 hours"),
        name => tr!("{name}'s last 24 hours"),
    };
    StoryView { aci: w.who.cloned(), title, name: w.name.clone(), items, empty, note: NOTE.text() }
}

pub fn badge(life: Option<&Life>, w: &Whose, r: &Reader) -> StoryBadge {
    let items = items(life, w, r);
    StoryBadge { count: items.len(), unseen: items.iter().filter(|i| !i.seen).count() }
}

/// A row of the list; None with nothing to tell.
pub fn head(life: Option<&Life>, w: &Whose, r: &Reader) -> Option<StoryHead> {
    let items = items(life, w, r);
    let last = items.last()?;
    Some(StoryHead { aci: w.who.cloned(), name: w.name.clone(), count: items.len(), unseen: items.iter().filter(|i| !i.seen).count(), line: last.line.clone(), at: last.at, when: last.when.clone() })
}

#[cfg(test)]
mod tests {
    use super::super::life::{PlaceIs, Point};
    use super::*;

    const MIN: u64 = 60_000;
    const T0: u64 = 1_765_000_000_000;

    #[test]
    fn a_day_in_words() {
        let ada = Aci("ada".into());
        let name = |a: &Aci| a.0.to_uppercase();
        let at = |min: u64, m: f64| Point { at: T0 + min * MIN, p: (37.77 + m / 111_195.0, -122.45), acc: 8.0, ..Default::default() };
        let mut l = Life::default();
        l.feed(Point { place: Some(("Home".into(), PlaceIs::Home)), ..at(0, 0.0) });
        l.feed(at(60, 0.0));
        for i in 1..=10u64 {
            l.feed(Point { speed: Some(1.4), trip: Some((9, "Café".into(), i == 10, i == 10)), ..at(60 + i * 2, i as f64 * 168.0) });
        }
        l.settle(T0 + 90 * MIN);
        l.met(Some(Aci("bea".into())), (37.78, -122.45), T0 + 92 * MIN);
        l.parted(Some(&Aci("bea".into())), T0 + 160 * MIN);
        let r = Reader { now: T0 + 170 * MIN, places: &[], homes: vec![], name: &name, named: None };
        let w = Whose { who: Some(&ada), name: "Ada".into(), mode: "precise", seen: T0 };
        let v = view(Some(&l), &w, &r);
        let said: Vec<(&str, &str, Option<&str>, bool)> = v.items.iter().map(|i| (i.kind, i.line.as_str(), i.detail.as_deref(), i.seen)).collect();
        assert_eq!(said, [
            ("home", "At home", Some("for 1 h or more"), true),
            ("walking", "Walked 1.7 km", Some("20 min"), false),
            ("trip", "Set out for Café", None, false),
            ("arrived", "Got to Café", None, false),
            ("spot", "At a spot", Some("for 1 h"), false),
            ("met", "Met BEA", Some("for 1 h 8 min"), false),
        ]);
        assert_eq!((v.title.as_str(), v.empty), ("Ada's last 24 hours", None));
        assert!(v.items[5].with[0].name == "BEA" && !v.items[5].with_us);
        let mut us = Life::default();
        us.met(None, (37.78, -122.45), T0 + 92 * MIN);
        let met = &view(Some(&us), &w, &r).items[0];
        assert!(met.line == "Met you" && met.with.is_empty() && met.with_us);
        assert!(v.items[1].path.len() > 3 && v.items[0].path.is_empty());
        assert_eq!(badge(Some(&l), &w, &r), StoryBadge { count: 6, unseen: 5 });
        assert_eq!(head(Some(&l), &w, &r).unwrap().line, "Met BEA");
        // A day on, it's gone, pruned or not.
        let later = Reader { now: T0 + 170 * MIN + super::super::life::KEPT_MS, ..r };
        assert_eq!(view(Some(&l), &w, &later).items.len(), 1, "only where they still are");
        assert!(head(None, &w, &later).is_none());
        assert_eq!(view(None, &Whose { mode: "approximate", ..w }, &later).empty.unwrap(), "Ada shares only roughly, and that makes no story.");
    }
}
