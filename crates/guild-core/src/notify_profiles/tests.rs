use super::page::Reading;
use super::*;
use crate::when::days_from_civil;

const H: u64 = 3_600_000;
const MIN: u64 = 60_000;

/// Berlin, whose clocks change on March 29 and October 25 in 2026.
fn berlin() -> Zone {
    let (spring, autumn) = (utc(3, 29, 1), utc(10, 25, 1));
    Zone::new(move |t| if t >= spring && t < autumn { 7200 } else { 3600 })
}

fn utc(m: u32, d: u32, h: u64) -> u64 {
    days_from_civil(2026, m, d) as u64 * 24 * H + h * H
}

/// A wall-clock time in Berlin.
fn at(m: u32, d: u32, h: u32, min: u32) -> u64 {
    moment(&berlin(), days_from_civil(2026, m, d), h * 60 + min)
}

fn sched(days: u8, start: u32, end: u32) -> Schedule {
    Schedule { on: true, start: start * 60, end: end * 60, days }
}

fn signals(id: &str, created: u64, schedule: Schedule) -> Profile {
    Profile { id: format!("signal:{id}"), name: id.into(), created, calls: true, schedule, ..Default::default() }
}

fn storage(version: u64, list: Vec<Profile>, hand: Hand) -> SignalProfiles {
    SignalProfiles { version, off: false, list, hand }
}

fn on(ours: &Shared, signal: &SignalProfiles, now: u64) -> Option<(String, Option<u64>)> {
    active(ours, signal, &berlin(), now).map(|a| (a.profile.name, a.until))
}

struct Mine {
    s: Shared,
    signal: SignalProfiles,
}

impl Mine {
    fn new() -> Mine {
        Mine { s: Shared::default(), signal: SignalProfiles::default() }
    }

    fn does(&mut self, op: Op, now: u64) -> Result<Option<String>, &'static str> {
        self.s.apply(&op, &self.signal, &berlin(), now, "d")
    }

    fn make(&mut self, name: &str, now: u64) -> String {
        self.does(Op::Look { id: None, name: name.into(), emoji: "💪".into(), color: None }, now).unwrap().unwrap()
    }

    fn plan(&mut self, id: &str, schedule: Schedule, now: u64) {
        self.does(Op::Schedule { id: id.into(), schedule }, now).unwrap();
    }

    fn turn(&mut self, id: &str, how: How, now: u64) {
        self.does(Op::On { id: id.into(), how }, now).unwrap();
    }

    fn on(&self, now: u64) -> Option<(String, Option<u64>)> {
        on(&self.s, &self.signal, now)
    }

    fn is(&self, now: u64) -> String {
        self.on(now).map_or("none".into(), |(n, _)| n)
    }
}

const MON: u8 = 1 << 1;
const FRI: u8 = 1 << 5;
const SAT: u8 = 1 << 6;

#[test]
fn a_schedule_runs_on_its_days() {
    let z = berlin();
    let s = sched(WEEKDAYS, 9, 17);
    let run = |now| s.running(&z, now);
    // January 9, 2026 is a Friday.
    assert_eq!(run(at(1, 9, 9, 0)), Some((at(1, 9, 9, 0), at(1, 9, 17, 0))), "from its first moment");
    assert_eq!(run(at(1, 9, 8, 59)), None);
    assert!(run(at(1, 9, 17, 0) - 1).is_some());
    assert_eq!(run(at(1, 9, 17, 0)), None, "not at its end");
    assert_eq!(run(at(1, 10, 12, 0)), None, "a day off");
    assert_eq!(Schedule { on: false, ..s }.running(&z, at(1, 9, 12, 0)), None);
    assert_eq!(Schedule { days: 0, ..s }.running(&z, at(1, 9, 12, 0)), None);
    for d in 0..7 {
        // January 4 is a Sunday: bit 0.
        assert!(sched(1 << d, 9, 17).running(&z, at(1, 4 + d, 12, 0)).is_some(), "day {d}");
    }
}

