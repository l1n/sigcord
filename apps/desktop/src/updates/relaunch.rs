//! The relaunch after a swap on Linux and Windows (DESIGN.md, Linux and
//! Windows from the same group): what the Mac's detached shell does with
//! `open` (`bundle::watch_after_exit`), done by a copy of the old build
//! started as a helper, since Windows has no shell to leave behind and a
//! program started directly can't say "it wouldn't open" as `open` does.
//!
//! The helper is our own executable with [`ARG`] first, a job and the app's
//! own arguments. Once process `pid` (the app that swapped) has gone, or
//! after a minute, it starts the app in `app`; if that can't start at all,
//! the old app goes back ([`folder::put_back`]) and starts instead. Then,
//! watching (`dir`, the update cache), for up to `ticks` tenths of a second
//! until the swap's record goes after the new build's first minute: if the
//! new build started (its pid in `first-run.pid`) and that process has
//! gone without a clean quit (which removes the pid file), it's started
//! once more, and that start finds the last one crashed and puts the old
//! app back (`guard.rs`).

use super::{bundle, folder, guard};
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The helper's first argument (never one a person types).
pub const ARG: &str = "--sigcord-relaunch";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    /// The app that swapped, which must end first.
    pub pid: u32,
    /// The app's folder: what starts is the executable its manifest names.
    pub app: PathBuf,
    /// The update cache, to watch the new build's first minute; none: just
    /// start it.
    pub dir: Option<PathBuf>,
    pub ticks: u32,
    /// Where the app ran from.
    pub cwd: Option<PathBuf>,
}

impl Job {
    /// As one argument, for the helper.
    pub fn to_arg(&self) -> String {
        let p = |p: &Path| p.to_string_lossy().into_owned();
        json!({"pid": self.pid, "app": p(&self.app), "dir": self.dir.as_deref().map(p), "ticks": self.ticks, "cwd": self.cwd.as_deref().map(p)}).to_string()
    }

    pub fn from_arg(arg: &str) -> Option<Job> {
        let v: Value = serde_json::from_str(arg).ok()?;
        let path = |k: &str| v.get(k).and_then(Value::as_str).map(PathBuf::from);
        Some(Job { pid: u32::try_from(v.get("pid")?.as_u64()?).ok()?, app: path("app")?, dir: path("dir"), ticks: u32::try_from(v.get("ticks")?.as_u64()?).ok()?, cwd: path("cwd") })
    }
}

/// Start the helper (`helper`, an executable of the old build) for `job`,
/// detached: it outlives us. `args` are the app's own, passed on.
pub fn spawn(helper: &Path, job: &Job, args: &[OsString]) -> std::io::Result<Child> {
    let mut cmd = Command::new(helper);
    cmd.arg(ARG).arg(job.to_arg()).arg("--").args(args);
    if let Some(dir) = job.app.parent() {
        cmd.current_dir(dir);
    }
    detach(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

/// Its own process group (Unix), or no console and its own group (Windows):
/// nothing that ends the app's ends it.
fn detach(cmd: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    {
        // CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW.
        std::os::windows::process::CommandExt::creation_flags(cmd, 0x0000_0200 | 0x0800_0000);
    }
}

/// First thing in `main`: if this process is a helper, do the job and
/// end; otherwise return at once.
pub fn helper_main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(ARG)) {
        return;
    }
    let job = args.next().and_then(|j| Job::from_arg(&j.to_string_lossy()));
    let rest: Vec<OsString> = args.skip_while(|a| a != "--").skip(1).collect();
    let code = match job {
        Some(job) => run(&job, &rest, &mut |exe, args, cwd| start(exe, args, cwd)),
        None => 2,
    };
    std::process::exit(code);
}

