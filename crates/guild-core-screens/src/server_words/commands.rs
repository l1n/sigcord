//! Slash Commands, by the bot that answers them: who may use each, and
//! where.

use super::Heading;
use crate::lang::Word;
use crate::{tr, tr_n, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub intro: Word,
    pub none: Word,
    /// The phone's, which has no room to say how a bot is run.
    pub how: Word,
    pub none_how: Word,
    pub on_messages: Word,
    pub on_members: Word,
    pub remove: Word,
    pub roles_heading: Heading,
    pub everyone: Word,
    pub only_roles: Word,
    pub channels_heading: Heading,
    pub everywhere: Word,
    pub only_channels: Word,
}

pub const WORDS: Words = Words {
    intro: word!("Typing / in a message offers these. A member's guild-admind registers and answers them (guild-admind --command NAME=PROGRAM), while it runs."),
    none: word!("No commands yet.", in "bots' slash commands"),
    how: word!("Type / in a channel to use one. It's sent as an ordinary message, and the bot's app answers with a reply. Each person can use 5 a minute.", in "over the list of bots' slash commands"),
    none_how: word!("No commands yet. A bot account with Manage webhooks adds its own; it needs its app running to answer them.", in "bots' slash commands"),
    on_messages: word!("on messages", in "a tag: what a bot's command is used on"),
    on_members: word!("on members", in "a tag: what a bot's command is used on"),
    remove: word!("Remove Commands", in "a button: a bot's"),
    roles_heading: Heading(word!("Roles", in "a heading: who can use a bot's command")),
    everyone: word!("Everyone can use it. Pick roles to allow only them.", in "a bot's command"),
    only_roles: word!("Only these roles can use it, and whoever can manage commands.", in "a bot's command"),
    channels_heading: Heading(word!("Channels", in "a heading: where a bot's command can be used")),
    everywhere: word!("Usable in every channel. Pick channels to allow only them.", in "a bot's command"),
    only_channels: word!("Only in these channels.", in "a bot's command"),
};

/// Once they're gone, on the phone.
pub fn removed(bot: &str) -> String {
    tr!("Removed {name}'s commands.", in "a bot's slash commands", name = bot)
}

/// Beside a bot's name.
pub fn count(n: usize) -> String {
    tr_n!(n, "1 command", "{n} commands")
}
