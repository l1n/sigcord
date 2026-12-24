//! How long since the person last touched the computer, for "nobody's
//! using sigcord" (guild_core::updates::desktop): the Mac's HID count,
//! X11's screen saver extension, Windows' last input. None when the system
//! won't say, which counts as busy.

use std::time::Duration;

/// Seconds since the last input from the person (keyboard, mouse,
/// trackpad), anywhere on the Mac: what the HID system counts, so events
/// apps make up don't count. Reading it needs no permission.
#[cfg(target_os = "macos")]
pub fn system_idle() -> Option<Duration> {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    // kCGEventSourceStateHIDSystemState, kCGAnyInputEventType.
    // SAFETY: a plain C function taking two integers.
    let s = unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) };
    (s.is_finite() && s >= 0.).then(|| Duration::from_secs_f64(s))
}

/// X11: the X server's own count since the last input to any client
/// (XScreenSaverQueryInfo, the MIT-SCREEN-SAVER extension, which needs no
/// permission). Wayland has no such question: `ext-idle-notify-v1` only
/// tells a client that asked beforehand, through its own connection, and
/// GPUI's doesn't offer it. XWayland's count there sees only X clients,
/// not sigcord's own Wayland window, so it would read "away" while the
/// person types into sigcord. So on Wayland it's None: busy, and an update
/// restarts the app only while its window isn't in front, or as it quits.
#[cfg(target_os = "linux")]
pub fn system_idle() -> Option<Duration> {
    use std::sync::Mutex;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::screensaver::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;
    if wayland_session(|k| std::env::var_os(k)) {
        return None;
    }
    // One connection, kept: asked every half minute.
    static CONN: Mutex<Option<(RustConnection, u32)>> = Mutex::new(None);
    let mut held = CONN.lock().unwrap_or_else(|e| e.into_inner());
    if held.is_none() {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen).map(|s| s.root)?;
        *held = Some((conn, root));
    }
    let (conn, root) = held.as_ref()?;
    match conn.screensaver_query_info(*root).ok().and_then(|c| c.reply().ok()) {
        Some(r) => Some(Duration::from_millis(r.ms_since_user_input.into())),
        None => {
            // The server went, or has no such extension: try afresh next time.
            *held = None;
            None
        }
    }
}

/// Another Unix: nothing to ask, so busy.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn system_idle() -> Option<Duration> {
    None
}

/// A Wayland session: its display, or a session type saying so.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn wayland_session(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    var("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) || var("XDG_SESSION_TYPE").is_some_and(|v| v == "wayland")
}

/// Windows: the session's last input (GetLastInputInfo), against the tick
/// count it's measured in, which wraps every 49.7 days.
#[cfg(windows)]
pub fn system_idle() -> Option<Duration> {
    #[repr(C)]
    struct LastInputInfo {
        size: u32,
        time: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut info = LastInputInfo { size: std::mem::size_of::<LastInputInfo>() as u32, time: 0 };
    // SAFETY: a struct of the size it says, filled in by the call.
    let (ok, now) = unsafe { (GetLastInputInfo(&mut info), GetTickCount()) };
    (ok != 0).then(|| Duration::from_millis(now.wrapping_sub(info.time).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_is_known_by_its_display_or_session() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| std::ffi::OsString::from(v));
        assert!(wayland_session(env(&[("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")])));
        assert!(wayland_session(env(&[("XDG_SESSION_TYPE", "wayland")])));
        assert!(!wayland_session(env(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "x11")])));
        assert!(!wayland_session(env(&[("WAYLAND_DISPLAY", "")])));
    }

    /// What the decision uses for "away": the Mac's count, X11's (the
    /// build server's tests run under Xvfb), Windows' (under Wine there).
    #[test]
    fn the_idle_time_reads() {
        let idle = system_idle().expect("the system's idle time");
        assert!(idle < Duration::from_secs(365 * 24 * 3600), "{idle:?}");
    }
}
