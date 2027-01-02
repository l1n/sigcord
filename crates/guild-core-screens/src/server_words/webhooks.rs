//! Webhooks: a server's list of them, making one, and its URL, which
//! shows once. What a webhook's row says is `views`' (`WebhookView`).
//!
//! The computer's words, which say more, in Discord's casing. The phone
//! said "Webhook URL" over the one just made, the computer "Webhook
//! Ready".

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub new: Word,
    pub create: Word,
    pub none: Word,
    pub delete: Word,
    /// On a button beside one.
    pub delete_short: Word,
    pub no_hosts: Word,
    pub about: Word,

    pub name: Word,
    pub name_heading: Heading,
    pub name_hint: Word,
    pub channel: Word,
    pub channel_heading: Heading,
    pub host: Word,
    pub host_heading: Heading,
    pub host_note: Word,
    pub creating: Word,

    pub ready: Word,
    pub ready_note: Word,
    pub copy: Word,
    pub copied: Word,
    pub url_copied: Word,
    pub once: Word,
    pub no_url: Word,
    /// The tag beside a webhook's or a bot's name.
    pub tag: Word,
}

pub const WORDS: Words = Words {
    new: word!("New Webhook", in "a button, and the title of its form"),
    create: word!("Create Webhook", in "a button"),
    none: word!("No webhooks yet."),
    delete: word!("Delete Webhook", in "a button"),
    delete_short: crate::asks::DELETE,
    no_hosts: word!("Nobody in this server hosts webhooks yet. A member needs to run guild-admind with --webhooks on an always-on machine with a public address."),
    about: word!("Lets another service post into a channel, under the webhook's name. A member's always-on guild-admind receives the posts and passes them on."),

    name: word!("Name", in "a box: a webhook's"),
    name_heading: Heading(word!("Name", in "a box: a webhook's")),
    name_hint: word!("e.g. Build Bot", in "an empty box: a webhook's name"),
    channel: word!("Channel", in "a box: where a webhook posts"),
    channel_heading: Heading(word!("Channel", in "a box: where a webhook posts")),
    host: word!("Hosted by", in "a box: whose program takes a webhook's posts"),
    host_heading: Heading(word!("Hosted by", in "a box: whose program takes a webhook's posts")),
    host_note: word!("Whose guild-admind takes its posts", in "under Hosted by: a webhook"),
    creating: word!("Creating…", in "a webhook"),

    ready: word!("Webhook Ready", in "a heading, over its address"),
    ready_note: word!("Services post to this URL, the way they post to a Discord webhook (JSON with content, and optionally username)."),
    copy: word!("Copy", in "a button: a webhook's address"),
    copied: word!("Copied", in "on the Copy button, once a webhook's address was copied"),
    url_copied: word!("Webhook URL copied."),
    once: word!("Copy it now: it won't be shown again. Anyone with it can post here, so keep it secret.", in "a webhook's address"),
    no_url: word!("Its host hasn't said where it takes posts yet.", in "a webhook"),
    tag: super::discovery::WORDS.app_tag,
};

/// Over the list: what they're for, and what takes their posts.
pub fn intro(hosted: bool) -> String {
    let passes = if hosted { tr!("A member's always-on guild-admind takes the posts and passes them on.", in "webhooks") } else { WORDS.no_hosts.text() };
    lang::sentences([tr!("Other services can post into a channel through a webhook URL."), passes])
}

pub fn posts_go_to(url: &str) -> String {
    tr!("Posts go to {address}", in "a webhook", address = url)
}

/// Whoever hosts the webhook a post came through: a button to their card.
pub fn view_host(name: &str) -> String {
    tr!("View {name}", in "a button: opens somebody's card")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_the_list() {
        assert_eq!(intro(true), "Other services can post into a channel through a webhook URL. A member's always-on guild-admind takes the posts and passes them on.");
        assert!(intro(false).contains("Nobody in this server hosts webhooks yet."));
    }
}
