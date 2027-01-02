//! Playing a video inside the app (see DESIGN.md, Videos and GIFs): the
//! rules every player follows, the limits on a received file, and the words
//! when it can't play here.
//!
//! The Mac and the phones play through their system's player. Linux has no
//! player every machine has, and Windows' own can't be tried where this is
//! built, so both use the one under here (feature `video`): our own reading
//! of MPEG-4 (`mp4.rs`), H.264 and HEVC decoded in Rust (`decode.rs`), the
//! picture made at the size it's drawn (`picture.rs`), the sound (AAC,
//! `sound.rs`), and the clock that keeps them together (`player.rs`). An
//! app gives it a sound output and draws the pictures.
//!
//! A received file is untrusted: its size, length, picture size and the
//! memory its pictures take are checked against the limits here before
//! anything is decoded.

use crate::lang::Word;
use crate::{tr, tr_n, word};
use crate::desktop_os::DesktopOs;

/// How to play.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Opts {
    /// From the start again at the end (Signal's GIFs).
    pub looping: bool,
    pub muted: bool,
    /// The pixels it's drawn at; none: its own.
    pub size: Option<(u32, u32)>,
    /// Turned upright first (a phone's video, recorded on its side).
    pub turned: bool,
}

/// Where a player is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub ready: bool,
    pub failed: bool,
    pub playing: bool,
    /// At the end (and not looping).
    pub ended: bool,
    pub muted: bool,
    /// Seconds in.
    pub position: f64,
    pub duration: Option<f64>,
}

/// What a video file is, read off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    /// Upright pixels.
    pub width: u32,
    pub height: u32,
    pub duration: Option<f64>,
    /// Stored on its side, with a turn to apply.
    pub turned: bool,
    /// The first frame, fitted to the size asked: (w, h, BGRA).
    pub poster: Option<(u32, u32, Vec<u8>)>,
}

// ------------------------------------------------------------- the rules

/// This close to the end is the end: a player's clock stops a frame or so
/// short of the length its file claims.
const AT_END: f64 = 0.05;

/// Whether a player at `position` has got to its end. A looping one never
/// does; one whose length isn't known yet hasn't.
pub fn ended(looping: bool, position: f64, duration: Option<f64>) -> bool {
    !looping && at_end(position, duration)
}

/// Whether a looping player that was asked to play has stopped at its end,
/// and so starts over.
pub fn starts_over(looping: bool, asked: bool, playing: bool, position: f64, duration: Option<f64>) -> bool {
    looping && asked && !playing && at_end(position, duration)
}

fn at_end(position: f64, duration: Option<f64>) -> bool {
    duration.is_some_and(|d| position >= d - AT_END)
}

/// The position shown: never past the end.
pub fn shown_position(position: f64, duration: Option<f64>) -> f64 {
    duration.map_or(position, |d| position.min(d))
}

/// The decode size for a box `w`×`h` points on a screen of `scale`: even
/// (NV12's halves), never bigger than the video, at least 2.
pub fn decode_size(box_pts: (f32, f32), scale: f32, video: Option<(u32, u32)>) -> (u32, u32) {
    let (mut w, mut h) = ((box_pts.0 * scale).round().max(2.) as u32, (box_pts.1 * scale).round().max(2.) as u32);
    if let Some((vw, vh)) = video.filter(|v| v.0 > 0 && v.1 > 0) {
        if w > vw || h > vh {
            (w, h) = (vw, vh);
        }
    }
    (w.max(2) & !1, h.max(2) & !1)
}

// ------------------------------------------------------------ the limits

/// The largest file our player opens: Signal's limit for an attachment.
pub const MOST_BYTES: u64 = crate::files::MAX_FILE_BYTES;
/// The longest video it plays: two hours, as a voice message's.
pub const MOST_MS: u64 = crate::voice_m4a::MOST_MS;
/// The largest picture it decodes, in pixels: H.264's and HEVC's level 5
/// (4096×2304; a phone's 4K is 3840×2160).
pub const MOST_PIXELS: u64 = 4096 * 2304;
/// The longest side of a picture.
pub const MOST_SIDE: u32 = 8192;
/// The memory the pictures a stream may ask to be kept for reference take.
pub const MOST_KEPT_BYTES: u64 = 256 << 20;

/// Whether a picture this big, keeping `kept` others (at `bytes` a sample),
/// is within the limits.
pub fn picture_fits(width: u32, height: u32, kept: u32, bytes: u32) -> bool {
    let pixels = u64::from(width) * u64::from(height);
    let one = pixels.saturating_mul(3) / 2 * u64::from(bytes.max(1));
    width > 0 && height > 0 && width.max(height) <= MOST_SIDE && pixels <= MOST_PIXELS && one.saturating_mul(u64::from(kept.max(1))) <= MOST_KEPT_BYTES
}