#[test]
fn past_midnight_its_the_day_it_starts_on() {
    let z = berlin();
    let s = sched(FRI, 22, 7);
    let night = Some((at(1, 9, 22, 0), at(1, 10, 7, 0)));
    assert_eq!(s.running(&z, at(1, 9, 23, 0)), night);
    assert_eq!(s.running(&z, at(1, 10, 6, 59)), night, "Saturday morning is still Friday's");
    assert_eq!(s.running(&z, at(1, 10, 7, 0)), None);
    assert_eq!(s.running(&z, at(1, 9, 6, 0)), None, "Friday morning was Thursday's");
    assert_eq!(s.running(&z, at(1, 10, 23, 0)), None);
    // The same start and end is a whole day, one after the other.
    let s = sched(FRI | SAT, 8, 8);
    assert_eq!(s.running(&z, at(1, 10, 7, 59)), Some((at(1, 9, 8, 0), at(1, 10, 8, 0))));
    assert_eq!(s.running(&z, at(1, 10, 8, 0)), Some((at(1, 10, 8, 0), at(1, 11, 8, 0))));
    assert_eq!(s.running(&z, at(1, 11, 8, 0)), None);
    // To midnight.
    assert_eq!(sched(FRI, 20, 0).running(&z, at(1, 9, 23, 59)), Some((at(1, 9, 20, 0), at(1, 10, 0, 0))));
}

/// Saturday night to Sunday, when the clocks change at 01:00 UTC.
#[test]
fn clocks_going_on_and_back() {
    let z = berlin();
    let s = sched(SAT, 22, 7);
    let (from, to) = s.running(&z, at(3, 29, 0, 30)).unwrap();
    assert_eq!((to - from) / H, 8, "an hour less");
    let (from, to) = s.running(&z, at(10, 25, 0, 30)).unwrap();
    assert_eq!((to - from) / H, 10, "an hour more");
    // 01:00 to 02:30, on the night half past two comes twice: to the first,
    // and it doesn't start again.
    let s = Schedule { on: true, start: 60, end: 150, days: 1 };
    let (from, to) = s.running(&z, at(10, 25, 1, 0)).unwrap();
    assert_eq!((to - from) / MIN, 90);
    assert_eq!(s.running(&z, to + 45 * MIN), None);
    // From 02:30, the night it's skipped: from when they change.
    let s = Schedule { on: true, start: 150, end: 300, days: 1 };
    assert_eq!(s.running(&z, utc(3, 29, 1)), Some((utc(3, 29, 1), at(3, 29, 5, 0))));
}

/// Somewhere else, it's the clock there that counts.
#[test]
fn another_time_zone() {
    let s = sched(WEEKDAYS, 9, 17);
    let now = utc(1, 9, 20);
    assert_eq!(s.running(&berlin(), now), None, "nine in the evening");
    assert!(s.running(&Zone::fixed(-8 * 3600), now).is_some(), "noon");
}

