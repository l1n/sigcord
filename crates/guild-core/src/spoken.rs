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

use crate::chat_style::palette::Ramp;
use crate::emoji::Segment;
use crate::media::Kind;
use crate::rich::Span;
use crate::views::{ChannelView, MemberView, MessageView, ServerView};
use crate::when::{when_short, Local};
use serde::{Deserialize, Serialize};

/// "1 mention", "3 mentions", "99+ mentions".
fn counted(n: &str, one: &str) -> String {
    format!("{n} {one}{}", if n == "1" { "" } else { "s" })
}

/// Its parts as one line, the empty ones left out. The apps' "·" between
/// parts is read out as "middle dot".
pub fn line(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().map(|p| p.replace(" · ", ", ")).filter(|p| !p.trim().is_empty()).collect::<Vec<_>>().join(", ")
}

/// A server on the rail: "Night Owls, 3 mentions, unread, muted"; Home as
/// "Home, 9 unread messages" (its picture has only the number).
pub fn server(s: &ServerView) -> String {
    let home = s.id == crate::HOME;
    let count = s.badge.as_ref().map(|b| counted(&b.text, if b.kind == "unread" { "unread message" } else { "mention" }));
    line([
        if home { "Home".into() } else { s.name.clone() },
        count.unwrap_or_default(),
        if !home && s.unread > 0 { "unread".into() } else { String::new() },
        if s.muted { "muted".into() } else { String::new() },
    ])
}

/// A name with a bare count beside it (a chat folder's tab, the archive,
/// the inbox): "Mentions, 3 unread".
pub fn unread(name: &str, n: u32) -> String {
    let n = match n {
        0 => return name.into(),
        100.. => "99+".into(),
        n => n.to_string(),
    };
    line([name.into(), format!("{n} unread")])
}

/// What a channel is, for the icon before its name; nothing for a person.
fn kind_words(kind: &str) -> &'static str {
    match kind {
        "text" => "text channel",
        "announcement" => "announcement channel",
        "voice" => "voice channel",
        "stage" => "stage channel",
        "forum" => "forum",
        "media" => "media channel",
        "group" => "group chat",
        _ => "",
    }
}

/// A channel or chat in its list: "general, 3 mentions, unread, text
/// channel, muted".
pub fn channel(c: &ChannelView) -> String {
    let when = |on: bool, said: &str| if on { said.to_string() } else { String::new() };
    let count = c.badge.as_ref().map(|b| counted(&b.text, if b.kind == "unread" { "unread message" } else { "mention" }));
    let counts_unread = c.badge.as_ref().is_some_and(|b| b.kind == "unread");
    line([
        c.name.clone(),
        count.unwrap_or_default(),
        when((c.unread > 0 || c.marked_unread) && !counts_unread, "unread"),
        when(c.request, "message request"),
        kind_words(&c.kind).into(),
        when(c.locked, "private"),
        when(c.age_restricted, "age-restricted"),
        when(c.muted, "muted"),
        when(c.pinned, "pinned"),
        when(c.blocked, "blocked"),
        // Its own words for why are `join_note`, on a tap.
        when(!c.joined && c.can_follow, "not followed"),
        when(!c.joined && !c.can_follow, "not joined yet"),
    ])
}

/// Something in the quick switcher, whose kind is only an icon there:
/// "memes, text channel, 2 mentions, unread, Night Owls".
pub fn switch_item(it: &crate::switcher::SwitchItem) -> String {
    use crate::switcher::SwitchKind::*;
    let what = match it.kind {
        Server => "server",
        Thread => "thread",
        Channel | Voice | Group => kind_words(&it.channel_kind),
        Person => "",
    };
    line([
        it.name.clone(),
        if it.mentions > 0 { counted(&it.mentions.to_string(), "mention") } else { String::new() },
        if it.unread > 0 && !it.muted { "unread".into() } else { String::new() },
        what.into(),
        it.context.clone(),
    ])
}

