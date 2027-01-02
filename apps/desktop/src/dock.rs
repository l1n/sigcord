//! The Dock icon's badge: unread 1:1 and group messages plus server mentions
//! (what the server rail badges), as Discord's and Signal's apps show.
//! Linux and Windows have no badge every desktop shows, so there the count
//! goes in the window's title, "(3) sigcord", as a browser tab's does
//! (docs/design/desktop-platforms.md).

/// What the badge says for `n` unread: nothing for none.
// Used where there's a Dock to badge or a title to count in (and by the tests).
#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub fn label(n: u32) -> Option<String> {
    match n {
        0 => None,
        1..=99 => Some(n.to_string()),
        _ => Some("99+".into()),
    }
}

/// Show `n` on the Dock icon (clears it at 0). Main thread only.
pub fn set_badge(n: u32) {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    // SAFETY: called from the app's own updates, which GPUI runs on the main
    // thread; NSApp exists once the application runs (checked for nil).
    unsafe {
        use objc2::runtime::AnyObject;
        use objc2_foundation::NSString;
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let tile: *mut AnyObject = objc2::msg_send![app, dockTile];
        if tile.is_null() {
            return;
        }
        let text = label(n).map(|s| NSString::from_str(&s));
        let ptr: *const NSString = text.as_deref().map_or(std::ptr::null(), |s| s as *const NSString);
        let _: () = objc2::msg_send![tile, setBadgeLabel: ptr];
    }
    #[cfg(not(target_os = "macos"))]
    TITLE_WANTS.store(n, std::sync::atomic::Ordering::Relaxed);
    #[cfg(all(target_os = "macos", not(feature = "presage")))]
    let _ = n;
}

/// The count the title should show, and the one it does.
#[cfg(not(target_os = "macos"))]
static TITLE_WANTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(not(target_os = "macos"))]
static TITLE_SHOWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The main window's title with `n` unread.
#[cfg_attr(target_os = "macos", allow(dead_code))]
// Not translated: a number and a name.
pub fn title(n: u32) -> String {
    match label(n) {
        Some(l) => format!("({l}) sigcord"),
        None => "sigcord".into(),
    }
}

/// Put the count `set_badge` was given in the window's title, if it
/// changed (the main window's draw calls this; the Mac has its Dock).
pub fn retitle(window: &mut gpui_kit::Window) {
    #[cfg(not(target_os = "macos"))]
    {
        use std::sync::atomic::Ordering::Relaxed;
        let n = TITLE_WANTS.load(Relaxed);
        if TITLE_SHOWS.swap(n, Relaxed) != n {
            window.set_window_title(&title(n));
        }
    }
    #[cfg(target_os = "macos")]
    let _ = window;
}

#[cfg(test)]
mod tests {
    #[test]
    fn badge_labels() {
        assert_eq!(super::label(0), None);
        assert_eq!(super::label(7).as_deref(), Some("7"));
        assert_eq!(super::label(99).as_deref(), Some("99"));
        assert_eq!(super::label(250).as_deref(), Some("99+"));
    }

    #[test]
    fn titles_count_unread() {
        assert_eq!(super::title(0), "sigcord");
        assert_eq!(super::title(3), "(3) sigcord");
        assert_eq!(super::title(120), "(99+) sigcord");
    }
}
