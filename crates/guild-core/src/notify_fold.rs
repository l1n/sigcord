//! What the apps show for core's notifications, the same on every one
//! (see docs/design/notifications.md). Core has already picked which
//! messages notify (settings, mutes, Do Not Disturb) and hidden what AutoMod
//! flagged; this folds them into what's on screen. The apps gather a burst
//! for [`GATHER_MS`], call [`fold`], post what it gives them (that's all
//! they do: the OS's notifications, or the desktop's toasts), and call it
//! again at `wake_at` with nothing new.
//!
//! - One notification per chat, replaced by its newest message, saying how
//!   many more since the chat was last read: "Ada: hi (+2 more)".
//! - A chat alerts at most once every [`PER_CHAT_MS`]. What comes sooner
//!   is held, not dropped, and shown when that's up.
//! - More than [`BURST`] chats at once (say, back after being offline)
//!   become one: "7 new messages / In #a, #b and 3 more".
//! - The chat in front of the user is skipped, and forgotten.
//! - An event reminder stands alone, never held or folded.
//!
//! Pure: the state is the caller's, and serialises (the phone keeps it as
//! JSON and passes it through `sg_pure`'s `notify_fold`).

use crate::backend::Attachment;
use crate::views::Notification;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How long the apps gather a burst before folding it.
pub const GATHER_MS: u64 = 400;
/// A chat alerts at most this often.
pub const PER_CHAT_MS: u64 = 5_000;
/// More chats than this at once become one notification.
pub const BURST: usize = 4;
/// A chat's notification shows this many of its newest messages.
pub const CONVERSATION: usize = 8;
/// Chats remembered (their counts and conversation) until read.
const KEPT: usize = 64;

/// A message AutoMod flagged, as its notification says it (never its text).
pub const FLAGGED: &str = "Flagged by AutoMod";

/// What's been shown, per chat, between folds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoldState {
    #[serde(default)]
    chats: BTreeMap<String, Chat>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Chat {
    /// When it last alerted (ms).
    #[serde(default)]
    shown_at: u64,
    /// Its messages that notified since it was last read.
    #[serde(default)]
    unseen: u32,
    /// How many of the newest of those wait for `PER_CHAT_MS` to pass.
    #[serde(default)]
    held: u32,
    /// One of those held mentions us.
    #[serde(default)]
    mention: bool,
    /// The chat's read marker, as its newest notification had it.
    #[serde(default)]
    read_up_to: u64,
    /// The chat, as its newest notification had it.
    #[serde(default)]
    title: String,
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    direct: bool,
    #[serde(default)]
    can_send: bool,
    /// From someone whose message request we haven't answered.
    #[serde(default)]
    request: bool,
    /// The newest of its unseen messages, oldest first: the conversation.
    #[serde(default)]
    recent: Vec<ShownMessage>,
}

impl Chat {
    fn due(&self, now: u64) -> bool {
        self.held > 0 && (now < self.shown_at || now - self.shown_at >= PER_CHAT_MS)
    }

    fn newest_at(&self) -> u64 {
        self.recent.last().map_or(0, |m| m.at)
    }
}

/// One notification to post (or replace).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// What it replaces: the chat's group, "event:<id>", or "summary".
    pub tag: String,
    pub title: String,
    pub body: String,
    /// The chat a tap opens; none for a summary or an event reminder.
    pub group: Option<String>,
    pub server: Option<String>,
    /// A reminder that this event is starting: a tap opens the events.
    pub event: Option<String>,
    /// The chat's name, without "Message request ·".
    pub chat: String,
    pub mention: bool,
    /// From someone whose message request we haven't answered.
    pub request: bool,
    /// A 1:1 chat (Android shows no chat name then).
    pub direct: bool,
    /// Reply makes sense: not a request, and we may post there.
    pub reply: bool,
    /// The chat's newest messages since it was read, oldest first, for a
    /// conversation: the last is the one the body shows.
    pub messages: Vec<ShownMessage>,
}

