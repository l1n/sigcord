//! Videos and GIFs played in the chat (see DESIGN.md, Videos and GIFs):
//! which received attachments the apps' own players take, and what the
//! file the player reads is called.
//!
//! Signal sends a GIF as a silent MP4 with its GIF flag set; the apps loop
//! it, muted, in the chat. Any other video gets a poster and plays when
//! tapped. A real GIF file is a picture: the apps' image code animates it.
//! Nothing here asks the sender's file name: the type decides, so a file
//! called `x.command` can't choose what reads it.

use crate::backend::Attachment;
use serde::{Deserialize, Serialize};

/// What an attachment is, for drawing it in the chat: each app draws the
/// kind core names, so one file can't be a picture on one and a file on
/// the other. By its type and Signal's flags alone, never its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A voice message: its own player.
    Voice,
    /// Signal's GIF: a video looped silently ([`Play::Gif`]).
    Gif,
    /// A video: a poster, played when tapped ([`Play::Video`]).
    Video,
    /// A picture both apps draw: PNG, JPEG, GIF (animated in place), WebP
    /// or BMP.
    Picture,
    /// Anything else: a file to open or save.
    File,
}

/// The pictures every app can draw, by type. HEIC and SVG aren't among
/// them: Flutter can't draw them everywhere, so they're files on both.
const PICTURES: &[&str] = &["image/png", "image/jpeg", "image/jpg", "image/gif", "image/webp", "image/bmp"];

/// What `a` is in the chat.
pub fn kind(a: &Attachment) -> Kind {
    if a.voice {
        return Kind::Voice;
    }
    match play_kind(a) {
        Some(Play::Gif) => return Kind::Gif,
        Some(Play::Video) => return Kind::Video,
        None => {}
    }
    let t = a.content_type.trim().to_ascii_lowercase();
    if PICTURES.contains(&t.split(';').next().unwrap_or("").trim()) {
        Kind::Picture
    } else {
        Kind::File
    }
}

/// How the chat plays an attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// Signal's GIF: a video looped silently, playing while it's on screen.
    Gif,
    /// A video: a poster, its length and ▶; it plays with sound and controls.
    Video,
}

/// Whether, and how, the chat's player takes `a`. Voice messages have a
/// player of their own; real GIF images are pictures.
pub fn play_kind(a: &Attachment) -> Option<Play> {
    if a.voice || player_ext(&a.content_type).is_none() {
        return None;
    }
    Some(if a.gif { Play::Gif } else { Play::Video })
}

/// The extension a player's copy of a video gets, from its type alone:
/// players (AVFoundation above all) pick their reader by it. Other types
/// aren't played.
pub fn player_ext(content_type: &str) -> Option<&'static str> {
    let t = content_type.trim().to_ascii_lowercase();
    Some(match t.split(';').next().unwrap_or("").trim() {
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/x-m4v" => "m4v",
        "video/3gpp" => "3gp",
        "video/webm" => "webm",
        _ => return None,
    })
}

/// "0:07", "1:02:03": a video's length, as Signal shows it on the poster.
pub use crate::fmt::clock;

/// Videos fetched for their poster without asking, up to this size, as
/// Signal's auto-download of media; bigger ones wait for a click or tap.
pub const AUTO_FETCH_BYTES: u64 = 25 * 1024 * 1024;

/// The largest GIF kept as a favourite.
pub const MAX_GIF_BYTES: u64 = 25 * 1024 * 1024;

/// The extension `a` is kept under as a favourite GIF: a GIF image, or a
/// looping video Signal marks as one (MP4, WebP); None for anything else.
pub fn gif_ext(a: &Attachment) -> Option<&'static str> {
    match a.content_type.as_str() {
        "image/gif" => Some("gif"),
        "video/mp4" if a.gif => Some("mp4"),
        "image/webp" if a.gif => Some("webp"),
        _ => None,
    }
}

/// Whether `a` can be saved to our favourite GIFs: one [`gif_ext`] takes,
/// not too big to keep. Each such attachment of a message is offered
/// (`MessageActions::save_gifs`): the computer starred each, the phone
/// offered the first alone.
pub fn saveable_gif(a: &Attachment) -> bool {
    gif_ext(a).is_some() && a.size <= MAX_GIF_BYTES
}

