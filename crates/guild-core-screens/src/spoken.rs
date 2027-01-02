//! What a screen reader says of what the apps draw (see
//! docs/design/screen-readers.md): a server on the rail, a channel or chat
//! in a list, a person, a message, and the names of buttons that show only
//! a picture. The views carry it as `spoken`, so TalkBack, VoiceOver on
//! the phone and VoiceOver on the computer say the same.
//!
//! What matters first: the name, then what's new, then what it is. A dot,
//! a colour or a crossed-out bell says nothing to someone who can't see
//! it, so each has its word here. What's hidden on the screen stays
//! hidden: a spoiler is "spoiler", a message AutoMod covered is only that.
//!
//! What's selected, on or open isn't said here: the apps mark that on the
//! control itself, and the reader has its own words for it.

pub use crate::chat_style::said::{color, ramp, swatch};
use crate::emoji::Segment;
pub use crate::lang::said as line;
use crate::lang::Word;
use crate::media::Kind;
use crate::rich::Span;
use crate::views::{Badge, ChannelView, MemberView, MessageView, ServerView};
use crate::when::{when_short, Local};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// What a badge counts: "1 mention", "3 mentions", "99+ mentions".
pub(crate) fn badge(b: &Badge) -> String {
    match (b.kind == "unread", b.text.parse::<u64>()) {
        (true, Ok(n)) => tr_n!(n, "1 unread message", "{n} unread messages"),
        (true, Err(_)) => tr!("{many} unread messages", in "more than are counted: 99+ unread messages", many = b.text),
        (false, Ok(n)) => mentions(n),
        (false, Err(_)) => tr!("{many} mentions", in "more than are counted: 99+ mentions", many = b.text),
    }
}

fn mentions(n: u64) -> String {
    tr_n!(n, "1 mention", "{n} mentions")
}

fn when(on: bool, said: Word) -> String {
    if on { said.to_string() } else { String::new() }
}

pub(crate) const UNREAD: Word = word!("unread", in "what a screen reader says of a server, a channel or a chat, after its name");
const MUTED: Word = word!("muted", in "what a screen reader says of a server, a channel or a chat, after its name: its notifications are off");

/// A server on the rail: "Night Owls, 3 mentions, unread, muted"; Home as
/// "Home, 9 unread messages, from Ada and Linus" (its picture has only
/// their faces and the number).
pub fn server(s: &ServerView) -> String {
    let home = s.id == crate::HOME;
    let from = s.waiting.names();
    line([
        if home { tr!("Home", in "the button at the top of the servers, which opens the chats that are in none").into() } else { s.name.clone() },
        s.badge.as_ref().map(badge).unwrap_or_default(),
        if from.is_empty() { from } else { tr!("from {names}", in "whom unread messages are from, said after how many there are", names = from) },
        when(!home && s.unread > 0, UNREAD),
        when(s.muted, MUTED),
    ])
}

/// A name with a bare count beside it (a chat folder's tab, the archive,
/// the inbox): "Mentions, 3 unread".
pub fn unread(name: &str, n: u32) -> String {
    let count = match n {
        0 => return name.into(),
        100.. => tr!("99+ unread", in "more than 99 unread messages, said after the name of a list of them").into(),
        n => tr_n!(n, "1 unread", "{n} unread", in "how many messages, said after the name of a list of them"),
    };
    line([name.into(), count])
}

/// What a channel is, for the icon before its name; nothing for a person.
fn kind_words(kind: &str) -> &'static str {
    match kind {
        "text" => tr!("text channel", in "what a screen reader says of a channel, after its name"),
        "announcement" => tr!("announcement channel", in "what a screen reader says of a channel, after its name"),
        "voice" => tr!("voice channel", in "what a screen reader says of a channel, after its name"),
        "stage" => tr!("stage channel", in "what a screen reader says of a channel, after its name"),
        "forum" => tr!("forum", in "what a screen reader says of a channel, after its name"),
        "media" => tr!("media channel", in "what a screen reader says of a channel, after its name"),
        "group" => tr!("group chat", in "what a screen reader says of a chat, after its name"),
        _ => "",
    }
}

