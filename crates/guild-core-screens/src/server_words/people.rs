//! Bans, what moderators do to a member, and small things said of a
//! server's people and its place on the rail.

use super::Heading;
use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    // Bans.
    pub bans_note: Word,
    pub no_bans: Word,
    pub unban: Word,

    // A member's sheet.
    pub about: Heading,
    pub nickname_note: Word,
    pub time_out_note: Word,
    pub kick_note: Word,
    pub time_out_intro: Word,

    // The list of a server's members.
    pub members: Word,
    pub invite: Word,
    pub hide_list: Word,
    pub show_list: Word,

    // A box for one emoji.
    pub clear: Word,
    pub pick_emoji: Word,

    // The computer's Advanced settings, and bots' answers.
    pub advanced_heading: Heading,
    pub developer_mode: Word,
    pub developer_note: Word,
    pub send_picks: Word,
    pub dismiss_message: Word,
    pub only_you: Word,
}

pub const WORDS: Words = Words {
    // Bans.
    bans_note: word!("Banned people are taken out of every channel's Signal group and can't be invited back. Unbanning lets them be invited again; it doesn't add them back."),
    no_bans: word!("No bans. Banned people show up here."),
    unban: word!("Unban", in "a button"),

    // A member's sheet.
    about: Heading(word!("About", in "a heading: what somebody says of themselves")),
    nickname_note: word!("How they appear in this server", in "under Change Nickname"),
    time_out_note: word!("They can read, but not post or react", in "under Time Out"),
    kick_note: word!("Removes them from every channel's Signal group", in "under Kick"),
    time_out_intro: word!("They stay in every channel and can read, but our apps won't let them post or react until it ends."),

    // The list of a server's members.
    members: word!("Members", in "a heading, and a button: everybody in a server"),
    invite: word!("Invite", in "a button: people to the server"),
    hide_list: word!("Hide Member List", in "a button"),
    show_list: word!("Show Member List", in "a button"),

    // A box for one emoji.
    clear: word!("Clear", in "a button: empties the box for an emoji"),
    pick_emoji: word!("Pick an emoji", in "a button"),

    // The computer's Advanced settings, and bots' answers.
    advanced_heading: Heading(word!("Advanced", in "a heading: settings")),
    developer_mode: word!("Developer Mode", in "a setting"),
    developer_note: word!("Adds Copy ID items to right-click menus: servers, categories, channels, threads, messages, people, emoji and sticker packs. IDs only go to your clipboard. Only on this computer.", in "under Developer Mode"),
    send_picks: word!("Send", in "a button: what was ticked in a bot's menu"),
    dismiss_message: word!("Dismiss message", in "a button: a bot's answer that only you can see"),
    only_you: super::automod::WORDS.only_you,
};

/// The title over Time Out's lengths.
pub fn time_out_title(name: &str) -> String {
    tr!("Time out {name}", in "a heading over how long")
}

/// A server on the rail whose news is muted.
pub fn muted(server: &str) -> String {
    tr!("{server} (muted)", in "a server: its name, over its picture")
}
