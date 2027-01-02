//! The demo's time in a screenshot run: it stands while anything is being
//! worked out and, as soon as nothing is, runs ahead to what comes next.
//!
//! The shots wait as a person would, "600 ms, then look", and so does what
//! they look at: a toast comes after one pause and goes after another, an
//! upload takes a while, a search waits for the typing to end. Waited for
//! on the computer's clock that was a third of a run, and on a busy
//! computer still too short now and then. So while a run holds the clock
//! ([`hold`]), no wait of ours takes real time:
//!
//! - Rust's clocks (`Instant`, `SystemTime`), GPUI's timers and a thread's
//!   sleep all go by [`NOW`]. They
//!   reach the system by three functions, `clock_gettime`,
//!   `dispatch_after_f` and `nanosleep` (and `dispatch_async_f`, to see
//!   what was handed to a queue and isn't done). Defined here, they're what the
//!   linker gives every Rust crate of this program, tokio and std too; the
//!   system's own libraries keep theirs.
//! - A thread of its own ([`run`]) moves it on by [`STEP`] at most, each
//!   time no thread of this program is computing: reading a file, decoding
//!   a picture, drawing, answering a request. So a wait ends with all of
//!   that done, however long it took, and whatever was due before its end
//!   done as well.
//!
//! A picture is then the same from run to run, moving ones too. What the
//! system plays or measures itself (video, sound, a frame's cost) needs
//! real time: [`real`].
//!
//! On a Mac only so far; elsewhere the waits are real (`shots.rs`, `clock`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_long, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

/// How far the time goes at once. tokio doesn't say when its next timer is
/// due, so one can be this late.
const STEP: u64 = 10_000_000;

/// Looks in a row that must find nothing going on before the time moves: a
/// look can fall between one thread handing its work on and the next one
/// waking.
const LOOKS: u32 = 3;

/// And as many, further apart, when there was work in this moment: it can
/// wait for a disk or another program in between.
const LOOKS_AFTER_WORK: u32 = 10;

/// How long the work of one moment may take. Then the run goes on without
/// what's still at it, and the log says what that is.
const LIMIT: Duration = Duration::from_secs(30);

/// How long a thread may be stuck in the system and still count as reading
/// a file. One of the system's own can wait there for good.
const STUCK: Duration = Duration::from_millis(500);

/// Nanoseconds that passed since the run began to hold the clock.
static NOW: AtomicU64 = AtomicU64::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
/// When it last moved, by the computer's clock.
static MOVED_AT: AtomicU64 = AtomicU64::new(0);
/// How many things need real time now ([`Real`]).
static REAL: Mutex<u32> = Mutex::new(0);

/// What's due later, soonest first. GPUI's timers and sleeping threads.
static LATER: Mutex<Vec<Later>> = Mutex::new(Vec::new());
static MOVED: Condvar = Condvar::new();

struct Later {
    at: u64,
    then: Then,
}

enum Then {
    /// A function and its argument, for one of the system's queues.
    Queue { queue: usize, context: usize, work: Work },
    /// A thread sleeps until then.
    Sleep,
}

type Work = extern "C" fn(*mut c_void);

#[repr(C)]
pub struct Timespec {
    secs: i64,
    nanos: c_long,
}

/// The clocks that say what time it is: REALTIME (`SystemTime`),
/// MONOTONIC_RAW, _APPROX, MONOTONIC, UPTIME_RAW (`Instant`) and its
/// _APPROX. The others measure the CPU.
const CLOCKS: [c_int; 6] = [0, 4, 5, 6, 8, 9];

extern "C" {
    static mach_task_self_: u32;
    fn clock_gettime_nsec_np(clock: c_int) -> u64;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn mach_timebase_info(info: *mut [u32; 2]) -> c_int;
    fn task_threads(task: u32, list: *mut *mut u32, count: *mut u32) -> c_int;
    fn thread_info(thread: u32, flavor: u32, out: *mut i32, count: *mut u32) -> c_int;
    fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    fn vm_deallocate(task: u32, at: usize, size: usize) -> c_int;
    fn pthread_from_mach_thread_np(thread: u32) -> *mut c_void;
    fn pthread_getname_np(thread: *mut c_void, name: *mut c_char, len: usize) -> c_int;
    fn pthread_mach_thread_np(thread: *mut c_void) -> u32;
    fn pthread_self() -> *mut c_void;
    fn proc_listchildpids(parent: c_int, list: *mut c_void, size: c_int) -> c_int;
    fn getpid() -> c_int;
}

