//! After a swap (DESIGN.md, "Mac updates through the same group"): the
//! new build's first minute, the one notice that it updated, the window
//! put back after a restart, and the way back to the old build if the new
//! one can't get through that minute. The same on Linux and Windows, with
//! the app's folder for sigcord.app.
//!
//! A swap leaves `swap.json` in the update cache (what was swapped for
//! what, how, and where the window was) and the old app beside the new as
//! `sigcord.app.backup`. Each start of the new build counts itself there
//! and leaves its pid in `first-run.pid`; a clean quit takes the count
//! back, and a minute's run ends it all: the record and the backup go. So
//! a start that finds an earlier one never got that far, and never quit,
//! knows that one crashed: it moves itself aside as `sigcord.app.failed`,
//! puts the backup back, and opens that in its place. The old build then
//! says so on its card, and never installs that build by itself again.

use super::{auto, bundle, cache_dir, Build, Installed, Ready};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The swap's record, in the update cache.
pub const SWAP: &str = "swap.json";
/// The pid of the new build's start, while in its first minute.
pub const PID: &str = "first-run.pid";

/// A new build that has run this long works: its backup can go.
pub const HEALTHY_AFTER: Duration = Duration::from_secs(60);

/// How the swap came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// As the app quit: the next launch is the new build.
    Quit,
    /// Restart to update, clicked.
    Restart,
    /// Restarted by itself, nobody using it.
    Auto,
}

impl How {
    fn key(self) -> &'static str {
        match self {
            How::Quit => "quit",
            How::Restart => "restart",
            How::Auto => "auto",
        }
    }
    fn from_key(k: &str) -> Option<How> {
        [How::Quit, How::Restart, How::Auto].into_iter().find(|h| h.key() == k)
    }
}

/// How the window was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// In front, key.
    #[default]
    Front,
    /// Open, behind another app.
    Back,
    /// Hidden (closed, or ⌘H): the app ran on without it.
    Hidden,
}

impl Shown {
    fn key(self) -> &'static str {
        match self {
            Shown::Front => "front",
            Shown::Back => "back",
            Shown::Hidden => "hidden",
        }
    }
    fn from_key(k: &str) -> Shown {
        match k {
            "back" => Shown::Back,
            "hidden" => Shown::Hidden,
            _ => Shown::Front,
        }
    }
}

/// The window's frame: windowed, zoomed or full screen, and its bounds
/// (for the last two, the size it goes back to).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub state: FrameState,
    /// x, y, width, height, in points.
    pub bounds: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameState {
    Windowed,
    Maximized,
    Fullscreen,
}

/// What a restart puts back: the window, and the chat that was open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resume {
    pub shown: Shown,
    pub frame: Option<Frame>,
    pub server: Option<String>,
    pub group: Option<String>,
    pub thread: Option<String>,
}

impl Resume {
    fn to_json(&self) -> Value {
        let frame = self.frame.map(|f| {
            let state = match f.state {
                FrameState::Windowed => "windowed",
                FrameState::Maximized => "maximized",
                FrameState::Fullscreen => "fullscreen",
            };
            json!({ "state": state, "bounds": f.bounds })
        });
        json!({ "shown": self.shown.key(), "frame": frame, "server": self.server, "group": self.group, "thread": self.thread })
    }

    fn from_json(v: &Value) -> Option<Resume> {
        let v = v.as_object()?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        let frame = v.get("frame").and_then(|f| {
            let state = match f.get("state")?.as_str()? {
                "windowed" => FrameState::Windowed,
                "maximized" => FrameState::Maximized,
                "fullscreen" => FrameState::Fullscreen,
                _ => return None,
            };
            let b: Vec<f32> = f.get("bounds")?.as_array()?.iter().filter_map(|n| n.as_f64().map(|n| n as f32)).collect();
            let bounds: [f32; 4] = b.try_into().ok()?;
            (bounds[2] >= 200. && bounds[3] >= 200. && bounds.iter().all(|n| n.is_finite())).then_some(Frame { state, bounds })
        });
        Some(Resume { shown: Shown::from_key(&s("shown").unwrap_or_default()), frame, server: s("server"), group: s("group"), thread: s("thread") })
    }
}

/// A swap, as recorded for the builds on either side of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    /// Where the new app is (and the old one waits beside it).
    pub bundle: PathBuf,
    pub from: Build,
    pub to: Build,
    /// The new build's version name, for "sigcord updated to …".
    pub name: String,
    pub how: How,
    /// For a restart: what to put back.
    pub resume: Option<Resume>,
    /// Starts of the new build that haven't yet run a minute or quit
    /// cleanly.
    pub starts: u32,
    /// "sigcord updated to …" was shown.
    pub announced: bool,
    /// The new build couldn't start, and put the old one back.
    pub rolled_back: bool,
}