/// A channel or chat in its list: "general, 3 mentions, unread, text
/// channel, muted".
pub fn channel(c: &ChannelView) -> String {
    let counts_unread = c.badge.as_ref().is_some_and(|b| b.kind == "unread");
    line([
        c.name.clone(),
        c.badge.as_ref().map(badge).unwrap_or_default(),
        when((c.unread > 0 || c.marked_unread) && !counts_unread, UNREAD),
        when(c.request, word!("message request", in "what a screen reader says of a channel or chat, after its name")),
        kind_words(&c.kind).into(),
        when(c.locked, word!("private", in "what a screen reader says of a channel or chat, after its name")),
        when(c.age_restricted, word!("age-restricted", in "what a screen reader says of a channel or chat, after its name")),
        c.bridged.as_ref().map(|t| t.said.clone()).unwrap_or_default(),
        when(c.muted, MUTED),
        when(c.pinned, word!("pinned", in "what a screen reader says of a channel or chat, after its name")),
        when(c.blocked, word!("blocked", in "what a screen reader says of a channel or chat, after its name")),
        // Its own words for why are `join_note`, on a tap.
        when(!c.joined && c.can_follow, word!("not followed", in "what a screen reader says of a channel or chat, after its name")),
        when(!c.joined && !c.can_follow, word!("not joined yet", in "what a screen reader says of a channel or chat, after its name")),
    ])
}

/// Something in the quick switcher, whose kind is only an icon there:
/// "memes, text channel, 2 mentions, unread, Night Owls".
pub fn switch_item(it: &crate::switcher::SwitchItem) -> String {
    use crate::switcher::SwitchKind::*;
    let what = match it.kind {
        Server => tr!("server", in "what a screen reader says of something found, after its name"),
        Thread => tr!("thread", in "what a screen reader says of something found, after its name"),
        Channel | Voice | Group => kind_words(&it.channel_kind),
        Person => "",
    };
    line([
        it.name.clone(),
        if it.mentions > 0 { mentions(it.mentions.into()) } else { String::new() },
        when(it.unread > 0 && !it.muted, UNREAD),
        what.into(),
        it.context.clone(),
    ])
}

/// Where a mention in the inbox was, before the message itself:
/// "#general, Night Owls, replied to you, unread".
pub fn inbox(place: &str, why: Option<&str>, unread: bool) -> String {
    line([place.into(), why.unwrap_or_default().into(), when(unread, UNREAD)])
}

/// Someone in a call, whose state is a ring and small icons there: "Ada,
/// talking, sharing their screen, muted".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InCall {
    pub name: String,
    pub talking: bool,
    pub hand: bool,
    pub presenting: bool,
    pub video: bool,
    pub muted: bool,
    pub deafened: bool,
}

pub fn in_call(p: &InCall) -> String {
    line([
        p.name.clone(),
        when(p.talking, word!("talking", in "what a screen reader says of someone in a call, after their name")),
        when(p.hand, word!("hand raised", in "what a screen reader says of someone in a call, after their name")),
        when(p.presenting, word!("sharing their screen", in "what a screen reader says of someone in a call, after their name")),
        when(p.video, word!("camera on", in "what a screen reader says of someone in a call, after their name")),
        // Deafened is muted too, as its one icon says.
        when(p.deafened, word!("deafened", in "what a screen reader says of someone in a call, after their name")),
        when(p.muted && !p.deafened, word!("muted", in "what a screen reader says of someone in a call, after their name: their microphone is off")),
    ])
}

/// Someone in the member list: "Ada, Online, owner, Moderator, sigcord".
/// Their status in place of the line about their role, as the list shows.
pub fn member(m: &MemberView) -> String {
    let status = crate::presence::status_line(m.status_text.as_deref(), m.status_emoji.as_deref());
    line([
        m.name.clone(),
        if m.presence.is_empty() { String::new() } else { crate::fmt::presence_label(&m.presence, false).into() },
        when(m.is_owner, word!("server owner", in "what a screen reader says of a member, after their name")),
        status.unwrap_or_else(|| m.sub_line.clone()),
        when(m.timed_out_until.is_some(), word!("timed out", in "what a screen reader says of a member, after their name: they may not write for a while")),
    ])
}