/// Where a mention in the inbox was, before the message itself:
/// "#general, Night Owls, replied to you, unread".
pub fn inbox(place: &str, why: Option<&str>, unread: bool) -> String {
    line([place.into(), why.unwrap_or_default().into(), if unread { "unread".into() } else { String::new() }])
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
    let when = |on: bool, said: &str| if on { said.to_string() } else { String::new() };
    line([
        p.name.clone(),
        when(p.talking, "talking"),
        when(p.hand, "hand raised"),
        when(p.presenting, "sharing their screen"),
        when(p.video, "camera on"),
        // Deafened is muted too, as its one icon says.
        when(p.deafened, "deafened"),
        when(p.muted && !p.deafened, "muted"),
    ])
}

/// A colour's name, for a swatch to pick (a role's, a folder's): near
/// enough to tell them apart. `rgb`: 0xRRGGBB.
pub fn color(rgb: u32) -> String {
    let [_, r, g, b] = rgb.to_be_bytes().map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (light, spread) = ((max + min) / 2.0, max - min);
    let vivid = if spread == 0.0 { 0.0 } else { spread / (1.0 - (2.0 * light - 1.0).abs()) };
    if vivid < 0.2 {
        return match light {
            l if l < 0.1 => "black",
            l if l < 0.4 => "dark gray",
            l if l < 0.7 => "gray",
            l if l < 0.95 => "light gray",
            _ => "white",
        }
        .into();
    }
    let hue = 60.0
        * if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
    let name = match hue {
        h if h < 14.0 => "red",
        h if h < 42.0 => "orange",
        h if h < 68.0 => "yellow",
        h if h < 160.0 => "green",
        h if h < 190.0 => "teal",
        h if h < 250.0 => "blue",
        h if h < 292.0 => "purple",
        h if h < 345.0 => "pink",
        _ => "red",
    };
    match light {
        l if l < 0.4 => format!("dark {name}"),
        l if l > 0.72 => format!("light {name}"),
        _ => name.into(),
    }
}

/// What a swatch is filled with: "teal", or "dark orange to dark red".
pub fn ramp(r: Ramp) -> String {
    let (from, to) = (color(r.from), color(r.to));
    if from == to { from } else { format!("{from} to {to}") }
}

/// A chat colour or a wallpaper to pick: "Ember, orange to dark red", as
/// its name alone needn't say what it looks like. `ramp`: none, it's the
/// theme's own.
pub fn swatch(name: &str, fill: Option<Ramp>) -> String {
    let fill = fill.map(ramp).filter(|f| !f.eq_ignore_ascii_case(name));
    line([name.to_string(), fill.unwrap_or_default()])
}

/// Someone in the member list: "Ada, Online, owner, Moderator, sigcord".
/// Their status in place of the line about their role, as the list shows.
pub fn member(m: &MemberView) -> String {
    let status = crate::presence::status_line(m.status_text.as_deref(), m.status_emoji.as_deref());
    line([
        m.name.clone(),
        if m.presence.is_empty() { String::new() } else { crate::fmt::presence_label(&m.presence, false).into() },
        if m.is_owner { "server owner".into() } else { String::new() },
        status.unwrap_or_else(|| m.sub_line.clone()),
        if m.timed_out_until.is_some() { "timed out".into() } else { String::new() },
    ])
}

/// A message, for the one stop it is: [`message_line`] puts them together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// "Ada"; "Dee, app" for a webhook's or a bridge's.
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
    format!("{} emoji", name.replace(['_', '-'], " ").trim())
}

/// An emoji on a button: itself, which a screen reader has a name for in
/// its own language, or a custom one's name.
pub fn emoji(e: &crate::control::ReactionEmoji) -> String {
    match e {
        crate::control::ReactionEmoji::Unicode(e) => e.clone(),
        crate::control::ReactionEmoji::Custom(name) => emoji_name(name),
    }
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
                out.push_str("spoiler");
            }
            in_spoiler = true;
            continue;
        }
        in_spoiler = false;
        match (&s.segment, &s.link) {
            (Segment::Text { text }, Some(url)) if text == url => {
                let host = crate::activity::host(url);
                out.push_str(&if host.is_empty() { text.clone() } else { format!("link to {}", host.trim_start_matches("www.")) });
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
            Kind::Voice => out.push("voice message".into()),
            Kind::File => out.push(match a.file_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => format!("file {n}"),
                None => "file".into(),
            }),
        }
    }
    for (n, one) in [(gifs, "GIF"), (videos, "video"), (photos, "photo")] {
        if n > 0 {
            out.insert(0, if n == 1 { one.into() } else { counted(&n.to_string(), one) });
        }
    }
    out
}

