//! A secret on the Mac's pasteboard, written beside GPUI (copied.rs):
//! GPUI's writer puts the text and its own metadata, with no way to add
//! another type or keep the copy on this computer.
//!
//! - nspasteboard.org's markers, which clipboard managers honour (Maccy
//!   skips both by default; a developer reports macOS 26's clipboard
//!   history in Spotlight skips them too): `org.nspasteboard.ConcealedType`,
//!   "content that should be treated as confidential", and
//!   `org.nspasteboard.TransientType`, "on the pasteboard only momentarily
//!   … should not be recorded or displayed in a pasteboard history". Their
//!   presence is the mark; we put empty data, as nspasteboard.org's sample
//!   does.
//! - `prepareForNewContentsWithOptions:` with
//!   `NSPasteboardContentsCurrentHostOnly` (macOS 10.12): "available only
//!   on the current device", so Universal Clipboard doesn't carry it to the
//!   person's other devices (iOS's `localOnly`).
//! - One NSPasteboardItem with all three types, written at once, so nothing
//!   watching the pasteboard sees the text without the markers.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSData, NSString};

pub(super) const CONCEALED: &str = "org.nspasteboard.ConcealedType";
pub(super) const TRANSIENT: &str = "org.nspasteboard.TransientType";
const TEXT: &str = "public.utf8-plain-text";
/// NSPasteboardContentsCurrentHostOnly (NSPasteboard.h).
const CURRENT_HOST_ONLY: usize = 1 << 0;

/// Writes `text` to `pb` (an NSPasteboard) as a secret. Its change count
/// after: while it stays that, the pasteboard holds our write (Apple's
/// `changeCount`: "compare it with a later value to determine whether you
/// still have ownership").
pub(super) fn write_secret(pb: &AnyObject, text: &str) -> isize {
    // SAFETY: NSPasteboardItem's new, setString:forType: and
    // setData:forType: with NSString and NSData; NSArray's arrayWithObject:
    // with that item; then, on `pb`, an NSPasteboard,
    // prepareForNewContentsWithOptions: (NSUInteger in, NSInteger out),
    // writeObjects: with an array of NSPasteboardWriting (the item) and
    // changeCount.
    unsafe {
        let item: Retained<AnyObject> = msg_send![class!(NSPasteboardItem), new];
        let s = NSString::from_str(text);
        let ty = NSString::from_str(TEXT);
        let _: bool = msg_send![&*item, setString: &*s, forType: &*ty];
        let empty = NSData::new();
        for mark in [CONCEALED, TRANSIENT] {
            let ty = NSString::from_str(mark);
            let _: bool = msg_send![&*item, setData: &*empty, forType: &*ty];
        }
        let items: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*item];
        let _: isize = msg_send![pb, prepareForNewContentsWithOptions: CURRENT_HOST_ONLY];
        let _: bool = msg_send![pb, writeObjects: &*items];
        msg_send![pb, changeCount]
    }
}

/// Empties `pb` if nothing was written to it since its count was `count`;
/// whether it did.
pub(super) fn clear_if(pb: &AnyObject, count: isize) -> bool {
    // SAFETY: changeCount and clearContents on an NSPasteboard.
    unsafe {
        let now: isize = msg_send![pb, changeCount];
        if now != count {
            return false;
        }
        let _: isize = msg_send![pb, clearContents];
    }
    true
}

/// The person's pasteboard.
#[cfg(not(test))]
fn general() -> Option<Retained<AnyObject>> {
    // SAFETY: a class method returning the shared pasteboard, or nil.
    unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
}

#[cfg(not(test))]
pub(super) fn write_secret_general(text: &str) -> isize {
    general().map_or(-1, |pb| write_secret(&pb, text))
}

#[cfg(not(test))]
pub(super) fn clear_general_if(count: isize) -> bool {
    general().is_some_and(|pb| clear_if(&pb, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use objc2_foundation::NSArray;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A pasteboard of the test's own, never the person's clipboard,
    /// released when done (named as paste/mac.rs's tests name theirs).
    struct Private(Retained<AnyObject>);

    impl Private {
        fn new() -> Private {
            static N: AtomicU32 = AtomicU32::new(0);
            let name = format!("org.signalguilds.desktop.test-copied.{}.{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
            let name = NSString::from_str(&name);
            // SAFETY: returns the pasteboard of that name, made if new.
            let pb: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSPasteboard), pasteboardWithName: &*name] };
            Private(pb.expect("a private pasteboard"))
        }

        fn types(&self) -> Vec<String> {
            // SAFETY: types on an NSPasteboard: an NSArray of NSString, or nil.
            let types: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![&*self.0, types] };
            types.map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default()
        }

        fn text(&self) -> Option<String> {
            let ty = NSString::from_str(TEXT);
            // SAFETY: stringForType: with an NSString; an NSString or nil.
            let s: Option<Retained<NSString>> = unsafe { msg_send![&*self.0, stringForType: &*ty] };
            s.map(|s| s.to_string())
        }

        /// Another app's copy: plain text.
        fn other_app(&self, text: &str) {
            let (s, ty) = (NSString::from_str(text), NSString::from_str(TEXT));
            // SAFETY: clearContents and setString:forType: on our own pasteboard.
            unsafe {
                let _: isize = msg_send![&*self.0, clearContents];
                let _: bool = msg_send![&*self.0, setString: &*s, forType: &*ty];
            }
        }
    }

    impl Drop for Private {
        fn drop(&mut self) {
            // SAFETY: our own pasteboard, gone after this.
            unsafe {
                let _: () = msg_send![&*self.0, releaseGlobally];
            }
        }
    }

    /// The text, with both of nspasteboard.org's markers beside it.
    #[test]
    fn the_secret_goes_with_its_markers() {
        let pb = Private::new();
        write_secret(&pb.0, "ABCD EFGH 1234");
        assert_eq!(pb.text().as_deref(), Some("ABCD EFGH 1234"));
        let types = pb.types();
        for t in [TEXT, CONCEALED, TRANSIENT] {
            assert!(types.iter().any(|x| x == t), "{t} in {types:?}");
        }
        // A plain copy has neither (nothing of ours left behind).
        pb.other_app("hello");
        let types = pb.types();
        assert!(!types.iter().any(|x| x == CONCEALED || x == TRANSIENT), "{types:?}");
    }

    /// Cleared while it's still ours; something copied since stays.
    #[test]
    fn cleared_only_while_its_still_ours() {
        let pb = Private::new();
        let n = write_secret(&pb.0, "ABCD EFGH 1234");
        assert!(clear_if(&pb.0, n));
        assert_eq!(pb.text(), None);
        assert!(pb.types().is_empty(), "{:?}", pb.types());

        let n = write_secret(&pb.0, "ABCD EFGH 1234");
        pb.other_app("another app's");
        assert!(!clear_if(&pb.0, n));
        assert_eq!(pb.text().as_deref(), Some("another app's"));
    }
}