/// A message in a chat's notification.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShownMessage {
    /// Tells senders apart: their ACI, or for a webhook's or bridged
    /// author's post that name under its host's ACI (one bridge account
    /// posts as many people).
    pub sender: String,
    /// The account it came from.
    pub author: String,
    pub name: String,
    pub text: String,
    pub at: u64,
    /// Their avatar's colour, as the chat draws it (`fmt::avatar_index`).
    pub seed: String,
    /// Posted through a webhook or a bridge: no Signal profile photo,
    /// but maybe the picture its host sent (fetched like an attachment).
    pub webhook: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_avatar: Option<Attachment>,
}

impl From<&Notification> for ShownMessage {
    fn from(n: &Notification) -> Self {
        let (sender, seed) = match &n.webhook {
            Some(w) => (format!("webhook:{}:{w}", n.author), format!("webhook:{w}")),
            None => (n.author.clone(), n.author.clone()),
        };
        ShownMessage {
            sender,
            author: n.author.clone(),
            name: n.author_name.clone(),
            text: n.body.clone(),
            at: n.sent_at,
            seed,
            webhook: n.webhook.is_some(),
            webhook_avatar: n.webhook_avatar.clone(),
        }
    }
}

/// What a fold gives.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folded {
    /// To post, in order (the newest chat last).
    pub shown: Vec<Shown>,
    /// When to fold again with nothing new, to show what's held back.
    pub wake_at: Option<u64>,
}

/// Fold `batch` (core's notifications, oldest first) into what to show at
/// `now` (ms). `open` is the chat in front of the user: none when the app
/// isn't.
pub fn fold(state: &mut FoldState, batch: Vec<Notification>, open: Option<&str>, now: u64) -> Folded {
    let mut shown = vec![];
    // The chat in front is being read: nothing of it is held or counted.
    if let Some(g) = open {
        state.chats.remove(g);
    }
    for n in batch {
        if let Some(id) = n.event.clone() {
            shown.push(Shown {
                tag: format!("event:{id}"),
                chat: n.title.clone(),
                title: n.title,
                body: n.body,
                server: n.server,
                event: Some(id),
                ..Default::default()
            });
            continue;
        }
        if Some(n.group.as_str()) == open {
            continue;
        }
        let c = state.chats.entry(n.group.clone()).or_default();
        if n.read_up_to > c.read_up_to {
            // Read since its last notification: what came before is seen.
            c.recent.retain(|m| m.at > n.read_up_to);
            c.unseen = c.recent.len() as u32;
            c.held = c.held.min(c.unseen);
            c.request &= c.unseen > 0;
            c.read_up_to = n.read_up_to;
        }
        c.unseen += 1;
        c.held += 1;
        c.mention |= n.mention;
        c.request |= n.request;
        c.recent.push(ShownMessage::from(&n));
        if c.recent.len() > CONVERSATION {
            c.recent.remove(0);
        }
        (c.title, c.server, c.direct, c.can_send) = (n.title, n.server, n.direct, n.can_send);
    }
    let mut due: Vec<String> = state.chats.iter().filter(|(_, c)| c.due(now)).map(|(g, _)| g.clone()).collect();
    due.sort_by_key(|g| (state.chats[g].newest_at(), g.clone()));
    if due.len() > BURST {
        shown.push(summary(state, &due));
    } else {
        shown.extend(due.iter().map(|g| chat_shown(g, &state.chats[g])));
    }
    for g in &due {
        let c = state.chats.get_mut(g).expect("due");
        (c.held, c.mention, c.shown_at) = (0, false, now);
    }
    let wake_at = state.chats.values().filter(|c| c.held > 0).map(|c| c.shown_at.saturating_add(PER_CHAT_MS)).min();
    forget_extra(state);
    Folded { shown, wake_at }
}

