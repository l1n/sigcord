//! Built-in slash commands, Discord's own (/shrug, /me, /nick, /kick, …):
//! offered in the slash popup beside bots' and installed apps' commands,
//! labelled "Built-in", and run by core rather than sent for a bot to
//! answer. Only those sigcord can really do, and each only where it makes
//! sense and we may use it (see DESIGN.md, Built-in slash commands).
//!
//! A bot's or an installed app's command of the same name wins: the
//! server (or the person) chose that bot, and people on Signal's own apps
//! who type the name reach the bot anyway.

use crate::lang::Word;
use crate::options::{CommandOption, OptionKind};
use crate::{tr, word};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    Invite,
    Nick,
    Leave,
    Me,
    Shrug,
    Tableflip,
    Unflip,
    Spoiler,
    Giphy,
    Msg,
    Kick,
    Ban,
    Timeout,
    Thread,
    Topic,
}

impl Builtin {
    pub const ALL: [Builtin; 15] = [
        Builtin::Ban,
        Builtin::Giphy,
        Builtin::Invite,
        Builtin::Kick,
        Builtin::Leave,
        Builtin::Me,
        Builtin::Msg,
        Builtin::Nick,
        Builtin::Shrug,
        Builtin::Spoiler,
        Builtin::Tableflip,
        Builtin::Thread,
        Builtin::Timeout,
        Builtin::Topic,
        Builtin::Unflip,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Invite => "invite",
            Builtin::Nick => "nick",
            Builtin::Leave => "leave",
            Builtin::Me => "me",
            Builtin::Shrug => "shrug",
            Builtin::Tableflip => "tableflip",
            Builtin::Unflip => "unflip",
            Builtin::Spoiler => "spoiler",
            Builtin::Giphy => "giphy",
            Builtin::Msg => "msg",
            Builtin::Kick => "kick",
            Builtin::Ban => "ban",
            Builtin::Timeout => "timeout",
            Builtin::Thread => "thread",
            Builtin::Topic => "topic",
        }
    }

    pub fn by_name(name: &str) -> Option<Builtin> {
        Builtin::ALL.into_iter().find(|b| b.name() == name)
    }

    /// What Discord appends to the message: /shrug's ¯\_(ツ)_/¯ and the
    /// table flips. Sent as is, never read as formatting.
    pub fn kaomoji(self) -> Option<&'static str> {
        match self {
            Builtin::Shrug => Some("¯\\_(ツ)_/¯"),
            Builtin::Tableflip => Some("(╯°□°)╯︵ ┻━┻"),
            Builtin::Unflip => Some("┬─┬ノ( º _ ºノ)"),
            _ => None,
        }
    }
}

/// What sort of chat a command is typed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// A server's channel.
    #[default]
    Server,
    /// A plain Signal group, outside any server.
    Group,
    /// A 1:1 chat.
    Dm,
}

/// Where a command is typed, and what we may do there: what the popup
/// offers follows it, as the menus do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Here {
    pub place: Place,
    /// We may post here (the text commands send a message).
    pub post: bool,
    /// Invite to the server, or add people to the group.
    pub invite: bool,
    /// Kick from the server, or remove from the group (its admins).
    pub kick: bool,
    pub ban: bool,
    pub timeout: bool,
    /// A server channel that takes threads.
    pub threads: bool,
    /// Set the channel's topic, or the group's description.
    pub topic: bool,
    /// Leave the server (not its owner), or the group.
    pub leave: bool,
    /// Set our nickname in the server.
    pub nick: bool,
    /// In a thread's or post's composer: what posts goes in the thread.
    pub in_thread: bool,
}

/// Whether `b` is offered here.
pub fn offered(b: Builtin, h: &Here) -> bool {
    // A thread can't hold a thread, and the GIF picker sends to the channel.
    if h.in_thread && matches!(b, Builtin::Thread | Builtin::Giphy) {
        return false;
    }
    match b {
        Builtin::Me | Builtin::Shrug | Builtin::Tableflip | Builtin::Unflip | Builtin::Spoiler | Builtin::Giphy => h.post,
        Builtin::Msg => true,
        Builtin::Invite => h.place != Place::Dm && h.invite,
        Builtin::Leave => h.place != Place::Dm && h.leave,
        Builtin::Kick => h.place != Place::Dm && h.kick,
        Builtin::Topic => h.place != Place::Dm && h.topic,
        // Signal has no nicknames per group, bans or timeouts: servers only.
        Builtin::Nick => h.place == Place::Server && h.nick,
        Builtin::Ban => h.place == Place::Server && h.ban,
        Builtin::Timeout => h.place == Place::Server && h.timeout,
        Builtin::Thread => h.place == Place::Server && h.threads,
    }
}