/// A message, for the one stop it is: [`message_line`] puts them together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// "Ada"; "CI, app" for a webhook's, "Dee, from Discord" for a
    /// bridge's (`name_tag`).
    pub who: String,
    /// All after the time: "replying to Bo, “Lunch?”, yes please, 2
    /// reactions, 👍, 🔥, edited".
    pub said: String,
    /// The same with its spoilers shown, when it has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
}

/// "Ada, 8:55 PM, are you coming?, 2 reactions, 👍, 🔥". The time alone
/// for today, as the eye skips a date it knows.
pub fn message_line(who: &str, at: Local, now: Local, clock24: bool, said: &str) -> String {
    line([who.into(), when_short(at, now, clock24), said.into()])
}

/// "party_parrot" → "party parrot emoji".
pub fn emoji_name(name: &str) -> String {
    tr!("{name} emoji", in "a server's own emoji, by the name it was given: party parrot emoji", name = plain_name(name))
}

fn plain_name(name: &str) -> String {
    name.replace(['_', '-'], " ").trim().to_string()
}

/// An emoji on a button: itself, which a screen reader has a name for in
/// its own language, or a custom one's name.
pub fn emoji(e: &crate::control::ReactionEmoji) -> String {
    match e {
        crate::control::ReactionEmoji::Unicode(e) => e.clone(),
        crate::control::ReactionEmoji::Custom(name) => emoji_name(name),
    }
}

/// A line with [`crate::rich::COVER`]s in it as it's said: not four squares.
pub fn aloud(line: &str) -> String {
    line.replace(crate::rich::COVER, words().hidden.text())
}

/// A message's text as it's read: a hidden spoiler as "spoiler", a custom
/// emoji by its name, and a bare link by its site: the whole address,
/// read a letter at a time, is noise.
fn text(spans: &[Span], spoilers: bool) -> String {
    let mut out = String::new();
    let mut in_spoiler = false;
    for s in spans {
        let hidden = s.style.spoiler && !spoilers;
        if hidden {
            if !in_spoiler {
                out.push_str(words().hidden.text());
            }
            in_spoiler = true;
            continue;
        }
        in_spoiler = false;
        match (&s.segment, &s.link) {
            (Segment::Text { text }, Some(url)) if text == url => {
                let host = crate::activity::host(url);
                out.push_str(&if host.is_empty() { text.clone() } else { tr!("link to {site}", in "what a screen reader says in place of an address in a message", site = host.trim_start_matches("www.")) });
            }
            // After a custom emoji's name, which brought its own space.
            (Segment::Text { text }, _) if out.ends_with(' ') => out.push_str(text.trim_start_matches(' ')),
            (Segment::Text { text }, _) | (Segment::Emoji { text, .. }, _) => out.push_str(text),
            (Segment::Custom { name, .. }, _) => {
                // By its neighbours, or ":a::b:" runs together.
                if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                    out.push(' ');
                }
                out.push_str(&emoji_name(name));
                out.push(' ');
            }
        }
    }
    out.trim().to_string()
}

/// "photo", "2 photos", "voice message", "file plan.pdf".
fn files(m: &MessageView) -> Vec<String> {
    let (mut photos, mut videos, mut gifs) = (0, 0, 0);
    let mut out = vec![];
    for a in &m.attachments {
        match crate::media::kind(a) {
            Kind::Picture => photos += 1,
            Kind::Video => videos += 1,
            Kind::Gif => gifs += 1,
            Kind::Voice => out.push(tr!("voice message", in "what a screen reader says a message has with it").into()),
            Kind::File => out.push(match a.file_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => tr!("file {name}", in "what a screen reader says a message has with it", name = n),
                None => tr!("file", in "what a screen reader says a message has with it").into(),
            }),
        }
    }
    let of = |n: u32, said: fn(u32) -> String| (n > 0).then(|| said(n));
    let drawn = [
        of(photos, |n| tr_n!(n, "photo", "{n} photos", in "what a screen reader says a message has with it")),
        of(videos, |n| tr_n!(n, "video", "{n} videos", in "what a screen reader says a message has with it")),
        of(gifs, |n| tr_n!(n, "GIF", "{n} GIFs", in "what a screen reader says a message has with it")),
    ];
    drawn.into_iter().flatten().chain(out).collect()
}