/// The app's executable now in `app`, started with `args`.
fn start(exe: &Path, args: &[OsString], cwd: &Path) -> std::io::Result<Child> {
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(cwd);
    detach(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

/// The job; `launch` starts a program (tests give a stand-in). Returns the
/// helper's exit code.
pub fn run(job: &Job, args: &[OsString], launch: &mut dyn FnMut(&Path, &[OsString], &Path) -> std::io::Result<Child>) -> i32 {
    let t = Instant::now();
    while alive(job.pid) && t.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Where the app ran from, unless that was inside the copy moved aside.
    let cwd = job.cwd.clone().filter(|c| c.is_dir() && !c.starts_with(bundle::backup_of(&job.app)) && !c.starts_with(bundle::failed_of(&job.app))).unwrap_or_else(|| job.app.clone());
    let mut open = || -> std::io::Result<Child> {
        let info = folder::read_info(&job.app).map_err(std::io::Error::other)?;
        launch(&job.app.join(info.exe), args, &cwd)
    };
    let mut child = match open() {
        Ok(c) => c,
        Err(_) => {
            // It won't start at all: the old app back, and that instead.
            let Some(_) = &job.dir else { return 1 };
            if folder::put_back(&job.app).is_err() {
                return 1;
            }
            return open().map(|_| 0).unwrap_or(1);
        }
    };
    let Some(dir) = &job.dir else { return 0 };
    let (swap, pidf) = (dir.join(guard::SWAP), dir.join(guard::PID));
    for _ in 0..job.ticks {
        std::thread::sleep(Duration::from_millis(100));
        // Reaped, so a start of ours that ended reads as gone.
        let _ = child.try_wait();
        if !swap.exists() {
            return 0;
        }
        let Some(p) = std::fs::read_to_string(&pidf).ok().and_then(|s| s.trim().parse::<u32>().ok()) else { continue };
        if alive(p) || !pidf.exists() {
            continue;
        }
        // It died in its first minute: once more, and that start goes back.
        return match open() {
            Ok(mut c) => {
                let _ = c.try_wait();
                0
            }
            Err(_) => 1,
        };
    }
    0
}

/// Whether process `pid` is still running.
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let Ok(p) = i32::try_from(pid) else { return false };
    if p <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks that the process exists.
    let r = unsafe { kill(p, 0) };
    // EPERM (1 on Linux and macOS): it exists, someone else's.
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(1)
}

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 0x102;
    // SAFETY: a handle we open, wait on for no time, and close.
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        running
    }
}

