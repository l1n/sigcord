//! Pictures, videos and files: in a message, full size, and saved. The
//! computer has a key for each of the viewer's buttons and says it
//! (`with_key`). "Try again" words are where something didn't load.

use super::with_key;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};

words! {
    // Full size.
    loading: Word = word!("Loading…", in "a picture or a video"),
    not_loaded: Word = word!("Couldn't load this picture"),
    not_full: Word = word!("Couldn't load the full-size picture"),
    retry: Word = word!("Retry", in "a button: a picture that didn't load"),
    open_link: Word = word!("Open link", in "a button: the link a picture belongs to"),
    zoom_in: Word = word!("Zoom in", in "a button over a picture"),
    zoom_out: Word = word!("Zoom out", in "a button over a picture"),
    fit: Word = word!("Fit", in "a button over a picture, and how large it's drawn: all of it is seen"),
    copy_picture: Word = word!("Copy picture", in "a button over a picture"),
    copied: Word = word!("Copied", in "in place of Copy picture, once it was pressed"),
    save_as: Word = word!("Save…", in "a button over a picture or a video: asks where to"),
    save: Word = word!("Save", in "a button over a picture: among the phone's own"),
    share: Word = word!("Share", in "a button: gives a picture, a video or a file to another app"),
    in_viewer: Word = word!("Open in your picture viewer", in "a button on a picture"),
    close: Word = word!("Close", in "a button: a picture shown large"),
    previous: Word = word!("Previous", in "a button: the picture before this one"),
    next: Word = word!("Next", in "a button: the picture after this one"),
    saved_ios: Word = word!("Saved to Photos", in "a picture; Photos is the iPhone's app"),
    saved_android: Word = word!("Saved to Pictures/sigcord", in "a picture; Pictures/sigcord is a folder"),

    // Videos.
    play: Word = word!("Play", in "a button: a video"),
    pause: Word = word!("Pause", in "a button: a video"),
    mute: Word = word!("Mute", in "a button: a video's sound"),
    unmute: Word = word!("Unmute", in "a button: a video's sound"),
    not_played: Word = word!("Couldn't play this video"),
    gif_still: Word = word!("Play GIF (Reduce Motion is on)", in "a button; Reduce Motion is a setting of the system's"),
    video_not_opened: Word = word!("Couldn't open the video", in "in the computer's own player; why is after it"),
    image_not_opened: Word = word!("Couldn't open the image", in "in the computer's own viewer; why is after it"),
    save_it: Word = word!("This video can't be played here: save it"),
    video: Word = word!("Video", in "on a video whose length isn't known"),

    // In a message.
    open: Word = word!("Open", in "a button: a file, in another app"),
    not_image: Word = word!("Couldn’t load the image", in "under the name of a file that is a picture"),
    cant_show: Word = word!("Can’t show this image", in "under the name of a file that is a picture"),
    more: Word = word!("More", in "a button: what else can be done with a file in a list"),
    unreachable: Word = word!("Can’t load on this network", in "in place of a picture"),
    tap_to_retry: Word = word!("Tap to retry", in "in place of a picture"),
    unreachable_said: Word = word!("Can’t load this picture on this network. Tap to retry"),

    // View once.
    opens_once: Word = word!("Opens once", in "under a photo or video that can be seen one time, by you"),
    view_once: Word = word!("View once", in "under a photo or video you sent: it can be seen one time"),
    view_once_on: Word = word!("View once: on", in "a switch on a photo or video that waits to be sent: it can be opened one time"),
    view_once_off: Word = word!("View once: off", in "a switch on a photo or video that waits to be sent: it can be opened one time"),
    once_photo: Word = word!("View-once photo", in "a message in a notification or quoted: it can be seen once"),
    once_video: Word = word!("View-once video", in "a message in a notification or quoted: it can be seen once"),
    hidden: Word = word!("Hidden while your screen is being recorded or shared", in "in place of a photo that can be seen once"),
}

/// The computer's buttons over a picture or a video, each with its key.
pub fn close_tip() -> String {
    // Not translated: as the key is marked.
    with_key(WORDS.close.text(), "Esc")
}

pub fn play_tip(playing: bool) -> String {
    with_key(if playing { WORDS.pause } else { WORDS.play }.text(), tr!("Space", in "the key on a keyboard"))
}

pub fn mute_tip(muted: bool) -> String {
    with_key(if muted { WORDS.unmute } else { WORDS.mute }.text(), "M")
}

/// The button that saves `file`.
pub fn save(file: &str) -> String {
    tr!("Save {file}", in "a button: a file, by its name")
}

/// The phone's, which gives it to another app.
pub fn share(file: &str) -> String {
    tr!("Share {file}", in "a button: gives a file, by its name, to another app")
}

/// The cross on a file that waits to be sent.
pub fn remove(file: &str) -> String {
    crate::spoken::does(crate::spoken::Does::Remove, file)
}

/// A picture as a screen reader says it, by its name.
pub fn picture(name: &str) -> String {
    tr!("Image {name}", in "what a screen reader says for a picture, by its file's name")
}

/// A video, with how long it is where that's known ("1:20").
pub fn video(name: &str, length: Option<&str>) -> String {
    lang::said([tr!("Video {name}", in "what a screen reader says for a video, by its file's name"), length.unwrap_or_default().to_string()])
}

/// Which of several pictures is shown: "2 of 5".
pub fn nth(at: usize, of: usize) -> String {
    tr!("{at} of {all}", in "which one of several pictures this is: 2 of 5", all = of)
}

/// What somebody did with `file` didn't work, and why.
pub fn not_saved(file: &str, why: &str) -> String {
    lang::because(&tr!("Couldn't save {file}"), why)
}

/// Several files, given by another app.
pub fn files(n: usize) -> String {
    tr_n!(n, "1 file", "{n} files")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((close_tip(), play_tip(true), mute_tip(true)), ("Close (Esc)".into(), "Pause (Space)".into(), "Unmute (M)".into()));
        assert_eq!((video("owl.mp4", Some("1:20")), video("owl.mp4", None)), ("Video owl.mp4, 1:20".into(), "Video owl.mp4".into()));
        assert_eq!(not_saved("owl.png", "the disk is full"), "Couldn't save owl.png: the disk is full");
        assert_eq!(nth(2, 5), "2 of 5");
    }
}
