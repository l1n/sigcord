//! A file's type from its name, and a name for a type, once for every app
//! (see DESIGN.md, Shared logic). The phone kept its own table beside
//! core's, and they drifted: an .m4v went as `video/mp4` from core but the
//! phone called it `video/x-m4v`; the phone knew .bmp, .md and .json and
//! core sent them as octet-stream; core knew .wav and .opus and the phone
//! didn't. A media post's picture-or-video list was written twice too.

/// Extensions and the type a file with each is sent as (and how a picked
/// file that comes without a type is guessed). The first extension for a
/// type is the one a file of that type is named with.
const TYPES: [(&str, &str); 25] = [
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

/// The type a file named `name` (or at a path) is sent as.
pub fn type_of_name(name: &str) -> &'static str {
    let ext = ext_of(name);
    TYPES.iter().find(|(e, _)| *e == ext).map_or(UNKNOWN, |(_, t)| t)
}

/// The extension a file of type `mime` is named with, or None for a type
/// the table doesn't know.
pub fn ext_of_type(mime: &str) -> Option<&'static str> {
    let t = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    TYPES.iter().find(|(_, m)| *m == t).map(|(e, _)| *e).or_else(|| ALIASES.iter().find(|(m, _)| *m == t).map(|(_, e)| *e))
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
        assert_eq!(ext_of_type("audio/ogg; codecs=opus"), Some("ogg"));
        assert_eq!(ext_of_type("application/x-thing"), None);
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
}