/// Signal-Android's own cases (NotificationProfilesTest).
#[test]
fn which_ones_on_as_android_has_it() {
    let nothing = Shared::default();
    let noon = at(1, 9, 12, 0);
    let (first, second) = (signals("First", 1000, sched(WEEKDAYS, 9, 17)), signals("Second", 2000, sched(WEEKDAYS, 10, 18)));
    let two = |hand| storage(1, vec![first.clone(), second.clone()], hand);
    assert_eq!(on(&nothing, &SignalProfiles::default(), noon), None);
    assert_eq!(on(&nothing, &two(Hand::Nothing), noon), Some(("Second".into(), Some(at(1, 9, 18, 0)))), "the one made last");
    assert_eq!(on(&nothing, &two(Hand::Nothing), at(1, 9, 9, 30)), Some(("First".into(), Some(at(1, 9, 17, 0)))), "the only one running");
    assert_eq!(on(&nothing, &two(Hand::Nothing), at(1, 10, 12, 0)), None);
    let by_hand = |until| Hand::On { id: "signal:First".into(), until };
    assert_eq!(on(&nothing, &two(by_hand(None)), noon), Some(("First".into(), None)), "by hand before a schedule");
    assert_eq!(on(&nothing, &two(by_hand(Some(noon + H))), noon), Some(("First".into(), Some(noon + H))));
    assert_eq!(on(&nothing, &two(by_hand(Some(noon))), noon), Some(("Second".into(), Some(at(1, 9, 18, 0)))), "over");
    assert_eq!(on(&nothing, &two(Hand::On { id: "signal:Deleted".into(), until: None }), noon).unwrap().0, "Second");
    // Turned off by hand: till one next starts.
    assert_eq!(on(&nothing, &two(Hand::Off { at: at(1, 9, 11, 0) }), noon), None);
    assert_eq!(on(&nothing, &two(Hand::Off { at: at(1, 9, 9, 45) }), noon).unwrap().0, "Second", "it began since");
    assert_eq!(on(&nothing, &two(Hand::Off { at: at(1, 9, 11, 0) }), at(1, 12, 9, 0)).unwrap().0, "First", "on Monday");
    // "Sync across devices" is off: none of it is ours.
    assert_eq!(on(&nothing, &SignalProfiles { off: true, ..two(by_hand(None)) }, noon), None);
}

#[test]
fn turning_ours_on_and_off() {
    let mut m = Mine::new();
    let day = at(1, 9, 7, 0);
    let (work, sleep) = (m.make("Work", day), m.make("Sleep", day + 1));
    m.plan(&work, sched(WEEKDAYS, 9, 17), day);
    assert_eq!(m.is(at(1, 9, 8, 0)), "none");
    assert_eq!(m.on(at(1, 9, 12, 0)), Some(("Work".into(), Some(at(1, 9, 17, 0)))));
    // Off at noon: off till Monday at nine, not till the next look.
    m.does(Op::Off, at(1, 9, 12, 0)).unwrap();
    assert_eq!(m.is(at(1, 9, 12, 1)), "none");
    assert_eq!(m.is(at(1, 12, 9, 0)), "Work");
    // On again during its hours: till they're over.
    m.turn(&work, How::Open, at(1, 9, 13, 0));
    assert_eq!(m.on(at(1, 9, 13, 0)), Some(("Work".into(), Some(at(1, 9, 17, 0)))));
    assert_eq!(m.is(at(1, 9, 17, 0)), "none");
    // Another for an hour. Work doesn't come back after, till it starts.
    m.turn(&sleep, How::Hour, at(1, 9, 14, 0));
    assert_eq!(m.on(at(1, 9, 14, 30)), Some(("Sleep".into(), Some(at(1, 9, 15, 0)))));
    assert_eq!(m.is(at(1, 9, 15, 0)), "none");
    assert_eq!(m.is(at(1, 12, 9, 0)), "Work");
    // Till it's turned off, whatever else starts.
    m.turn(&sleep, How::Open, at(1, 9, 20, 0));
    assert_eq!(m.on(at(1, 12, 10, 0)), Some(("Sleep".into(), None)));
    m.does(Op::Delete { id: sleep.clone() }, at(1, 12, 10, 0)).unwrap();
    assert_eq!(m.is(at(1, 12, 10, 0)), "Work", "one that's gone holds nothing off that began since");
    assert_eq!(m.does(Op::On { id: sleep, how: How::Open }, at(1, 13, 10, 0)), Err(GONE));
}

/// The clock was wrong when it was turned off, days ahead: that holds
/// nothing off once it's put right.
#[test]
fn the_clock_put_back() {
    let mut m = Mine::new();
    let work = m.make("Work", at(1, 9, 7, 0));
    m.plan(&work, sched(WEEKDAYS, 9, 17), at(1, 9, 7, 0));
    m.does(Op::Off, at(2, 20, 12, 0)).unwrap();
    assert_eq!(m.is(at(1, 9, 12, 0)), "Work");
    // One turned on for an hour then: it says till when, and is on till then.
    m.turn(&work, How::Until { at: at(1, 9, 20, 0) }, at(1, 9, 18, 0));
    assert_eq!(m.is(at(1, 9, 18, 30)), "Work");
    assert_eq!(m.is(at(1, 9, 20, 0)), "none");
}

