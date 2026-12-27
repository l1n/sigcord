//! App lock, hiding sigcord in the app switcher and screenshots, and the
//! incognito keyboard: three settings of this device alone (see
//! docs/design/app-lock.md). What they mean and every word about them is
//! here; the apps draw it, call the system and do what a [`View`] says.
//!
//! The lock is a gate on the screen, not encryption. The check is the
//! system's own (fingerprint, face, PIN, password), never one of ours, and
//! nothing secret is kept: only [`Settings`], in a small file read before
//! any account opens.
//!
//! - Locked at every start, once out of sight for [`Settings::after`], at
//!   "Lock now", and when a computer's own screen locks or it sleeps.
//! - Time is the system's since it started, sleep included ([`clock`]), so
//!   setting the date changes nothing. Should it ever go back, it locks.
//! - Coming to a locked sigcord raises the check once by itself; cancelled,
//!   it waits for the Unlock button. "Lock now" doesn't raise it.
//! - What was asked for while locked (a notification's chat, a link, a
//!   share) waits, only the newest of it, and opens once after unlocking.
//! - A device that has no lock of its own any more can't check anybody: it
//!   lets in, as Signal on Android does, and says so.
//! - Settings that can't be read, or a start that failed, count as on: it's
//!   locked, says why, and the check opens it. They're read again whenever
//!   somebody comes to it.
//!
//! Pure but for the settings file: the caller gives the time.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub mod clock;
pub mod words;

pub use words::{Page, Screen};

/// The settings' file, in the app's data folder.
pub const FILE: &str = "privacy.json";

/// What "Lock automatically" offers, in seconds: Signal-iOS's.
pub const AFTER: [u32; 6] = [0, 60, 5 * 60, 15 * 60, 30 * 60, 60 * 60];

/// Our own check may take us out of sight for this long without locking:
/// Android 10 and older ask for the PIN on a screen of its own, and a Mac's
/// question comes to the front.
const CHECK_MS: u64 = 60_000;

/// Let in while still behind the system's question, "at once" waits this
/// long for us to come back to the front.
const BACK_MS: u64 = 5_000;

/// The clock may seem to step back by this much (two readings crossing).
const SLACK_MS: u64 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Os {
    Android,
    Ios,
    Mac,
    Windows,
    Linux,
    Web,
}

impl Os {
    pub const fn phone(self) -> bool {
        matches!(self, Os::Android | Os::Ios)
    }

    /// This desktop build's.
    pub const fn desktop() -> Self {
        use crate::desktop_os::DesktopOs;
        match DesktopOs::current() {
            DesktopOs::Mac => Os::Mac,
            DesktopOs::Windows => Os::Windows,
            DesktopOs::Linux => Os::Linux,
            DesktopOs::Web => Os::Web,
        }
    }
}

/// The device it runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub os: Os,
    /// Android's API level; 0 elsewhere.
    pub sdk: u32,
}

impl Device {
    /// From 13, Android can leave a window out of the app switcher's
    /// pictures alone. Before, only with screenshots blocked too.
    fn hides_switcher_alone(self) -> bool {
        self.os != Os::Android || self.sdk >= 33
    }
}

/// What the person chose, on this device only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub on: bool,
    /// How long out of sight before it locks, in seconds ([`AFTER`]).
    pub after: u32,
    /// Hide sigcord in the app switcher and screenshots, as far as the
    /// system can.
    #[serde(default)]
    pub hide: bool,
    /// Ask keyboards not to learn from what's typed (Android).
    #[serde(default)]
    pub incognito: bool,
}

impl Settings {
    /// Off. The wait, for when it's turned on, is the shortest that lets one
    /// look something up in another app: Signal-Android's minute on a phone;
    /// on a computer, where every other app is "out of sight" for it,
    /// Signal-iOS's 15 minutes.
    fn new(os: Os) -> Self {
        Settings { on: false, after: if os.phone() { 60 } else { 15 * 60 }, hide: false, incognito: false }
    }

    /// Everything on: for a file that's there but can't be read. It isn't
    /// known what was chosen, and the system's check still lets its owner in.
    fn guarded(os: Os) -> Self {
        Settings { on: true, hide: true, incognito: true, ..Settings::new(os) }
    }

    /// None: it's there, and can't be read.
    fn read(file: &Path, os: Os) -> Option<Self> {
        match std::fs::read(file) {
            Ok(b) => serde_json::from_slice(&b).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Settings::new(os)),
            Err(_) => None,
        }
    }

    /// Whole or not at all: beside it, then in its place.
    fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("json.new");
        std::fs::write(&tmp, serde_json::to_vec(self).expect("settings serialise"))?;
        std::fs::rename(&tmp, file)
    }
}

