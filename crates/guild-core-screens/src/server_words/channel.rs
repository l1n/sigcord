//! A channel's form (made or edited) and, on the phone, its sheet. The
//! kinds and their help are `channel_editor`'s, the lengths of slowmode
//! `choices`', the titles `menu_words`'.
//!
//! The computer's form explained each setting under it, the phone's in a
//! few words; the computer's explanations won, as they say what Signal's
//! own apps do, and the phone's short names.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, word};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub name: Word,
    pub name_heading: Heading,
    /// In its empty box, as channels are named.
    pub new_name: Word,
    pub name_hint: Word,
    pub topic: Word,
    pub topic_heading: Heading,
    pub topic_hint: Word,
    pub category: Word,
    pub category_heading: Heading,
    pub no_category: Word,
    pub type_heading: Heading,
    pub following_heading: Heading,
    pub following_note: Word,
    pub post_tags_heading: Heading,
    pub forum_tags_heading: Heading,
    pub no_tags: Word,
    pub tag_hint: Word,
    pub new_tag: Word,
    pub add_tag: Word,
    pub slowmode: Word,
    pub slowmode_heading: Heading,
    pub private: Word,
    pub private_heading: Heading,
    pub private_note: Word,
    pub membership_heading: Heading,
    pub opt_in: Word,
    pub opt_in_note: Word,
    pub age_heading: Heading,
    pub age: Word,
    pub age_note: Word,
    pub discovery_heading: Heading,
    pub directory: Word,
    pub directory_note: Word,
    /// The form's first page; its other is `menu_words::PERMISSIONS`.
    pub overview: Word,

    // The phone's sheet: what a channel is, and what its rows do.
    pub is_announcement: Word,
    pub is_voice: Word,
    pub is_stage: Word,
    pub is_private: Word,
    pub waiting: Word,
    pub not_in_group: Word,
    pub follow: Word,
    pub follow_note: Word,
    pub unfollow: Word,
    pub unfollow_note: Word,
    pub unfollow_tip: Word,
    pub permissions_note: Word,
    pub roles_decide: Word,
}

pub const WORDS: Words = Words {
    name: word!("Channel name", in "a box"),
    name_heading: Heading(word!("Channel name", in "a box")),
    new_name: word!("new-channel", in "an example in an empty box: a channel's name, in small letters and with dashes"),
    name_hint: word!("channel-name", in "an example in an empty box: a channel's name, in small letters and with dashes"),
    topic: word!("Topic", in "a box: what a channel is about"),
    topic_heading: Heading(word!("Topic", in "a box: what a channel is about")),
    topic_hint: word!("What's it about? (optional)", in "an empty box: a channel"),
    category: word!("Category", in "what a channel is under"),
    category_heading: Heading(word!("Category", in "what a channel is under")),
    no_category: word!("No category", in "a choice: what a channel is under"),
    type_heading: Heading(word!("Type", in "a heading: text, voice, announcement and so on")),
    following_heading: Heading(word!("Following", in "a heading: other servers' channels whose posts come into this one")),
    following_note: word!("Posts there show up here. Remove a follow in Server Settings → Integrations."),
    post_tags_heading: Heading(word!("Post tags", in "a heading: what posts in a media channel can be tagged with")),
    forum_tags_heading: Heading(word!("Forum tags", in "a heading: what posts in a forum can be tagged with")),
    no_tags: word!("No tags yet.", in "a forum"),
    tag_hint: word!("New tag, e.g. Question", in "an empty box: for posts in a forum"),
    new_tag: word!("New tag", in "a box: for posts in a forum"),
    add_tag: word!("Add Tag", in "a button: for posts in a forum"),
    slowmode: word!("Slowmode", in "how long members wait between messages"),
    slowmode_heading: Heading(word!("Slowmode", in "how long members wait between messages")),
    private: word!("Private channel", in "a switch"),
    private_heading: Heading(word!("Private to roles (none = everyone)", in "a heading over roles to tick: who is in a channel")),
    private_note: word!("Private channels are Signal groups that only hold members with these roles; the server's admins add and remove people as roles change."),
    membership_heading: Heading(word!("Membership", in "a heading: whether everybody is in a channel, or only who follows it")),
    opt_in: word!("Opt-in", in "a channel only those who follow it are in"),
    opt_in_note: word!("Only people who follow it are in its Signal group. For big servers: nobody can be in thousands of Signal groups, so members pick the channels they want."),
    age_heading: Heading(word!("Age restriction", in "a heading")),
    age: word!("Age-restricted channel"),
    age_note: word!("Members confirm they're 18 or older before they see what's in it. Signal itself can't hide it: the regular app shows the group as usual."),
    discovery_heading: Heading(word!("Discovery", in "a heading: a channel where servers can be found")),
    directory: word!("Directory channel", in "a switch: servers can be found in it"),
    directory_note: word!("Servers post their listings here, and everyone in this server finds them under Discover."),
    overview: word!("Overview", in "a page of a channel's settings"),

    // The phone's sheet: what a channel is, and what its rows do.
    is_announcement: word!("Announcement", in "a tag: what kind of channel it is"),
    is_voice: word!("Voice channel", in "a tag: what kind of channel it is"),
    is_stage: word!("Stage", in "a tag: what kind of channel it is"),
    is_private: word!("Private", in "a tag: only some roles are in the channel"),
    waiting: word!("Waiting to be added", in "a tag: you follow this channel, and aren't in its Signal group yet"),
    not_in_group: word!("Not in its Signal group yet", in "a tag: you, and a channel"),
    follow: word!("Follow", in "a button: a channel only those who follow it are in"),
    follow_note: word!("An admin's device adds you to its Signal group", in "under Follow"),
    unfollow: word!("Unfollow", in "a button: a channel only those who follow it are in"),
    unfollow_note: word!("Leave its Signal group", in "under Unfollow"),
    unfollow_tip: word!("Leave this opt-in channel's Signal group", in "over Unfollow"),
    permissions_note: word!("Who may post and react here", in "under Permissions"),
    roles_decide: word!("Your roles decide which channels you are in."),
};

/// Under the lengths of slowmode: what the one picked does.
pub fn slowmode(secs: u64) -> String {
    if secs == 0 {
        return tr!("Members can send messages as fast as they like.").into();
    }
    tr!("Members can send one message every {time}. People who manage channels aren't held.", time = crate::fmt::long_duration(secs))
}

/// One of the channels it follows, and who followed it.
pub fn followed(source: &str, by: &str) -> String {
    // For translators: {name} is who followed another server's channel into this one.
    lang::facts([source.to_string(), tr!("by {name}", in "after another server's channel: who made its posts come here", name = by)])
}

/// Once Directory channel was turned on or off.
pub fn directory_set(name: &str, on: bool) -> String {
    if on {
        tr!("#{name} is a directory: links posted there show in Discover.", in "a channel where servers can be found")
    } else {
        tr!("#{name} isn't a directory any more.", in "a channel where servers could be found")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_or_not() {
        assert_eq!(slowmode(0), "Members can send messages as fast as they like.");
        assert!(slowmode(30).starts_with("Members can send one message every 30 seconds."));
    }

    #[test]
    fn followed_by() {
        assert_eq!(followed("Owls #news", "Ada"), "Owls #news · by Ada");
    }
}
