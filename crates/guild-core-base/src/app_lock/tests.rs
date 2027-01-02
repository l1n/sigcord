use super::*;
use proptest::prelude::*;

const PHONE: Device = Device { os: Os::Android, sdk: 34 };
const MAC: Device = Device { os: Os::Mac, sdk: 0 };

fn on(after: u32) -> Settings {
    Settings { on: true, after, hide: false, incognito: false }
}

/// A fresh start with `s` saved, at 1,000,000 ms.
fn started(s: Settings, d: Device) -> (AppLock, tempdir::Dir) {
    let dir = tempdir::Dir::new();
    s.write(&dir.0.join(FILE)).unwrap();
    (AppLock::start(Some(&dir.0), d, Able::Yes, T), dir)
}

const T: u64 = 1_000_000;
const MIN: u64 = 60_000;

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Self {
            let d = std::env::temp_dir().join(format!("app-lock-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn yes(l: &mut AppLock, v: &View, now: u64) -> View {
    l.tell(Do::Answer { id: v.ask.as_ref().unwrap().id, answer: Answer::Yes }, now)
}

#[test]
fn off_it_does_nothing() {
    let mut l = AppLock::start(None, PHONE, Able::Yes, T);
    for w in [Do::InSight { call: false }, Do::OutOfSight, Do::Lock, Do::SystemLocked, Do::Unlock, Do::Look, Do::Arrive] {
        let v = l.tell(w, T + 90 * MIN);
        assert_eq!((v.locked, v.ask, v.wait, v.locks_in, v.hide_switcher, v.block_shots), (false, None, None, None, false, false), "{w:?}");
    }
    assert_eq!(l.settings(), Settings { on: false, after: 60, hide: false, incognito: false });
    assert_eq!(AppLock::start(None, MAC, Able::Yes, T).settings().after, 900);
}

/// Locked at the start, asked for once by itself, and let in.
#[test]
fn a_start() {
    let (mut l, _d) = started(on(60), PHONE);
    assert!(l.locked());
    assert_eq!(l.tell(Do::Look, T).ask, None, "not before anybody's there");
    let v = l.tell(Do::InSight { call: false }, T);
    assert_eq!(v.ask, Some(Ask { id: 1, reason: "Unlock sigcord" }));
    assert_eq!(v.screen.as_ref().unwrap().title, "sigcord is locked");
    // Cancelled: it waits for the button.
    let v = l.tell(Do::Answer { id: 1, answer: Answer::No }, T);
    assert_eq!((v.locked, v.ask), (true, None));
    assert_eq!(l.tell(Do::InSight { call: false }, T).ask, None);
    let v = l.tell(Do::Unlock, T);
    assert_eq!(v.ask.as_ref().unwrap().id, 2);
    // The first one's late answer isn't this one's.
    assert!(l.tell(Do::Answer { id: 1, answer: Answer::Yes }, T).locked);
    let v = yes(&mut l, &v, T);
    assert_eq!((v.locked, v.screen, v.ask), (false, None, None));
}

#[test]
fn it_locks_after_the_wait() {
    let (mut l, _d) = started(on(60), PHONE);
    let v = l.tell(Do::InSight { call: false }, T);
    yes(&mut l, &v, T);
    assert_eq!(l.tell(Do::Look, T + 90 * MIN).locks_in, None, "never in front of somebody");
    let t = T + 100 * MIN;
    assert_eq!(l.tell(Do::OutOfSight, t).locks_in, Some(MIN));
    // Said again (Android pauses, then stops): from the first time.
    assert_eq!(l.tell(Do::OutOfSight, t + 20_000).locks_in, Some(MIN - 20_000));
    let v = l.tell(Do::InSight { call: false }, t + MIN - 1);
    assert_eq!((v.locked, v.locks_in), (false, None));
    let t = t + 5 * MIN;
    l.tell(Do::OutOfSight, t);
    assert!(l.tell(Do::Look, t + MIN).locked);
    let v = l.tell(Do::InSight { call: false }, t + MIN);
    assert!(v.locked && v.ask.is_some(), "come back to it: asked at once");
}

#[test]
fn at_once_is_at_once() {
    let (mut l, _d) = started(on(0), PHONE);
    let v = l.tell(Do::InSight { call: false }, T);
    yes(&mut l, &v, T);
    let v = l.tell(Do::OutOfSight, T + 5);
    assert_eq!((v.locked, v.locks_in), (true, None));
}

/// The Mac's question comes to the front: that isn't leaving, nor is the
/// moment between its answer and our coming back.
#[test]
fn our_own_question_doesnt_lock_us() {
    let (mut l, _d) = started(on(0), MAC);
    let v = l.tell(Do::InSight { call: false }, T);
    assert_eq!(v.ask.as_ref().unwrap().reason, "unlock your chats");
    l.tell(Do::OutOfSight, T + 100);
    let v = yes(&mut l, &v, T + 4_000);
    assert_eq!((v.locked, v.locks_in), (false, Some(BACK_MS)));
    let v = l.tell(Do::InSight { call: false }, T + 4_200);
    assert_eq!((v.locked, v.locks_in, v.ask), (false, None, None));
    // From Settings, too.
    let v = l.tell(Do::Set(Change { on: Some(false), ..Default::default() }), T + 9_000);
    assert_eq!(v.ask.as_ref().unwrap().reason, "turn off App lock");
    assert!(!l.tell(Do::OutOfSight, T + 9_100).locked);
    assert!(!l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::No }, T + 12_000).locked);
    let v = l.tell(Do::InSight { call: false }, T + 12_100);
    assert_eq!((v.locked, v.settings.on), (false, true));
}