// ------------------------------------------------------------- the words

/// A picture's or a sound's format that isn't decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Format {
    /// By its own name, the same in every language.
    Named(&'static str),
    /// A kind of that one the decoder doesn't know, and its word for it
    /// (none for a sound's).
    Uncommon(&'static str, String),
    Protected,
    /// Only the sound's: the file doesn't say which.
    Mp3OrOldAac,
    /// Only the sound's.
    Uncompressed,
    Unknown,
}

/// Why a video can't play in the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Over [`MOST_BYTES`].
    TooBig,
    /// Over [`MOST_MS`].
    TooLong,
    /// Over [`MOST_PIXELS`], [`MOST_SIDE`] or [`MOST_KEPT_BYTES`]: its width
    /// and height.
    TooLarge(u32, u32),
    /// A format this player doesn't decode: "VP9", "WebM".
    Format(Format),
    /// Damaged, cut short before its first picture, or not a video.
    Damaged,
    /// The file couldn't be read.
    Unreadable,
}

impl Why {
    /// What the person is told where the video would play.
    pub fn say(&self) -> String {
        match self {
            Why::TooBig => tr!("This video is over {size} MB, too big to play here.", size = MOST_BYTES >> 20),
            Why::TooLong => tr_n!(hours = MOST_MS / 3_600_000, "This video is over {hours} hours long, too long to play here."),
            Why::TooLarge(w, h) => tr!("This video's picture is {width}×{height}, too large to play here.", width = w, height = h),
            Why::Format(Format::Named(name)) => tr!("This video is {format}, which doesn't play here.", in "{format} is a name: VP9", format = name),
            Why::Format(Format::Uncommon(name, what)) => tr!("This video is an uncommon kind of {format} ({what}), which doesn't play here.", in "{format} is a name: H.264", format = name),
            Why::Format(Format::Protected) => tr!("This video is copy-protected, which doesn't play here.").into(),
            Why::Format(_) => tr!("This video is in a format sigcord doesn't know, which doesn't play here.").into(),
            Why::Damaged => tr!("This video is damaged, so it can't play here.").into(),
            Why::Unreadable => tr!("This video's file couldn't be read.").into(),
        }
    }
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.say())
    }
}

/// Said after [`Why::say`] where the system's player can have it instead
/// (an ordinary video: not a GIF, never view-once).
pub const ELSEWHERE: Word = word!("Open it in your video player instead.", in "a video that doesn't play here");

/// [`ELSEWHERE`] on that desktop: a browser can only download it.
pub fn elsewhere(os: DesktopOs) -> &'static str {
    match os {
        DesktopOs::Web => tr!("Download it to play it.", in "a video"),
        _ => ELSEWHERE.text(),
    }
}

/// The button that does it.
pub fn elsewhere_button(os: DesktopOs) -> &'static str {
    match os {
        DesktopOs::Web => tr!("Download", in "a button on a video"),
        _ => tr!("Open in your video player", in "a button on a video"),
    }
}

/// The mute button of a video whose sound is in a format the player
/// doesn't decode.
pub fn no_sound(format: &Format) -> String {
    match format {
        Format::Named(name) => tr!("This video's sound is {format}, which doesn't play here", in "{format} is a name: Opus", format = name),
        Format::Uncommon(name, _) => tr!("This video's sound is an uncommon kind of {format}, which doesn't play here", in "{format} is a name: AAC", format = name),
        Format::Mp3OrOldAac => tr!("This video's sound is MP3 or an old kind of AAC, which doesn't play here").into(),
        Format::Uncompressed => tr!("This video's sound is uncompressed, which doesn't play here").into(),
        _ => tr!("This video's sound is in a format sigcord doesn't know, which doesn't play here").into(),
    }
}

/// The mute button where the computer has no sound output that opens.
pub const NO_OUTPUT: Word = word!("No sound output: this video plays silently");

#[cfg(any(test, feature = "video"))]
mod decode;
#[cfg(any(test, feature = "video"))]
mod mp4;
#[cfg(any(test, feature = "video"))]
mod picture;
#[cfg(any(test, feature = "video"))]
mod player;
#[cfg(any(test, feature = "video"))]
mod sound;

#[cfg(any(test, feature = "video"))]
pub use picture::Picture;
#[cfg(any(test, feature = "video"))]
pub use player::{decode_all, probe, OpenSound, Player, SoundOut};

#[cfg(test)]
mod tests;
