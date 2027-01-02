//! What the page and the list say.

use super::super::*;
use super::{self as page, Reading};
use crate::ids::GroupId;
use crate::when::days_from_civil;

const H: u64 = 3_600_000;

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
}

const FRI: u8 = 1 << 5;
const SAT: u8 = 1 << 6;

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
    assert_eq!(l.notes, [page::OURS.text()]);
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
    assert_eq!((l.rows.len(), l.notes.len(), l.notes[1].as_str()), (2, 2, page::SYNC_OFF.text()));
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
    assert_eq!(v.allowed.iter().map(|a| a.place.name.as_str()).collect::<Vec<_>>(), ["Owls", page::UNKNOWN.text()]);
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
    assert_eq!(v.times.note, page::NO_SCHEDULE.text(), "nothing to set up here");
    assert_eq!(page::naming(None).suggested.len(), 5);
    let n = page::naming(Some(&Profile { color: 0x12_3456, name: "Work".into(), ..Default::default() }));
    assert_eq!((n.colors[0], n.colors.len(), n.suggested.len(), n.save.as_str()), (0x12_3456, 10, 0, "Save"));
}