/// Unlocked from behind the question, and then somewhere else.
#[test]
fn not_back_soon_is_gone() {
    let (mut l, _d) = started(on(0), MAC);
    let v = l.tell(Do::InSight { call: false }, T);
    l.tell(Do::OutOfSight, T + 100);
    yes(&mut l, &v, T + 4_000);
    assert!(l.tell(Do::Look, T + 4_000 + BACK_MS).locked);
    assert!(l.tell(Do::InSight { call: false }, T + MIN).ask.is_some());
}

/// Cancelled on a Mac, we come back to the front at once: no asking for
/// ever. Left with the home button (which cancels it), we're asked again.
#[test]
fn cancelling_doesnt_ask_again() {
    let (mut l, _d) = started(on(60), MAC);
    let v = l.tell(Do::InSight { call: false }, T);
    l.tell(Do::OutOfSight, T + 100);
    l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::No }, T + 2_000);
    assert_eq!(l.tell(Do::InSight { call: false }, T + 2_100).ask, None);
    l.tell(Do::OutOfSight, T + 3_000);
    let v = l.tell(Do::InSight { call: false }, T + 4_000);
    l.tell(Do::OutOfSight, T + 5_000);
    l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::No }, T + 5_100);
    assert!(l.tell(Do::InSight { call: false }, T + 60_000).ask.is_some());
}

#[test]
fn lock_now_doesnt_ask() {
    let (mut l, _d) = started(on(3600), PHONE);
    let v = l.tell(Do::InSight { call: false }, T);
    yes(&mut l, &v, T);
    let v = l.tell(Do::Lock, T);
    assert_eq!((v.locked, v.ask), (true, None));
    assert_eq!(l.tell(Do::InSight { call: false }, T + 1).ask, None);
    l.tell(Do::OutOfSight, T + 2);
    assert!(l.tell(Do::InSight { call: false }, T + 3).ask.is_some());
}

/// Come to answer a call: no question over its buttons. Come back later,
/// there is.
#[test]
fn not_over_a_call() {
    let (mut l, _d) = started(on(60), PHONE);
    let v = l.tell(Do::InSight { call: true }, T);
    assert_eq!((v.locked, v.ask), (true, None));
    l.tell(Do::OutOfSight, T + 1);
    assert!(l.tell(Do::InSight { call: false }, T + 2).ask.is_some());
}

/// The question's up as a call comes: it leaves the call's buttons free,
/// and its late answer opens nothing. Asked for, it's back, and stays.
#[test]
fn a_call_takes_the_question_down() {
    let (mut l, _d) = started(on(60), PHONE);
    let up = l.tell(Do::InSight { call: false }, T).ask.unwrap().id;
    let v = l.tell(Do::Call, T + 1);
    assert_eq!((v.locked, v.ask), (true, None));
    assert!(l.tell(Do::Answer { id: up, answer: Answer::Yes }, T + 2).locked);
    // Android 10's own screen for the PIN was in front of us.
    assert_eq!(l.tell(Do::InSight { call: true }, T + 3).ask, None);
    let v = l.tell(Do::Unlock, T + 4);
    assert!(!yes(&mut l, &v, T + 5).locked);
    // Open, a question in the settings is the owner's own business.
    let v = l.tell(Do::Set(Change { on: Some(false), ..Default::default() }), T + 6);
    assert_eq!(l.tell(Do::Call, T + 7).ask, v.ask);
}

