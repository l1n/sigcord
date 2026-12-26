//! What a message row shows besides its text, worked out once for every
//! app (see DESIGN.md, The message view): what we may do to it, whether it
//! goes on under the one before, whether its emoji are drawn large, what
//! its files are, its link previews' words, and who's typing. The desktop
//! reads these from [`MessageView`]; the phone gets them in its JSON.

use super::MessageView;
use crate::backend::{Attachment, LinkPreview};
use crate::control::Button;
use crate::emoji::Segment;
use crate::rich::Span;
use serde::{Deserialize, Serialize, Serializer};

/// What we may do to a message where it is, as core allows it: the apps
/// offer these and nothing else. Copy and the like aren't here: they're
/// always there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageActions {
    /// Reply: where we may post (the chat's `can_send`), as the composer
    /// the reply goes in is open only there; not in an archived thread
    /// ([`read_only`]). Both apps offered it everywhere, and a reply
    /// started where the composer was closed had nowhere to go.
    #[serde(default)]
    pub can_reply: bool,
    /// Ours, and only text: an edit replaces the text alone, so a message
    /// with files, a sticker, a poll or view-once media stays as sent
    /// ([`crate::client::Client::edit_message`] refuses the rest).
    #[serde(default)]
    pub can_edit: bool,
    /// For everyone: ours, or anyone's as an admin of the Signal group.
    #[serde(default)]
    pub can_delete: bool,
    #[serde(default)]
    pub can_pin: bool,
    /// Start a thread on it: in a server's text or announcement channel
    /// where we may post (not timed out), not in a thread, and only once.
    #[serde(default)]
    pub can_thread: bool,
    /// Report it to the server's moderators: someone else's, in a server.
    #[serde(default)]
    pub can_report: bool,
    /// Add a reaction: where reacting is allowed and we're not timed out.
    #[serde(default)]
    pub can_react: bool,
    /// Mark Unread from here (Discord's, Alt+click on the computer):
    /// someone else's message, shown in its chat, not a thread's.
    #[serde(default)]
    pub can_mark_unread: bool,
    /// Forward it to other chats ([`crate::forward`]): needs no right
    /// here, but not a view-once, a poll or what isn't a message's content.
    #[serde(default)]
    pub can_forward: bool,
    /// The attachments (their places) we may save to our favourite GIFs
    /// ([`crate::media::saveable_gif`]): every one, not view-once media.
    /// The computer starred each GIF; the phone offered the first alone.
    #[serde(default)]
    pub save_gifs: Vec<usize>,
}

/// How long after the one before a message still goes on under it.
pub const GROUP_GAP_MS: u64 = 5 * 60 * 1000;

/// Whether `m` goes on under `prev` (Discord's grouping), in a channel or
/// a thread alike: the same author under the same name, not a call, a
/// passed-on post or a reply, both from history or both not, and within
/// [`GROUP_GAP_MS`]. A mention of us doesn't break it: the row is
/// highlighted instead.
pub fn continues(prev: &MessageView, m: &MessageView) -> bool {
    prev.author == m.author
        && prev.webhook == m.webhook
        && prev.call.is_none()
        && m.call.is_none()
        && prev.crosspost.is_none()
        && m.crosspost.is_none()
        && prev.imported == m.imported
        && m.quote.is_none()
        && m.sent_at.saturating_sub(prev.sent_at) < GROUP_GAP_MS
}

/// Set `grouped` on each of a list, oldest first.
pub fn mark_grouped(list: &mut [MessageView]) {
    for i in 0..list.len() {
        let g = i > 0 && continues(&list[i - 1], &list[i]);
        list[i].grouped = g;
    }
}

/// A thread's messages (its root first, if `root_author` and
/// `root_sent_at` are it) as its view shows them: no thread to start in a
/// thread; a reply to the root says so by being here, so its quote of the
/// root isn't shown (and doesn't break the grouping); and the first reply
/// starts afresh under the root.
pub fn finish_thread(list: &mut [MessageView], root_author: &str, root_sent_at: u64) {
    let is_root = |m: &MessageView| m.author == root_author && m.sent_at == root_sent_at;
    let replies = match list.split_first_mut() {
        Some((root, rest)) if is_root(root) => {
            root.actions.can_thread = false;
            root.grouped = false;
            rest
        }
        _ => list,
    };
    for m in replies.iter_mut() {
        m.actions.can_thread = false;
        if m.quote.as_ref().is_some_and(|q| q.author == root_author && q.sent_at == root_sent_at) {
            m.quote = None;
        }
    }
    mark_grouped(replies);
}

