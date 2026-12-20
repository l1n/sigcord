//! The Dock icon's badge: unread 1:1 and group messages plus server mentions
//! (what the server rail badges), as Discord's and Signal's apps show.

/// What the badge says for `n` unread: nothing for none.
// Used only where there's a Dock to badge (and by the tests).
#[cfg_attr(not(all(target_os = "macos", feature = "presage")), allow(dead_code))]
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
    #[cfg(not(all(target_os = "macos", feature = "presage")))]
    let _ = n;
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
}
