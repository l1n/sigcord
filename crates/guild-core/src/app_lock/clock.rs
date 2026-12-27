//! Milliseconds since the device started, sleep included. Not the date,
//! which the person holding the phone can set back; and not std's `Instant`,
//! which on Linux, Android and Apple's systems stands still in sleep: a
//! phone asleep in a pocket for an hour would count as gone for a minute.

/// Signal's clocks: Android's `elapsedRealtime`, and Apple's
/// `CLOCK_MONOTONIC_RAW` (Signal-iOS's screen lock).
#[cfg(all(unix, not(target_arch = "wasm32")))]
pub fn since_boot_ms() -> u64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const CLOCK: libc::clockid_t = libc::CLOCK_BOOTTIME;
    #[cfg(target_vendor = "apple")]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC_RAW;
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is ours to write, and the clock is one the system has.
    unsafe { libc::clock_gettime(CLOCK, &mut t) };
    t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000
}

#[cfg(windows)]
pub fn since_boot_ms() -> u64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
    }
    // SAFETY: takes nothing, and can't fail.
    unsafe { GetTickCount64() }
}

/// A browser tab has no lock (`Able::Never`): never read.
#[cfg(target_arch = "wasm32")]
pub fn since_boot_ms() -> u64 {
    0
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn it_goes_on() {
        let a = super::since_boot_ms();
        std::thread::sleep(std::time::Duration::from_millis(30));
        let b = super::since_boot_ms();
        assert!(a > 0 && b >= a + 25, "{a} {b}");
    }
}
