//! A server's template: copying, saving or sharing it, and making a server
//! from one. What's in a template, and why one can't be read, are
//! `template`'s.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    // The settings' page.
    pub intro: Word,
    pub copy: Word,
    pub copied: Word,
    pub copied_notice: Word,
    pub save_as: Word,
    pub share: Word,

    // A server from one.
    pub create_title: Word,
    pub create_intro: Word,
    pub template: Word,
    pub template_heading: Heading,
    pub paste: Word,
    pub open_file: Word,
    pub open_title: Word,
    pub empty_hint: Word,
    pub empty_hint_phone: Word,
    pub name_note: Word,
    pub create: Word,
    /// The phone, which hasn't counted them.
    pub creating_each: Word,
}

pub const WORDS: Words = Words {
    // The settings' page.
    intro: word!("A template is this server's shape: channels, categories, roles, permissions, AutoMod and rules. Not its members, messages or emoji. Anyone can make a new server from it with + → Create from Template."),
    copy: word!("Copy Template", in "a button"),
    copied: word!("Copied", in "on the Copy Template button, once it was copied"),
    copied_notice: word!("Template copied."),
    save_as: word!("Save as File…", in "a button: a server's template"),
    share: word!("Share Template", in "a button"),

    // A server from one.
    create_title: word!("Create from Template", in "a heading, and what opens it: a server"),
    create_intro: word!("A template brings channels, categories, roles, permissions, AutoMod and rules. Not members, messages or emoji."),
    template: word!("Template", in "a box: the text of a server's template"),
    template_heading: Heading(word!("Template", in "a box: the text of a server's template")),
    paste: word!("Paste", in "a button: what was copied goes into the box for a template"),
    open_file: word!("Open File…", in "a button: a server's template"),
    open_title: word!("Open Template", in "over the window where a file is picked"),
    empty_hint: word!("Paste a template someone shared, or open a .json file."),
    empty_hint_phone: word!("Paste a template someone shared."),
    name_note: word!("Empty keeps the template's name", in "under the box for a new server's name"),
    create: word!("Create Server", in "a button"),
    creating_each: word!("Making a Signal group for each channel…"),
};

/// While Signal makes a group for each channel.
pub fn creating(groups: usize) -> String {
    tr_n!(n = groups, "Creating 1 Signal group for the channels…", "Creating {n} Signal groups for the channels…")
}

pub fn creating_note(secs: u64) -> String {
    tr!("Each channel is its own Signal group, made one at a time. {time} so far.", in "making a server", time = crate::fmt::short_duration(secs))
}

pub fn not_made(why: &str) -> String {
    lang::because(tr!("Couldn't create the server"), why)
}

pub fn unreadable(file: &str, why: &str) -> String {
    lang::because(&tr!("Couldn't read {file}", in "a file with a server's template"), why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn making_one() {
        assert_eq!(creating(1), "Creating 1 Signal group for the channels…");
        assert_eq!(creating(4), "Creating 4 Signal groups for the channels…");
        assert!(creating_note(4).ends_with("made one at a time. 4s so far."));
    }
}