/// Whether the "GIF" label goes on a GIF drawn `w` by `h`, with its letters
/// `text` high as they're drawn (the phone's text size counted): all of the
/// word, 6 clear of the edges on both sides, on no more than half the
/// picture's height. On a smaller one it was cut off, as "GI", and hid most
/// of the picture, which shows what it is by moving.
pub fn gif_label_fits(w: f32, h: f32, text: f32) -> bool {
    const CLEAR: f32 = 6.;
    // The word in bold, with its padding: 1.7 times as wide as its letters
    // are high in San Francisco and Roboto, and a line's height.
    let (wide, high) = (text * 1.7 + 10., text * 1.4 + 2.);
    w >= wide + 2. * CLEAR && h >= 2. * (high + CLEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(content_type: &str, gif: bool, voice: bool) -> Attachment {
        Attachment { id: "x".into(), content_type: content_type.into(), gif, voice, ..Default::default() }
    }

    #[test]
    fn signals_gif_flag_makes_a_video_loop() {
        assert_eq!(play_kind(&att("video/mp4", true, false)), Some(Play::Gif));
        assert_eq!(play_kind(&att("video/mp4", false, false)), Some(Play::Video));
        assert_eq!(play_kind(&att("video/quicktime", false, false)), Some(Play::Video));
        // A real GIF is a picture; the image code animates it.
        assert_eq!(play_kind(&att("image/gif", false, false)), None);
        assert_eq!(play_kind(&att("image/gif", true, false)), None);
        // A voice message has its own player.
        assert_eq!(play_kind(&att("audio/mp4", false, true)), None);
        assert_eq!(play_kind(&att("video/mp4", false, true)), None);
        assert_eq!(play_kind(&att("application/octet-stream", true, false)), None);
    }

    #[test]
    fn only_the_type_names_the_players_copy() {
        assert_eq!(player_ext("video/MP4"), Some("mp4"));
        assert_eq!(player_ext(" video/mp4; codecs=avc1 "), Some("mp4"));
        assert_eq!(player_ext("video/quicktime"), Some("mov"));
        assert_eq!(player_ext("video/3gpp"), Some("3gp"));
        for no in ["application/x-sh", "text/html", "video/x-msvideo", "image/gif", ""] {
            assert_eq!(player_ext(no), None, "{no}");
        }
    }

    #[test]
    fn the_type_and_flags_say_what_it_is() {
        let file = |ct: &str, name: &str| Attachment { id: "x".into(), content_type: ct.into(), file_name: Some(name.into()), ..Default::default() };
        assert_eq!(kind(&att("audio/aac", false, true)), Kind::Voice);
        assert_eq!(kind(&att("video/mp4", true, false)), Kind::Gif);
        assert_eq!(kind(&att("video/mp4", false, false)), Kind::Video);
        assert_eq!(kind(&att("image/gif", true, false)), Kind::Picture, "a real GIF animates as a picture");
        assert_eq!(kind(&att("IMAGE/JPEG", false, false)), Kind::Picture);
        assert_eq!(kind(&att("image/webp; q=1", false, false)), Kind::Picture);
        // Not by name, and not what neither app can draw.
        assert_eq!(kind(&file("application/octet-stream", "clip.mp4")), Kind::File);
        assert_eq!(kind(&file("application/octet-stream", "photo.jpg")), Kind::File);
        assert_eq!(kind(&file("", "photo.png")), Kind::File);
        assert_eq!(kind(&att("image/heic", false, false)), Kind::File);
        assert_eq!(kind(&att("image/svg+xml", false, false)), Kind::File);
        assert_eq!(kind(&att("audio/mpeg", false, false)), Kind::File, "audio without the voice flag is a file");
    }

    #[test]
    fn the_gif_label_fits_whole_or_isnt_there() {
        // The demo's owl on the computer; the least a phone shows one at.
        assert!(!gif_label_fits(32., 32., 12.));
        assert!(gif_label_fits(128., 128., 11.));
        // Too narrow for the word, or too low.
        assert!(!gif_label_fits(40., 300., 12.) && gif_label_fits(60., 300., 12.));
        assert!(!gif_label_fits(300., 40., 12.) && gif_label_fits(300., 60., 12.));
        // Large text needs more of it.
        assert!(!gif_label_fits(128., 90., 33.) && gif_label_fits(128., 128., 33.));
    }

    #[test]
    fn gifs_that_can_be_saved() {
        assert_eq!(gif_ext(&att("image/gif", false, false)), Some("gif"));
        assert_eq!(gif_ext(&att("video/mp4", true, false)), Some("mp4"));
        assert_eq!(gif_ext(&att("image/webp", true, false)), Some("webp"));
        assert_eq!(gif_ext(&att("video/mp4", false, false)), None, "a plain video");
        assert_eq!(gif_ext(&att("image/png", false, false)), None);
        assert!(saveable_gif(&att("image/gif", false, false)));
        let big = Attachment { size: MAX_GIF_BYTES + 1, ..att("image/gif", false, false) };
        assert!(!saveable_gif(&big), "too big to keep");
    }

    #[test]
    fn lengths_read_as_signals() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(4_000), "0:04");
        assert_eq!(clock(4_499), "0:04");
        assert_eq!(clock(62_000), "1:02");
        assert_eq!(clock(3_723_000), "1:02:03");
    }
}