#[test]
fn signals_word_and_ours() {
    let noon = at(1, 9, 12, 0);
    let never = Schedule::default();
    let list = || vec![signals("Phone", 10, never), signals("Other", 20, never)];
    let phone = |until| Hand::On { id: "signal:Phone".into(), until };
    let mut m = Mine::new();
    m.signal = storage(5, list(), phone(None));
    let mine = m.make("Mine", noon);
    assert_eq!(m.is(noon), "Phone");
    // Turned off here: off here, though Signal still says it's on.
    m.does(Op::Off, noon).unwrap();
    assert!(!m.s.settle(&m.signal), "it said that already");
    assert_eq!(m.is(noon), "none");
    m.turn(&mine, How::Open, noon + 1);
    // Something else in the storage changed.
    m.signal.version = 6;
    assert!(!m.s.settle(&m.signal));
    assert_eq!(m.is(noon + 2), "Mine");
    // The phone's app cleared its own: ours stays. The same turned on again
    // there is a later word, though it's what it said before.
    m.signal = storage(7, list(), Hand::Nothing);
    assert!(m.s.settle(&m.signal) && !m.s.settle(&m.signal));
    assert_eq!(m.is(noon + 3), "Mine");
    m.signal = storage(8, list(), phone(None));
    assert!(m.s.settle(&m.signal));
    assert_eq!(m.is(noon + 4), "Phone");
    // Signal's from here, for an hour.
    m.turn("signal:Other", How::Hour, noon + 5);
    assert_eq!(m.on(noon + 6), Some(("Other".into(), Some(noon + 5 + H))));
    // Turned off there after that.
    m.signal = storage(9, list(), Hand::Off { at: noon + 7 });
    assert!(m.s.settle(&m.signal));
    assert_eq!(m.is(noon + 8), "none");
    // What was said there before ours, but read after it, isn't later.
    m.turn(&mine, How::Open, noon + 20);
    m.signal = storage(10, list(), Hand::Off { at: noon + 15 });
    m.s.settle(&m.signal);
    assert_eq!(m.is(noon + 21), "Mine");
    m.signal = storage(11, list(), phone(Some(noon + 18)));
    m.s.settle(&m.signal);
    assert_eq!(m.is(noon + 21), "Mine");
    // An older reading, on a device that hasn't looked since.
    assert!(!m.s.settle(&storage(3, list(), phone(None))));
}

/// Two devices read the storage's news in turn, one missing what it said in
/// between: they agree once they've heard each other.
#[test]
fn settled_on_two_devices() {
    let noon = at(1, 9, 12, 0);
    let list = || vec![signals("Phone", 10, Schedule::default())];
    let phone = || Hand::On { id: "signal:Phone".into(), until: None };
    let mut m = Mine::new();
    m.signal = storage(1, list(), Hand::Nothing);
    let mine = m.make("Mine", noon);
    m.turn(&mine, How::Open, noon);
    let (mut a, mut b) = (m.s.clone(), m.s.clone());
    // One sees it turned on, and the other only that it's been cleared.
    a.settle(&storage(2, list(), phone()));
    let now = storage(3, list(), Hand::Off { at: noon + 1 });
    a.settle(&now);
    b.settle(&now);
    a.merge(&b);
    b.merge(&a);
    assert_eq!(a, b);
    assert_eq!(on(&a, &now, noon + 2), None);
}