/// The computer's own lock takes our question down and locks.
#[test]
fn the_computer_locks() {
    let (mut l, _d) = started(on(3600), MAC);
    let v = l.tell(Do::InSight { call: false }, T);
    yes(&mut l, &v, T);
    let up = l.tell(Do::Set(Change { on: Some(false), ..Default::default() }), T);
    let v = l.tell(Do::SystemLocked, T);
    assert_eq!((v.locked, v.ask), (true, None));
    assert!(l.tell(Do::Answer { id: up.ask.unwrap().id, answer: Answer::Yes }, T).locked);
    // Unlocked, with us still in front.
    assert!(l.tell(Do::InSight { call: false }, T + 5).ask.is_some());
}

#[test]
fn the_clock_going_back_locks() {
    let (mut l, _d) = started(on(3600), PHONE);
    let v = l.tell(Do::InSight { call: false }, T);
    yes(&mut l, &v, T);
    assert!(!l.tell(Do::Look, T - SLACK_MS).locked);
    assert!(l.tell(Do::Look, T - SLACK_MS - 1).locked);
    let v = l.tell(Do::Unlock, 10);
    yes(&mut l, &v, 10);
    l.tell(Do::OutOfSight, 20);
    assert!(!l.tell(Do::Look, 30).locked);
}

#[test]
fn what_waits_opens_once() {
    let (mut l, _d) = started(on(60), PHONE);
    assert_eq!(l.tell(Do::Arrive, T).wait, Some(1));
    let v = l.tell(Do::InSight { call: false }, T);
    assert_eq!(l.tell(Do::Arrive, T).wait, Some(2));
    assert_eq!(yes(&mut l, &v, T).open, Some(2), "the newest, alone");
    assert_eq!(l.tell(Do::Look, T).open, None);
    assert_eq!(l.tell(Do::Arrive, T).wait, None, "open: go on");
}

/// Turning it on, off, and a longer wait take the check; a shorter wait
/// and the others don't.
#[test]
fn what_takes_a_check() {
    let dir = tempdir::Dir::new();
    let mut l = AppLock::start(Some(&dir.0), PHONE, Able::Yes, T);
    l.tell(Do::InSight { call: false }, T);
    let set = |l: &mut AppLock, c: Change| l.tell(Do::Set(c), T);
    let v = set(&mut l, Change { on: Some(true), ..Default::default() });
    assert_eq!((v.settings.on, v.ask.as_ref().unwrap().reason), (false, "Turn on App lock"));
    assert!(!dir.0.join(FILE).exists());
    let v = yes(&mut l, &v, T);
    assert_eq!((v.settings.on, v.locked), (true, false));
    assert_eq!(Settings::read(&dir.0.join(FILE), Os::Android), Some(l.settings()));
    let v = set(&mut l, Change { after: Some(300), ..Default::default() });
    assert_eq!((v.settings.after, v.ask.as_ref().unwrap().reason), (60, "Wait longer before sigcord locks"));
    assert_eq!(l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::No }, T).settings.after, 60);
    let v = set(&mut l, Change { after: Some(0), hide: Some(true), incognito: Some(true), ..Default::default() });
    assert_eq!((v.settings, v.ask), (Settings { on: true, after: 0, hide: true, incognito: true }, None));
    let v = set(&mut l, Change { on: Some(false), ..Default::default() });
    let v = yes(&mut l, &v, T);
    assert!(!v.settings.on && v.settings.hide);
    assert_eq!(set(&mut l, Change { after: Some(3600), ..Default::default() }).settings.after, 3600, "off, the wait is only a number");
}

#[test]
fn not_while_locked() {
    let (mut l, _d) = started(on(60), PHONE);
    l.tell(Do::InSight { call: false }, T);
    let v = l.tell(Do::Set(Change { hide: Some(true), on: Some(false), ..Default::default() }), T);
    assert_eq!((v.settings, v.ask.unwrap().id), (on(60), 1));
}