/// Settings to change; the rest stay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incognito: Option<bool>,
}

/// Whether the system can check it's the owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Able {
    #[default]
    Yes,
    /// It could, but the device has no lock set up (no PIN, no password).
    NotSetUp,
    /// This system has no check an app can rely on: App lock isn't offered.
    Never,
}

/// What the system's check came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Yes,
    /// Cancelled or failed.
    No,
    /// It couldn't ask now (too many tries, busy): try again.
    Later,
    /// The device has no lock of its own: only when the system says so.
    NotSetUp,
}

/// What happened, or is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Do {
    /// Only how it stands now.
    Look,
    /// The app is in front (again). With a `call` on the lock screen the
    /// check doesn't raise itself over its buttons.
    InSight {
        #[serde(default)]
        call: bool,
    },
    /// The app went away: another's in front, or the screen's off.
    OutOfSight,
    /// A call has come up on the lock screen: a question that's up would
    /// cover its buttons, so it goes. The lock's own button asks again.
    Call,
    /// "Lock now".
    Lock,
    /// The computer's screen locked, or it went to sleep. Also a phone's
    /// app that got no answer to something before: maybe that it was left.
    SystemLocked,
    /// The lock screen's button.
    Unlock,
    /// The check `id` ([`Ask`]) came to this. An old one's changes nothing.
    Answer { id: u64, answer: Answer },
    Able { able: Able },
    /// Something from outside is to open: now, or after unlocking
    /// ([`View::wait`]).
    Arrive,
    Set(Change),
}

/// The system's check to raise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ask {
    /// A new one for each time it's raised.
    pub id: u64,
    /// Why, in the system's own dialog.
    pub reason: &'static str,
}

/// How things stand, and what to do. The apps ask with every [`Do`] and
/// follow this alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    #[serde(flatten)]
    pub settings: Settings,
    /// Nothing of the app is drawn, readable or reachable but [`Screen`] and
    /// a call's own.
    pub locked: bool,
    /// The lock screen's words, while locked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<Screen>,
    /// Raise this check, once for each id; none: take ours down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// It locks by itself after this many ms if nothing happens: look again
    /// then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locks_in: Option<u64>,
    /// [`Do::Arrive`]'s, if it has to wait: under which number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<u64>,
    /// What waited under this number opens now. Said once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<u64>,
    /// To tell the person. Said once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    /// Keep the app switcher's picture blank.
    pub hide_switcher: bool,
    /// Keep out of screenshots, recordings and shared screens, as far as the
    /// system can.
    pub block_shots: bool,
}

/// What a check is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    Unlock,
    Change(Change),
}

#[derive(Debug)]
pub struct AppLock {
    device: Device,
    able: Able,
    settings: Settings,
    file: Option<PathBuf>,
    /// What was chosen couldn't be read: `settings` are
    /// [`Settings::guarded`], and the lock screen says why it's locked.
    unread: bool,
    locked: bool,
    in_sight: bool,
    /// When it went out of sight, if it is.
    out_since: Option<u64>,
    /// This time out of sight it waits at least so long ([`CHECK_MS`],
    /// [`BACK_MS`]).
    spare: u64,
    now: u64,
    /// The check that's up, and what for.
    asking: Option<(u64, For)>,
    asked: u64,
    /// Come to since it locked: the check may raise itself.
    arrived: bool,
    /// When a check was cancelled with us out of sight.
    cancelled: Option<u64>,
    waiting: Option<u64>,
    waited: u64,
    /// The last try couldn't be made: the lock screen says why.
    trouble: bool,
    /// Said that the device has no lock any more, since it last had one.
    told_open: bool,
}

impl AppLock {
    /// At the app's start: locked, if it's on. `dir` is the app's data
    /// folder (none: nothing's kept).
    pub fn start(dir: Option<&Path>, device: Device, able: Able, now: u64) -> Self {
        let file = dir.map(|d| d.join(FILE));
        let found = file.as_deref().map_or_else(|| Some(Settings::new(device.os)), |f| Settings::read(f, device.os));
        let mut lock = AppLock {
            device,
            able,
            settings: found.unwrap_or_else(|| Settings::guarded(device.os)),
            unread: found.is_none(),
            file,
            locked: false,
            in_sight: false,
            out_since: Some(now),
            spare: 0,
            now,
            asking: None,
            asked: 0,
            arrived: true,
            cancelled: None,
            waiting: None,
            waited: 0,
            trouble: false,
            told_open: false,
        };
        lock.locked = lock.guards();
        lock
    }