#[test]
fn ours_are_changed_and_signals_arent() {
    let mut m = Mine::new();
    let now = at(1, 9, 12, 0);
    m.signal = storage(1, vec![signals("Phone", 10, Schedule::default())], Hand::Nothing);
    let work = m.make("  Work  ", now);
    let look = |id: Option<&str>, name: &str| Op::Look { id: id.map(Into::into), name: name.into(), emoji: String::new(), color: Some(0xFF12_3456) };
    assert_eq!(m.does(look(None, "  "), now), Err(NO_NAME));
    assert_eq!(m.does(look(None, "Work"), now), Err(NAME_TAKEN));
    assert_eq!(m.does(look(None, "Phone"), now), Err(NAME_TAKEN), "nor one of Signal's");
    assert_eq!(m.does(look(Some(&work), &"é".repeat(50)), now), Ok(None));
    let p = m.s.list().remove(0);
    assert_eq!((p.name.chars().count(), p.color, p.calls, p.mentions), (MAX_NAME, 0x12_3456, true, false));
    assert_eq!((p.schedule, p.created), (Schedule::default(), now));
    assert_eq!(m.does(Op::Calls { id: "signal:Phone".into(), on: false }, now), Err(SIGNALS));
    assert_eq!(m.does(Op::Delete { id: "signal:Phone".into() }, now), Err(SIGNALS));
    assert_eq!(m.does(Op::Schedule { id: work.clone(), schedule: sched(0, 9, 17) }, now), Err(NO_DAYS));
    assert!(m.does(Op::Schedule { id: work.clone(), schedule: sched(MON, 24, 17) }, now).is_err());
    let (a, b) = (Target::Chat(GroupId([1; 32])), Target::Server("s".into()));
    m.does(Op::Allow { id: work.clone(), who: vec![a.clone(), b.clone()], on: true }, now).unwrap();
    m.does(Op::Allow { id: work.clone(), who: vec![a.clone()], on: false }, now).unwrap();
    let p = m.s.list().remove(0);
    assert_eq!(p.allowed, [b.clone()].into());
    assert!(p.lets(&[a.clone(), b.clone()], Kind::Message) && !p.lets(&[a.clone()], Kind::Message));
    for i in 1..MAX_PROFILES {
        m.make(&format!("P{i}"), now);
    }
    assert_eq!(m.does(look(None, "One more"), now), Err(TOO_MANY));
    m.does(Op::Delete { id: work }, now).unwrap();
    m.make("One more", now);
}

#[test]
fn what_gets_through() {
    let (here, there) = ([Target::Chat(GroupId([1; 32]))], [Target::Chat(GroupId([2; 32])), Target::Server("s".into())]);
    let lets = |p: &Profile, at: &[Target]| [Kind::Message, Kind::Mention, Kind::Call, Kind::Reaction, Kind::Event, Kind::Map].map(|k| p.lets(at, k));
    let p = Profile { allowed: here.iter().cloned().collect(), ..Default::default() };
    assert_eq!(lets(&p, &here), [true; 6]);
    assert_eq!(lets(&p, &there), [false; 6]);
    let p = Profile { calls: true, mentions: true, ..p };
    assert_eq!(lets(&p, &there), [false, true, true, false, false, false], "the two exceptions are only that");
    let p = Profile { allowed: [Target::Server("s".into())].into(), ..Default::default() };
    assert_eq!((lets(&p, &there), lets(&p, &here)), ([true; 6], [false; 6]));
}

#[test]
fn deleting_wins_and_leaves_nothing() {
    let mut m = Mine::new();
    let work = m.make("Work", 1000);
    let mut other = m.s.clone();
    m.does(Op::Delete { id: work.clone() }, 2000).unwrap();
    other.apply(&Op::Look { id: Some(work.clone()), name: "Renamed later".into(), emoji: String::new(), color: None }, &m.signal, &berlin(), 9000, "e").unwrap();
    let mut a = m.s.clone();
    a.merge(&other);
    other.merge(&m.s);
    assert_eq!(a, other);
    assert!(a.list().is_empty());
    assert!(!serde_json::to_string(&a).unwrap().contains("Renamed"));
}