/// "👍", or a custom one by its name.
fn reaction_name(r: &crate::views::ReactionView) -> String {
    match &r.emoji {
        crate::control::ReactionEmoji::Custom(n) => emoji_name(n),
        _ => r.label.clone(),
    }
}

/// "3 reactions, 👍 2, 🔥": how many in all, then which, with their own
/// counts past one. Past five kinds, how many more.
fn reactions(m: &MessageView) -> String {
    const KINDS: usize = 5;
    let total: u32 = m.reactions.iter().map(|r| r.count).sum();
    if total == 0 {
        return String::new();
    }
    let mut parts = vec![counted(&total.to_string(), "reaction")];
    for r in m.reactions.iter().take(KINDS) {
        let name = reaction_name(r);
        parts.push(if r.count > 1 { format!("{name} {}", r.count) } else { name });
    }
    if m.reactions.len() > KINDS {
        parts.push(format!("{} more kinds", m.reactions.len() - KINDS));
    }
    line(parts)
}

/// What a message says, in `spoken` (see [`Said`]).
pub fn message(m: &MessageView) -> Said {
    let who = match &m.webhook {
        Some(name) => format!("{name}, app"),
        None => m.author_name.clone(),
    };
    if m.deleted {
        return Said { who, said: "This message was deleted.".into(), shown: None };
    }
    let with = |spoilers: bool| {
        let mut parts: Vec<String> = vec![];
        if let Some(from) = &m.crosspost {
            parts.push(format!("from {from}"));
        }
        if let Some(q) = &m.quote {
            // The start of it, as the line above the message shows.
            let start = crate::report::cut(&q.text, 80);
            let start = if start.is_empty() { String::new() } else { format!(", “{start}{}”", if start.chars().count() < q.text.trim().chars().count() { "…" } else { "" }) };
            parts.push(format!("replying to {}{start}", q.author_name));
        }
        if let Some(s) = &m.special {
            parts.extend([s.title.clone(), s.text.clone(), s.note.clone()]);
            // One contact is its text already.
            parts.extend(s.contacts.iter().map(|c| c.name.clone()).filter(|n| n != &s.text));
        }
        if let Some(c) = &m.call {
            parts.push(c.text.clone());
        } else if let Some(o) = m.once.as_ref().filter(|_| m.view_once) {
            parts.push(format!("view-once media, {}", o.label));
        } else if let Some(p) = &m.poll {
            parts.push(format!("poll, {}{}", p.question, if p.ended { ", ended" } else { "" }));
        } else if let Some(a) = &m.activity {
            parts.push(format!("started {} by {}", a.name, a.app));
        } else if m.flagged {
            // Covered until tapped: the cover says how.
            parts.push("hidden by AutoMod".into());
        } else if !m.spans.is_empty() {
            parts.push(text(&m.spans, spoilers));
        } else {
            parts.push(m.body.clone());
        }
        if let Some(s) = &m.sticker {
            parts.push(format!("sticker {}", s.emoji));
        }
        if !m.view_once {
            parts.extend(files(m));
        }
        parts.push(reactions(m));
        if m.mentions_me {
            parts.push("mentions you".into());
        }
        if m.edited {
            parts.push("edited".into());
        }
        if m.pinned {
            parts.push("pinned".into());
        }
        line(parts.into_iter().map(|p| p.trim().to_string()))
    };
    let said = with(false);
    let shown = (!m.flagged && m.spans.iter().any(|s| s.style.spoiler)).then(|| with(true));
    Said { who, said, shown }
}

/// The view with its `spoken`, from its own fields.
pub fn with_message(mut m: MessageView) -> MessageView {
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
    line([name, counted(&count.to_string(), "reaction"), if mine { "yours".into() } else { String::new() }])
}

/// A poll's answer: "Pizza, 3 votes, 60%".
pub fn poll_option(text: &str, votes: u32, percent: u32) -> String {
    line([text.to_string(), counted(&votes.to_string(), "vote"), if votes > 0 { format!("{percent}%") } else { String::new() }])
}