impl Swap {
    fn to_json(&self) -> Value {
        json!({
            "bundle": self.bundle.to_string_lossy(),
            "from": self.from.to_string(),
            "to": self.to.to_string(),
            "name": self.name,
            "how": self.how.key(),
            "resume": self.resume.as_ref().map(Resume::to_json),
            "starts": self.starts,
            "announced": self.announced,
            "rolled_back": self.rolled_back,
        })
    }

    fn from_json(v: &Value) -> Option<Swap> {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str());
        let b = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        Some(Swap {
            bundle: PathBuf::from(s("bundle")?),
            from: Build::parse(s("from")?)?,
            to: Build::parse(s("to")?)?,
            name: s("name")?.to_string(),
            how: How::from_key(s("how")?)?,
            resume: v.get("resume").and_then(Resume::from_json),
            starts: v.get("starts").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            announced: b("announced"),
            rolled_back: b("rolled_back"),
        })
    }
}

pub fn read(dir: &Path) -> Option<Swap> {
    let text = std::fs::read(dir.join(SWAP)).ok()?;
    let r = serde_json::from_slice::<Value>(&text).ok().and_then(|v| Swap::from_json(&v));
    if r.is_none() {
        tracing::warn!("updates: {} can't be read; ignoring it", dir.join(SWAP).display());
    }
    r
}

/// Written whole, then renamed into place: never half there.
fn save(dir: &Path, s: &Swap) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{SWAP}.part"));
    std::fs::write(&part, s.to_json().to_string())?;
    std::fs::rename(&part, dir.join(SWAP))
}

fn clear(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(SWAP));
    let _ = std::fs::remove_file(dir.join(PID));
}

fn write_pid(dir: &Path, pid: u32) {
    let _ = std::fs::write(dir.join(PID), pid.to_string());
}

fn pid_is(dir: &Path, pid: u32) -> bool {
    std::fs::read_to_string(dir.join(PID)).is_ok_and(|s| s.trim() == pid.to_string())
}

/// Held while a swap happens and while the old copy is cleared, so the
/// minute's clean-up never takes a backup a swap has just made.
static SWAPPING: Mutex<()> = Mutex::new(());

/// Swap `r` in for the app at `bundle` (build `from`), and record it.
/// On failure, nothing changed and nothing is recorded.
pub fn swap(r: &Ready, bundle: &Path, dir: &Path, from: Build, how: How, resume: Option<Resume>) -> Result<(), bundle::InstallError> {
    let _held = SWAPPING.lock().unwrap_or_else(|e| e.into_inner());
    bundle::install(&r.staged, bundle)?;
    let s = Swap { bundle: bundle.to_path_buf(), from, to: r.build, name: r.name.clone(), how, resume, starts: 0, announced: false, rolled_back: false };
    // The new build's first start hasn't happened: no pid of ours stands
    // for it.
    let _ = std::fs::remove_file(dir.join(PID));
    if let Err(e) = save(dir, &s) {
        // It's in; only the rollback and the notice are lost.
        tracing::warn!("updates: couldn't record the swap: {e}");
    }
    Ok(())
}

/// What a start found.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing to do with an update.
    Normal,
    /// The first start of a new build: say so once, put the window back.
    Updated { name: String, build: Build, how: How, resume: Option<Resume> },
    /// A later start of a new build, still in its first minute.
    Again,
    /// We're the old build again: the new one (`name`, `build`) didn't
    /// start, and was put back.
    WentBack { name: String, build: Build, resume: Option<Resume> },
    /// We're the new build, and an earlier start of ours crashed: the old
    /// app is back in place, to open in ours. Quit at once.
    RolledBack,
}

/// At start, before anything that could crash: read the swap's record
/// and act on it. `pid` is ours.
pub fn at_start(me: &Installed, dir: &Path, pid: u32) -> Outcome {
    let Some(mut s) = read(dir) else {
        return Outcome::Normal;
    };
    let ours = me.info.build;
    if s.bundle != me.bundle {
        // Some other copy's.
        clear(dir);
        return Outcome::Normal;
    }
    if ours == s.from {
        // The old build again: put back by the new one's start, by the
        // relaunch, or by hand. It never installs that one by itself again.
        clear(dir);
        auto::mark_tried(dir, s.to);
        return Outcome::WentBack { name: s.name, build: s.to, resume: s.resume };
    }
    if ours != s.to || s.rolled_back {
        // Installed some other way since.
        clear(dir);
        return Outcome::Normal;
    }
    if s.starts >= 1 {
        // The last start of this build neither ran a minute nor quit.
        match bundle::put_back(&s.bundle) {
            Ok(()) => {
                tracing::warn!("updates: sigcord {} ({}) didn't get through its first start, so the old app is back", s.name, s.to);
                s.rolled_back = true;
                let _ = save(dir, &s);
                let _ = std::fs::remove_file(dir.join(PID));
                auto::mark_tried(dir, s.to);
                return Outcome::RolledBack;
            }
            Err(e) => tracing::warn!("updates: an earlier start of this build crashed, and the old app can't come back: {e}"),
        }
    }
    let first = !s.announced;
    s.starts += 1;
    s.announced = true;
    if let Err(e) = save(dir, &s) {
        tracing::warn!("updates: couldn't count this start: {e}");
    }
    write_pid(dir, pid);
    if first {
        Outcome::Updated { name: s.name, build: s.to, how: s.how, resume: s.resume }
    } else {
        Outcome::Again
    }
}

