//! This computer's battery, for the friend map's fixes, on Linux and
//! Windows (the Mac's is location.rs's, from IOKit).

use std::path::Path;

/// Its charge and whether it's charging; None without one.
#[cfg(target_os = "linux")]
pub fn now() -> Option<(u8, bool)> {
    in_folder(Path::new("/sys/class/power_supply"))
}

/// The kernel's power supplies, a folder each. A mouse's or a headset's
/// battery is one too, marked as a device's.
#[cfg_attr(windows, allow(dead_code))]
fn in_folder(supplies: &Path) -> Option<(u8, bool)> {
    let mut all: Vec<_> = std::fs::read_dir(supplies).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    all.iter().find_map(|d| {
        let read = |f: &str| std::fs::read_to_string(d.join(f)).ok().map(|s| s.trim().to_string());
        if read("type")? != "Battery" || read("scope").is_some_and(|s| s == "Device") {
            return None;
        }
        let charge = read("capacity")?.parse::<u8>().ok()?.min(100);
        Some((charge, read("status").is_some_and(|s| s == "Charging")))
    })
}

#[cfg(windows)]
pub fn now() -> Option<(u8, bool)> {
    /// SYSTEM_POWER_STATUS.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        ac: u8,
        flag: u8,
        percent: u8,
        saver: u8,
        seconds_left: u32,
        seconds_full: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(status: *mut Status) -> i32;
    }
    let mut s = Status::default();
    // SAFETY: a SYSTEM_POWER_STATUS of our own for it to fill in.
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return None;
    }
    of(s.flag, s.percent)
}

/// BatteryFlag and BatteryLifePercent: 128 is no battery, 255 unknown.
#[cfg_attr(not(windows), allow(dead_code))]
fn of(flag: u8, percent: u8) -> Option<(u8, bool)> {
    const CHARGING: u8 = 8;
    const NONE: u8 = 128;
    (flag != 255 && flag & NONE == 0 && percent <= 100).then_some((percent, flag & CHARGING != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_battery_not_a_mouses() {
        let dir = std::env::temp_dir().join(format!("sg-battery-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        let put = |supply: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(dir.join(supply)).unwrap();
            for (f, v) in files {
                std::fs::write(dir.join(supply).join(f), format!("{v}\n")).unwrap();
            }
        };
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(in_folder(&dir), None, "a desktop computer");
        put("AC", &[("type", "Mains"), ("online", "1")]);
        put("A-mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity", "12"), ("status", "Discharging")]);
        assert_eq!(in_folder(&dir), None, "a mouse's isn't ours");
        put("BAT0", &[("type", "Battery"), ("capacity", "83"), ("status", "Charging")]);
        assert_eq!(in_folder(&dir), Some((83, true)));
        put("BAT0", &[("status", "Not charging")]);
        assert_eq!(in_folder(&dir), Some((83, false)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_power_status() {
        assert_eq!(of(8, 55), Some((55, true)));
        assert_eq!(of(1, 90), Some((90, false)));
        assert_eq!(of(128, 255), None, "no battery");
        assert_eq!(of(255, 255), None, "not known");
    }
}