/// A sticker, by the emoji its pack gives it.
pub fn sticker(emoji: &str) -> String {
    format!("Sticker {emoji}").trim_end().to_string()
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
    pub servers: &'static str,
    pub channels: &'static str,
    pub messages: &'static str,
    pub members: &'static str,
    /// What a tap beside an open tray does.
    pub back_to_chat: &'static str,
    pub add_server: &'static str,
    /// What a long press opens on a server, a channel or a message: as an
    /// action's name, and after "double tap and hold to".
    pub menu: &'static str,
    pub menu_hint: &'static str,
    pub move_up: &'static str,
    pub move_down: &'static str,
    pub cancel_reply: &'static str,
    /// An opt-in channel's chip, as its row's action.
    pub follow: &'static str,
    /// A message's own actions, beside its menu's.
    pub react_with: &'static str,
    pub take_back: &'static str,
    pub go_to_quoted: &'static str,
    pub show_spoilers: &'static str,
    pub open_link: &'static str,
    pub profile_of: &'static str,
    pub about_emoji: &'static str,
    pub show_picture: &'static str,
    /// The voice message button: held by others, tapped to start and tapped
    /// to send with a screen reader on, whose taps can't be held.
    pub record: &'static str,
    pub record_hint: &'static str,
    pub record_send: &'static str,
    pub record_cancel: &'static str,
    pub recording: &'static str,
    pub set_status_emoji: &'static str,
    pub remove: &'static str,
    pub background: &'static str,
    pub picture: &'static str,
}

/// The words; `{}` stands for the name an app puts in.
pub fn words() -> Words {
    Words {
        servers: "Servers",
        channels: "Channels",
        messages: "Messages",
        members: "Members",
        back_to_chat: "Back to the chat",
        add_server: "Add a server",
        menu: "Open the menu",
        menu_hint: "open the menu",
        move_up: crate::server_folders::MOVE_UP,
        move_down: crate::server_folders::MOVE_DOWN,
        cancel_reply: "Cancel the reply",
        follow: "Follow",
        react_with: "React with {}",
        take_back: "Take back {}",
        go_to_quoted: "Go to the message replied to",
        show_spoilers: "Show spoilers",
        open_link: "Open the link to {}",
        profile_of: "Profile of {}",
        about_emoji: "About the {}",
        show_picture: "Show the picture",
        record: "Record a voice message",
        record_hint: "start recording",
        record_send: "Stop and send the voice message",
        record_cancel: "Throw the recording away",
        recording: "Recording a voice message",
        set_status_emoji: "Status emoji",
        remove: "Remove {}",
        background: "Background {}",
        picture: "Picture",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Badge;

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
        Span { segment: Segment::Text { text: text.into() }, style: Default::default(), mention: None, link: None, group: None }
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
    fn colors_are_told_apart() {
        // Discord's role swatches, as the role editor offers them.
        for (rgb, name) in [
            (0x1ABC9C, "teal"), (0x2ECC71, "green"), (0x3498DB, "blue"), (0x9B59B6, "purple"), (0xE91E63, "pink"),
            (0xF1C40F, "yellow"), (0xE67E22, "orange"), (0xE74C3C, "red"), (0x11806A, "dark teal"), (0x992D22, "dark red"),
            (0x000000, "black"), (0xFFFFFF, "white"), (0x99AAB5, "gray"), (0xFFB3BA, "light red"),
        ] {
            assert_eq!(color(rgb), name, "{rgb:06X}");
        }
    }

    #[test]
    fn swatches_say_what_they_look_like() {
        use crate::chat_style::palette;
        let named = |p: &palette::Preset| swatch(p.name, Some(p.ramp));
        assert_eq!(named(palette::color("ember").unwrap()), "Ember, orange to dark red");
        assert_eq!(named(palette::color("basil").unwrap()), "Basil, dark teal to dark green");
        // Not "Blue, blue".
        assert_eq!(named(palette::color("blue").unwrap()), "Blue");
        assert_eq!(named(palette::wallpaper("sky").unwrap()), "Sky, light blue");
        assert_eq!(swatch("Auto", None), "Auto");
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