/// The system's own function of this name, past ours.
fn systems(name: &CStr) -> *mut c_void {
    const NEXT: *mut c_void = -1isize as *mut c_void;
    // SAFETY: a name that ends, looked for in the libraries after us.
    let f = unsafe { dlsym(NEXT, name.as_ptr()) };
    assert!(!f.is_null(), "no {name:?} in the system");
    f
}

/// What one of [`CLOCKS`] said when the run began to hold them.
fn began(clock: c_int) -> Option<u64> {
    static BEGAN: OnceLock<[u64; CLOCKS.len()]> = OnceLock::new();
    let all = BEGAN.get_or_init(|| CLOCKS.map(|c| unsafe { clock_gettime_nsec_np(c) }));
    CLOCKS.iter().position(|c| *c == clock).map(|i| all[i])
}

/// What `SystemTime` says: [`NOW`], and ahead of it by what the work of
/// this moment took so far. Two messages written in one moment are still
/// one after the other, as their order goes by it; and since NOW catches
/// up, a slow computer's is no later in the end.
fn wall(began: u64) -> u64 {
    /// What it said last, and when by the computer's clock.
    static SAID: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let at = real_now();
    let worked = at.saturating_sub(said.1.max(MOVED_AT.load(SeqCst)));
    *said = ((said.0 + worked).max(began + NOW.load(SeqCst)), at);
    said.0
}

/// # Safety
/// As the system's: `out` is a timespec to write.
#[no_mangle]
pub unsafe extern "C" fn clock_gettime(clock: c_int, out: *mut Timespec) -> c_int {
    let nanos = match began(clock) {
        Some(b) if HELD.load(SeqCst) => if clock == 0 { wall(b) } else { b + NOW.load(SeqCst) },
        _ => clock_gettime_nsec_np(clock),
    };
    out.write(Timespec { secs: (nanos / 1_000_000_000) as i64, nanos: (nanos % 1_000_000_000) as c_long });
    0
}

/// # Safety
/// As the system's: `asked` is a timespec, `left` one or null.
#[no_mangle]
pub unsafe extern "C" fn nanosleep(asked: *const Timespec, left: *mut Timespec) -> c_int {
    if !HELD.load(SeqCst) {
        return real_nanosleep(asked, left);
    }
    let at = NOW.load(SeqCst) + (*asked).secs.max(0) as u64 * 1_000_000_000 + (*asked).nanos.max(0) as u64;
    let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
    put(&mut later, Later { at, then: Then::Sleep });
    // Work that sleeps waits for the time, and not the other way round.
    let in_work = usize::from(IN_WORK.get() > 0);
    HANDED.fetch_sub(in_work, SeqCst);
    while NOW.load(SeqCst) < at {
        later = MOVED.wait(later).unwrap_or_else(|e| e.into_inner());
    }
    HANDED.fetch_add(in_work, SeqCst);
    0
}

unsafe fn real_nanosleep(asked: *const Timespec, left: *mut Timespec) -> c_int {
    static REALLY: OnceLock<usize> = OnceLock::new();
    let f = *REALLY.get_or_init(|| systems(c"nanosleep") as usize);
    std::mem::transmute::<usize, unsafe extern "C" fn(*const Timespec, *mut Timespec) -> c_int>(f)(asked, left)
}

/// # Safety
/// As the system's: `work` takes `context` on `queue`, which lives on.
#[no_mangle]
pub unsafe extern "C" fn dispatch_after_f(when: u64, queue: *mut c_void, context: *mut c_void, work: Work) {
    if !HELD.load(SeqCst) {
        static REALLY: OnceLock<usize> = OnceLock::new();
        let f = *REALLY.get_or_init(|| systems(c"dispatch_after_f") as usize);
        return std::mem::transmute::<usize, unsafe extern "C" fn(u64, *mut c_void, *mut c_void, Work)>(f)(when, queue, context, work);
    }
    // `when` is the system's own count of ticks from now on.
    static TICK: OnceLock<[u32; 2]> = OnceLock::new();
    let [n, d] = *TICK.get_or_init(|| {
        let mut t = [1, 1];
        mach_timebase_info(&mut t);
        t
    });
    let wait = when.saturating_sub(dispatch_time(0, 0)) * u64::from(n) / u64::from(d);
    // To the nearest tenth of a millisecond: what asking took isn't in it.
    let wait = (wait + 50_000) / 100_000 * 100_000;
    let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
    put(&mut later, Later { at: NOW.load(SeqCst) + wait, then: Then::Queue { queue: queue as usize, context: context as usize, work } });
}

