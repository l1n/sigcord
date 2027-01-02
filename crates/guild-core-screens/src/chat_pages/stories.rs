//! Stories: their list, one shown large, and the page that makes one
//! (`story_compose` has its choices, `asks` its questions, the engine whose
//! a story is, how old and who saw it).
//!
//! Where the apps said one thing in two ways, one is left: Turn Off
//! Stories, Photo or Video, Send Story, Unhide story (Signal's) and Delete
//! for everyone are the computer's; that there are none yet is the phone's,
//! which is true with hidden ones as well.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};

words! {
    // The list.
    title: Word = word!("Stories", in "the page with your friends' stories, and the button that opens it"),
    mine: Word = word!("My Stories", in "your own, over them or in place of a name"),
    add: Word = word!("Add a story", in "a button"),
    /// The phone's, under [`Words::add`].
    add_note: Word = word!("A photo, video or text, for 24 hours", in "under: Add a story"),
    none: Word = word!("No new stories. Stories from your Signal connections and groups show here."),
    hidden: Word = word!("Hidden stories", in "a heading over them, which opens and closes"),
    hide: Word = word!("Hide story", in "in a menu: whoever it's from, their stories move to the hidden ones"),
    unhide: Word = word!("Unhide story", in "in a menu: whoever it's from, their stories are in the list again"),
    /// A screen reader, where others see the ring.
    unseen: Word = word!("new", in "a screen reader, after whose stories they are: one you haven't seen"),
    /// The computer's, beside the list.
    click: Word = word!("Click a story to view it"),

    // On and off.
    turn_off: Word = word!("Turn Off Stories", in "a button"),
    turn_on: Word = word!("Turn On Stories", in "a button"),
    off: Word = word!("Stories are off"),
    off_about: Word = word!("Turn them on to share photos, videos and text that disappear after 24 hours, and to see your connections’ stories.", in "under: Stories are off"),
    /// The computer's settings.
    heading: Heading = Heading(word!("Stories", in "the page with your friends' stories, and the button that opens it")),
    switch: Word = word!("Share & view stories", in "a switch"),
    switch_about: Word = word!("Signal's stories: photos, videos and text that disappear after 24 hours. Your phone has the same setting.", in "under the switch: Share & view stories"),

    // One, shown large.
    gone: Word = word!("This story is no longer available"),
    photo_not_loaded: Word = word!("Couldn't load this photo"),
    reply: Word = word!("Reply", in "in the empty box under a story"),
    reply_sent: Word = word!("Reply sent", in "to a story"),
    reaction_sent: Word = word!("Reaction sent", in "to a story"),
    delete: Word = word!("Delete for everyone", in "a button on your own story"),
    deleted: Word = word!("Story deleted"),
    /// At the end of a caption that's cut.
    more_after: Word = word!("...Read more", in "after the first lines of a long text under a photo: shows all of it"),
    more: Word = word!("Read more", in "a button: the whole of a long text under a photo"),
    less: Word = word!("Read less", in "a button: a long text under a photo is cut short again"),
    previous: Word = word!("Previous", in "a button: the story before this one"),
    next: Word = word!("Next", in "a button: the story after this one"),
    views: Word = word!("Views", in "who saw your story: a heading, and the button that opens it"),
    views_off: Word = word!("Enable view receipts to see who's viewed your stories.", in "under your story; view receipts are a setting of Signal's"),

    // Making one.
    new: Word = word!("New story", in "a title: the page that makes one"),
    text: Word = word!("Text", in "a button: a story that's only words"),
    file: Word = word!("Photo or Video", in "a button: a story from one of yours"),
    /// The system's file dialog's button.
    choose: Word = word!("Choose", in "a button: takes the file that's picked"),
    kinds: Word = word!("A story is a photo, a video or text."),
    file_heading: Heading = Heading(word!("File", in "a heading over the photo or video of a new story")),
    text_heading: Heading = Heading(word!("Text", in "a heading over the words of a new story")),
    caption: Heading = Heading(word!("Caption", in "a heading over the box for what's under a photo")),
    style: Heading = Heading(word!("Style", in "a heading over the kinds of letters a story can have")),
    background: Heading = Heading(word!("Background", in "a heading over the colors to put behind a story's words")),
    text_color: Heading = Heading(word!("Text color", in "a heading over the colors a story's words can have")),
    text_background: Heading = Heading(word!("Text background", in "a heading over what's right behind a story's words: nothing, or a box")),
    to: Heading = Heading(word!("Send to", in "a heading over those who can get a new story")),
    send: Word = word!("Send Story", in "a button"),
    sending: Word = word!("Sending…", in "in place of: Send Story"),
    sent: Word = word!("Story sent"),
}

