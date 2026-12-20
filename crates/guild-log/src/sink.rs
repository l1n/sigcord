//! The system's own log gets a copy too, for `adb logcat -s sigcord` and
//! Xcode's console: Android's logcat through liblog (always there, so no
//! crate for it), and Apple's unified log through syslog(3), which iOS hands
//! on to it. Elsewhere there's the terminal instead.

use tracing::Level;

#[cfg(target_os = "android")]
pub fn system(level: Level, text: &str) {
    use std::ffi::{c_char, c_int, CString};
    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    let prio = match level {
        Level::ERROR => 6,
        Level::WARN => 5,
        Level::INFO => 4,
        Level::DEBUG => 3,
        _ => 2,
    };
    // logcat cuts an entry at about 4 KB: a long one goes in pieces.
    for piece in pieces(text, 3800) {
        if let Ok(c) = CString::new(piece.replace('\0', "")) {
            // SAFETY: NUL-terminated strings that outlive the call.
            unsafe { __android_log_write(prio, c"sigcord".as_ptr(), c.as_ptr()) };
        }
    }
}

#[cfg(target_os = "ios")]
pub fn system(level: Level, text: &str) {
    use std::ffi::{c_char, c_int, CString};
    extern "C" {
        fn syslog(priority: c_int, format: *const c_char, ...);
    }
    let prio = match level {
        Level::ERROR => 3,
        Level::WARN => 4,
        Level::INFO => 6,
        _ => 7,
    };
    for piece in pieces(text, 3800) {
        if let Ok(c) = CString::new(piece.replace('\0', "")) {
            // SAFETY: a "%s" format with one NUL-terminated string.
            unsafe { syslog(prio, c"%s".as_ptr(), c.as_ptr()) };
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn system(_level: Level, _text: &str) {}

/// `text` in pieces of at most `max` bytes, cut at line ends where it can
/// be (and always on a char boundary).
#[cfg_attr(not(any(target_os = "android", target_os = "ios", test)), allow(dead_code))]
pub fn pieces(text: &str, max: usize) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = text.trim_end_matches('\n');
    while rest.len() > max {
        let mut end = max;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let cut = rest[..end].rfind('\n').map(|i| i + 1).unwrap_or(end);
        out.push(rest[..cut].trim_end_matches('\n'));
        rest = &rest[cut..];
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::pieces;

    #[test]
    fn pieces_cut_at_lines_then_chars() {
        assert_eq!(pieces("short\n", 10), vec!["short"]);
        assert_eq!(pieces("aaaa\nbbbb\ncccc", 10), vec!["aaaa\nbbbb", "cccc"]);
        assert_eq!(pieces("abcdefghijkl", 5), vec!["abcde", "fghij", "kl"]);
        // Never inside a character: é is 2 bytes.
        assert_eq!(pieces("ééé", 3), vec!["é", "é", "é"]);
    }
}