/// Work given to the system's queues and not done. Before it begins there
/// may be no thread for it, and inside it one can wait for what computes
/// elsewhere: the graphics card, the system's font server.
static HANDED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// How deep this thread is in such work.
    static IN_WORK: Cell<u32> = const { Cell::new(0) };
}

/// # Safety
/// As the system's: `work` takes `context` on `queue`.
#[no_mangle]
pub unsafe extern "C" fn dispatch_async_f(queue: *mut c_void, context: *mut c_void, work: Work) {
    static REALLY: OnceLock<usize> = OnceLock::new();
    let f = *REALLY.get_or_init(|| systems(c"dispatch_async_f") as usize);
    let really = std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *mut c_void, Work)>(f);
    if !held() {
        return really(queue, context, work);
    }
    extern "C" fn begin(both: *mut c_void) {
        // SAFETY: the box made below, which only this takes.
        let (context, work) = *unsafe { Box::from_raw(both.cast::<(*mut c_void, Work)>()) };
        IN_WORK.set(IN_WORK.get() + 1);
        work(context);
        IN_WORK.set(IN_WORK.get() - 1);
        HANDED.fetch_sub(1, SeqCst);
    }
    HANDED.fetch_add(1, SeqCst);
    really(queue, Box::into_raw(Box::new((context, work))).cast(), begin);
}

fn put(later: &mut Vec<Later>, new: Later) {
    let i = later.partition_point(|l| l.at <= new.at);
    later.insert(i, new);
}

/// Hold the clock for the rest of this run, but for the GIFs' and what
/// measures (and with SIGNAL_GUILDS_SHOTS_CLOCK=real). Before the tokio
/// runtime is made: its timers count whole milliseconds from then, and so
/// do ours.
pub fn hold() {
    let set = |name: &str| std::env::var_os(name).is_some();
    if ["SIGNAL_GUILDS_REEL", "SIGNAL_GUILDS_CHAT_LOAD", "SIGNAL_GUILDS_LIST_LOAD", "SIGNAL_GUILDS_PICTURE_LOAD"].into_iter().any(set) || std::env::var("SIGNAL_GUILDS_SHOTS_CLOCK").as_deref() == Ok("real") {
        return;
    }
    began(0);
    HELD.store(true, SeqCst);
}

/// Whether waits take no time in this run. Then nothing measures anything.
pub fn held() -> bool {
    HELD.load(SeqCst)
}

/// Move it on from here, once there's a runtime.
pub fn start(rt: tokio::runtime::Handle) {
    if !held() {
        return;
    }
    let started = std::thread::Builder::new().name("shots clock".into()).spawn(move || run(rt));
    if let Err(e) = started {
        HELD.store(false, SeqCst);
        tracing::error!("the shots' clock: {e}; waits take real time");
    }
}

/// Time runs as the computer's does while this is kept.
pub struct Real(());

/// Real time from now on, for what the system plays or what's measured.
pub fn real() -> Real {
    *REAL.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    Real(())
}

impl Drop for Real {
    fn drop(&mut self) {
        let mut real = REAL.lock().unwrap_or_else(|e| e.into_inner());
        *real -= 1;
        if *real == 0 {
            whole_minute();
        }
    }
}

/// On to the next whole minute, after what takes now this long and now
/// that: everything that moves is then as far in every run.
pub fn whole_minute() {
    const MINUTE: u64 = 60_000_000_000;
    if held() {
        move_on(MINUTE - NOW.load(SeqCst) % MINUTE);
    }
}

/// Between two parts: what the one before left for a moment (a toast, a
/// note) has gone, and what moves is as far along as in another run.
pub fn between_parts() {
    const STEP: u64 = 20_000_000_000;
    /// Longer than a toast stays (app/notify.rs).
    const AT_LEAST: u64 = 10_000_000_000;
    if held() {
        let now = NOW.load(SeqCst);
        move_on((now + AT_LEAST).next_multiple_of(STEP) - now);
    }
}

/// How far `SystemTime` is from when the run began.
pub fn skipped() -> Duration {
    Duration::from_nanos(if held() { NOW.load(SeqCst) } else { 0 })
}

fn really_sleep(nanos: c_long) {
    unsafe { real_nanosleep(&Timespec { secs: 0, nanos }, std::ptr::null_mut()) };
}

fn real_now() -> u64 {
    unsafe { clock_gettime_nsec_np(8) }
}

