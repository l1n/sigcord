//! A voice message: recorded, looked over and played (`voice_note` has
//! what goes wrong with the microphone, `spoken` what a screen reader says).

use crate::lang::{self, Word};
use crate::{tr, word};

words! {
    // The computer's.
    record: Word = word!("Record a Voice Message", in "a button"),
    send: Word = word!("Send", in "a button: a voice message"),
    cancel: Word = word!("Cancel", in "a button: a voice message that's being recorded"),
    stop_recording: Word = word!("Stop Recording", in "a button: a voice message"),
    delete: Word = word!("Delete", in "a button: a voice message that was recorded and not sent"),
    play: Word = word!("Play", in "a button: a voice message"),
    stop: Word = word!("Stop", in "a button: a voice message that's playing"),
    pause: Word = word!("Pause", in "a button: a voice message that's playing"),
    save: Word = word!("Save voice message", in "a button"),
    voice_message: Word = word!("Voice message", in "on one, sent or only recorded so far"),

    // The phone's, whose button is held.
    hold: Word = word!("Hold to record a voice message", in "a button's tooltip"),
    hold_how: Word = word!("Hold the mic button to record, release to send."),
    hold_again: Word = word!("Hold the mic button to record a voice message."),
    mic_on: Word = word!("Microphone on. Hold the mic button to record.", in "once the phone asked whether sigcord may use the microphone"),
    mic_off: Word = word!("Microphone access is off. Turn it on in Settings to record.", in "Settings is the phone's own app"),
    release: Word = word!("Release to cancel", in "while a voice message is recorded and the finger is far to the left"),
    slide: Word = word!("‹ Slide left to cancel", in "while a voice message is recorded"),
    play_message: Word = word!("Play voice message", in "a button"),
    pause_message: Word = word!("Pause voice message", in "a button"),
}

/// One whose length isn't known, with its size.
pub fn sized(size: &str) -> String {
    lang::facts([tr!("Voice message", in "one whose length isn't known: its size is after it"), size])
}

/// The same for a screen reader.
pub fn sized_said(size: &str) -> String {
    lang::said([tr!("Voice message", in "one whose length isn't known: its size is after it").to_string(), size.to_string()])
}

pub fn not_played(why: &str) -> String {
    lang::because(tr!("Can’t play this voice message"), why)
}

pub fn not_recorded(why: &str) -> String {
    lang::because(tr!("Can’t record", in "a voice message"), why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((sized("12 KB"), sized_said("12 KB")), ("Voice message · 12 KB".into(), "Voice message, 12 KB".into()));
        assert_eq!(not_recorded("the disk is full"), "Can’t record: the disk is full");
    }
}