/// "👍", or a custom one by its name.
fn reaction_name(r: &crate::views::ReactionView) -> String {
    match &r.emoji {
        crate::control::ReactionEmoji::Custom(n) => emoji_name(n),
        _ => r.label.clone(),
    }
}

fn reacted(n: u32) -> String {
    tr_n!(n, "1 reaction", "{n} reactions")
}

/// "3 reactions, 👍 2, 🔥": how many in all, then which, with their own
/// counts past one. Past five kinds, how many more.
fn reactions(m: &MessageView) -> String {
    const KINDS: usize = 5;
    let total: u32 = m.reactions.iter().map(|r| r.count).sum();
    if total == 0 {
        return String::new();
    }
    let mut parts = vec![reacted(total)];
    for r in m.reactions.iter().take(KINDS) {
        let name = reaction_name(r);
        parts.push(if r.count > 1 { tr!("{emoji} {count}", in "a reaction and how many gave it, said by a screen reader: 👍 2", emoji = name, count = r.count) } else { name });
    }
    if m.reactions.len() > KINDS {
        parts.push(tr_n!(n = m.reactions.len() - KINDS, "1 more kind", "{n} more kinds", in "of reactions to a message, past the first few"));
    }
    line(parts)
}

/// What a message says, in `spoken` (see [`Said`]).
pub fn message(m: &MessageView) -> Said {
    let who = match &m.webhook {
        Some(name) => line([name.clone(), crate::name_tag::of(m).map(|t| t.said).unwrap_or_default()]),
        None => m.author_name.clone(),
    };
    if m.deleted {
        return Said { who, said: crate::inbox_words::DELETED.to_string(), shown: None };
    }
    let with = |spoilers: bool| {
        let mut parts: Vec<String> = vec![];
        if let Some(from) = &m.crosspost {
            parts.push(tr!("from {channel}", in "where a message in a followed channel was posted first, said by a screen reader", channel = from));
        }
        if let Some(q) = &m.quote {
            // The start of it, as the line above the message shows; its
            // covers as the message's own are said.
            let text = aloud(&q.text);
            let start = crate::report::cut(&text, 80);
            let cut = start.chars().count() < text.trim().chars().count();
            parts.push(if start.is_empty() {
                tr!("replying to {name}", in "what a screen reader says of a message, before what it says", name = q.author_name)
            } else {
                let start = if cut { format!("{start}…") } else { start };
                tr!("replying to {name}, “{message}”", in "what a screen reader says of a message, before what it says: whom it answers, and how theirs begins", name = q.author_name, message = start)
            });
        }
        if let Some(s) = &m.special {
            parts.extend([s.title.clone(), s.text.clone(), s.note.clone()]);
            // One contact is its text already.
            parts.extend(s.contacts.iter().map(|c| c.name.clone()).filter(|n| n != &s.text));
        }
        if let Some(c) = &m.call {
            parts.push(c.text.clone());
        } else if let Some(o) = m.once.as_ref().filter(|_| m.view_once) {
            parts.extend([tr!("view-once media", in "what a screen reader says a message is: a photo or video that can be seen once").into(), o.label.to_string()]);
        } else if let Some(p) = &m.poll {
            parts.extend([
                tr!("poll", in "what a screen reader says a message is, before its question").into(),
                p.question.clone(),
                when(p.ended, word!("ended", in "what a screen reader says of a poll, after its question")),
            ]);
        } else if let Some(a) = &m.activity {
            parts.push(tr!("started {activity} by {app}", in "what a screen reader says a message is: a game or the like that was started in a call, and the app it's from", activity = a.name, app = a.app));
        } else if m.flagged {
            // Covered until tapped: the cover says how.
            parts.push(tr!("hidden by AutoMod", in "what a screen reader says in place of a message").into());
        } else if !m.spans.is_empty() {
            parts.push(text(&m.spans, spoilers));
        } else {
            parts.push(m.body.clone());
        }
        if let Some(s) = &m.sticker {
            parts.push(tr!("sticker {emoji}", in "what a screen reader says a message is, by the emoji the sticker goes with", emoji = s.emoji));
        }
        if !m.view_once {
            parts.extend(files(m));
            parts.extend(m.card_video.iter().flat_map(|v| files(v)));
        }
        parts.push(reactions(m));
        parts.push(when(m.mentions_me, word!("mentions you", in "what a screen reader says of a message, after what it says")));
        parts.push(when(m.edited, word!("edited", in "what a screen reader says of a message, after what it says")));
        parts.push(when(m.pinned, word!("pinned", in "what a screen reader says of a message, after what it says")));
        line(parts.into_iter().map(|p| p.trim().to_string()))
    };
    let said = with(false);
    let shown = (!m.flagged && m.spans.iter().any(|s| s.style.spoiler)).then(|| with(true));
    Said { who, said, shown }
}