fn run(rt: tokio::runtime::Handle) {
    let mut at_work = AtWork::default();
    let mut calm = 0;
    let mut since = real_now();
    // While it runs as the computer's does: that one, when last looked at.
    let mut beside = None;
    // What the time waits for, and for how many looks.
    let mut waited: HashMap<String, u32> = HashMap::new();
    loop {
        let at = real_now();
        if *REAL.lock().unwrap_or_else(|e| e.into_inner()) > 0 {
            move_on(at - beside.unwrap_or(at));
            (since, calm, beside) = (at, 0, Some(at));
            waited.clear();
            really_sleep(500_000);
            continue;
        }
        beside = None;
        let mut busy = at_work.look(at);
        let looks = if waited.is_empty() { LOOKS } else { LOOKS_AFTER_WORK };
        if busy.is_empty() && calm + 1 == looks {
            busy = children();
        }
        calm = if busy.is_empty() { calm + 1 } else { 0 };
        for b in &busy {
            *waited.entry(b.name.clone()).or_default() += 1;
        }
        if at - since > LIMIT.as_nanos() as u64 {
            tracing::error!("the shots' clock stood for {} s and goes on without what's still at work: {}", LIMIT.as_secs(), busy.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", "));
            at_work.without.extend(busy.iter().map(|b| b.id));
            since = at;
        }
        if calm < looks {
            really_sleep(if waited.is_empty() { 20_000 } else { 100_000 });
            continue;
        }
        if at - since > 1_000_000_000 {
            tracing::info!("the shots' clock stood for {} ms: {waited:?}", (at - since) / 1_000_000);
        }
        waited.clear();
        let now = NOW.load(SeqCst);
        // To the next whole step, or what's due before it.
        let next = LATER.lock().unwrap_or_else(|e| e.into_inner()).first().map_or(u64::MAX, |l| l.at);
        let to = ((now / STEP + 1) * STEP).min(next.max(now));
        move_on(to - now);
        wake_tokio(&rt);
        (calm, since) = (0, real_now());
    }
}

/// `by` nanoseconds later: what's due by then starts.
fn move_on(by: u64) {
    let now = NOW.fetch_add(by, SeqCst) + by;
    MOVED_AT.store(real_now(), SeqCst);
    let due: Vec<Later> = {
        let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
        let n = later.partition_point(|l| l.at <= now);
        later.drain(..n).collect()
    };
    if due.iter().any(|l| matches!(l.then, Then::Sleep)) {
        MOVED.notify_all();
    }
    for l in due {
        if let Then::Queue { queue, context, work } = l.then {
            // SAFETY: what dispatch_after_f was given, once.
            unsafe { dispatch_async_f(queue as *mut c_void, context as *mut c_void, work) };
        }
    }
}

/// tokio's timers wait in the system for as long as was left when they last
/// looked. A new one that's due already has them look again, and ends once
/// all that were due have. Due a millisecond ago, all but a nanosecond:
/// tokio rounds up to a whole one.
fn wake_tokio(rt: &tokio::runtime::Handle) {
    let (done, ended) = std::sync::mpsc::channel();
    let at = tokio::time::Instant::now() - Duration::from_nanos(999_999);
    rt.spawn(async move {
        tokio::time::sleep_until(at).await;
        let _ = done.send(());
    });
    let _ = ended.recv();
}

/// Something that isn't done: one of this program's threads, or a program
/// it started.
struct Busy {
    id: usize,
    name: String,
}

#[derive(Default)]
struct AtWork {
    /// Threads seen stuck in the system, since when.
    stuck: HashMap<usize, u64>,
    /// What had [`LIMIT`] and isn't waited for any more, until it rests.
    without: HashSet<usize>,
}