#[test]
fn between_our_devices() {
    let mut m = Mine::new();
    let work = m.make("Work", 1000);
    m.turn(&work, How::Open, 2000);
    m.does(Op::Allow { id: work.clone(), who: vec![Target::Chat(GroupId([7; 32])), Target::Server("abc".into())], on: true }, 3000).unwrap();
    let bytes = encode(&m.s);
    assert!(crate::backend::is_app_payload(&bytes), "older versions drop it");
    assert!(crate::friend_map::wire::BUCKETS.contains(&bytes.len()));
    assert_eq!(decode(&bytes).as_ref(), Some(&m.s));
    assert_eq!(decode(&bytes[..20]), None);
    assert_eq!(decode(b"sgfld1xxxxxxxx"), None);
    let mut odd = m.s.clone();
    odd.profiles.get_mut(&work).unwrap().schedule.is.start = 5000;
    assert_eq!(decode(&encode(&odd)), None);

    // As many chats as anyone has fit, and past what fits it says so and
    // changes nothing.
    let chats = |from: u32, n: u32| (from..from + n).map(|i| Target::Chat(GroupId(hex::decode(crate::control::sha256_hex(&i.to_be_bytes())).unwrap().try_into().unwrap()))).collect::<Vec<_>>();
    let mut m = Mine::new();
    let work = m.make("Work", 1000);
    m.does(Op::Allow { id: work.clone(), who: chats(0, 700), on: true }, 1000).unwrap();
    let before = m.s.clone();
    assert_eq!(m.does(Op::Allow { id: work.clone(), who: chats(1000, 3000), on: true }, 2000), Err(TOO_MUCH));
    assert_eq!(m.s, before);
    let bytes = encode(&m.s);
    assert!(bytes.len() <= crate::backend::MAX_APP_PAYLOAD && decode(&bytes) == Some(before));
}

fn read<'a>(zone: &'a Zone, now: u64, clock24: bool) -> Reading<'a> {
    Reading { zone, now, clock24 }
}

#[test]
fn whats_said_of_them() {
    let z = berlin();
    let mut m = Mine::new();
    let early = at(1, 9, 7, 0);
    let work = m.make("Work", early);
    m.plan(&work, sched(WEEKDAYS, 9, 17), early);
    m.make("Sleep", early + 1);
    m.signal = storage(1, vec![Profile { emoji: String::new(), ..signals("Phone", 10, sched(FRI | SAT, 22, 7)) }], Hand::Nothing);
    let noon = at(1, 9, 12, 0);
    let list = |m: &Mine, now, c24| page::list(&m.s, &m.signal, active(&m.s, &m.signal, &z, now).as_ref(), &read(&z, now, c24));
    let l = list(&m, noon, false);
    let lines: Vec<_> = l.rows.iter().map(|r| (r.name.as_str(), r.emoji.as_str(), r.line.as_str(), r.on)).collect();
    assert_eq!(
        lines,
        [("Sleep", "💪", "Off", false), ("Work", "💪", "On until 5:00 PM", true), ("Phone", "🌙", "Fri, Sat, 10:00 PM to 7:00 AM the next day", false)],
        "the newest first"
    );
    assert_eq!(l.rows[1].toggle, Op::Off);
    assert_eq!(l.rows[0].quick.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["For 1 hour", "Until 6:00 PM"]);
    assert_eq!(l.rows[2].spoken, "Phone, From Signal, Fri, Sat, 10:00 PM to 7:00 AM the next day");
    assert_eq!(l.notes, [page::OURS]);
    // Signal's three: before eight, in the day, and in the evening.
    for (h, label, till) in [(6, "Until 08:00", at(1, 9, 8, 0)), (8, "Until 18:00", at(1, 9, 18, 0)), (18, "Until 08:00", at(1, 10, 8, 0))] {
        let q = list(&m, at(1, 9, h, 0), true).rows[0].quick[1].clone();
        assert_eq!((q.label.as_str(), matches!(q.op, Op::On { how: How::Until { at }, .. } if at == till)), (label, true), "at {h}");
    }
    let a = active(&m.s, &m.signal, &z, noon).unwrap();
    let sign = page::sign(&a, &read(&z, noon, false));
    assert_eq!((sign.name.as_str(), sign.line.as_str(), sign.spoken.as_str()), ("Work", "On until 5:00 PM", "Notification profile Work, On until 5:00 PM"));
    m.signal.off = true;
    let l = list(&m, noon, false);
    assert_eq!((l.rows.len(), l.notes.len(), l.notes[1].as_str()), (2, 2, page::SYNC_OFF));
}