/// The phone's own lock is gone: in, saying so once.
#[test]
fn no_device_lock_any_more() {
    let (mut l, _d) = started(on(60), PHONE);
    let gone = |l: &mut AppLock, v: View| l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::NotSetUp }, T);
    l.tell(Do::Arrive, T);
    let v = l.tell(Do::InSight { call: false }, T);
    let v = gone(&mut l, v);
    assert_eq!((v.locked, v.open, v.settings.on), (false, Some(1), true));
    assert!(v.say.unwrap().contains("no screen lock any more"));
    let row = l.page().lock.unwrap().switch;
    assert!(row.on && row.enabled && row.note.starts_with("Not locking anything now."), "{}", row.note);
    l.tell(Do::Lock, T);
    let v = l.tell(Do::Unlock, T);
    assert_eq!(gone(&mut l, v).say, None);
    // Off it goes, unasked; on it doesn't.
    let v = l.tell(Do::Set(Change { on: Some(false), ..Default::default() }), T);
    let v = gone(&mut l, v);
    assert_eq!((v.settings.on, v.say), (false, None));
    assert!(!l.page().lock.unwrap().switch.enabled);
    let v = l.tell(Do::Set(Change { on: Some(true), ..Default::default() }), T);
    let v = gone(&mut l, v);
    assert!(!v.settings.on && v.say.unwrap().contains("Set one in Android’s settings first."));
}

/// Too many tries: not a way in, and the lock screen says what to do.
#[test]
fn it_cant_ask_now() {
    let (mut l, _d) = started(on(60), PHONE);
    let v = l.tell(Do::InSight { call: false }, T);
    let v = l.tell(Do::Answer { id: v.ask.unwrap().id, answer: Answer::Later }, T);
    assert_eq!((v.locked, v.say), (true, None));
    assert!(v.screen.unwrap().line.contains("can’t check"));
    assert!(!l.tell(Do::Unlock, T).screen.unwrap().line.contains("can’t check"));
}

#[test]
fn a_file_that_cant_be_read_locks() {
    let dir = tempdir::Dir::new();
    for bad in ["", "{", "{\"on\":false}", "null", "\0\0\0"] {
        std::fs::write(dir.0.join(FILE), bad).unwrap();
        let l = AppLock::start(Some(&dir.0), PHONE, Able::Yes, T);
        assert!(l.locked() && l.settings().hide, "{bad:?}");
        assert!(!AppLock::start(Some(&dir.0), Device { os: Os::Linux, sdk: 0 }, Able::Never, T).locked(), "with nothing to unlock it by");
    }
    std::fs::remove_file(dir.0.join(FILE)).unwrap();
    assert!(!AppLock::start(Some(&dir.0), PHONE, Able::Yes, T).locked());
}

/// Settings that couldn't be read, and later can: they count from then on.
/// Till then the lock screen says why it's locked, and the check opens it.
#[test]
fn settings_that_can_be_read_later() {
    let dir = tempdir::Dir::new();
    let file = dir.0.join(FILE);
    let unread = |v: &View| v.locked && v.screen.as_ref().unwrap().line.starts_with("sigcord couldn’t read its App lock settings");
    let start = || {
        std::fs::write(&file, "").unwrap();
        AppLock::start(Some(&dir.0), Device { os: Os::Ios, sdk: 0 }, Able::Yes, T)
    };

    // Off: it opens for whoever comes, and so does what waited. A look
    // changes nothing, as its answer may be nobody's to follow.
    let mut l = start();
    assert_eq!(l.tell(Do::Arrive, T).wait, Some(1));
    let v = l.tell(Do::InSight { call: false }, T);
    assert!(unread(&v) && v.ask.is_some());
    assert!(v.screen.unwrap().line.ends_with("Unlock with Face ID, Touch ID or this phone’s passcode."));
    let off = Settings { on: false, ..on(300) };
    off.write(&file).unwrap();
    let v = l.tell(Do::Look, T);
    assert!(unread(&v) && v.open.is_none());
    l.tell(Do::OutOfSight, T);
    let v = l.tell(Do::InSight { call: false }, T);
    assert_eq!((v.locked, v.open, v.ask, v.settings), (false, Some(1), None, off));

    // At the button, too.
    let mut l = start();
    l.tell(Do::InSight { call: false }, T);
    off.write(&file).unwrap();
    let v = l.tell(Do::Unlock, T);
    assert_eq!((v.locked, v.ask, v.settings), (false, None, off));

    // On: locked as before, with nothing to explain.
    let mut l = start();
    on(300).write(&file).unwrap();
    let v = l.tell(Do::InSight { call: false }, T);
    assert!(v.locked && !unread(&v) && v.ask.is_some());
    assert_eq!(v.settings, on(300));

    // Never: the check opens it, and what's then chosen is kept.
    let mut l = start();
    let v = l.tell(Do::InSight { call: false }, T);
    let v = yes(&mut l, &v, T);
    assert!(!v.locked && v.settings.on && v.settings.hide);
    l.tell(Do::Set(Change { hide: Some(true), ..Default::default() }), T);
    assert_eq!(Settings::read(&file, Os::Ios), Some(Settings::guarded(Os::Ios)));
    assert!(!unread(&l.tell(Do::Lock, T)));
}