    /// For an app whose [`AppLock::start`] failed: App lock may be on, so
    /// it's as with settings that can't be read.
    pub fn start_unread(device: Device, now: u64) -> Self {
        let mut lock = AppLock::start(None, device, Able::Yes, now);
        (lock.settings, lock.unread) = (Settings::guarded(device.os), true);
        lock.locked = lock.guards();
        lock
    }

    pub fn device(&self) -> Device {
        self.device
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// On, and there's a check to unlock it with.
    fn guards(&self) -> bool {
        self.settings.on && self.able != Able::Never
    }

    /// Settings' page: every row's name, note and state.
    pub fn page(&self) -> Page {
        words::page(self.device, self.able, self.settings)
    }

    /// Starting to share the screen: what the others won't see of sigcord.
    pub fn sharing_note(&self) -> Option<&'static str> {
        words::sharing_note(self.device, self.settings.hide || self.blocks_for_switcher())
    }

    /// App lock hides it in the app switcher, and this system can't do that
    /// without blocking screenshots.
    fn blocks_for_switcher(&self) -> bool {
        self.guards() && !self.device.hides_switcher_alone()
    }

    /// `what` happened at `now` ([`clock::since_boot_ms`]): what to do.
    pub fn tell(&mut self, what: Do, now: u64) -> View {
        self.pass(now);
        let (mut wait, mut open, mut say) = (None, None, None);
        match what {
            Do::Look => {}
            Do::InSight { call } => {
                self.in_sight = true;
                (self.out_since, self.spare) = (None, 0);
                open = self.read_again();
                // Back from cancelling the check, it isn't raised again. A
                // while after (the home button cancels it too), it is.
                self.arrived |= self.cancelled.take().is_some_and(|at| self.now.saturating_sub(at) > BACK_MS);
                if self.locked && self.arrived && self.asking.is_none() && !call {
                    self.ask(For::Unlock);
                }
                self.arrived = false;
            }
            Do::OutOfSight => {
                if self.in_sight || self.out_since.is_none() {
                    self.out_since = Some(self.now);
                    self.spare = if self.asking.is_some() { CHECK_MS } else { 0 };
                }
                self.in_sight = false;
                // Behind our own question isn't having left.
                self.arrived |= self.asking.is_none();
            }
            Do::Call => {
                if self.locked {
                    self.asking = None;
                }
            }
            Do::Lock if self.guards() => {
                (self.locked, self.asking, self.arrived, self.trouble) = (true, None, false, false);
            }
            Do::SystemLocked if self.guards() => {
                (self.locked, self.asking, self.arrived, self.trouble) = (true, None, true, false);
            }
            Do::Lock | Do::SystemLocked => {}
            Do::Unlock => {
                open = self.read_again();
                if self.locked {
                    self.ask(For::Unlock);
                }
            }
            Do::Answer { id, answer } => {
                if let Some((_, what)) = self.asking.take_if(|(up, _)| *up == id) {
                    (open, say) = self.answered(what, answer);
                }
            }
            Do::Able { able } => {
                self.able = able;
                if self.locked && !self.guards() {
                    open = self.let_in();
                }
            }
            Do::Arrive => {
                if self.locked {
                    self.waited += 1;
                    // The newest is what's wanted, as an app's window has
                    // room for one.
                    self.waiting = Some(self.waited);
                    wait = self.waiting;
                }
            }
            Do::Set(c) => say = self.set(c),
        }
        // "At once" is now, not at the next look.
        self.pass(now);
        self.view(wait, open, say)
    }

    fn view(&self, wait: Option<u64>, open: Option<u64>, say: Option<String>) -> View {
        let s = self.settings;
        View {
            settings: s,
            locked: self.locked,
            screen: self.locked.then(|| words::screen(self.device, self.trouble, self.unread)),
            ask: self.asking.map(|(id, what)| Ask {
                id,
                reason: words::reason(
                    self.device.os,
                    match what {
                        For::Unlock => words::Why::Unlock,
                        For::Change(Change { on: Some(true), .. }) if !s.on => words::Why::TurnOn,
                        For::Change(Change { on: Some(false), .. }) => words::Why::TurnOff,
                        For::Change(_) => words::Why::Longer,
                    },
                ),
            }),
            locks_in: self.locks_at().map(|at| at.saturating_sub(self.now)),
            wait,
            open,
            say,
            hide_switcher: s.hide || self.guards(),
            block_shots: s.hide || self.blocks_for_switcher(),
        }
    }