/// One chat's notification: its newest message, and how many more.
fn chat_shown(group: &str, c: &Chat) -> Shown {
    let newest = c.recent.last().expect("a held chat has a message");
    // A 1:1 chat is already titled with the sender's name.
    let line = if c.direct || newest.name.is_empty() { newest.text.clone() } else { format!("{}: {}", newest.name, newest.text) };
    Shown {
        tag: group.to_string(),
        title: if c.request { format!("Message request · {}", c.title) } else { c.title.clone() },
        body: if c.unseen > 1 { format!("{line} (+{} more)", c.unseen - 1) } else { line },
        group: Some(group.to_string()),
        server: c.server.clone(),
        event: None,
        chat: c.title.clone(),
        mention: c.mention,
        request: c.request,
        direct: c.direct,
        // A request is answered in the app (Accept first).
        reply: !c.request && c.can_send,
        messages: c.recent.clone(),
    }
}

/// Many chats at once: one notification for them all.
fn summary(state: &FoldState, due: &[String]) -> Shown {
    let chats: Vec<&Chat> = due.iter().map(|g| &state.chats[g]).collect();
    let total: u32 = chats.iter().map(|c| c.held).sum();
    let titles: Vec<&str> = chats.iter().map(|c| c.title.as_str()).collect();
    let body = match titles.as_slice() {
        [a, b, rest @ ..] if rest.len() > 1 => format!("In {a}, {b} and {} more", rest.len()),
        _ => format!("In {}", join_and(&titles)),
    };
    Shown {
        tag: "summary".into(),
        title: format!("{total} new messages"),
        body,
        mention: chats.iter().any(|c| c.mention),
        ..Default::default()
    }
}