/// The app couldn't start it at all: the same.
#[test]
fn a_start_that_failed() {
    let mut l = AppLock::start_unread(PHONE, T);
    let v = l.tell(Do::InSight { call: false }, T);
    assert!(v.locked && v.settings.on && v.hide_switcher && v.block_shots);
    assert!(v.screen.as_ref().unwrap().line.contains("couldn’t read its App lock settings"));
    assert!(!yes(&mut l, &v, T).locked);
    assert!(l.tell(Do::Lock, T).locked, "and it goes on as with any other");
}

/// It can't be written: it isn't on, and says why.
#[test]
fn unsaved_is_not_on() {
    let dir = tempdir::Dir::new();
    std::fs::write(dir.0.join("file"), "").unwrap();
    let mut l = AppLock::start(Some(&dir.0.join("file")), PHONE, Able::Yes, T);
    l.settings = Settings::new(Os::Android);
    l.locked = false;
    let v = l.tell(Do::Set(Change { on: Some(true), ..Default::default() }), T);
    let v = yes(&mut l, &v, T);
    assert!(!v.settings.on && v.say.unwrap().starts_with("Couldn’t save"));
}

/// With App lock on, the app switcher shows nothing. Android 12 and older
/// can only do it with screenshots blocked.
#[test]
fn what_is_hidden() {
    let hides = |s: Settings, d: Device| {
        let v = AppLock { settings: s, ..AppLock::start(None, d, Able::Yes, T) }.tell(Do::Look, T);
        (v.hide_switcher, v.block_shots)
    };
    let old = Device { os: Os::Android, sdk: 32 };
    assert_eq!((hides(on(60), PHONE), hides(on(60), old), hides(on(60), MAC)), ((true, false), (true, true), (true, false)));
    let hide = Settings { hide: true, on: false, ..on(60) };
    assert_eq!((hides(hide, PHONE), hides(hide, old)), ((true, true), (true, true)));
}

/// Each system's page says only what it can do.
#[test]
fn the_page_for_each() {
    let page = |os, able| words::page(Device { os, sdk: 34 }, able, on(60));
    let l = page(Os::Linux, Able::Never);
    assert!(l.lock.is_none() && l.hide.is_none() && l.incognito.is_none() && l.no_lock.unwrap().contains("Linux"));
    for os in [Os::Android, Os::Ios, Os::Mac, Os::Windows] {
        let p = page(os, Able::Yes);
        let lock = p.lock.unwrap();
        assert!(p.no_lock.is_none() && lock.switch.note.contains("isn’t encryption"), "{os:?}");
        assert_eq!(lock.after.iter().map(|c| c.label).collect::<Vec<_>>(), ["At once", "After 1 minute", "After 5 minutes", "After 15 minutes", "After 30 minutes", "After 1 hour"]);
        assert_eq!(lock.after_label, "After 1 minute");
        assert_eq!(lock.after.iter().filter(|c| c.on).map(|c| c.secs).collect::<Vec<_>>(), [60]);
        let hide = p.hide.unwrap();
        assert_eq!(hide.title.contains("app switcher"), os.phone(), "{os:?}");
        assert_eq!(p.incognito.is_some(), os == Os::Android);
    }
    let ios = page(Os::Ios, Able::Yes).hide.unwrap();
    assert!(!ios.title.contains("screenshots") && ios.note.contains("don’t let apps block screenshots"));
    assert!(page(Os::Mac, Able::Yes).hide.unwrap().note.contains("macOS 15"));
}

