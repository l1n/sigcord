//! This process's share of the computer's memory: how much it is, and
//! giving some back when the system runs short (docs/design/picture-memory.md,
//! When the system runs short).

use gpui_kit::{App, Entity};

#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOCATOR: guild_core::big_blocks::BigApart = guild_core::big_blocks::BigApart;

/// Memory the system counts as ours, in bytes: `footprint`'s number and
/// Activity Monitor's on a Mac, compressed and swapped out included, and
/// the graphics' share. None where we don't ask.
#[allow(dead_code)]
pub fn footprint() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            static mach_task_self_: u32;
            fn task_info(task: u32, flavor: u32, info: *mut u64, count: *mut u32) -> i32;
        }
        const TASK_VM_INFO: u32 = 22;
        /// `phys_footprint`'s place in `task_vm_info`, in its 8-byte words.
        const FOOTPRINT: usize = 18;
        let mut info = [0u64; 64];
        let mut count = (info.len() * 2) as u32;
        // SAFETY: our own task, and a buffer as long as `count` (in 4-byte
        // words) says; the kernel writes no more and says how much.
        let done = unsafe { task_info(mach_task_self_, TASK_VM_INFO, info.as_mut_ptr(), &mut count) };
        (done == 0 && count as usize > FOOTPRINT * 2 + 1).then(|| info[FOOTPRINT])
    }
    // Without the graphics' share: only its driver knows that.
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = |name: &str| s.lines().find_map(|l| l.strip_prefix(name)?.trim().strip_suffix(" kB")?.parse::<u64>().ok());
        Some((kb("RssAnon:")? + kb("VmSwap:").unwrap_or(0)) << 10)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

/// Let go of what can be made again whenever the system says it's short.
pub fn watch(app: &Entity<crate::app::GuildApp>, cx: &mut App) {
    let (to, mut from) = tokio::sync::mpsc::unbounded_channel();
    system::listen(to);
    let app = app.downgrade();
    cx.spawn(async move |cx| {
        while from.recv().await.is_some() {
            // Said twice while we were busy: once is enough.
            while from.try_recv().is_ok() {}
            let before = footprint();
            cx.update(|cx| {
                let _ = app.update(cx, |a, cx| a.let_go_of_memory(cx));
            });
            give_back();
            let mb = |b: Option<u64>| b.map_or("?".into(), |b| (b >> 20).to_string());
            tracing::info!("the system is short of memory: {} MB, now {}", mb(before), mb(footprint()));
        }
    })
    .detach();
}

/// Freed memory the allocator still holds, back to the system. A Mac's has
/// a call for it too, which gives nothing back (core's big_blocks.rs).
fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: no pointers of ours.
    unsafe {
        libc::malloc_trim(0);
    }
}

type Tell = tokio::sync::mpsc::UnboundedSender<()>;

#[cfg(target_os = "macos")]
mod system {
    use super::Tell;
    use std::ffi::c_void;

    extern "C" {
        static _dispatch_source_type_memorypressure: c_void;
        fn dispatch_get_global_queue(class: isize, flags: usize) -> *mut c_void;
        fn dispatch_source_create(kind: *const c_void, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
        fn dispatch_source_set_event_handler_f(source: *mut c_void, f: extern "C" fn(*mut c_void));
        fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
        fn dispatch_resume(object: *mut c_void);
    }
    const WARN: usize = 2;
    const CRITICAL: usize = 4;

    extern "C" fn short(tell: *mut c_void) {
        // SAFETY: what `listen` gave it, which is never freed.
        let _ = unsafe { &*tell.cast::<Tell>() }.send(());
    }

    pub fn listen(tell: Tell) {
        // SAFETY: a source for as long as the app runs, and its context
        // with it.
        unsafe {
            let queue = dispatch_get_global_queue(0, 0);
            let source = dispatch_source_create(&raw const _dispatch_source_type_memorypressure, 0, WARN | CRITICAL, queue);
            if !source.is_null() {
                dispatch_set_context(source, Box::into_raw(Box::new(tell)).cast());
                dispatch_source_set_event_handler_f(source, short);
                dispatch_resume(source);
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::Tell;
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMemoryResourceNotification(kind: i32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    }
    const LOW: i32 = 0;
    const FOREVER: u32 = u32::MAX;

    pub fn listen(tell: Tell) {
        let _ = std::thread::Builder::new().name("memory".into()).spawn(move || {
            // SAFETY: a handle of our own, kept until the app quits.
            let low = unsafe { CreateMemoryResourceNotification(LOW) };
            // Signalled for as long as it's low: once a minute does.
            while !low.is_null() && unsafe { WaitForSingleObject(low, FOREVER) } == 0 && tell.send(()).is_ok() {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        });
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::Tell;
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;

    /// Pressure stall information: something waited for memory a tenth of
    /// two seconds (the only window the kernel lets everyone ask for).
    pub fn listen(tell: Tell) {
        let _ = std::thread::Builder::new().name("memory".into()).spawn(move || {
            let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open("/proc/pressure/memory") else { return };
            // Not translated: the kernel's own form.
            if f.write_all(b"some 200000 2000000\0").is_err() {
                return;
            }
            let mut on = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
            loop {
                // SAFETY: one descriptor, open as long as this loop.
                let n = unsafe { libc::poll(&mut on, 1, -1) };
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if n < 0 || on.revents & libc::POLLERR != 0 || tell.send(()).is_err() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        });
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod system {
    /// A browser says nothing of it.
    pub fn listen(_: super::Tell) {}
}

#[cfg(test)]
mod tests {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn whats_freed_goes_back() {
        let mb = || super::footprint().unwrap() >> 20;
        let mut held: Vec<Vec<u8>> = (0..1000).map(|i| vec![i as u8 | 1; 100_000]).collect();
        let full = mb();
        // One left at the end, or glibc gives it all back unasked.
        held.drain(..999);
        super::give_back();
        let after = mb();
        assert!(after + 80 < full, "{full} {after} {}", held[0][0]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn whats_freed_is_no_longer_ours() {
        let before = super::footprint().unwrap();
        let mut held: Vec<Vec<u8>> = (0..60).map(|i| vec![i as u8 + 1; 1_920_000]).collect();
        assert!(super::footprint().unwrap() > before + (100 << 20));
        held.truncate(1);
        let after = super::footprint().unwrap();
        assert!(after < before + (20 << 20), "{before} {after} {}", held[0][0]);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_footprint_grows_with_what_we_hold() {
        let before = super::footprint().unwrap();
        let held = vec![7u8; 64 << 20];
        let after = super::footprint().unwrap();
        assert!(after >= before + (60 << 20), "{before} {after} {}", held[held.len() / 2]);
    }
}