impl AtWork {
    /// This program's other threads that are computing now or would if a
    /// core were free, or that read a file.
    fn look(&mut self, at: u64) -> Vec<Busy> {
        /// thread_info's THREAD_BASIC_INFO: ten numbers, the seventh the state.
        const BASIC: u32 = 3;
        const RUNNING: i32 = 1;
        const UNINTERRUPTIBLE: i32 = 4;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        let (mut busy, mut stuck) = (vec![], HashMap::new());
        // SAFETY: the kernel gives a list of `count` ports that is ours to
        // free, each with a right of its own; the buffers are as long as said.
        unsafe {
            let (task, me) = (mach_task_self_, pthread_mach_thread_np(pthread_self()));
            if task_threads(task, &mut list, &mut count) != 0 {
                return vec![Busy { id: 0, name: "(its threads can't be listed)".into() }];
            }
            for i in 0..count as usize {
                let t = *list.add(i);
                let (mut info, mut n) = ([0i32; 10], 10u32);
                let state = if t != me && thread_info(t, BASIC, info.as_mut_ptr(), &mut n) == 0 { info[6] } else { 0 };
                let id = if matches!(state, RUNNING | UNINTERRUPTIBLE) { pthread_from_mach_thread_np(t) as usize } else { 0 };
                let mut counts = state == RUNNING;
                if state == UNINTERRUPTIBLE {
                    let first = *self.stuck.get(&id).unwrap_or(&at);
                    stuck.insert(id, first);
                    counts = at - first < STUCK.as_nanos() as u64;
                }
                if counts {
                    let mut name = [0 as c_char; 64];
                    let named = id != 0 && pthread_getname_np(id as *mut c_void, name.as_mut_ptr(), name.len()) == 0 && name[0] != 0;
                    busy.push(Busy { id, name: if named { CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned() } else { "a thread".into() } });
                }
                mach_port_deallocate(task, t);
            }
            vm_deallocate(task, list as usize, count as usize * size_of::<u32>());
        }
        if HANDED.load(SeqCst) > 0 {
            busy.push(Busy { id: 1, name: "work on a queue".into() });
        }
        self.stuck = stuck;
        self.without.retain(|w| busy.iter().any(|b| b.id == *w));
        busy.retain(|b| !self.without.contains(&b.id));
        busy
    }
}

/// The programs this one started and that still run.
fn children() -> Vec<Busy> {
    let mut pids = [0 as c_int; 16];
    // SAFETY: the list is as long as said.
    let n = unsafe { proc_listchildpids(getpid(), pids.as_mut_ptr().cast(), size_of_val(&pids) as c_int) };
    pids.iter().take(n.max(0) as usize).map(|pid| Busy { id: *pid as usize, name: format!("program {pid}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// The whole program's clock is held, so it's another copy of this one
    /// that tries it.
    #[test]
    fn a_wait_takes_no_time_and_ends_with_the_work_done() {
        let me = std::env::current_exe().expect("this program");
        let ran = std::process::Command::new(me).args(["--ignored", "--exact", "--nocapture", "shots::clock::tests::held"]).output().expect("it runs");
        assert!(ran.status.success(), "{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    }

    #[test]
    #[ignore = "holds this program's clock: a_wait_takes_no_time_and_ends_with_the_work_done runs it in one of its own"]
    fn held() {
        const SEC: Duration = Duration::from_secs(1);
        hold();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime");
        let started = real_now();
        start(rt.handle().clone());

        let t = Instant::now();
        std::thread::sleep(30 * SEC);
        assert_eq!(t.elapsed(), 30 * SEC, "a thread's sleep ends when it's due");
        let t = tokio::time::Instant::now();
        rt.block_on(async { tokio::time::sleep(30 * SEC).await });
        let late = t.elapsed() - 30 * SEC;
        assert!(late <= Duration::from_nanos(STEP), "tokio's ended {late:?} late");
        let took = Duration::from_nanos(real_now() - started);
        assert!(took < 30 * SEC, "a minute of waiting took {took:?}");

        // Half a second of work, and a wait of a hundredth begun with it.
        let (done, work) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let until = real_now() + 500_000_000;
            while real_now() < until {}
            let _ = done.send(());
        });
        std::thread::sleep(Duration::from_millis(10));
        assert!(work.try_recv().is_ok(), "the wait ended before the work");

        let really = real();
        let began = real_now();
        std::thread::sleep(Duration::from_millis(100));
        drop(really);
        assert!(real_now() - began >= 90_000_000, "real time is real");
        assert_eq!(NOW.load(SeqCst) % 60_000_000_000, 0, "and ends with a whole minute");
    }

    #[test]
    fn what_computes_has_a_name() {
        let on = std::sync::Arc::new(AtomicBool::new(true));
        let spins = on.clone();
        let t = std::thread::Builder::new().name("spins".into()).spawn(move || while spins.load(SeqCst) {}).expect("a thread");
        let mut at_work = AtWork::default();
        let found = (0..1000).any(|_| {
            really_sleep(1_000_000);
            at_work.look(real_now()).iter().any(|b| b.name == "spins")
        });
        on.store(false, SeqCst);
        t.join().expect("it ends");
        assert!(found, "a thread that computes is seen, by its name");
        assert!(!at_work.look(real_now()).iter().any(|b| b.name == "spins"));
    }
}