/// Turned on from behind the system's question, the wait counts from when we
/// went out of sight, also if the system said again meanwhile that it can
/// check (as a computer's settings ask it).
#[test]
fn the_wait_is_from_leaving() {
    let mut l = AppLock::start(None, MAC, Able::Yes, T);
    l.tell(Do::InSight { call: false }, T);
    let v = l.tell(Do::Set(Change { on: Some(true), ..Default::default() }), T);
    l.tell(Do::OutOfSight, T);
    l.tell(Do::Able { able: Able::Yes }, T + 9 * MIN);
    assert_eq!(yes(&mut l, &v, T + 10 * MIN).locks_in, Some(5 * MIN));
    assert!(l.tell(Do::Look, T + 15 * MIN).locked);
}

/// PROPTEST_CASES asks for more.
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(2_000)
}

/// Anything, in any order.
fn anything() -> impl Strategy<Value = Do> {
    let maybe = |b: BoxedStrategy<Option<bool>>| b;
    let b = || maybe(proptest::option::of(any::<bool>()).boxed());
    prop_oneof![
        3 => Just(Do::Look),
        4 => any::<bool>().prop_map(|call| Do::InSight { call }),
        4 => Just(Do::OutOfSight),
        2 => Just(Do::Call),
        1 => Just(Do::Lock),
        1 => Just(Do::SystemLocked),
        2 => Just(Do::Unlock),
        // Ids near the one that's up: right, stale, or never given.
        5 => (0u64..12, prop_oneof![Just(Answer::Yes), Just(Answer::No), Just(Answer::Later), Just(Answer::NotSetUp)]).prop_map(|(id, answer)| Do::Answer { id, answer }),
        1 => prop_oneof![Just(Able::Yes), Just(Able::NotSetUp)].prop_map(|able| Do::Able { able }),
        3 => Just(Do::Arrive),
        3 => (b(), proptest::option::of(0u32..5000), b(), b()).prop_map(|(on, after, hide, incognito)| Do::Set(Change { on, after, hide, incognito })),
    ]
}