/// An archived thread's messages (its root too, as shown there): it's
/// read-only until someone who manages it unarchives it, so nothing in
/// it takes a reply, a reaction or an edit (Discord's, for an archived
/// thread). Its composer is closed on both apps, yet their menus still
/// offered Reply, with nowhere for it to go. Delete, Pin and Report stay:
/// taking back or moderating a message doesn't wait for an unarchive.
pub fn read_only(list: &mut [MessageView]) {
    for m in list {
        m.actions.can_reply = false;
        m.actions.can_react = false;
        m.actions.can_edit = false;
        m.actions.can_thread = false;
    }
}

/// Whether text is nothing but a few emoji (Discord's jumbo emoji): up to
/// 27, with only spaces between, none of them a mention or hidden in a
/// spoiler.
pub fn jumbo(spans: &[Span]) -> bool {
    let n = spans.iter().filter(|s| !matches!(s.segment, Segment::Text { .. })).count();
    n > 0
        && n <= 27
        && spans.iter().all(|s| match &s.segment {
            Segment::Text { text } => s.mention.is_none() && text.trim().is_empty(),
            _ => !s.style.spoiler,
        })
}

/// Who's typing, as the line under the chat says it: "Ada is typing…",
/// "Ada and Bo are typing…", "Ada, Bo and Cy are typing…", then
/// "Several people are typing…" (Discord names up to three). Empty for
/// no one.
pub fn typing_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => format!("{a} is typing…"),
        [a, b] => format!("{a} and {b} are typing…"),
        [a, b, c] => format!("{a}, {b} and {c} are typing…"),
        _ => "Several people are typing…".into(),
    }
}

/// "example.org" from "https://www.example.org/a/b": a link's site, as a
/// preview card names it.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // No one's name and password, nor the port.
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_ascii_lowercase()
}

impl LinkPreview {
    /// Its site: "example.org" (see [`host_of`]).
    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    /// Its title, or with none the link itself, so a card always has
    /// something to click.
    pub fn display_title(&self) -> String {
        match self.title.trim() {
            "" => self.url.clone(),
            t => t.to_string(),
        }
    }
}

/// An attachment with its [`crate::media::Kind`], for the JSON.
#[derive(Serialize)]
struct WithKind<'a> {
    #[serde(flatten)]
    a: &'a Attachment,
    kind: crate::media::Kind,
}

pub(super) fn attachments_with_kinds<S: Serializer>(list: &[Attachment], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(list.iter().map(|a| WithKind { a, kind: crate::media::kind(a) }))
}

pub(crate) fn cover_with_kind<S: Serializer>(cover: &Option<Attachment>, s: S) -> Result<S::Ok, S::Error> {
    cover.as_ref().map(|a| WithKind { a, kind: crate::media::kind(a) }).serialize(s)
}

pub(super) fn previews_with_words<S: Serializer>(list: &[LinkPreview], s: S) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Words<'a> {
        #[serde(flatten)]
        p: &'a LinkPreview,
        host: String,
        display_title: String,
    }
    s.collect_seq(list.iter().map(|p| Words { p, host: p.host(), display_title: p.display_title() }))
}

/// A bot's select menu's rule, over its choices: "Pick 2", "Pick up to
/// 3", "Pick 1 to 2"; empty when one choice is all it takes.
pub fn select_rule(menu: &Button) -> String {
    let (min, max) = (menu.min as usize, menu.max_picks());
    match () {
        _ if max <= 1 => String::new(),
        _ if min >= max => format!("Pick {max}"),
        _ if min == 0 => format!("Pick up to {max}"),
        _ => format!("Pick {min} to {max}"),
    }
}

