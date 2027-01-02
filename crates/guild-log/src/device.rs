//! What the log's header says about where it ran: the OS and its version,
//! and the device model. Read from the system itself, so every platform
//! fills it in the same way (Android's system properties, Apple's sysctl).
//!
//! Not translated: in the log.

use std::time::{SystemTime, UNIX_EPOCH};

/// "Android 14 (API 34)", "iOS 18.2", "macOS 15.2", "Linux (Ubuntu 24.04)".
pub fn os() -> String {
    imp::os()
}

/// "Google Pixel 8", "iPhone16,1", "Mac14,2"; "" if unknown.
pub fn model() -> String {
    imp::model()
}

#[cfg(target_os = "android")]
mod imp {
    use std::ffi::{c_char, c_int, CStr, CString};

    extern "C" {
        // Bionic's; PROP_VALUE_MAX is 92.
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    }

    fn prop(name: &str) -> String {
        let Ok(name) = CString::new(name) else { return String::new() };
        let mut buf = [0 as c_char; 92];
        // SAFETY: a NUL-terminated name and a buffer of PROP_VALUE_MAX.
        unsafe {
            __system_property_get(name.as_ptr(), buf.as_mut_ptr());
            CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
        }
    }

    pub fn os() -> String {
        format!("Android {} (API {})", prop("ro.build.version.release"), prop("ro.build.version.sdk"))
    }

    pub fn model() -> String {
        let (maker, model) = (prop("ro.product.manufacturer"), prop("ro.product.model"));
        if model.to_lowercase().starts_with(&maker.to_lowercase()) {
            model
        } else {
            format!("{maker} {model}")
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod imp {
    use std::ffi::{c_char, c_int, c_void, CString};

    extern "C" {
        fn sysctlbyname(name: *const c_char, oldp: *mut c_void, oldlenp: *mut usize, newp: *mut c_void, newlen: usize) -> c_int;
    }

    fn sysctl(name: &str) -> String {
        let Ok(name) = CString::new(name) else { return String::new() };
        let mut buf = [0u8; 256];
        let mut len = buf.len();
        // SAFETY: a NUL-terminated name, and our buffer with its length.
        let r = unsafe { sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
        if r != 0 {
            return String::new();
        }
        let s = &buf[..len.min(buf.len())];
        String::from_utf8_lossy(s.split(|&c| c == 0).next().unwrap_or(s)).into_owned()
    }

    pub fn os() -> String {
        let name = if cfg!(target_os = "ios") { "iOS" } else { "macOS" };
        format!("{name} {}", sysctl("kern.osproductversion"))
    }

    pub fn model() -> String {
        // The simulator says only "arm64"; it names the device it plays.
        if let Ok(sim) = std::env::var("SIMULATOR_MODEL_IDENTIFIER") {
            return format!("{sim} (simulator)");
        }
        sysctl(if cfg!(target_os = "ios") { "hw.machine" } else { "hw.model" })
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "macos")))]
mod imp {
    pub fn os() -> String {
        let release = std::fs::read_to_string("/etc/os-release").ok().and_then(|t| {
            t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        });
        match release {
            Some(r) => format!("{} ({r})", std::env::consts::OS),
            None => std::env::consts::OS.to_string(),
        }
    }

    pub fn model() -> String {
        std::fs::read_to_string("/sys/devices/virtual/dmi/id/product_name").map(|s| s.trim().to_string()).unwrap_or_default()
    }
}

/// Year, month, day, hour, minute, second in UTC.
pub fn utc(t: SystemTime) -> (i64, u32, u32, u32, u32, u32) {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32)
}

/// "2026-12-15"
pub fn utc_date(t: SystemTime) -> String {
    let (y, m, d, ..) = utc(t);
    format!("{y:04}-{m:02}-{d:02}")
}

/// "2026-12-15 09:30:05 UTC"
pub fn utc_time(t: SystemTime) -> String {
    let (y, m, d, hh, mm, ss) = utc(t);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc_time(at(0)), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc_time(at(951_782_400)), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc_time(at(1_765_791_005)), "2025-12-15 09:30:05 UTC");
        assert_eq!(utc_date(at(1_798_761_599)), "2026-12-31");
        assert_eq!(utc_date(at(1_798_761_600)), "2027-01-01");
        assert_eq!(utc_date(at(4_107_542_400)), "2100-03-01");
    }

    #[test]
    fn os_and_model_say_something() {
        assert!(!os().trim().is_empty());
        let _ = model();
    }
}