/// A clean quit: this start doesn't count as a crash.
pub fn quit_cleanly(dir: &Path, build: Build, pid: u32) {
    if let Some(mut s) = read(dir) {
        if s.to == build && !s.rolled_back && s.starts > 0 {
            s.starts = 0;
            let _ = save(dir, &s);
        }
    }
    if pid_is(dir, pid) {
        let _ = std::fs::remove_file(dir.join(PID));
    }
}

/// The app (`build`, at `bundle`) has run a minute: a new build works, so
/// its record and the old copy can go; the old build back after a failed
/// one clears the failed copy. Not while a swap of ours is under way.
pub fn ran_a_minute(bundle: &Path, dir: &Path, build: Build) {
    let _held = SWAPPING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = read(dir) {
        if s.to != build {
            // We've swapped since: its backup is us.
            return;
        }
        clear(dir);
        tracing::info!("updates: sigcord {} ({}) has run a minute; the old copy goes", s.name, s.to);
    }
    bundle::after_start(bundle);
}

// ------------------------------------------------------------ this run

struct Run {
    build: Build,
    dir: PathBuf,
    outcome: Outcome,
}

static RUN: OnceLock<Run> = OnceLock::new();

/// Once this copy holds its account (one copy at a time), before the store
/// opens: act on a swap's record. A crashed first start means the old app
/// goes back and opens instead of us, so this may not return. Only when
/// running from sigcord.app.
#[cfg_attr(not(any(feature = "presage", feature = "screenshot")), allow(dead_code))]
pub fn start() {
    let Some(me) = Installed::running() else { return };
    let dir = cache_dir();
    let outcome = at_start(&me, &dir, std::process::id());
    match &outcome {
        Outcome::RolledBack => {
            // The old app, once we've gone, as the window was.
            let flags = read(&dir).and_then(|s| s.resume.map(|r| open_flags(How::Auto, r.shown))).unwrap_or_else(|| vec!["-n"]);
            if let Err(e) = bundle::relaunch_after_exit(&me.bundle, &flags) {
                tracing::warn!("updates: couldn't reopen the old app: {e}");
            }
            std::process::exit(0);
        }
        Outcome::Updated { name, build, how, .. } => tracing::info!("updates: this is sigcord {name} ({build}), just installed ({})", how.key()),
        Outcome::WentBack { name, build, .. } => tracing::warn!("updates: sigcord {name} ({build}) didn't start, so this is {} again", me.info.build),
        Outcome::Again | Outcome::Normal => {}
    }
    let (bundle, build) = (me.bundle.clone(), me.info.build);
    let d = dir.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HEALTHY_AFTER);
        ran_a_minute(&bundle, &d, build);
    });
    let _ = RUN.set(Run { build, dir, outcome });
}

/// What this start found (Normal unless [`start`] ran).
pub fn outcome() -> Outcome {
    RUN.get().map(|r| r.outcome.clone()).unwrap_or(Outcome::Normal)
}

/// The old build, while this one is in its first minute after an update
/// and would be put back should it crash (at_rest waits for that).
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
pub fn would_go_back() -> Option<String> {
    RUN.get().and_then(|r| goes_back_to(&r.outcome, &r.dir))
}

pub(super) fn goes_back_to(found: &Outcome, dir: &Path) -> Option<String> {
    matches!(found, Outcome::Updated { .. } | Outcome::Again).then(|| read(dir))?.map(|s| s.from.to_string())
}

/// What to put back, after a restart (not after a quit: the next launch
/// is the person's own).
pub fn resume() -> Option<Resume> {
    match RUN.get().map(|r| &r.outcome) {
        Some(Outcome::Updated { how: How::Restart | How::Auto, resume, .. } | Outcome::WentBack { resume, .. }) => resume.clone(),
        _ => None,
    }
}

/// The app is quitting cleanly.
pub fn on_quit() {
    if let Some(r) = RUN.get() {
        quit_cleanly(&r.dir, r.build, std::process::id());
    }
}

/// `open`'s flags for a relaunch: a new instance (ours has quit, but Launch
/// Services may not know yet); not brought forward if the window wasn't in
/// front for a restart nobody asked for; hidden if it was.
pub fn open_flags(how: How, shown: Shown) -> Vec<&'static str> {
    let mut f = vec!["-n"];
    if how == How::Auto && shown != Shown::Front {
        f.push("-g");
    }
    if shown == Shown::Hidden {
        f.push("-j");
    }
    f
}