/// A page has no processes, and nothing to relaunch.
#[cfg(target_arch = "wasm32")]
pub fn alive(_: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::folder::tests::{fake_folder, marker};
    use crate::updates::unzip::tests::tmp;
    use guild_core::updates::Platform;
    use std::sync::{Arc, Mutex};

    /// This test binary again, running only `test`: a stand-in program
    /// that works the same on every platform (Wine included).
    fn this_binary(test: &str) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--ignored", "--test-threads=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// A started app that ends at once.
    fn quick() -> Child {
        this_binary("updates::relaunch::tests::no_such_test")
    }

    /// A started app that runs until killed.
    fn long() -> Child {
        this_binary("updates::relaunch::tests::sleeper")
    }

    #[test]
    #[ignore = "a stand-in app for the tests here, not a test"]
    fn sleeper() {
        std::thread::sleep(Duration::from_secs(60));
    }

    /// A process id that has already ended: the app that quit.
    fn gone_pid() -> u32 {
        let mut c = quick();
        let pid = c.id();
        c.wait().unwrap();
        pid
    }

    fn kill(pid: u32) {
        let _ = if cfg!(windows) { Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output() } else { Command::new("kill").arg(pid.to_string()).output() };
    }

    /// The app after a swap: the new build (2) in place, the old (1) as its
    /// backup, and the swap's record in the cache.
    fn swapped(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let d = tmp(tag);
        let p = Platform::Linux;
        let app = fake_folder(&d, "sigcord", folder::ID, "0.1.0", "1", "old", p);
        let new = fake_folder(&d.join("staged"), "sigcord", folder::ID, "0.1.1", "2", "new", p);
        bundle::install_as(bundle::Swap::Entries, &new, &app, &mut |a, b| std::fs::rename(a, b)).unwrap();
        let cache = d.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join(guard::SWAP), "{}").unwrap();
        (d, app, cache)
    }

    fn job(app: &Path, dir: Option<&Path>, ticks: u32) -> Job {
        Job { pid: gone_pid(), app: app.to_path_buf(), dir: dir.map(Path::to_path_buf), ticks, cwd: None }
    }

    #[test]
    fn starts_the_new_build_once_we_have_gone() {
        let (d, app, cache) = swapped("relaunch-ok");
        // The app that swapped is still running for a moment.
        let mut old = long();
        let mut j = job(&app, Some(&cache), 100);
        j.pid = old.id();
        let started: Arc<Mutex<Vec<(PathBuf, Vec<OsString>, u32)>>> = Arc::default();
        let t = std::thread::spawn({
            let started = started.clone();
            move || {
                run(&j, &["--demo".into()], &mut |exe, args, _| {
                    let c = long();
                    started.lock().unwrap().push((exe.to_path_buf(), args.to_vec(), c.id()));
                    Ok(c)
                })
            }
        });
        std::thread::sleep(Duration::from_millis(500));
        assert!(started.lock().unwrap().is_empty(), "not while the app runs");
        old.kill().unwrap();
        old.wait().unwrap();
        crate::test_wait::until_blocking("the new build starts", || !started.lock().unwrap().is_empty());
        // Its minute: the record goes, and the helper with it.
        std::fs::remove_file(cache.join(guard::SWAP)).unwrap();
        assert_eq!(t.join().unwrap(), 0);
        let started = started.lock().unwrap().clone();
        assert_eq!(started.len(), 1, "once");
        assert_eq!((&started[0].0, &started[0].1), (&app.join("guild-desktop"), &vec![OsString::from("--demo")]), "the app's own arguments passed on");
        kill(started[0].2);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn if_the_new_build_wont_start_the_old_one_does() {
        let (d, app, cache) = swapped("relaunch-refused");
        let mut n = 0;
        let code = run(&job(&app, Some(&cache), 10), &[], &mut |_, _, _| {
            n += 1;
            if n == 1 {
                Err(std::io::Error::other("exec format error"))
            } else {
                Ok(quick())
            }
        });
        assert_eq!((code, n), (0, 2));
        assert_eq!(marker(&app), "old", "the old app is back in place");
        assert_eq!(marker(&bundle::failed_of(&app)), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_new_build_that_dies_in_its_first_minute_is_started_once_more() {
        let (d, app, cache) = swapped("relaunch-dies");
        let pidf = cache.join(guard::PID);
        let mut n = 0;
        let code = run(&job(&app, Some(&cache), 200), &[], &mut |_, _, _| {
            n += 1;
            // Its start counts itself, then it dies without a clean quit.
            let c = quick();
            std::fs::write(&pidf, c.id().to_string()).unwrap();
            Ok(c)
        });
        assert_eq!((code, n), (0, 2), "started again after the crash");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_healthy_or_cleanly_quit_new_build_is_left_alone() {
        // Quit cleanly: the pid file goes before the process does.
        let (d, app, cache) = swapped("relaunch-clean");
        let pidf = cache.join(guard::PID);
        let mut n = 0;
        let code = run(&job(&app, Some(&cache), 20), &[], &mut |_, _, _| {
            n += 1;
            let c = quick();
            std::fs::write(&pidf, c.id().to_string()).unwrap();
            std::fs::remove_file(&pidf).unwrap();
            Ok(c)
        });
        assert_eq!((code, n), (0, 1));
        // Healthy: still running when the helper stops watching.
        let mut running = None;
        let code = run(&job(&app, Some(&cache), 20), &[], &mut |_, _, _| {
            let c = long();
            std::fs::write(&pidf, c.id().to_string()).unwrap();
            running = Some(c.id());
            Ok(c)
        });
        assert_eq!(code, 0);
        let pid = running.unwrap();
        assert!(alive(pid), "never started twice, never stopped");
        kill(pid);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn without_a_cache_it_only_starts() {
        let (d, app, _) = swapped("relaunch-plain");
        let mut n = 0;
        let code = run(&job(&app, None, 100), &[], &mut |_, _, _| {
            n += 1;
            Ok(quick())
        });
        assert_eq!((code, n), (0, 1));
        // Not starting is just that: nothing put back.
        assert_eq!(run(&job(&app, None, 100), &[], &mut |_, _, _| Err(std::io::Error::other("no"))), 1);
        assert_eq!(marker(&app), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_job_survives_its_trip() {
        let j = Job { pid: 42, app: PathBuf::from("/opt/sig cord"), dir: Some(PathBuf::from("/c")), ticks: 900, cwd: Some(PathBuf::from("/home/x")) };
        assert_eq!(Job::from_arg(&j.to_arg()), Some(j.clone()));
        assert_eq!(Job::from_arg(&Job { dir: None, cwd: None, ..j }.to_arg()).map(|j| (j.dir, j.cwd)), Some((None, None)));
        assert_eq!(Job::from_arg("nope"), None);
        assert!(alive(std::process::id()));
        assert!(!alive(gone_pid()));
    }
}
