//! What a bot's part of a chat says: its commands while one is typed, the
//! form it asks us to fill in, and its cards (`options` has what's wrong
//! with what was typed; `server_words::commands` the page in a server's
//! settings).

use crate::lang::{self, Word};
use crate::{tr, word};
use super::Heading;

words! {
    keys: Word = word!("↑↓ to choose • tab or enter to pick • a bot's app answers while it's running", in "keys, under a list of a server's commands"),
    app: Word = word!("APP", in "a small mark: a command that one person's app answers, and not the server's bot"),
    built_in: Heading = Heading(word!("Built-in", in "a mark beside one of sigcord's own slash commands")),
    /// Over the bots' commands in a message's or a member's menu.
    apps: Heading = Heading(word!("Apps", in "a heading: bots' commands")),
    form: Word = word!("Form", in "a heading, for a bot's form that has no title"),
    submit: Word = word!("Submit", in "a button: sends a bot's form, filled in"),
    sending: Word = word!("Sending…", in "a bot's form"),
    send_picks: Word = word!("Send", in "a button: what was picked in a bot's menu of several"),
    join: Word = word!("Join", in "a button: an activity (a game or the like) that somebody started"),

    // Signal's link code, which somebody sent so another device can join.
    link_code: Word = word!("Link code", in "a heading over a code to scan: it links an app to somebody's Signal"),
    link_code_note: Word = word!("On your phone open Signal → Settings → Linked devices → Link new device, and scan this. It works for a minute or two after it was sent.", in "the words after Signal → are rows in Signal's own app"),
}

/// Over the commands that match what's typed after the slash; `typed` with
/// it, "/" alone for all.
pub fn heading(typed: &str) -> String {
    match typed.trim_start_matches('/') {
        "" => lang::capitals(tr!("Commands", in "a heading: those of a server's bots")).into(),
        _ => lang::capitals(&tr!("Commands matching {typed}", in "a heading; {typed} begins with a slash: /wea")).into(),
    }
}

/// What's wrong with a command's values so far, and how they're typed.
pub fn problem(problem: &str) -> String {
    lang::facts([problem, tr!("type name: value, or the values in order", in "how a command's values are typed, after what's wrong with them")])
}

/// Beside a command one person's own app answers.
pub fn answers_as_you(app: &str) -> String {
    lang::facts([app, tr!("answers here as you", in "after the name of an app that answers a command: its answer is posted under your name")])
}

/// The same, while it's filled in.
pub fn goes_to(app: &str) -> String {
    tr!("Goes to {app} privately. Its answer is posted here under your name.", in "a command that an app answers")
}

/// The option being filled in: its name bold, what it takes and what it's
/// for.
pub fn option(name: &str, kind: &str, about: &str) -> lang::Line {
    let what = tr!("{option} {kind}", in "an option of a bot's command, and what it takes: city text", option = lang::bold(name));
    lang::Line::marked(&match about.trim() {
        "" => what,
        about => tr!("{option} — {about}", in "an option of a bot's command with what it takes (city text), and the bot's words for it", option = what),
    })
}

/// Over a bot's form: whose it is.
pub fn form_from(bot: &str, server: &str) -> String {
    tr!("From {bot}, a bot in {server}. Never give a form your Signal PIN or a password.", in "over a form that a bot asks you to fill in")
}

/// Which channel the form is about.
pub fn form_in(channel: &str) -> String {
    tr!("In #{channel}", in "over a form that a bot asks you to fill in")
}

/// An activity's card: whose it is, and the site it opens.
pub fn activity(app: &str, site: &str) -> String {
    lang::facts([tr!("An activity by {app}", in "a game or the like that somebody started").as_str(), site])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_lines() {
        assert_eq!((heading("/"), heading("/wea")), ("COMMANDS".into(), "COMMANDS MATCHING /WEA".into()));
        assert_eq!(problem("city is needed"), "city is needed · type name: value, or the values in order");
        assert_eq!((option("city", "text", "").plain(), option("city", "text", "Where").plain()), ("city text".into(), "city text — Where".into()));
        assert_eq!(activity("Owl Games", "owl.example"), "An activity by Owl Games · owl.example");
        assert_eq!(answers_as_you("Weather"), "Weather · answers here as you");
    }
}