/// Time Out's lengths, as Discord offers them: (as typed, seconds, words).
pub const TIMEOUTS: [(&str, u64, Word); 6] = [
    ("60s", 60, word!("60 seconds", in "how long a member is timed out for")),
    ("5m", 300, word!("5 minutes", in "how long a member is timed out for")),
    ("10m", 600, word!("10 minutes", in "how long a member is timed out for")),
    ("1h", 3600, word!("1 hour", in "how long a member is timed out for")),
    ("1d", 86_400, word!("1 day", in "how long a member is timed out for")),
    ("1w", 604_800, word!("1 week", in "how long a member is timed out for")),
];

fn opt(name: &str, description: &str, kind: OptionKind, required: bool) -> CommandOption {
    CommandOption { name: name.into(), description: description.into(), kind, required, ..Default::default() }
}

/// What `b` says it does here, and what it takes. The names of commands and
/// options are typed, so they're the same in every language.
pub fn spec(b: Builtin, h: &Here) -> (String, Vec<CommandOption>) {
    use OptionKind::{String as Text, User};
    let group = h.place == Place::Group;
    let message = |required| opt("message", tr!("What to say", in "after a command"), Text, required);
    let appends;
    let (description, options) = match b {
        Builtin::Invite if group => (tr!("Add people to this group, or open the list", in "what a command does"), vec![opt("who", tr!("Someone from your contacts", in "after /invite"), User, false)]),
        Builtin::Invite => (tr!("Invite someone to this server, or open Invite People", in "what a command does; Invite People is a window's name"), vec![opt("who", tr!("Someone from your contacts", in "after /invite"), User, false)]),
        Builtin::Nick => (tr!("Change your nickname in this server", in "what a command does"), vec![opt("nickname", tr!("Your new nickname (leave it out to clear it)", in "after /nick"), Text, false)]),
        Builtin::Leave if group => (tr!("Leave this group", in "what a command does"), vec![]),
        Builtin::Leave => (tr!("Leave this server", in "what a command does"), vec![]),
        Builtin::Me => (tr!("Say something in italics, about yourself", in "what a command does"), vec![message(true)]),
        Builtin::Shrug | Builtin::Tableflip | Builtin::Unflip => {
            appends = tr!("Append {face} to your message", in "what a command does: a face made of signs, ¯\\_(ツ)_/¯", face = b.kaomoji().unwrap_or_default());
            (appends.as_str(), vec![message(false)])
        }
        Builtin::Spoiler => (tr!("Send a message hidden until tapped", in "what a command does"), vec![message(true)]),
        Builtin::Giphy => (tr!("Search GIPHY for a GIF to send", in "what a command does"), vec![opt("search", tr!("What to look for", in "after /giphy"), Text, true)]),
        Builtin::Msg => (tr!("Open a 1:1 chat, and send a message there", in "what a command does"), vec![opt("who", tr!("Who to write to", in "after /msg"), User, true), opt("message", tr!("What to send them", in "after /msg"), Text, false)]),
        Builtin::Kick if group => (tr!("Remove someone from this group", in "what a command does"), vec![opt("who", tr!("Who to remove", in "after /kick"), User, true)]),
        Builtin::Kick => (tr!("Kick a member from this server", in "what a command does"), vec![opt("who", tr!("Who to kick", in "after /kick"), User, true), opt("reason", tr!("Why, for the audit log", in "after a command"), Text, false)]),
        Builtin::Ban => (tr!("Ban a member from this server", in "what a command does"), vec![opt("who", tr!("Who to ban", in "after /ban"), User, true), opt("reason", tr!("Why, for the audit log", in "after a command"), Text, false)]),
        Builtin::Timeout => {
            let mut how_long = opt("duration", tr!("How long", in "after /timeout"), Text, true);
            how_long.choices = TIMEOUTS.iter().map(|t| t.0.to_string()).collect();
            (tr!("Time out a member: they can't post or react for a while", in "what a command does"), vec![opt("who", tr!("Who to time out", in "after /timeout"), User, true), how_long, opt("reason", tr!("Why, for the audit log", in "after a command"), Text, false)])
        }
        Builtin::Thread => (tr!("Start a thread in this channel", in "what a command does"), vec![opt("name", tr!("The thread's name", in "after /thread"), Text, true)]),
        Builtin::Topic if group => (tr!("Set this group's description", in "what a command does"), vec![opt("text", tr!("The new description (leave it out to clear it)", in "after /topic"), Text, false)]),
        Builtin::Topic => (tr!("Set this channel's topic", in "what a command does"), vec![opt("text", tr!("The new topic (leave it out to clear it)", in "after /topic"), Text, false)]),
    };
    (description.into(), options)
}