/// Time between two of them, now and then backwards.
fn gap() -> impl Strategy<Value = i64> {
    prop_oneof![6 => 0i64..3_000, 3 => 0i64..5_000_000, 1 => -4_000_000i64..0]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..Default::default() })]

    /// Locked means nothing is given out, whatever order starts, taps,
    /// answers, clock changes and settings come in. Only the system's yes
    /// (or its word that the device has no lock) to the question that's up
    /// opens it.
    #[test]
    fn locked_gives_nothing_out(
        at_start in any::<bool>(),
        after in 0usize..AFTER.len(),
        d in prop_oneof![Just(PHONE), Just(MAC), Just(Device { os: Os::Android, sdk: 28 })],
        steps in proptest::collection::vec((anything(), gap()), 1..60),
        // Its file can't be read. (Last: the cases kept are then the same.)
        unread in any::<bool>(),
    ) {
        let (mut l, dir) = started(Settings { on: at_start, ..on(AFTER[after]) }, d);
        if unread {
            std::fs::write(dir.0.join(FILE), "{").unwrap();
            l = AppLock::start(Some(&dir.0), d, Able::Yes, T);
        }
        prop_assert_eq!(l.locked(), at_start || unread, "a start is locked");
        let mut now = 10_000_000u64;
        let mut was = l.tell(Do::Look, now);
        let mut given = vec![];
        let mut newest = None;
        let mut out_since: Option<u64> = Some(now);
        for (what, gap) in steps {
            let before = now;
            now = now.saturating_add_signed(gap);
            let v = l.tell(what, now);
            // Opened only by the answer to the question that was up.
            if was.locked && !v.locked {
                let right = matches!(what, Do::Answer { id, answer: Answer::Yes | Answer::NotSetUp } if was.ask.as_ref().is_some_and(|a| a.id == id));
                prop_assert!(right, "{:?} opened it", what);
            }
            // Nothing goes out while it's locked, nothing twice, and only
            // the newest of what waited.
            if let Some(n) = v.open {
                prop_assert!(!v.locked && was.locked);
                prop_assert!(!given.contains(&n));
                prop_assert_eq!(Some(n), newest);
                given.push(n);
                newest = None;
            }
            if matches!(what, Do::Arrive) {
                prop_assert_eq!(v.wait.is_some(), v.locked);
                newest = v.wait.or(newest);
            } else {
                prop_assert_eq!(v.wait, None);
            }
            if was.locked && !v.locked {
                prop_assert_eq!(newest, None, "what waited was given");
            }
            // Off is never locked; the settings don't change while locked
            // but by the owner's answer.
            prop_assert!(!v.locked || v.settings.on);
            if was.locked && v.locked {
                prop_assert_eq!(v.settings, was.settings);
            }
            // Turned on or off, or a longer wait, only by an answer.
            if v.settings.on != was.settings.on || (was.settings.on && v.settings.after > was.settings.after) {
                prop_assert!(matches!(what, Do::Answer { answer: Answer::Yes | Answer::NotSetUp, .. }), "{:?}", what);
            }
            // Going back locks, and so does being out of sight for the
            // wait (our own question's minute aside).
            let answered = matches!(what, Do::Answer { .. });
            if was.settings.on && now + SLACK_MS < before {
                prop_assert!(v.locked || answered);
            }
            let out = out_since.filter(|_| was.settings.on && now >= before).map_or(0, |t| now.saturating_sub(t));
            let wait = u64::from(was.settings.after) * 1000;
            let (over, gone) = (was.settings.on && out >= wait, out >= wait.max(CHECK_MS));
            if was.settings.on && gone {
                prop_assert!(v.locked || answered, "{:?} after {:?}", what, out_since);
            }
            match what {
                Do::InSight { .. } => out_since = None,
                Do::OutOfSight if out_since.is_none() => out_since = Some(now),
                // Let in from behind the question, the wait starts there: also
                // if it ran out unseen before the answer, which locked it.
                Do::Answer { .. } if !v.locked && (was.locked || over) && out_since.is_some() => out_since = Some(now),
                _ if now < before => out_since = out_since.map(|_| now),
                _ => {}
            }
            // The lock screen's words are there exactly while it's locked,
            // and the wait is only told where there is one.
            prop_assert_eq!(v.screen.is_some(), v.locked);
            prop_assert!(v.locks_in.is_none() || (!v.locked && v.settings.on));
            prop_assert!(!v.settings.on || v.hide_switcher);
            // What it says it kept is what a new start finds.
            prop_assert_eq!(Settings::read(l.file.as_deref().unwrap(), d.os).unwrap_or_else(|| Settings::guarded(d.os)), v.settings);
            was = v;
        }
    }

    /// Nobody's locked out for good: from anywhere, the button and the
    /// owner's yes open it.
    #[test]
    fn the_owner_always_gets_in(steps in proptest::collection::vec((anything(), gap()), 0..40)) {
        let (mut l, _dir) = started(on(60), PHONE);
        let mut now = 10_000_000u64;
        for (what, gap) in steps {
            now = now.saturating_add_signed(gap);
            l.tell(what, now);
        }
        l.tell(Do::InSight { call: false }, now);
        let v = l.tell(Do::Unlock, now);
        if v.locked {
            prop_assert!(!yes(&mut l, &v, now).locked);
            prop_assert!(!l.tell(Do::Look, now + 100 * MIN).locked, "nor again while it's looked at");
        }
    }
}

/// The apps ask in JSON.
#[test]
fn over_json() {
    let what: Do = serde_json::from_str(r#"{"do":"answer","id":3,"answer":"not_set_up"}"#).unwrap();
    assert_eq!(what, Do::Answer { id: 3, answer: Answer::NotSetUp });
    let what: Do = serde_json::from_str(r#"{"do":"set","after":0}"#).unwrap();
    assert_eq!(what, Do::Set(Change { after: Some(0), ..Default::default() }));
    assert_eq!(serde_json::from_str::<Do>(r#"{"do":"in_sight"}"#).unwrap(), Do::InSight { call: false });
    let v = serde_json::to_value(AppLock::start(None, PHONE, Able::Yes, T).tell(Do::Look, T)).unwrap();
    assert_eq!(v, serde_json::json!({"on": false, "after": 60, "hide": false, "incognito": false, "locked": false, "hide_switcher": false, "block_shots": false}));
}
