//! A file's type from its name, and a name for a type, once for every app
//! (see DESIGN.md, Shared logic). The phone kept its own table beside
//! core's, and they drifted: an .m4v went as `video/mp4` from core but the
//! phone called it `video/x-m4v`; the phone knew .bmp, .md and .json and
//! core sent them as octet-stream; core knew .wav and .opus and the phone
//! didn't. A media post's picture-or-video list was written twice too.

/// Extensions and the type a file with each is sent as (and how a picked
/// file that comes without a type is guessed). The first extension for a
/// type is the one a file of that type is named with.
pub const TYPES: [(&str, &str); 26] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    // An .m4v is MPEG-4 video: `video/mp4` is the registered type, and
    // what Signal's apps play everywhere; Apple's `video/x-m4v` is read
    // below, as it comes from iPhones.
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("webm", "video/webm"),
    ("3gp", "video/3gpp"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("pdf", "application/pdf"),
    ("txt", "text/plain"),
    ("log", "text/plain"),
    ("md", "text/markdown"),
    ("json", "application/json"),
    ("zip", "application/zip"),
];

/// Other names for a type, as other apps and systems send them, and the
/// extension each gets.
const ALIASES: [(&str, &str); 6] = [
    ("image/jpg", "jpg"),
    ("video/x-m4v", "m4v"),
    ("audio/x-m4a", "m4a"),
    ("audio/mp3", "mp3"),
    ("audio/x-wav", "wav"),
    ("audio/wave", "wav"),
];

/// What isn't in the table goes as.
pub const UNKNOWN: &str = "application/octet-stream";

/// What a media post may be: a picture or a video, by extension.
pub const MEDIA_POST: [&str; 10] = ["png", "jpg", "jpeg", "gif", "webp", "heic", "mp4", "mov", "webm", "m4v"];

/// The lowercased extension of a path or file name ("" for none).
pub fn ext_of(name: &str) -> String {
    std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// The type of a file named `name` (or at a path).
pub fn type_of_name(name: &str) -> &'static str {
    let ext = ext_of(name);
    TYPES.iter().find(|(e, _)| *e == ext).map_or(UNKNOWN, |(_, t)| t)
}

/// The type a file named `name` is sent as, on Signal and in the demo.
/// That's [`type_of_name`], but an .m4a goes as our voice messages do,
/// which are .m4a files (voice_note.rs).
pub fn sent_type(name: &str) -> &'static str {
    match ext_of(name).as_str() {
        "m4a" => crate::voice_note::CONTENT_TYPE,
        _ => type_of_name(name),
    }
}

/// The extension a file of type `mime` is named with, or None for a type
/// the table doesn't know.
pub fn ext_of_type(mime: &str) -> Option<&'static str> {
    let t = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    TYPES.iter().find(|(_, m)| *m == t).map(|(e, _)| *e).or_else(|| ALIASES.iter().find(|(m, _)| *m == t).map(|(_, e)| *e))
}

/// What a photo or video is by its first bytes, or a recording that
/// shares a video's format; None for anything else.
pub fn type_of_bytes(head: &[u8]) -> Option<&'static str> {
    let brand = head.get(4..8).filter(|k| *k == b"ftyp").and_then(|_| head.get(8..12));
    Some(match head {
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'A', b'V', b'I', b' ', ..] => "video/x-msvideo",
        // Its length, then four bytes always zero.
        [b'B', b'M', _, _, _, _, 0, 0, 0, 0, ..] => "image/bmp",
        [b'I', b'I', b'*', 0, ..] | [b'M', b'M', 0, b'*', ..] => "image/tiff",
        [0, 0, 0, 12, b'J', b'X', b'L', b' ', ..] => "image/jxl",
        [0, 0, 0, 12, b'j', b'P', b' ', b' ', ..] => "image/jp2",
        [0x1A, 0x45, 0xDF, 0xA3, ..] => "video/webm",
        _ => match brand? {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" => "image/heic",
            b"mif1" | b"msf1" | b"mif2" => "image/heif",
            b"avif" | b"avis" => "image/avif",
            b"M4A " | b"M4B " | b"M4P " => "audio/mp4",
            b"qt  " => "video/quicktime",
            b if b.starts_with(b"3g") => "video/3gpp",
            _ => "video/mp4",
        },
    })
}

fn seen(mime: &str) -> Option<&'static str> {
    match mime.split('/').next() {
        Some("image") => Some("photo"),
        Some("video") => Some("video"),
        _ => None,
    }
}

/// What a file that came without a name goes by, as photos and videos do:
/// "photo.jpg", "video.mp4", "attachment.pdf".
pub fn plain_name(mime: &str) -> String {
    let word = seen(mime.trim().to_ascii_lowercase().as_str()).unwrap_or("attachment");
    ext_of_type(mime).map_or_else(|| word.to_string(), |e| format!("{word}.{e}"))
}

/// The name a file at `path`, which begins with `head` and goes as `mime`,
/// is sent under. A photo or video goes without: phones name them by when
/// they were taken, to the second (`PXL_20261226_151208.jpg`), or by the
/// app that was on the screen. Signal's Android and desktop apps leave it
/// out too, and give only the type. Where `mime` doesn't say what it is, a
/// plain name does, with its ending. Documents and sound keep theirs, and a
/// link card's video its own ([`crate::card_video::file_name`]).
pub fn sent_name(path: &str, head: &[u8], mime: &str) -> Option<String> {
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned());
    let ext = ext_of(path);
    let sound = type_of_name(path).starts_with("audio/") || matches!(ext.as_str(), "mka" | "weba");
    let Some(kind) = type_of_bytes(head).filter(|_| !sound) else { return name };
    let Some(word) = seen(kind) else { return name };
    // A link card's video: its name says which link, and nothing else.
    if name.as_deref().is_some_and(crate::card_video::is_named) {
        return name;
    }
    if seen(mime).is_some() {
        return None;
    }
    let ext = Some(ext).filter(|e| !e.is_empty() && e.len() <= 5).or_else(|| ext_of_type(kind).map(Into::into));
    Some(ext.map_or_else(|| word.to_string(), |e| format!("{word}.{e}")))
}