pub(super) fn buttons_with_rules<S: Serializer>(list: &[Button], s: S) -> Result<S::Ok, S::Error> {
    // A select menu's rule and how many it takes, as core checks them
    // (`Button::accepts`); nothing more on a plain button.
    #[derive(Serialize)]
    struct Rules<'a> {
        #[serde(flatten)]
        b: &'a Button,
        #[serde(skip_serializing_if = "Option::is_none")]
        rule: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_picks: Option<usize>,
    }
    s.collect_seq(list.iter().map(|b| {
        let select = b.is_select();
        Rules { b, rule: select.then(|| select_rule(b)), max_picks: select.then(|| b.max_picks()) }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::Style;

    #[test]
    fn select_rules_say_how_many() {
        let menu = |min, max, n: usize| Button {
            id: "m".into(),
            label: "Pick".into(),
            options: (0..n).map(|i| crate::control::SelectOption { value: i.to_string(), label: i.to_string(), ..Default::default() }).collect(),
            min,
            max,
            ..Default::default()
        };
        assert_eq!(select_rule(&menu(0, 0, 3)), "", "one choice");
        assert_eq!(select_rule(&menu(1, 1, 3)), "");
        assert_eq!(select_rule(&menu(1, 2, 3)), "Pick 1 to 2");
        assert_eq!(select_rule(&menu(0, 3, 5)), "Pick up to 3");
        assert_eq!(select_rule(&menu(2, 2, 3)), "Pick 2");
        assert_eq!(select_rule(&menu(0, 9, 2)), "Pick up to 2", "no more than there are");
        let j = buttons_with_rules(&[menu(1, 2, 3), Button { id: "b".into(), label: "Go".into(), ..Default::default() }], serde_json::value::Serializer).unwrap();
        assert_eq!((&j[0]["rule"], &j[0]["max_picks"]), (&serde_json::json!("Pick 1 to 2"), &serde_json::json!(2)));
        assert!(j[1].get("rule").is_none() && j[1]["label"] == "Go");
    }

    #[test]
    fn typing_names_up_to_three() {
        let n = |v: &[&str]| typing_line(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), "");
        assert_eq!(n(&["Ada"]), "Ada is typing…");
        assert_eq!(n(&["Ada", "Bo"]), "Ada and Bo are typing…");
        assert_eq!(n(&["Ada", "Bo", "Cy"]), "Ada, Bo and Cy are typing…");
        assert_eq!(n(&["Ada", "Bo", "Cy", "Di"]), "Several people are typing…");
    }

    #[test]
    fn previews_name_their_site_and_always_have_a_title() {
        let p = |url: &str, title: &str| LinkPreview { url: url.into(), title: title.into(), ..Default::default() };
        assert_eq!(p("https://www.example.org/x", "").host(), "example.org");
        assert_eq!(p("https://www.example.org/x", "").display_title(), "https://www.example.org/x");
        assert_eq!(p("http://signal.org", "  Signal  ").display_title(), "Signal");
        assert_eq!(host_of("https://user:pw@Docs.Example.org:8443/a?b#c"), "docs.example.org");
        assert_eq!(host_of("example.org/path"), "example.org");
        let j = serde_json::to_value(super::super::ThreadView::default()).unwrap();
        assert!(j["cover"].is_null());
    }

    fn span(segment: Segment, spoiler: bool) -> Span {
        Span { segment, style: Style { spoiler, ..Default::default() }, mention: None, link: None, group: None }
    }

    #[test]
    fn jumbo_is_only_emoji() {
        let e = || Segment::Emoji { text: "😀".into(), files: vec![] };
        let t = |s: &str| Segment::Text { text: s.into() };
        assert!(jumbo(&[span(e(), false), span(t(" "), false), span(e(), false)]));
        assert!(!jumbo(&[span(e(), false), span(t(" hi"), false)]));
        assert!(!jumbo(&[span(e(), true)]), "a spoiler stays small");
        assert!(!jumbo(&[span(t("  "), false)]));
        assert!(!jumbo(&vec![span(e(), false); 28]));
        assert!(jumbo(&vec![span(e(), false); 27]));
        let mut mention = span(t("@Ada"), false);
        mention.mention = Some("a".into());
        assert!(!jumbo(&[span(e(), false), mention]));
    }
}