/// The button's tip: how many people or groups have one you haven't seen.
pub fn button(unseen: usize) -> String {
    match unseen {
        0 => WORDS.title.to_string(),
        n => lang::facts([WORDS.title.text().to_string(), tr_n!(n, "1 new", "{n} new", in "stories you haven't seen, after the word Stories")]),
    }
}

/// Under My Stories on the computer: how many, and how old the last is.
pub fn mine_line(n: usize, last: &str) -> String {
    match n {
        0 => WORDS.add.to_string(),
        1 => last.to_string(),
        n => lang::facts([tr_n!(n, "1 story", "{n} stories"), last.to_string()]),
    }
}

/// Over the hidden ones on the computer.
pub fn hidden_heading(n: usize) -> String {
    lang::capitals(&lang::headed(WORDS.hidden.text(), n)).into_owned()
}

/// Under a story: its replies; none for none.
pub fn replies(n: usize) -> Option<String> {
    (n > 0).then(|| tr_n!(n, "1 reply", "{n} replies", in "under a story"))
}

/// The phone's button that steps through what's behind a story's words.
pub fn text_background(now: &str) -> String {
    tr!("Text background: {kind}", in "a button in making a story; {kind} is None, Background or Inverse", kind = now)
}

pub fn not_sent(why: &str) -> String {
    lang::because(tr!("Couldn't send", in "a story, before why"), why)
}

pub fn not_replied(why: &str) -> String {
    lang::because(tr!("Couldn't send the reply", in "to a story, before why"), why)
}

pub fn not_reacted(why: &str) -> String {
    lang::because(tr!("Couldn't send the reaction", in "to a story, before why"), why)
}

pub fn not_deleted(why: &str) -> String {
    lang::because(tr!("Couldn't delete the story", in "before why"), why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn its_lines() {
        assert_eq!((button(0), button(1), button(3)), ("Stories".into(), "Stories · 1 new".into(), "Stories · 3 new".into()));
        assert_eq!((mine_line(0, ""), mine_line(1, "5m"), mine_line(2, "5m")), ("Add a story".into(), "5m".into(), "2 stories · 5m".into()));
        assert_eq!(hidden_heading(2), "HIDDEN STORIES — 2");
        assert_eq!((replies(0), replies(1), replies(3)), (None, Some("1 reply".into()), Some("3 replies".into())));
        assert_eq!(text_background("None"), "Text background: None");
        assert_eq!(not_replied("This story takes no replies."), "Couldn't send the reply: This story takes no replies.");
        assert_eq!((WORDS.text_color.text(), WORDS.to.text()), ("TEXT COLOR".into(), "SEND TO".into()));
    }

    #[test]
    fn made_up() {
        assert_eq!(all_whole(|| json!([replies(1), replies(3), text_background("None")])), 3);
        assert_eq!(all_whole(|| [button(3), mine_line(2, "[5m]")].iter().flat_map(|row| row.split(" · ")).collect()), 4);
        let before_why = || [not_sent("x"), not_replied("x"), not_reacted("x"), not_deleted("x")].iter().map(|s| s.split(": ").next().unwrap().to_string()).collect();
        assert_eq!(all_whole(before_why), 4);
    }
}
