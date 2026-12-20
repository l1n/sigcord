//! The picture on the Mac's pasteboard beside text. GPUI's reader returns
//! the text alone when there is any, so a browser's Copy Image (the picture
//! and its address) read as the address. Read-only, and only on the
//! person's own ⌘V (see `paste.rs`).

use gpui_kit::{Image, ImageFormat};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSData, NSString};

/// The pasteboard's picture types we can send, most faithful first: a GIF
/// keeps its frames, a JPEG its original bytes; TIFF, which most Mac apps
/// put, is the fallback (sent as PNG).
const TYPES: [(&str, ImageFormat); 6] = [
    ("com.compuserve.gif", ImageFormat::Gif),
    ("public.png", ImageFormat::Png),
    ("public.jpeg", ImageFormat::Jpeg),
    ("org.webmproject.webp", ImageFormat::Webp),
    ("public.tiff", ImageFormat::Tiff),
    ("com.microsoft.bmp", ImageFormat::Bmp),
];

/// The general pasteboard's picture, if it has one.
#[cfg(not(test))]
pub(super) fn general_picture() -> Option<Image> {
    // SAFETY: a class method that returns the shared pasteboard (or nil,
    // checked); it only reads.
    let pb: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSPasteboard), generalPasteboard] };
    picture_on(&*pb?)
}

/// The picture on `pb` (an NSPasteboard), if it has one.
pub(super) fn picture_on(pb: &AnyObject) -> Option<Image> {
    for (uti, format) in TYPES {
        let ty = NSString::from_str(uti);
        // SAFETY: `pb` is an NSPasteboard; dataForType: takes an NSString
        // and returns NSData or nil (absent type), retained here.
        let data: Option<Retained<NSData>> = unsafe { msg_send![pb, dataForType: &*ty] };
        if let Some(bytes) = data.map(|d| d.to_vec()).filter(|b| !b.is_empty()) {
            return Some(Image::from_bytes(format, bytes));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// A pasteboard of the test's own (never the person's clipboard),
    /// released when done.
    struct Private(Retained<AnyObject>);

    impl Private {
        fn new() -> Private {
            // SAFETY: returns a new, uniquely named pasteboard.
            let pb: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSPasteboard), pasteboardWithUniqueName] };
            Private(pb.expect("a private pasteboard"))
        }

        fn put(&self, entries: &[(&str, &[u8])]) {
            // SAFETY: clearContents, then setData:forType: with NSData and
            // NSString, on our own pasteboard.
            unsafe {
                let _: isize = msg_send![&*self.0, clearContents];
                for (ty, bytes) in entries {
                    let data = NSData::with_bytes(bytes);
                    let ty = NSString::from_str(ty);
                    let ok: bool = msg_send![&*self.0, setData: &*data, forType: &*ty];
                    assert!(ok, "wrote {ty}");
                }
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

    /// Safari's Copy Image: a TIFF and the image's address as text. We
    /// find the picture GPUI's reader leaves out.
    #[test]
    fn finds_the_picture_beside_the_text() {
        let pb = Private::new();
        let tiff = super::super::tests::tiff(4, 3);
        pb.put(&[("public.utf8-plain-text", b"https://example.org/owl.jpg"), ("public.tiff", &tiff)]);
        let p = picture_on(&pb.0).expect("the picture");
        assert_eq!((p.format, p.bytes), (ImageFormat::Tiff, tiff));
    }

    /// A PNG beside a TIFF (a screenshot, Chrome): the PNG. Text alone:
    /// nothing.
    #[test]
    fn prefers_the_most_faithful_type_and_finds_none_in_text() {
        let pb = Private::new();
        pb.put(&[("public.tiff", b"II*\0tiff"), ("public.png", b"\x89PNG png")]);
        assert_eq!(picture_on(&pb.0).map(|p| p.format), Some(ImageFormat::Png));
        pb.put(&[("public.utf8-plain-text", b"https://example.org/")]);
        assert_eq!(picture_on(&pb.0), None);
    }
}