/// The view with its `spoken` and its `line`, from its own fields.
pub fn with_message(mut m: MessageView) -> MessageView {
    m.line = crate::message_line::of(&m);
    m.spoken = message(&m);
    m
}

/// The name of a reaction's button: "👍, 2 reactions, yours", for what a
/// tap does the control says itself.
pub fn reaction(label: &str, count: u32, mine: bool) -> String {
    let name = match label.strip_prefix(':').and_then(|l| l.strip_suffix(':')) {
        Some(n) if !n.is_empty() => emoji_name(n),
        _ => label.to_string(),
    };
    line([name, reacted(count), when(mine, word!("yours", in "what a screen reader says of a reaction: you gave it too"))])
}

/// A poll's answer: "Pizza, 3 votes, 60%".
pub fn poll_option(text: &str, votes: u32, percent: u32) -> String {
    line([text.to_string(), tr_n!(n = votes, "1 vote", "{n} votes"), if votes > 0 { format!("{percent}%") } else { String::new() }])
}

/// A sticker, by the emoji its pack gives it.
pub fn sticker(emoji: &str) -> String {
    if emoji.is_empty() {
        return tr!("Sticker", in "what a screen reader says for a sticker that no emoji was given").into();
    }
    tr!("Sticker {emoji}", in "what a screen reader says for a sticker, by the emoji it goes with")
}

/// One of an open chat's messages, for [`news`].
#[derive(Clone, Debug, Deserialize)]
pub struct Shown {
    /// Which it is, as the app tells them apart.
    pub key: String,
    /// Not to be said by itself: ours, or deleted.
    #[serde(default)]
    pub ours: bool,
}

/// As many as come together and are each said ([`news`]).
pub const NEWS_MOST: usize = 3;

/// Which messages of the open chat a screen reader says by itself, as they
/// come: someone else's, at its end. `was` is its newest a moment ago, `now`
/// what it shows, newest first. None when `was` isn't among them: another
/// stretch of the chat was opened. Many at once (back from a tunnel): the
/// newest is said, and the rest are there to read.
pub fn news(was: &str, now: &[Shown]) -> Vec<String> {
    let Some(n) = now.iter().position(|m| m.key == was) else { return vec![] };
    let mut came: Vec<String> = now[..n].iter().filter(|m| !m.ours).map(|m| m.key.clone()).collect();
    if came.len() > NEWS_MOST {
        came.truncate(1);
    }
    came
}

/// Names for what shows only a picture, and what a screen reader offers
/// where others swipe, hold or tap twice.
#[derive(Clone, Debug, Serialize)]
pub struct Words {
    /// The parts of the window, by name.
    pub servers: Word,
    pub channels: Word,
    pub messages: Word,
    pub members: Word,
    /// What a tap beside an open tray does.
    pub back_to_chat: Word,
    pub add_server: Word,
    /// What a long press opens on a server, a channel or a message: as an
    /// action's name, and after "double tap and hold to".
    pub menu: Word,
    pub menu_hint: Word,
    /// What holding a thread, a post or a role gives in Developer Mode.
    pub ids: Word,
    pub move_up: Word,
    pub move_down: Word,
    pub cancel_reply: Word,
    /// An opt-in channel's chip, as its row's action.
    pub follow: Word,
    /// A message's own actions, beside its menu's and [`does`].
    pub go_to_quoted: Word,
    pub show_spoilers: Word,
    /// In place of words that are covered.
    pub hidden: Word,
    pub show_picture: Word,
    /// The voice message button: held by others, tapped to start and tapped
    /// to send with a screen reader on, whose taps can't be held.
    pub record: Word,
    pub record_hint: Word,
    pub record_send: Word,
    pub record_cancel: Word,
    pub recording: Word,
    pub set_status_emoji: Word,
    pub picture: Word,
}