#[test]
fn ones_page() {
    let z = berlin();
    let mut m = Mine::new();
    let work = m.make("Work", 1000);
    let (known, gone) = (Target::Server("s".into()), Target::Chat(GroupId([9; 32])));
    m.does(Op::Allow { id: work.clone(), who: vec![known.clone(), gone.clone()], on: true }, 1000).unwrap();
    let place = |t: &Target| (*t == known).then(|| page::Place { name: "Owls".into(), kind: "server".into(), server: Some("s".into()), ..Default::default() });
    let p = m.s.list().remove(0);
    let v = page::page(&p, None, &read(&z, at(1, 9, 12, 0), false), place);
    assert!(v.can_edit && v.note.is_none());
    assert_eq!(v.allowed.iter().map(|a| a.place.name.as_str()).collect::<Vec<_>>(), ["Owls", page::UNKNOWN]);
    assert_eq!(v.allowed[1].op, Some(Op::Allow { id: work.clone(), who: vec![gone], on: false }));
    // Everything on it does what it says.
    m.does(v.calls.op.clone(), 2000).unwrap();
    m.does(v.mentions.op.clone(), 2000).unwrap();
    m.does(v.times.on.op.clone(), 2000).unwrap();
    let p = m.s.list().remove(0);
    assert_eq!((p.calls, p.mentions, p.schedule.on), (false, true, true));
    let v = page::page(&p, None, &read(&z, at(1, 10, 12, 0), false), place);
    assert_eq!((v.times.line.as_str(), v.times.start.text.as_str(), v.row.line.as_str()), ("Weekdays, 9:00 AM to 5:00 PM", "9:00 AM", "Weekdays, 9:00 AM to 5:00 PM"));
    assert_eq!(v.times.days.iter().map(|d| d.on).collect::<Vec<_>>(), [false, true, true, true, true, true, false], "Sunday first");
    m.does(v.times.days[6].op.clone(), 3000).unwrap();
    assert_eq!(m.s.list()[0].schedule.days, WEEKDAYS | SAT);
    // Signal's: looked at, not changed.
    let v = page::page(&signals("Phone", 10, Schedule::default()), None, &read(&z, 1000, false), place);
    assert!(!v.can_edit && v.note.is_some() && v.row.from.is_some());
    assert_eq!(v.times.note, page::NO_SCHEDULE, "nothing to set up here");
    assert_eq!(page::naming(None).suggested.len(), 5);
    let n = page::naming(Some(&Profile { color: 0x12_3456, name: "Work".into(), ..Default::default() }));
    assert_eq!((n.colors[0], n.colors.len(), n.suggested.len(), n.save.as_str()), (0x12_3456, 10, 0, "Save"));
}

/// What's saved and sent stays readable: the names are the format.
#[test]
fn how_its_written() {
    let op = |v: serde_json::Value| serde_json::from_value::<Op>(v).unwrap();
    assert_eq!(op(serde_json::json!({"op": "off"})), Op::Off);
    assert_eq!(op(serde_json::json!({"op": "on", "id": "a", "how": "hour"})), Op::On { id: "a".into(), how: How::Hour });
    assert_eq!(op(serde_json::json!({"op": "on", "id": "a", "how": {"until": {"at": 5}}})), Op::On { id: "a".into(), how: How::Until { at: 5 } });
    assert_eq!(op(serde_json::json!({"op": "look", "name": "Work"})), Op::Look { id: None, name: "Work".into(), emoji: String::new(), color: None });
    assert_eq!(serde_json::to_value(Target::Server("s".into())).unwrap(), "server:s");
    let g = Target::Chat(GroupId([3; 32]));
    assert_eq!(serde_json::from_value::<Target>(serde_json::to_value(&g).unwrap()).unwrap(), g);
    for bad in ["", "server:", "chat:???", "who:x"] {
        assert!(Target::try_from(bad.to_string()).is_err(), "{bad}");
    }
}
