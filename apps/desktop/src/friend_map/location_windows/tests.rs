//! What we ask of Windows' location service, and when, with a stand-in for
//! it; and the service itself under Wine, which has none. On Windows
//! itself no test calls it: it would ask where this computer is.

use super::*;
use crate::test_wait::until_blocking;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default)]
struct Fake {
    log: Arc<Mutex<Vec<String>>>,
    /// What asking answers, in turn; then yes.
    answers: Arc<Mutex<VecDeque<Result<(), NoLocation>>>>,
    off: Arc<AtomicBool>,
}

impl Service for Fake {
    fn allowed(&mut self) -> Result<(), NoLocation> {
        self.log.lock().unwrap().push("ask".into());
        self.answers.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
    fn switched_off(&self) -> bool {
        self.off.load(Ordering::SeqCst)
    }
    fn look(&mut self, ask: Ask) -> Result<(), NoLocation> {
        self.log.lock().unwrap().push(format!("look best={} moved={}", ask.best, ask.moved_m));
        Ok(())
    }
    fn stop(&mut self) {
        self.log.lock().unwrap().push("stop".into());
    }
}

struct World {
    fake: Fake,
    wants: Sender<Capture>,
    why: Why,
}

fn world(answers: Vec<Result<(), NoLocation>>, off: bool) -> World {
    let fake = Fake { answers: Arc::new(Mutex::new(answers.into())), off: Arc::new(AtomicBool::new(off)), ..Default::default() };
    let (wants, rx) = channel();
    let why = Why::default();
    let (f, w) = (fake.clone(), why.clone());
    std::thread::spawn(move || run(f, rx, &w, Duration::from_millis(30)));
    World { fake, wants, why }
}

impl World {
    fn log(&self) -> Vec<String> {
        self.fake.log.lock().unwrap().clone()
    }
    fn until_log(&self, want: &[&str]) {
        until_blocking(&format!("{want:?}"), || self.log() == want);
    }
}

/// Nothing is asked until the map wants a position, then once; more or
/// less of it asks nothing again; off stops it.
#[test]
fn asks_only_once_the_map_wants_a_position() {
    let w = world(vec![], false);
    std::thread::sleep(Duration::from_millis(100));
    assert!(w.log().is_empty(), "nothing before sharing is on");
    w.wants.send(Capture::Background).unwrap();
    w.until_log(&["ask", "look best=false moved=200"]);
    w.wants.send(Capture::Live).unwrap();
    w.until_log(&["ask", "look best=false moved=200", "look best=true moved=5"]);
    assert_eq!(w.why.get(), None);
    w.wants.send(Capture::Off).unwrap();
    until_blocking("stopped", || w.log().last().is_some_and(|l| l == "stop"));
    assert_eq!(w.log().iter().filter(|l| *l == "ask").count(), 1);
}

/// A no is the person's: it isn't asked again until they share again.
#[test]
fn a_no_stands_until_sharing_starts_again() {
    let w = world(vec![Err(NoLocation::Denied)], false);
    w.wants.send(Capture::Background).unwrap();
    until_blocking("denied", || w.why.get() == Some(NoLocation::Denied));
    w.wants.send(Capture::Live).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(w.log(), ["ask"], "asked once, looked never");
    assert_eq!(w.why.get(), Some(NoLocation::Denied));
    w.wants.send(Capture::Off).unwrap();
    until_blocking("off", || w.why.get().is_none());
    w.wants.send(Capture::Background).unwrap();
    until_blocking("asked again and looking", || w.log().last().is_some_and(|l| l.starts_with("look")));
    assert_eq!(w.why.get(), None);
}

/// Switched off in Settings: Windows isn't asked again while it is, and
/// it starts by itself once it's on.
#[test]
fn it_starts_once_the_switch_is_on() {
    let w = world(vec![Err(NoLocation::SwitchedOff)], true);
    w.wants.send(Capture::Background).unwrap();
    until_blocking("switched off", || w.why.get() == Some(NoLocation::SwitchedOff));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(w.log(), ["ask"], "asked once while it's off");
    w.fake.off.store(false, Ordering::SeqCst);
    w.until_log(&["ask", "ask", "look best=false moved=200"]);
    until_blocking("no reason left", || w.why.get().is_none());
}

#[test]
fn what_the_service_says_of_itself() {
    assert_eq!(reason(PositionStatus::Disabled), Some(NoLocation::SwitchedOff));
    assert_eq!(reason(PositionStatus::NotAvailable), Some(NoLocation::NoService));
    assert_eq!(reason(PositionStatus::NoData), Some(NoLocation::NoFix));
    assert_eq!(reason(PositionStatus::Ready), None);
    assert_eq!(reason(PositionStatus::Initializing), None);
}

#[test]
fn a_position_as_ours() {
    // 2026-12-22 12:00:00 UTC.
    let ticks = 134_424_144_000_000_000;
    let f = fix_of(37.8, -122.4, 25.0, Some(f64::NAN), None, ticks, Some((80, true))).unwrap();
    assert_eq!((f.lat, f.lon, f.acc, f.at), (37.8, -122.4, 25.0, 1_797_940_800_000));
    assert_eq!((f.speed, f.heading, f.battery, f.charging), (None, None, Some(80), true));
    let f = fix_of(37.8, -122.4, 25.0, Some(1.5), Some(90.0), ticks, None).unwrap();
    assert_eq!((f.speed, f.heading, f.battery), (Some(1.5), Some(90.0), None));
    assert_eq!(fix_of(f64::NAN, 0.0, 1.0, None, None, ticks, None), None);
    assert_eq!(fix_of(91.0, 0.0, 1.0, None, None, ticks, None), None);
}

/// The real calls, under Wine: its Geolocator is a stub that can't be
/// asked, so the map says there's no location service.
#[test]
fn under_wine_there_is_no_service() {
    if !crate::wine_exit::under_wine() {
        return;
    }
    let (fixes, _keep) = tokio::sync::mpsc::unbounded_channel();
    let mut l = Locator::new(fixes).unwrap();
    assert_eq!(l.why(), None);
    l.set(Capture::Background);
    until_blocking("a reason", || l.why() == Some(NoLocation::NoService));
    l.set(Capture::Off);
    until_blocking("off", || l.why().is_none());
}