pub const fn words() -> Words {
    Words {
        servers: word!("Servers", in "the name of a part of the window"),
        channels: word!("Channels", in "the name of a part of the window"),
        messages: word!("Messages", in "the name of a part of the window"),
        members: word!("Members", in "the name of a part of the window"),
        back_to_chat: word!("Back to the chat"),
        add_server: word!("Add a server"),
        menu: word!("Open the menu", in "an action a screen reader offers"),
        menu_hint: word!("open the menu", in "what holding does, after a screen reader's own \"double tap and hold to\""),
        ids: word!("Copy ID", in "what holding a thread, a post or a role gives a developer"),
        move_up: crate::server_folders::MOVE_UP,
        move_down: crate::server_folders::MOVE_DOWN,
        cancel_reply: word!("Cancel the reply"),
        follow: word!("Follow", in "an action on a channel that can be joined, offered by a screen reader"),
        go_to_quoted: word!("Go to the message replied to"),
        show_spoilers: word!("Show spoilers"),
        hidden: word!("spoiler", in "what a screen reader says in place of words that are hidden until they're tapped"),
        show_picture: word!("Show the picture"),
        record: word!("Record a voice message"),
        record_hint: word!("start recording", in "what a tap does, after a screen reader's own \"double tap to\""),
        record_send: word!("Stop and send the voice message"),
        record_cancel: word!("Throw the recording away", in "an action a screen reader offers while a voice message is recorded"),
        recording: word!("Recording a voice message", in "what the voice message button says while it records"),
        set_status_emoji: word!("Status emoji", in "a button that chooses the emoji of your status"),
        picture: word!("Picture", in "what a screen reader says for a picture that nothing else names"),
    }
}

/// What a button or an action does to one thing, whose name only the app
/// has at hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// With an emoji ([`emoji`]).
    ReactWith,
    TakeBack,
    /// To a site.
    OpenLink,
    /// Someone's, or a webhook's.
    ProfileOf,
    /// A custom one, by its name as the server has it.
    AboutEmoji,
    /// A tag, a word, a channel out of a list.
    Remove,
    /// A story's, by its number.
    Background,
    /// A button on a row, and whose row it is.
    OpenMenu,
    Invite,
    Add,
    RemoveMember,
    RemoveAdmin,
    /// Someone's card.
    Close,
    Join,
    AskToJoin,
    Joined,
    Asked,
    EditRole,
    DeleteRole,
    RemoveEmoji,
}

