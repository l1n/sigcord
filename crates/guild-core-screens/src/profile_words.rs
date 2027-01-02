//! My Profile (our Signal profile), and our status: what both apps say
//! there (see DESIGN.md, Shared logic). They had it twice: the computer in
//! Discord's Title Case ("Change Photo", "Set Custom Status"), which both
//! have now, the phone in sentence case; and two ways of saying who sees a
//! profile, what happens to its photo, and that it was saved. The rules,
//! and why a profile isn't taken, are my_profile.rs's; the states, and when
//! a status clears, presence.rs's.

use crate::lang::Word;
use crate::{tr, word};
use serde::{Serialize, Serializer};

#[derive(Serialize)]
pub struct Words {
    // My Profile.
    pub about_profile: Word,
    pub change_photo: Word,
    pub add_photo: Word,
    pub remove_photo: Word,
    pub about_photo: Word,
    pub photo_goes: Word,
    pub first_name: Word,
    pub last_name: Word,
    pub about: Word,
    pub emoji: Word,
    pub saved: Word,
    /// A phone's crop of a picked photo.
    pub crop: Word,
    pub use_photo: Word,
    // Our status.
    pub your_status: Word,
    pub share: Word,
    pub about_sharing: Word,
    pub set_status: Word,
    pub status_title: Word,
    pub clear_status: Word,
    pub happening: Word,
    #[serde(serialize_with = "in_capitals")]
    pub clear_after: Word,
    // Somebody's card.
    #[serde(serialize_with = "in_capitals")]
    pub about_me: Word,
    pub message: Word,
}

pub const WORDS: Words = Words {
    about_profile: word!("Your Signal profile. Everyone you chat with on Signal sees it, here and in the Signal apps."),
    change_photo: word!("Change Photo", in "a button: your profile's"),
    add_photo: word!("Add Photo", in "a button: to your profile"),
    remove_photo: word!("Remove Photo", in "a button: your profile's"),
    about_photo: word!("Your photo is cropped square and saved again at most 640 px, so location and camera details in the file aren’t sent."),
    photo_goes: word!("The photo will be removed when you save."),
    first_name: word!("First name (required)", in "over or in the box for it"),
    last_name: word!("Last name (optional)", in "over or in the box for it"),
    about: word!("About", in "over the box for a few words about yourself, in your profile"),
    emoji: word!("Emoji", in "over or in the box for an emoji of yours: your profile's, or your status's"),
    saved: word!("Profile saved. Your phone and other devices will update too."),
    crop: word!("Move and scale", in "a page's title: the part of a picture that's used"),
    use_photo: word!("Use photo", in "a button: the part of the picture shown becomes your photo"),
    your_status: word!("Your status", in "over what you say of yourself: online or not, and a few words"),
    share: word!("Share my status", in "a setting: whether your servers see that you're online"),
    about_sharing: word!("Tells your servers when you’re online. Signal itself never shows this."),
    set_status: word!("Set Custom Status", in "a button: a few words of your own beside your name"),
    status_title: word!("Set a Custom Status", in "a window's title: a few words of your own beside your name"),
    clear_status: word!("Clear Status", in "a button: takes the words beside your name away"),
    happening: word!("What's happening?", in "over or in the box for your custom status"),
    clear_after: word!("Clear after", in "over the times after which your custom status goes"),
    about_me: word!("About me", in "over what somebody says of themselves in their profile"),
    message: word!("Message", in "a button on somebody's card: opens your chat with them"),
};

/// A small heading, as a phone gets it: in capitals where the language has
/// them, which Dart can't tell.
fn in_capitals<S: Serializer>(w: &Word, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::lang::capitals(w.text()))
}

/// Our profile couldn't be read.
pub fn not_loaded(why: &str) -> String {
    tr!("Couldn't load your profile: {why}")
}

/// When our custom status goes; `when` is a time ("Today at 11:59 PM").
pub fn clears(when: &str) -> String {
    tr!("Clears {when}", in "your custom status: Clears Today at 11:59 PM")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn in_english() {
        assert_eq!(not_loaded("offline"), "Couldn't load your profile: offline");
        assert_eq!(clears("Today at 11:59 PM"), "Clears Today at 11:59 PM");
        assert_eq!((&json!(WORDS)["about_me"], &json!(WORDS)["clear_after"]), (&json!("ABOUT ME"), &json!("CLEAR AFTER")));
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!(WORDS)), 23);
        assert_eq!(all_whole(|| json!([not_loaded("offline"), clears("tonight")])), 2);
    }
}