fn join_and(xs: &[&str]) -> String {
    match xs {
        [] => String::new(),
        [a] => a.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Chats never read are forgotten, least lately shown first, beyond
/// [`KEPT`] (one with messages held back is kept).
fn forget_extra(state: &mut FoldState) {
    while state.chats.len() > KEPT {
        let Some(g) = state.chats.iter().filter(|(_, c)| c.held == 0).min_by_key(|(_, c)| c.shown_at).map(|(g, _)| g.clone()) else { return };
        state.chats.remove(&g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(group: &str, title: &str, author: &str, body: &str, at: u64) -> Notification {
        Notification {
            group: group.into(),
            title: title.into(),
            author: format!("aci-{author}"),
            author_name: author.into(),
            body: body.into(),
            sent_at: at,
            can_send: true,
            ..Default::default()
        }
    }

    fn titles(f: &Folded) -> Vec<(String, String)> {
        f.shown.iter().map(|s| (s.title.clone(), s.body.clone())).collect()
    }

    const T: u64 = 1_000_000;

    #[test]
    fn skips_the_open_chat_and_holds_a_second_alert_for_five_seconds() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![note("g1", "#general", "Ada", "hi", 1), note("g2", "#memes", "Grace", "lol", 2)], Some("g1"), T);
        assert_eq!(titles(&f), [("#memes".into(), "Grace: lol".into())]);
        assert_eq!(f.wake_at, None);
        // Within 5 s, #memes is held, not dropped, and shown when that's up.
        let f = fold(&mut s, vec![note("g2", "#memes", "Grace", "again", 3)], None, T + 2_000);
        assert!(f.shown.is_empty());
        assert_eq!(f.wake_at, Some(T + PER_CHAT_MS));
        let f = fold(&mut s, vec![], None, T + PER_CHAT_MS);
        assert_eq!(titles(&f), [("#memes".into(), "Grace: again (+1 more)".into())]);
        assert_eq!(f.wake_at, None);
        // Opening it forgets it.
        fold(&mut s, vec![], Some("g2"), T + 6_000);
        let f = fold(&mut s, vec![note("g2", "#memes", "Grace", "later", 4)], None, T + 20_000);
        assert_eq!(titles(&f), [("#memes".into(), "Grace: later".into())]);
    }

    #[test]
    fn counts_since_the_chat_was_read() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![note("g1", "#general", "Ada", "one", 10), note("g1", "#general", "Grace", "two", 11)], None, T);
        assert_eq!(titles(&f), [("#general".into(), "Grace: two (+1 more)".into())]);
        assert_eq!(f.shown[0].messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        // Read on another device (or from the notification): its marker moved.
        let mut n = note("g1", "#general", "Ada", "three", 20);
        n.read_up_to = 11;
        let f = fold(&mut s, vec![n], None, T + 10_000);
        assert_eq!(titles(&f), [("#general".into(), "Ada: three".into())]);
        assert_eq!(f.shown[0].messages.len(), 1, "the conversation starts again");
    }

    #[test]
    fn many_chats_at_once_become_one() {
        let mut s = FoldState::default();
        let batch: Vec<_> = (0..6).map(|i| note(&format!("g{i}"), &format!("#c{i}"), "Ada", "x", i)).collect();
        let f = fold(&mut s, batch, None, T);
        assert_eq!(titles(&f), [("6 new messages".into(), "In #c0, #c1 and 4 more".into())]);
        assert_eq!((f.shown[0].group.as_deref(), f.shown[0].tag.as_str()), (None, "summary"));
        // Two chats with three each: two notifications, each folded.
        let mut s = FoldState::default();
        let batch: Vec<_> = (0..6).map(|i| note(&format!("g{}", i % 2), &format!("#c{}", i % 2), "Ada", &format!("m{i}"), i)).collect();
        let f = fold(&mut s, batch, None, T);
        assert_eq!(titles(&f), [("#c0".into(), "Ada: m4 (+2 more)".into()), ("#c1".into(), "Ada: m5 (+2 more)".into())]);
    }

    #[test]
    fn requests_one_to_ones_webhooks_and_reminders() {
        let mut s = FoldState::default();
        let mut req = note("dm", "Sam", "Sam", "hello?", 1);
        (req.request, req.direct) = (true, true);
        let mut hook = note("g1", "#general", "Dee", "from Discord", 2);
        (hook.webhook, hook.author) = (Some("Dee".into()), "aci-bridge".into());
        let mut ev = note("g2", "Night Owls", "Ada", "Movie night is starting now", 3);
        (ev.event, ev.server) = (Some("e1".into()), Some("s1".into()));
        let mut news = note("g3", "#news", "Ada", "news", 4);
        news.can_send = false;
        let f = fold(&mut s, vec![req, hook, ev, news], Some("g2"), T);
        let by = |tag: &str| f.shown.iter().find(|s| s.tag == tag).unwrap().clone();
        let r = by("dm");
        assert_eq!((r.title.as_str(), r.body.as_str(), r.chat.as_str(), r.request, r.reply, r.direct), ("Message request · Sam", "hello?", "Sam", true, false, true));
        let h = by("g1");
        assert_eq!(h.messages[0].sender, "webhook:aci-bridge:Dee");
        assert_eq!((h.messages[0].seed.as_str(), h.messages[0].webhook), ("webhook:Dee", true));
        let e = by("event:e1");
        assert_eq!((e.event.as_deref(), e.group.as_deref(), e.server.as_deref()), (Some("e1"), None, Some("s1")), "shown even with its channel open");
        assert!(!by("g3").reply, "announcement-only");
        assert_eq!(f.shown[0].tag, "event:e1", "reminders first");
    }

    #[test]
    fn the_state_round_trips_and_stays_bounded() {
        let mut s = FoldState::default();
        for i in 0..100 {
            fold(&mut s, vec![note(&format!("g{i}"), "#c", "Ada", "x", i)], None, T + i * 10_000);
        }
        assert_eq!(s.chats.len(), KEPT);
        assert!(s.chats.contains_key("g99") && !s.chats.contains_key("g0"));
        let back: FoldState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        // A mention among those held is kept until shown.
        let mut s = FoldState::default();
        fold(&mut s, vec![note("g1", "#general", "Ada", "a", 1)], None, T);
        let mut m = note("g1", "#general", "Ada", "@you", 2);
        m.mention = true;
        fold(&mut s, vec![m, note("g1", "#general", "Ada", "c", 3)], None, T + 1_000);
        let f = fold(&mut s, vec![], None, T + 6_000);
        assert!(f.shown[0].mention);
    }
}