    /// When it locks by itself, if it stays as it is.
    fn locks_at(&self) -> Option<u64> {
        let since = self.out_since.filter(|_| self.guards() && !self.locked)?;
        Some(since.saturating_add((u64::from(self.settings.after) * 1000).max(self.spare)))
    }

    /// Time passes.
    fn pass(&mut self, now: u64) {
        let back = now.saturating_add(SLACK_MS) < self.now;
        self.now = if back { now } else { now.max(self.now) };
        if (back && self.guards()) || self.locks_at().is_some_and(|at| at <= self.now) {
            // A check that's up stays: it's still the owner who answers it.
            self.locked = true;
            self.trouble = false;
        }
        if back {
            self.out_since = self.out_since.map(|_| now);
        }
    }

    /// The settings a start couldn't read count once they can be: an iPhone
    /// that hasn't been unlocked since it was switched on keeps them from an
    /// app it starts in the background. With App lock off, that opens it.
    /// Only where the answer is sure to be followed, not at any look: what
    /// opens is said once.
    fn read_again(&mut self) -> Option<u64> {
        if !self.unread {
            return None;
        }
        self.settings = Settings::read(self.file.as_deref()?, self.device.os)?;
        self.unread = false;
        if !self.locked || self.guards() {
            return None;
        }
        self.asking = None;
        self.let_in()
    }

    fn ask(&mut self, what: For) {
        self.asked += 1;
        self.asking = Some((self.asked, what));
        self.trouble = false;
    }

    /// In: what waited opens.
    fn let_in(&mut self) -> Option<u64> {
        self.locked = false;
        self.trouble = false;
        if !self.in_sight {
            // Still behind the system's question. Not back soon, it's
            // locked again, and coming then is coming anew.
            (self.out_since, self.spare, self.arrived) = (Some(self.now), BACK_MS, true);
        }
        self.waiting.take()
    }

    /// (what opens, what to say)
    fn answered(&mut self, what: For, answer: Answer) -> (Option<u64>, Option<String>) {
        match answer {
            Answer::No => {
                self.cancelled = (!self.in_sight).then_some(self.now);
                (None, None)
            }
            Answer::Later => {
                self.trouble = self.locked;
                (None, (!self.locked).then(|| words::later(self.device).into()))
            }
            Answer::Yes => {
                (self.able, self.told_open) = (Able::Yes, false);
                let say = match what {
                    For::Unlock => None,
                    For::Change(c) => self.apply(c),
                };
                // Whoever answered is the owner: that opens it, too.
                (self.locked.then(|| self.let_in()).flatten(), say)
            }
            Answer::NotSetUp => {
                self.able = Able::NotSetUp;
                let say = match what {
                    // Nothing could unlock it.
                    For::Change(c) if self.with(c).on && !self.settings.on => Some(words::set_up_first(self.device).into()),
                    For::Change(c) => self.apply(c),
                    For::Unlock => None,
                };
                if !self.locked {
                    return (None, say);
                }
                let told = std::mem::replace(&mut self.told_open, true);
                (self.let_in(), say.or_else(|| (!told && self.settings.on).then(|| words::no_lock_any_more(self.device).into())))
            }
        }
    }

    fn set(&mut self, c: Change) -> Option<String> {
        // Settings aren't reachable while locked.
        if self.locked {
            return None;
        }
        let (s, to) = (self.settings, self.with(c));
        // A longer wait weakens it, as turning it off does (Signal-iOS's
        // rule); a shorter one doesn't.
        if to.on != s.on || (s.on && to.after > s.after) {
            self.ask(For::Change(c));
            return None;
        }
        self.apply(c)
    }

    /// The settings, once `c` is made.
    fn with(&self, c: Change) -> Settings {
        let s = self.settings;
        Settings {
            on: c.on.unwrap_or(s.on) && self.able != Able::Never,
            after: c.after.unwrap_or(s.after).min(AFTER[AFTER.len() - 1]),
            hide: c.hide.unwrap_or(s.hide),
            incognito: c.incognito.unwrap_or(s.incognito),
        }
    }

    /// Saved first: a lock that's gone at the next start isn't one.
    fn apply(&mut self, c: Change) -> Option<String> {
        let to = self.with(c);
        if let Some(Err(e)) = self.file.as_deref().filter(|_| self.unread || to != self.settings).map(|f| to.write(f)) {
            return Some(words::not_saved(&e.to_string()));
        }
        (self.settings, self.unread) = (to, false);
        None
    }
}

#[cfg(test)]
mod tests;