pub fn does(what: Does, to: &str) -> String {
    match what {
        Does::ReactWith => tr!("React with {emoji}", emoji = to),
        Does::TakeBack => tr!("Take back {emoji}", in "a button: you gave this reaction, and it goes away", emoji = to),
        Does::OpenLink => tr!("Open the link to {site}", site = to),
        Does::ProfileOf => tr!("Profile of {name}", name = to),
        Does::AboutEmoji => tr!("About the {name} emoji", in "a button: what a server's own emoji is called and where it's from", name = plain_name(to)),
        Does::Remove => tr!("Remove {name}", in "a button: takes a tag, a word or a channel out of a list", name = to),
        Does::Background => tr!("Background {number}", in "one of the colors to put behind a story's words", number = to),
        Does::OpenMenu => tr!("Open the menu, {name}", in "a button on a row, as a screen reader says it: what it does, and whose row it is", name = to),
        Does::Invite => tr!("Invite, {name}", in "a button on a row, as a screen reader says it: what it does, and to whom", name = to),
        Does::Add => tr!("Add, {name}", in "a button on a row, as a screen reader says it: what it does, and to whom", name = to),
        Does::RemoveMember => tr!("Remove, {name}", in "a button on a row, as a screen reader says it: what it does, and to whom", name = to),
        Does::RemoveAdmin => tr!("Remove as admin, {name}", in "a button on a row, as a screen reader says it: what it does, and to whom", name = to),
        Does::Close => tr!("Close, {name}", in "the button that closes somebody's card, as a screen reader says it", name = to),
        Does::Join => tr!("Join, {server}", in "a button on a server to discover, as a screen reader says it", server = to),
        Does::AskToJoin => tr!("Ask to Join, {server}", in "a button on a server to discover, as a screen reader says it", server = to),
        Does::Joined => tr!("Joined, {server}", in "on a server to discover, as a screen reader says it: we're in it", server = to),
        Does::Asked => tr!("Asked, {server}", in "on a server to discover, as a screen reader says it: we've asked to join", server = to),
        Does::EditRole => tr!("Edit Role, {role}", in "a button on a role, as a screen reader says it", role = to),
        Does::DeleteRole => tr!("Delete Role, {role}", in "a button on a role, as a screen reader says it", role = to),
        Does::RemoveEmoji => tr!("Remove Emoji, {emoji}", in "a button on a server's own emoji, as a screen reader says it", emoji = to),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Aci;
    use crate::views::waiting::Waiting;
    use crate::views::PersonRef;

    #[test]
    fn news_is_what_others_just_said() {
        let m = |key: &str, ours| Shown { key: key.into(), ours };
        let chat = [m("5", false), m("4", true), m("3", false), m("2", false), m("1", false)];
        assert_eq!(news("2", &chat), ["5", "3"], "not ours");
        assert_eq!(news("5", &chat), [""; 0], "older ones paged in");
        assert_eq!(news("1", &chat), ["5", "3", "2"]);
        let many: Vec<Shown> = (0..=9).rev().map(|n| m(&n.to_string(), false)).collect();
        assert_eq!(news("0", &many), ["9"], "the newest of a flood");
        assert_eq!(news("gone", &chat), [""; 0], "somewhere else in it");
    }

    #[test]
    fn answers_and_stickers() {
        assert_eq!(poll_option("Pizza", 3, 60), "Pizza, 3 votes, 60%");
        assert_eq!(poll_option("Pasta", 1, 20), "Pasta, 1 vote, 20%");
        assert_eq!(poll_option("Soup", 0, 0), "Soup, 0 votes");
        assert_eq!(sticker("🎉"), "Sticker 🎉");
        assert_eq!(sticker(""), "Sticker");
        use crate::control::ReactionEmoji::{Custom, Unicode};
        assert_eq!((emoji(&Unicode("👍".into())), emoji(&Custom("party_parrot".into()))), ("👍".into(), "party parrot emoji".into()));
    }

    #[test]
    fn servers() {
        let s = |unread, mentions, muted| ServerView { id: "s".into(), name: "Night Owls".into(), unread, mentions, muted, badge: Badge::for_server(false, unread, mentions), ..Default::default() };
        assert_eq!(server(&s(0, 0, false)), "Night Owls");
        assert_eq!(server(&s(4, 1, false)), "Night Owls, 1 mention, unread");
        assert_eq!(server(&s(0, 200, true)), "Night Owls, 99+ mentions, muted");
        let home = ServerView { id: crate::HOME.into(), name: "Signal".into(), unread: 9, badge: Badge::for_server(true, 9, 2), ..Default::default() };
        assert_eq!(server(&home), "Home, 9 unread messages");
        let from = |names: &[&str]| {
            let who = |n: &&str| (PersonRef::new(&Aci::new(*n), n.to_string(), false), true);
            server(&ServerView { waiting: Waiting::of(names.iter().map(who)), ..home.clone() })
        };
        assert_eq!(from(&["Ada"]), "Home, 9 unread messages, from Ada");
        assert_eq!(from(&["Ada", "Linus"]), "Home, 9 unread messages, from Ada and Linus");
        assert_eq!(from(&["Ada", "Linus", "Grace"]), "Home, 9 unread messages, from Ada, Linus and Grace");
        // Those with no face aren't left out.
        assert_eq!(from(&["Ada", "Linus", "Grace", "Bo", "Cy", "Dee"]), "Home, 9 unread messages, from Ada, Linus, Grace, Bo, Cy and others");
    }

    #[test]
    fn channels() {
        let c = |kind: &str, unread, mentions| {
            let mut c = ChannelView { name: "general".into(), kind: kind.into(), unread, mentions, joined: true, ..Default::default() };
            c.badge = Badge::for_channel(&c);
            c
        };
        assert_eq!(channel(&c("text", 0, 0)), "general, text channel");
        assert_eq!(channel(&c("text", 5, 2)), "general, 2 mentions, unread, text channel");
        assert_eq!(channel(&ChannelView { muted: true, locked: true, ..c("voice", 0, 0) }), "general, voice channel, private, muted");
        // A DM counts every message: "unread" again would say it twice.
        assert_eq!(channel(&ChannelView { name: "Ada".into(), ..c("dm", 1, 0) }), "Ada, 1 unread message");
        assert_eq!(channel(&ChannelView { name: "Ada".into(), marked_unread: true, request: true, ..c("dm", 0, 0) }), "Ada, unread, message request");
        assert_eq!(channel(&ChannelView { joined: false, can_follow: true, ..c("text", 0, 0) }), "general, text channel, not followed");
        assert_eq!(channel(&ChannelView { joined: false, ..c("text", 0, 0) }), "general, text channel, not joined yet");
    }

    #[test]
    fn members() {
        let m = MemberView { name: "Ada".into(), presence: "dnd".into(), sub_line: "Moderator · sigcord".into(), ..Default::default() };
        assert_eq!(member(&m), "Ada, Do Not Disturb, Moderator, sigcord");
        assert_eq!(member(&MemberView { status_text: Some("on owl watch".into()), status_emoji: Some("🦉".into()), is_owner: true, ..m.clone() }), "Ada, Do Not Disturb, server owner, 🦉 on owl watch");
        assert_eq!(member(&MemberView { presence: String::new(), timed_out_until: Some(5), ..m }), "Ada, Moderator, sigcord, timed out");
    }

    fn span(text: &str) -> Span {
        Span { segment: Segment::Text { text: text.into() }, style: Default::default(), mention: None, link: None, masked: false, group: None }
    }

    fn spoiler(mut s: Span) -> Span {
        s.style.spoiler = true;
        s
    }

    #[test]
    fn texts() {
        let custom = Span { segment: Segment::Custom { name: "party_parrot".into(), pack_id: String::new(), pack_key: String::new(), sticker_id: 1, fallback: "🦜".into() }, ..span("") };
        let link = Span { link: Some("https://www.example.com/a?b=1".into()), ..span("https://www.example.com/a?b=1") };
        assert_eq!(text(&[span("look "), link.clone()], false), "look link to example.com");
        assert_eq!(text(&[span("yes"), custom.clone(), custom, span("!")], false), "yes party parrot emoji party parrot emoji !");
        let custom = Span { segment: Segment::Custom { name: "owl".into(), pack_id: String::new(), pack_key: String::new(), sticker_id: 1, fallback: "🦉".into() }, ..span("") };
        assert_eq!(text(&[custom, span(" hi")], false), "owl emoji hi", "one space");
        let hidden = [span("the end: "), spoiler(span("Rosebud")), spoiler(link), span(".")];
        assert_eq!(text(&hidden, false), "the end: spoiler.", "a run of them once, and nothing of what's in it");
        assert_eq!(text(&hidden, true), "the end: Rosebudlink to example.com.");
    }

    #[test]
    fn a_line_for_a_message() {
        let t = |ms| Local { ms, offset: 0 };
        // Dec 26 2026, 8:55 PM and 9:00 PM.
        assert_eq!(message_line("Ada", t(1_798_318_500_000), t(1_798_318_800_000), false, "are you coming?, 2 reactions, 👍 2"), "Ada, 8:55 PM, are you coming?, 2 reactions, 👍 2");
        assert_eq!(message_line("Ada", t(1_798_232_100_000), t(1_798_318_800_000), true, ""), "Ada, Yesterday at 20:55");
    }

    #[test]
    fn in_calls() {
        let p = InCall { name: "Ada".into(), talking: true, muted: true, ..Default::default() };
        assert_eq!(in_call(&p), "Ada, talking, muted");
        assert_eq!(in_call(&InCall { deafened: true, talking: false, presenting: true, ..p }), "Ada, sharing their screen, deafened");
    }

    #[test]
    fn inbox_places() {
        assert_eq!(inbox("#general · Night Owls", Some("replied to you"), true), "#general, Night Owls, replied to you, unread");
        assert_eq!(inbox("Family", None, false), "Family");
    }

    #[test]
    fn reaction_buttons() {
        assert_eq!(reaction("👍", 1, false), "👍, 1 reaction");
        assert_eq!(reaction(":party_parrot:", 3, true), "party parrot emoji, 3 reactions, yours");
    }
}