/// A media post's file: whether core takes it, by its extension.
pub fn media_post_ok(path: &str) -> bool {
    MEDIA_POST.contains(&ext_of(path).as_str())
}

/// The extension a picked file goes up as a media post with: its path's,
/// else one for its type, or None if it's neither a picture nor a video.
/// A picked file can come as a cache path with no extension, and core goes
/// by the path's, so the phone renames it with this first.
pub fn media_post_ext(path: &str, mime: &str) -> Option<&'static str> {
    let ext = ext_of(path);
    MEDIA_POST.iter().find(|e| **e == ext).copied().or_else(|| ext_of_type(mime).filter(|e| MEDIA_POST.contains(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_types_both_ways() {
        assert_eq!(type_of_name("/tmp/Clip.M4V"), "video/mp4");
        assert_eq!(type_of_name("notes.md"), "text/markdown");
        assert_eq!(type_of_name("scan.bmp"), "image/bmp");
        assert_eq!(type_of_name("voice.opus"), "audio/ogg");
        assert_eq!(type_of_name("README"), UNKNOWN);
        assert_eq!(ext_of_type("image/jpeg"), Some("jpg"), "the first for a type");
        assert_eq!(ext_of_type("video/mp4"), Some("mp4"));
        assert_eq!(ext_of_type("video/x-m4v"), Some("m4v"), "an iPhone's");
        assert_eq!(ext_of_type("Image/JPG"), Some("jpg"));
        assert_eq!((ext_of_type("audio/ogg; codecs=opus"), type_of_name("call.oga")), (Some("ogg"), "audio/ogg"));
        assert_eq!(ext_of_type("application/x-thing"), None);
        assert_eq!((sent_type("a/voice-message.M4A"), sent_type("clip.mov")), ("audio/aac", "video/quicktime"));
        // Every type the table sends, read back, names a file of that type.
        for (_, t) in TYPES {
            assert_eq!(type_of_name(&format!("f.{}", ext_of_type(t).unwrap())), t);
        }
    }

    #[test]
    fn media_posts_are_pictures_and_videos() {
        assert!(media_post_ok("/a/b/Sky.JPG") && media_post_ok("x.m4v"));
        assert!(!media_post_ok("x.pdf") && !media_post_ok("x"));
        assert_eq!(media_post_ext("/cache/picker123", "image/jpeg"), Some("jpg"));
        assert_eq!(media_post_ext("/cache/clip.mov", "application/octet-stream"), Some("mov"));
        assert_eq!(media_post_ext("/cache/picker123", "video/x-m4v"), Some("m4v"));
        assert_eq!(media_post_ext("/cache/doc", "application/pdf"), None, "a type we know, but not a picture");
        assert_eq!(media_post_ext("/cache/doc", ""), None);
    }

    #[test]
    fn a_photos_own_name_stays_here() {
        const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF";
        const MP4: &[u8] = b"\0\0\0\x18ftypmp42";
        for (path, head, sent) in [
            ("/a/PXL_20261226_151208.jpg", JPEG, None),
            ("/a/Screenshot 2026-12-26 at 3.12.08 PM.png", b"\x89PNG\r\n\x1a\n", None),
            ("/a/IMG_0001.HEIC", b"\0\0\0\x18ftypheic", None),
            ("/a/VID_20261226.mp4", MP4, None),
            // A link card's, by which our apps find the card.
            ("/a/x-owls-1a2b3c4d.mp4", MP4, Some("x-owls-1a2b3c4d.mp4")),
            ("/a/x-owls-1a2b3c4d.jpg", JPEG, None),
            // The type wouldn't say what it is: its ending does.
            ("/a/PXL_20261226.dng", b"II*\0\x08\0\0\0", Some("photo.dng")),
            ("/a/PXL_20261226_151208", JPEG, Some("photo.jpg")),
            // Not pictures, or not known as such: they keep theirs.
            ("/a/Minutes.pdf", b"%PDF-1.7", Some("Minutes.pdf")),
            ("/a/really a document.jpg", b"%PDF-1.7", Some("really a document.jpg")),
            ("/a/Song.m4a", b"\0\0\0\x18ftypM4A ", Some("Song.m4a")),
            ("/a/Recording.m4a", MP4, Some("Recording.m4a")),
            ("/a/Recording.weba", b"\x1A\x45\xDF\xA3", Some("Recording.weba")),
            ("/a/empty.jpg", b"", Some("empty.jpg")),
        ] {
            assert_eq!(sent_name(path, head, type_of_name(path)).as_deref(), sent, "{path}");
        }
        assert_eq!(sent_name("/a/VID_1.webm", b"\x1A\x45\xDF\xA3", UNKNOWN).as_deref(), Some("video.webm"), "from a backend that doesn't know it");
        assert_eq!(["image/jpeg", "video/quicktime", "image/x-odd", "application/pdf", ""].map(plain_name), ["photo.jpg", "video.mov", "photo", "attachment.pdf", "attachment"]);
    }
}