/// The person at the start of what was typed after the command, by one of
/// `people`'s names (the longest that fits, ignoring case, with or without
/// an "@") or as a mention: `(their id, bytes it took)`. Names may have
/// spaces, which the options' one-word-each order can't, so this reads
/// them first.
pub fn leading_person<'a>(args: &str, people: &'a [(String, String)]) -> Option<(&'a str, usize)> {
    let lead = args.len() - args.trim_start().len();
    let rest = &args[lead..];
    if let Some(inner) = rest.strip_prefix("<@") {
        let end = inner.find('>')?;
        let id = &inner[..end];
        return people.iter().find(|(a, _)| a == id).map(|(a, _)| (a.as_str(), lead + 2 + end + 1));
    }
    let at = usize::from(rest.starts_with('@'));
    let body = &rest[at..];
    let fits: Vec<&(String, String)> = people
        .iter()
        .filter(|(_, name)| {
            !name.is_empty()
                && body.len() >= name.len()
                && body.is_char_boundary(name.len())
                && body[..name.len()].eq_ignore_ascii_case(name)
                && body[name.len()..].chars().next().is_none_or(char::is_whitespace)
        })
        .collect();
    let longest = fits.iter().map(|(_, n)| n.len()).max()?;
    let mut best = fits.into_iter().filter(|(_, n)| n.len() == longest);
    // Two people of that name: a mention tells them apart, a name can't.
    match (best.next(), best.next()) {
        (Some((a, _)), None) => Some((a.as_str(), lead + at + longest)),
        _ => None,
    }
}

/// `args` with the person [`leading_person`] found written as a mention,
/// so the options read them as one word.
pub fn with_leading_person(args: &str, people: &[(String, String)]) -> Option<String> {
    let (id, took) = leading_person(args, people)?;
    Some(format!("<@{id}>{}", &args[took..]))
}

/// Find someone among `people` by what an option was given: their id (a
/// mention's), or their whole name when no one else has it.
pub fn find_person<'a>(t: &str, people: &'a [(String, String)]) -> Option<(&'a str, &'a str)> {
    if let Some((a, n)) = people.iter().find(|(a, _)| a == t) {
        return Some((a, n));
    }
    let mut named = people.iter().filter(|(_, n)| n.eq_ignore_ascii_case(t));
    match (named.next(), named.next()) {
        (Some((a, n)), None) => Some((a, n)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(place: Place) -> Here {
        Here { place, post: true, invite: true, kick: true, ban: true, timeout: true, threads: true, topic: true, leave: true, nick: true, in_thread: false }
    }

    fn names(h: &Here) -> Vec<&'static str> {
        Builtin::ALL.into_iter().filter(|b| offered(*b, h)).map(Builtin::name).collect()
    }

    #[test]
    fn each_where_it_makes_sense() {
        assert_eq!(names(&here(Place::Server)).len(), 15);
        assert_eq!(names(&here(Place::Group)), ["giphy", "invite", "kick", "leave", "me", "msg", "shrug", "spoiler", "tableflip", "topic", "unflip"]);
        assert_eq!(names(&here(Place::Dm)), ["giphy", "me", "msg", "shrug", "spoiler", "tableflip", "unflip"], "no invite, leave or kick in a 1:1 chat");
        // Only what we may do.
        let plain_member = Here { place: Place::Group, post: true, leave: true, ..Default::default() };
        assert!(!names(&plain_member).contains(&"invite") && !names(&plain_member).contains(&"kick"));
        let muted = Here { place: Place::Server, post: false, ..Default::default() };
        assert_eq!(names(&muted), ["msg"]);
    }

    #[test]
    fn names_are_unique_and_valid_and_options_are_too() {
        let mut seen = std::collections::BTreeSet::new();
        for b in Builtin::ALL {
            assert!(seen.insert(b.name()) && crate::manifest::valid_command_name(b.name()));
            assert_eq!(Builtin::by_name(b.name()), Some(b));
            for p in [Place::Server, Place::Group, Place::Dm] {
                let (d, opts) = spec(b, &here(p));
                assert!(!d.is_empty() && crate::options::valid_options(&opts), "{b:?}");
            }
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), Builtin::ALL.map(Builtin::name), "listed A to Z");
    }

    #[test]
    fn a_name_with_spaces_comes_first() {
        let people = vec![("a1".to_string(), "Ada".to_string()), ("a2".to_string(), "Ada Lovelace".to_string()), ("g".to_string(), "Grace".to_string())];
        assert_eq!(leading_person("Ada Lovelace being rude", &people), Some(("a2", 12)));
        assert_eq!(leading_person(" @ada hi", &people), Some(("a1", 5)));
        assert_eq!(leading_person("grace", &people), Some(("g", 5)));
        assert_eq!(leading_person("Gracey", &people), None, "a whole name, not part of a word");
        assert_eq!(leading_person("<@g> spam", &people), Some(("g", 4)));
        assert_eq!(leading_person("<@zz> spam", &people), None);
        assert_eq!(leading_person("", &people), None);
        let twins = vec![("x".to_string(), "Sam".to_string()), ("y".to_string(), "sam".to_string())];
        assert_eq!(leading_person("Sam hi", &twins), None, "two Sams: a mention picks one");
        assert_eq!(find_person("sam", &twins), None);
        assert_eq!(find_person("y", &twins), Some(("y", "sam")));
        assert_eq!(with_leading_person("Ada Lovelace being rude", &people).as_deref(), Some("<@a2> being rude"));
    }
}
