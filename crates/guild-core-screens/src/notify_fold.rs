//! What the apps show for core's notifications, the same on every one
//! (see docs/design/notifications.md). Core has already picked which
//! messages notify (settings, mutes, Do Not Disturb) and hidden what AutoMod
//! flagged; this folds them into what's on screen. The apps gather a burst
//! for [`GATHER_MS`], call [`fold`], take down and post what it gives them
//! (that's all they do: the OS's notifications, or the desktop's toasts),
//! and call it again at `wake_at` with nothing new.
//!
//! - One notification per chat, replaced by its newest message, saying how
//!   many more since the chat was last read: "Ada: hi (+2 more)".
//! - A chat alerts at most once every [`PER_CHAT_MS`]. What comes sooner
//!   is held, not dropped, and shown when that's up.
//! - With another of our devices in use, a message waits
//!   [`ELSEWHERE_MS`] first (`Notification::wait`), as Signal's apps wait:
//!   read there meanwhile, it's never shown. A chat's wait runs from its
//!   first unread message, however many follow. See
//!   docs/design/notifications.md, Another device in use.
//! - More than [`BURST`] chats at once (say, back after being offline)
//!   become one: "7 new messages / In #a, #b and 3 more".
//! - The chat in front of the user is skipped, and forgotten.
//! - An event reminder stands alone, never held or folded, and so does
//!   what comes ready to show (`Notification::shown`: a scheduled message
//!   that wasn't sent).
//! - A chat that's read, here or on another device, takes its notification
//!   down ([`Folded::gone`]) and what it had held is never shown. Read in
//!   part, its notification says what's left, without alerting again
//!   ([`Shown::quiet`]). See docs/design/notifications.md, Read somewhere
//!   else.
//! - Someone new whose name is found after their message notified is named
//!   in what's up, as quietly.
//! - Reactions to our messages have their own beside the chat's
//!   (notify_fold/reactions.rs).
//! - While App lock has sigcord locked ([`FoldState::lock`]) they keep the
//!   names and leave out the rest: "Locked message", and nothing to answer
//!   with. As it locks or unlocks, what's up is said again so, quietly. As
//!   Signal's on Android (docs/design/app-lock.md, Notifications).
//!
//! Pure: the state is the caller's, and serialises (the phone keeps it as
//! JSON and passes it through `sg_pure`'s `notify_fold`).

use crate::backend::Attachment;
use crate::lang::Word;
use crate::views::Notification;
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod locked;
mod reactions;
pub use reactions::tag_message;

/// How long the apps gather a burst before folding it.
pub const GATHER_MS: u64 = 400;
/// A chat alerts at most this often.
pub const PER_CHAT_MS: u64 = 5_000;
/// How long a message waits while another of our devices is in use, in
/// case it's read there (Signal-Android's; Signal-iOS waits 20 s).
pub const ELSEWHERE_MS: u64 = 5_000;
/// More chats than this at once become one notification.
pub const BURST: usize = 4;
/// A chat's notification shows this many of its newest messages.
pub const CONVERSATION: usize = 8;
/// Chats remembered (their counts and conversation) until read.
const KEPT: usize = 64;
/// How many of a chat's unseen messages before its [`CONVERSATION`] have
/// their times kept, to count what's left when it's read in part.
const TIMES: usize = 200;
/// The tag of the one for many chats.
const SUMMARY: &str = "summary";

/// A message AutoMod flagged, as its notification says it (never its text).
pub const FLAGGED: Word = word!("Flagged by AutoMod");

/// What's been shown, per chat, between folds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoldState {
    #[serde(default)]
    chats: BTreeMap<String, Chat>,
    /// The chats the last summary told of that aren't read yet, each with
    /// the time of its newest message then.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    summary: BTreeMap<String, u64>,
    /// Reactions to our messages.
    #[serde(default, skip_serializing_if = "reactions::Reactions::is_empty")]
    reactions: reactions::Reactions,
    /// Whether sigcord is locked, and what that needs said again.
    #[serde(default, skip_serializing_if = "locked::Lock::is_empty")]
    lock: locked::Lock,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Chat {
    /// When it last alerted (ms).
    #[serde(default)]
    shown_at: u64,
    /// Its messages that notified since it was last read.
    #[serde(default)]
    unseen: u32,
    /// How many of the newest of those aren't shown yet: they wait for
    /// `PER_CHAT_MS` or `ELSEWHERE_MS` to pass.
    #[serde(default)]
    held: u32,
    /// When each of those came (ms): 0 for one with no wait of its own. Of
    /// more than [`TIMES`], the last, the first of them for all before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    came: Vec<u64>,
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
    /// When the unseen ones before those were sent (the last [`TIMES`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    before: Vec<u64>,
    /// How many messages its own notification says there are: 0 with none
    /// up (the user may have swept one away, which only the apps can see).
    #[serde(default)]
    says: u32,
    /// How many of those are unseen still: the oldest unseen ones. The
    /// rest are held, or were in a summary.
    #[serde(default)]
    said: u32,
}

fn passed(at: u64, ms: u64, now: u64) -> bool {
    now.saturating_sub(at) >= ms
}

impl Chat {
    /// Something's held, and the chat may alert again.
    fn due(&self, now: u64) -> bool {
        self.held > 0 && passed(self.shown_at, PER_CHAT_MS, now) && self.waited(now)
    }

    /// One held needn't wait (any longer) for our other device.
    fn waited(&self, now: u64) -> bool {
        self.came.is_empty() || self.came.iter().any(|t| *t == 0 || passed(*t, ELSEWHERE_MS, now))
    }

    /// When what's held is due, if nothing more happens.
    fn due_at(&self) -> u64 {
        let waited = match self.came.iter().min() {
            None | Some(0) => 0,
            Some(first) => first.saturating_add(ELSEWHERE_MS),
        };
        waited.max(self.shown_at.saturating_add(PER_CHAT_MS))
    }

    fn newest_at(&self) -> u64 {
        self.recent.last().map_or(0, |m| m.at)
    }

    /// `came`: when, if it waits for our other device, else 0.
    fn add(&mut self, m: ShownMessage, came: u64) {
        self.unseen += 1;
        self.held += 1;
        self.came.push(came);
        if self.came.len() > TIMES {
            // The next stands for it too, so a flood doesn't stretch the wait.
            let first = self.came.remove(0);
            self.came[0] = self.came[0].min(first);
        }
        self.recent.push(m);
        if self.recent.len() > CONVERSATION {
            self.before.push(self.recent.remove(0).at);
        }
        if self.before.len() > TIMES {
            self.before.remove(0);
        }
    }

    /// Read up to `up_to`: what was sent till then is seen.
    fn read(&mut self, up_to: u64) {
        let times: Vec<u64> = self.before.iter().copied().chain(self.recent.iter().map(|m| m.at)).collect();
        // The oldest of very many, whose times aren't kept: seen once any is.
        let untimed = (self.unseen as usize).saturating_sub(times.len());
        let unread = |i: usize| times.get(i.saturating_sub(untimed)).is_some_and(|t| *t > up_to);
        // Unseen ones are numbered as they came: how many of these still are.
        let left = |from: u32, to: u32| (from as usize..to as usize).filter(|i| unread(*i)).count() as u32;
        // Of those held, the last have when they came.
        let first = self.unseen as usize - self.came.len().min(self.unseen as usize);
        let mut i = first..;
        self.came.retain(|_| i.next().is_some_and(unread));
        let (unseen, held, said) = (left(0, self.unseen), left(self.unseen.saturating_sub(self.held), self.unseen), left(0, self.said));
        self.before.retain(|t| *t > up_to);
        self.recent.retain(|m| m.at > up_to);
        (self.unseen, self.held, self.said) = (unseen, held, said);
        if self.recent.is_empty() {
            // Nothing left to say it by (only older ones, by a clock ahead).
            self.before.clear();
            self.came.clear();
            (self.unseen, self.held, self.said) = (0, 0, 0);
        }
        self.mention &= self.held > 0;
        self.request &= self.unseen > 0;
        self.read_up_to = self.read_up_to.max(up_to);
    }
}

impl Chat {
    /// `n.author` is called something else now. Whether this said their old
    /// name; one it knows by another (a server's nickname) stays.
    fn rename(&mut self, n: &Notification, old: &str) -> bool {
        let theirs = |m: &&mut ShownMessage| !m.webhook && m.author == n.author && m.name == old;
        let mut said = false;
        for m in self.recent.iter_mut().filter(theirs) {
            m.name = n.author_name.clone();
            said = true;
        }
        if said && self.direct && self.title == old {
            self.title = n.author_name.clone();
        }
        said
    }
}

/// One notification to post (or replace).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// What it replaces: the chat's group, "event:<id>", "summary",
    /// "reply-failed:<group>" ([`reply_failed`]), "scheduled:<group>"
    /// ([`crate::scheduled::not_sent`]; "scheduled:unread:<group>",
    /// [`crate::scheduled::unreadable`]), "reactions:<group>:<our
    /// message's time>" or "reactions". [`tag_chat`] and [`tag_message`]
    /// read it back.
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
    /// Nothing new: some of what it said has been read, or someone in it is
    /// called something else now. It takes the place
    /// of the one that's up, with no sound and no banner, and isn't posted
    /// where none is (the user swept it away).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// Something new, but not worth a sound or a banner: posted, whether or
    /// not its tag is up already.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub silent: bool,
    /// It's about this message of ours (when it was sent): a tap opens the
    /// chat there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<u64>,
    /// sigcord is locked: no message in it, and no buttons on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// The phones list a chat's notifications as one stack, the newest over
    /// the rest. This one is in a stack of its own, so named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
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
    /// To take down first, by tag: nothing they say is unread any more.
    #[serde(default)]
    pub gone: Vec<String>,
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
    let mut gone: Vec<String> = vec![];
    let mut renamed: BTreeSet<String> = BTreeSet::new();
    // Times ahead of us are from before the clock was put back. Nobody
    // knows how long ago that was, and showing one early beats holding it
    // for as long as the clock went back.
    for c in state.chats.values_mut() {
        c.shown_at = if c.shown_at > now { 0 } else { c.shown_at };
        c.came.iter_mut().filter(|t| **t > now).for_each(|t| *t = 0);
    }
    // The chat in front is being read: nothing of it is held or counted.
    if let Some(g) = open {
        state.chats.remove(g);
    }
    state.reactions.start(open, now);
    let mut reacted = vec![];
    for n in batch {
        if let Some(s) = n.shown {
            shown.push(*s);
            continue;
        }
        if let Some(what) = n.reacted {
            state.reactions.take(n, what, open, now, &mut reacted, &mut gone);
            continue;
        }
        if let Some(left) = n.read {
            read(state, n, left, &mut gone);
            continue;
        }
        if let Some(old) = &n.renamed {
            renamed.extend(state.chats.iter_mut().filter_map(|(g, c)| c.rename(&n, old).then(|| g.clone())));
            continue;
        }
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
            c.read(n.read_up_to);
        }
        let m = ShownMessage::from(&n);
        // Told of again (an app that starts asks for what it may have
        // missed, and a message can come meanwhile): it's there already.
        if c.recent.iter().any(|r| r.at == m.at && r.sender == m.sender) {
            continue;
        }
        c.add(m, if n.wait { now } else { 0 });
        c.mention |= n.mention;
        c.request |= n.request;
        (c.title, c.server, c.direct, c.can_send) = (n.title, n.server, n.direct, n.can_send);
    }
    // Read in part, or someone's name is new: what's left is said again. One with something held says
    // it all when that's shown, in a moment.
    for (g, c) in state.chats.iter_mut().filter(|(g, c)| c.held == 0 && c.said > 0 && (c.said < c.says || renamed.contains(*g))) {
        shown.push(Shown { quiet: true, ..chat_shown(g, c, state.lock.on) });
        (c.says, c.said) = (c.unseen, c.unseen);
    }
    let mut due: Vec<String> = state.chats.iter().filter(|(_, c)| c.due(now)).map(|(g, _)| g.clone()).collect();
    due.sort_by_key(|g| (state.chats[g].newest_at(), g.clone()));
    if due.len() > BURST {
        shown.push(summary(state, &due));
        state.summary = due.iter().map(|g| (g.clone(), state.chats[g].recent.iter().map(|m| m.at).max().unwrap_or(0))).collect();
    } else {
        for g in &due {
            let c = state.chats.get_mut(g).expect("due");
            shown.push(chat_shown(g, c, state.lock.on));
            (c.says, c.said) = (c.unseen, c.unseen);
        }
    }
    for g in &due {
        let c = state.chats.get_mut(g).expect("due");
        (c.held, c.mention, c.shown_at) = (0, false, now);
        c.came.clear();
    }
    let FoldState { chats, reactions, .. } = state;
    shown.extend(reactions.show(reacted, |g| chats.get(g).map_or(0, |c| c.shown_at), now));
    let wake_at = chats.values().filter(|c| c.held > 0).map(Chat::due_at).chain(reactions.wake_at()).min();
    // A read chat is kept only for when it last alerted.
    state.chats.retain(|_, c| c.unseen > 0 || !passed(c.shown_at, PER_CHAT_MS, now));
    forget_extra(state);
    // One posted again takes the old one's place by itself.
    gone.retain(|t| !shown.iter().any(|s| s.tag == *t));
    state.locked(&gone, &mut shown);
    Folded { gone, shown, wake_at }
}

/// `n` says its chat was read, `left` of it still unread: nothing read is
/// shown any more, neither what's up nor what's held.
fn read(state: &mut FoldState, n: Notification, left: u32, gone: &mut Vec<String>) {
    let mut down = |tag: String| {
        if !gone.contains(&tag) {
            gone.push(tag);
        }
    };
    if state.summary.get(&n.group).is_some_and(|newest| *newest <= n.read_up_to) {
        state.summary.remove(&n.group);
        if state.summary.is_empty() {
            down(SUMMARY.into());
        }
    }
    let Some(c) = state.chats.get_mut(&n.group) else {
        // One from before the app last started, maybe: its tag is all
        // that's known of it, not what it says. With nothing unread in the
        // chat, it goes.
        if left == 0 {
            down(n.group);
        }
        return;
    };
    c.read(n.read_up_to);
    if c.said == 0 {
        // All it said is read; what's held hasn't been said yet.
        c.says = 0;
        down(n.group);
    }
}

/// One chat's notification: its newest message, and how many more.
/// `locked`: who wrote them, without what.
fn chat_shown(group: &str, c: &Chat, locked: bool) -> Shown {
    let mut messages = c.recent.clone();
    if locked {
        messages.iter_mut().for_each(|m| m.text = locked::LOCKED_MESSAGE.text().into());
    }
    let newest = messages.last().expect("a held chat has a message");
    // A 1:1 chat is already titled with the sender's name.
    let line = if c.direct || newest.name.is_empty() { newest.text.clone() } else { tr!("{name}: {message}", in "a notification: who wrote, and what", name = crate::bidi::apart(&newest.name), message = newest.text) };
    Shown {
        tag: group.to_string(),
        title: if c.request { tr!("Message request · {name}", name = c.title) } else { c.title.clone() },
        body: if c.unseen > 1 { tr_n!(n = c.unseen - 1, "{line} (+{n} more)", line = crate::bidi::apart(&line)) } else { line },
        group: Some(group.to_string()),
        server: c.server.clone(),
        chat: c.title.clone(),
        mention: c.mention,
        request: c.request,
        direct: c.direct,
        // A request is answered in the app (Accept first).
        reply: !c.request && c.can_send,
        messages,
        ..Default::default()
    }
}

/// Many chats at once: one notification for them all.
fn summary(state: &FoldState, due: &[String]) -> Shown {
    let chats: Vec<&Chat> = due.iter().map(|g| &state.chats[g]).collect();
    let total: u32 = chats.iter().map(|c| c.held).sum();
    let titles: Vec<&str> = chats.iter().map(|c| c.title.as_str()).collect();
    Shown {
        tag: SUMMARY.into(),
        title: tr_n!(n = total, "1 new message", "{n} new messages"),
        body: in_chats(&titles),
        mention: chats.iter().any(|c| c.mention),
        ..Default::default()
    }
}

/// "In #a, #b and 3 more".
fn in_chats(titles: &[&str]) -> String {
    match titles {
        [a, b, rest @ ..] if rest.len() > 1 => tr_n!(n = rest.len(), "In {a}, {b} and {n} more"),
        _ => tr!("In {chats}", in "where new messages are: In #a, #b and #c", chats = crate::lang::list(titles)),
    }
}

/// A failed reply's tag starts so: the chat's group follows.
const REPLY_FAILED: &str = "reply-failed:";

/// A reply typed in a chat's notification that didn't go: why, in a
/// notification of its own. Not under the chat's tag, as the chat's next
/// message would replace it at once (and it would take the chat's
/// messages away), nor in the chat's stack, where that would cover it. A
/// tap opens the chat, where a reply that failed on its way waits with
/// Retry; no Reply, which would fail the same way.
pub fn reply_failed(group: &str, server: Option<String>, why: String) -> Shown {
    let tag = format!("{REPLY_FAILED}{group}");
    Shown {
        stack: Some(tag.clone()),
        tag,
        title: tr!("Couldn’t send your reply").into(),
        body: why,
        group: Some(group.to_string()),
        server,
        reply: false,
        ..Default::default()
    }
}

/// A reply typed in a notification that no chat can keep, as the account's
/// files can't be opened, or not in time: the notification has what was
/// typed (`text`; none where App lock is on, which shows nothing of a chat).
pub fn reply_unopened(group: &str, text: Option<&str>) -> Shown {
    reply_failed(group, None, match text {
        Some(reply) => tr!("sigcord couldn't open your messages, so it wasn't sent. You wrote: “{reply}”"),
        None => tr!("sigcord couldn't open your messages, so it wasn't sent.").into(),
    })
}

/// Nothing comes in then, and a phone that has sigcord running in its
/// pocket would show no sign of it.
pub fn unopened() -> Shown {
    Shown {
        tag: "unopened".into(),
        stack: Some("unopened".into()),
        title: tr!("sigcord can't open your messages").into(),
        body: tr!("No messages or calls come in until it can. Open sigcord to see why.").into(),
        ..Default::default()
    }
}

/// And a widget's Buzz then, in its friend's line.
pub const BUZZ_UNOPENED: Word = word!("Not sent: open sigcord");

/// The chat a notification's tag stands for, for an app that gets only the
/// tag back when it's pressed: a chat's own, a failed reply's, a scheduled
/// message's that wasn't sent, or that of reactions in it. None for a summary or an event's reminder. (Groups are
/// base64: no colons.)
pub fn tag_chat(tag: &str) -> Option<&str> {
    if tag == SUMMARY || tag == reactions::MANY || tag.starts_with("event:") {
        return None;
    }
    if let Some((group, _)) = tag_message(tag) {
        return Some(group);
    }
    if let Some(rest) = tag.strip_prefix(crate::scheduled::TAG) {
        return crate::scheduled::tag_chat(rest);
    }
    Some(tag.strip_prefix(REPLY_FAILED).unwrap_or(tag))
}

/// Chats never read are forgotten, least lately shown first, beyond
/// [`KEPT`] (one with messages held back is kept). Once read, theirs still
/// goes: by its tag, as one from before a restart.
fn forget_extra(state: &mut FoldState) {
    while state.chats.len() > KEPT {
        let Some(g) = state.chats.iter().filter(|(_, c)| c.held == 0).min_by_key(|(_, c)| c.shown_at).map(|(g, _)| g.clone()) else { return };
        state.chats.remove(&g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In another language: our words in it, and what people and servers
    /// wrote as they wrote it.
    #[test]
    fn made_up() {
        use crate::lang;
        lang::with(lang::MADE_UP, || {
            let mut s = FoldState::default();
            let f = fold(&mut s, vec![note("g1", "#general", "Ada", "one", 10), note("g1", "#general", "Grace", "two", 11)], None, T);
            assert_eq!(titles(&f), [("#general".into(), "[Grace: two (+1 ɱööŕéé)]".into())]);
            // More chats at once than one each.
            let all = (0..9).map(|i| note(&format!("c{i}"), &format!("#c{i}"), "Ada", "hi", 20 + i)).collect();
            let f = fold(&mut s, all, None, T + 60_000);
            assert_eq!(f.shown.len(), 1);
            assert!(f.shown[0].title.starts_with('[') && f.shown[0].title.contains('9'), "{}", f.shown[0].title);
            let failed = reply_failed("g1", None, "why".into());
            assert!(failed.title.starts_with('['), "{}", failed.title);
        });
    }

    /// A name or words from right to left don't turn round what we say of
    /// them (docs/design/right-to-left.md), and others have no marks.
    #[test]
    fn a_name_from_the_right_turns_nothing_round() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![note("g1", "#general", "נועה", "see you", 10)], None, T);
        assert_eq!(titles(&f), [("#general".into(), "\u{2068}נועה\u{2069}: see you".into())]);
        let f = fold(&mut s, vec![note("g1", "#general", "Ada", "מחר (2)", 11)], None, T + 60_000);
        assert_eq!(titles(&f), [("#general".into(), "\u{2068}Ada: מחר (2)\u{2069} (+1 more)".into())]);
    }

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

    /// A failed reply has a tag of its own, beside the chat's: the chat's
    /// next message doesn't replace it, nor it the chat's. Each tag reads
    /// back to the chat it opens.
    #[test]
    fn a_failed_reply_stands_beside_its_chat() {
        let mut s = FoldState::default();
        let chat = fold(&mut s, vec![note("g1+/=", "#general", "Ada", "hi", 1)], None, T).shown.remove(0);
        let failed = reply_failed("g1+/=", Some("s1".into()), "You're sending too fast.".into());
        assert_eq!((chat.tag.as_str(), failed.tag.as_str()), ("g1+/=", "reply-failed:g1+/="));
        assert_eq!((failed.title.as_str(), failed.body.as_str()), ("Couldn’t send your reply", "You're sending too fast."));
        assert_eq!((failed.group.as_deref(), failed.server.as_deref(), failed.reply), (Some("g1+/="), Some("s1"), false));
        // Nor under it, in a phone's list; and each chat's apart.
        assert_eq!((chat.stack, failed.stack.as_deref()), (None, Some("reply-failed:g1+/=")));
        assert_ne!(reply_failed("g2", None, "No".into()).stack, failed.stack);
        assert_eq!(tag_chat(&chat.tag), Some("g1+/="));
        assert_eq!(tag_chat(&failed.tag), Some("g1+/="));
        // One no chat can keep has what was typed, unless App lock is on.
        let lost = reply_unopened("g1+/=", Some("on my way"));
        assert_eq!((&lost.tag, &lost.title), (&failed.tag, &failed.title));
        assert!(lost.body.ends_with("You wrote: “on my way”"), "{}", lost.body);
        assert_eq!(reply_unopened("g1+/=", None).body, "sigcord couldn't open your messages, so it wasn't sent.");
        let event = fold(&mut s, vec![Notification { event: Some("e1".into()), title: "Movie night".into(), ..Default::default() }], None, T).shown.remove(0);
        assert_eq!(tag_chat(&event.tag), None);
        assert_eq!(tag_chat("summary"), None);
    }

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

    /// Core's word that a chat was read up to `up_to`, `left` still unread.
    fn read_to(group: &str, up_to: u64, left: u32) -> Notification {
        Notification { group: group.into(), read_up_to: up_to, read: Some(left), ..Default::default() }
    }

    fn hi(group: &str, at: u64) -> Notification {
        note(group, "#general", "Ada", &format!("m{at}"), at)
    }

    #[test]
    fn a_chat_read_elsewhere_takes_its_notification_down() {
        let mut s = FoldState::default();
        fold(&mut s, vec![hi("g1", 1), hi("g2", 2)], None, T);
        let f = fold(&mut s, vec![read_to("g1", 1, 0)], None, T + 60_000);
        assert_eq!((f.gone, f.shown, f.wake_at), (vec!["g1".to_string()], vec![], None));
        // The next message starts afresh: no count of what was read.
        let f = fold(&mut s, vec![hi("g1", 3)], None, T + 70_000);
        assert_eq!((titles(&f), f.gone), (vec![("#general".into(), "Ada: m3".into())], vec![]));
        // #memes' is untouched, and counts on.
        let f = fold(&mut s, vec![hi("g2", 4)], None, T + 80_000);
        assert_eq!(titles(&f), [("#general".into(), "Ada: m4 (+1 more)".into())]);
    }

    /// Read before it's shown, still being gathered or held back: it never is.
    #[test]
    fn what_is_read_before_its_shown_never_is() {
        let mut s = FoldState::default();
        // Gathered together: the message, and that it was read.
        let f = fold(&mut s, vec![hi("g1", 1), hi("g2", 2), read_to("g1", 1, 0)], None, T);
        assert_eq!(f.shown.iter().map(|s| s.tag.as_str()).collect::<Vec<_>>(), ["g2"]);
        // One more in #memes, held (it alerted just now); read meanwhile.
        let f = fold(&mut s, vec![hi("g2", 3)], None, T + 1_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + PER_CHAT_MS)));
        let f = fold(&mut s, vec![read_to("g2", 3, 0)], None, T + 2_000);
        assert_eq!((f.gone, f.wake_at), (vec!["g2".to_string()], None));
        let f = fold(&mut s, vec![], None, T + PER_CHAT_MS);
        assert_eq!((f.gone, f.shown), (vec![], vec![]));
        // A message after the read, in one gathering: that one shows, and
        // takes the old one's place (taking it down first would be late).
        fold(&mut s, vec![hi("g3", 4)], None, T);
        let f = fold(&mut s, vec![read_to("g3", 4, 0), hi("g3", 5)], None, T + 10_000);
        assert_eq!((titles(&f), f.gone), (vec![("#general".into(), "Ada: m5".into())], vec![]));
        // Reading a chat doesn't let it alert again within the five seconds.
        fold(&mut s, vec![read_to("g3", 5, 0)], None, T + 11_000);
        let f = fold(&mut s, vec![hi("g3", 6)], None, T + 12_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + 15_000)));
    }

    /// Someone new, whose name was found after their message notified.
    #[test]
    fn a_name_found_later_is_put_right_quietly() {
        let hi = |g: &str, title: &str, at: u64, direct: bool| Notification { direct, author: "aci-1".into(), ..note(g, title, "User aci-1", "hi", at) };
        let named = |old: &str, new: &str| Notification { author: "aci-1".into(), author_name: new.into(), renamed: Some(old.into()), ..Default::default() };
        let mut s = FoldState::default();
        // A 1:1 chat, a channel, and one where they have a nickname.
        let mut nick = hi("g3", "#memes", 3, false);
        nick.author_name = "Night Ada".into();
        fold(&mut s, vec![hi("g1", "User aci-1", 1, true), hi("g2", "#general", 2, false), nick, note("g4", "#other", "Bo", "yo", 4)], None, T);
        let f = fold(&mut s, vec![named("User aci-1", "Ada")], None, T + 60_000);
        assert_eq!(titles(&f), [("Ada".into(), "hi".into()), ("#general".into(), "Ada: hi".into())]);
        assert!(f.shown.iter().all(|s| s.quiet && s.messages[0].name == "Ada") && f.gone.is_empty());
        // Told again, or once nothing's up: nothing.
        assert_eq!(fold(&mut s, vec![named("User aci-1", "Ada")], None, T + 61_000), Folded::default());
        // Before it's shown at all: it only ever says the name.
        let f = fold(&mut s, vec![hi("g5", "User aci-1", 5, true), named("User aci-1", "Ada")], None, T + 70_000);
        assert_eq!((titles(&f), f.shown[0].quiet), (vec![("Ada".into(), "hi".into())], false));
        // Held back: shown under the name when its time is up.
        fold(&mut s, vec![hi("g5", "User aci-1", 6, true)], None, T + 71_000);
        let f = fold(&mut s, vec![named("User aci-1", "Ada")], None, T + 72_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + 75_000)));
        let f = fold(&mut s, vec![], None, T + 75_000);
        assert_eq!(titles(&f), [("Ada".into(), "hi (+1 more)".into())]);
    }

    /// Some of it read on another device: what's left, counted again, in
    /// its place without a sound.
    #[test]
    fn one_read_in_part_says_whats_left_quietly() {
        let mut s = FoldState::default();
        let f = fold(&mut s, (1..=3).map(|i| hi("g1", i)).collect(), None, T);
        assert_eq!((titles(&f), f.shown[0].quiet), (vec![("#general".into(), "Ada: m3 (+2 more)".into())], false));
        let f = fold(&mut s, vec![read_to("g1", 1, 2)], None, T + 1_000);
        assert_eq!((titles(&f), f.gone), (vec![("#general".into(), "Ada: m3 (+1 more)".into())], vec![]));
        assert!(f.shown[0].quiet && f.shown[0].messages.len() == 2);
        // Heard again (each of our devices may say so): nothing to do.
        let f = fold(&mut s, vec![read_to("g1", 1, 2)], None, T + 2_000);
        assert_eq!((f.gone, f.shown), (vec![], vec![]));
        // All it said is read, with one held: it goes, and that one shows
        // when its five seconds are up.
        fold(&mut s, vec![hi("g1", 4)], None, T + 3_000);
        let f = fold(&mut s, vec![read_to("g1", 3, 1)], None, T + 4_000);
        assert_eq!((f.gone, f.shown, f.wake_at), (vec!["g1".to_string()], vec![], Some(T + PER_CHAT_MS)));
        let f = fold(&mut s, vec![], None, T + PER_CHAT_MS);
        assert_eq!((titles(&f), f.shown[0].quiet), (vec![("#general".into(), "Ada: m4".into())], false));
        // Part of it read while one's held: nothing in between.
        fold(&mut s, vec![hi("g1", 5), hi("g1", 6)], None, T + 20_000);
        fold(&mut s, vec![hi("g1", 7)], None, T + 21_000);
        let f = fold(&mut s, vec![read_to("g1", 5, 2)], None, T + 22_000);
        assert_eq!((f.gone, f.shown, f.wake_at), (vec![], vec![], Some(T + 25_000)));
        let f = fold(&mut s, vec![], None, T + 25_000);
        assert_eq!(titles(&f), [("#general".into(), "Ada: m7 (+1 more)".into())]);
    }

    /// The count is right with more unseen than the conversation shows,
    /// or than have their times kept.
    #[test]
    fn a_long_one_read_in_part_counts_what_is_left() {
        let mut s = FoldState::default();
        let many = 3 * TIMES as u64;
        fold(&mut s, (1..=many).map(|i| hi("g1", i)).collect(), None, T);
        let mut after = |up_to: u64| {
            let f = fold(&mut s, vec![read_to("g1", up_to, (many - up_to) as u32)], None, T + 1_000);
            f.shown.iter().map(|s| s.body.clone()).collect::<Vec<_>>()
        };
        // Among the oldest, whose times are gone: unknown, so as it was.
        assert_eq!(after(10), Vec::<String>::new());
        assert_eq!(after(many - 20), [format!("Ada: m{many} (+19 more)")]);
        assert_eq!(after(many - 3), [format!("Ada: m{many} (+2 more)")]);
        assert_eq!(after(many - 1), [format!("Ada: m{many}")]);
    }

    fn waiting(group: &str, at: u64) -> Notification {
        Notification { wait: true, ..hi(group, at) }
    }

    /// With another of our devices in use a message waits, and what's read
    /// there meanwhile is never shown; what isn't comes as any other does.
    #[test]
    fn with_another_device_in_use_a_message_waits_to_be_read_there() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![waiting("g1", 1), waiting("g2", 2), hi("g3", 3)], None, T);
        assert_eq!((f.shown.iter().map(|s| s.tag.as_str()).collect::<Vec<_>>(), f.wake_at), (vec!["g3"], Some(T + ELSEWHERE_MS)));
        // A moment short of it, #general is read there.
        let f = fold(&mut s, vec![read_to("g1", 1, 0)], None, T + 4_900);
        assert_eq!((f.shown, f.wake_at), (vec![], Some(T + ELSEWHERE_MS)));
        let f = fold(&mut s, vec![], None, T + ELSEWHERE_MS);
        assert_eq!((titles(&f), f.wake_at), (vec![("#general".into(), "Ada: m2".into())], None));
        assert!(!f.shown[0].quiet, "it alerts, as it would have");
    }

    /// The wait is the first unread message's: more in the same chat don't
    /// put it off, and a read of some leaves the rest their own.
    #[test]
    fn a_busy_chat_waits_for_its_first_unread_message_only() {
        let mut s = FoldState::default();
        for i in 0..5 {
            let f = fold(&mut s, vec![waiting("g1", i + 1)], None, T + i * 1_000);
            assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + ELSEWHERE_MS)), "{i}");
        }
        let f = fold(&mut s, vec![], None, T + ELSEWHERE_MS);
        assert_eq!(titles(&f), [("#general".into(), "Ada: m5 (+4 more)".into())]);
        // The next came at 20 s and 23 s. The first is read there at 24:
        // the other still has till 28, and reading on doesn't move that.
        fold(&mut s, vec![waiting("g1", 11)], None, T + 20_000);
        fold(&mut s, vec![waiting("g1", 12)], None, T + 23_000);
        for (read, at) in [(5, 23_500), (11, 24_000), (11, 27_000)] {
            let f = fold(&mut s, vec![read_to("g1", read, 1)], None, T + at);
            assert!(f.shown.iter().all(|s| s.quiet), "{f:?}");
            assert_eq!(f.wake_at, Some(T + if read == 5 { 25_000 } else { 28_000 }));
        }
        assert_eq!(titles(&fold(&mut s, vec![], None, T + 28_000)), [("#general".into(), "Ada: m12".into())]);
        // Far more at once than have their times kept.
        let mut s = FoldState::default();
        fold(&mut s, (0..1_000).map(|i| waiting("g1", i + 1)).collect(), None, T);
        let f = fold(&mut s, (1_000..2_000).map(|i| waiting("g1", i + 1)).collect(), None, T + 4_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(T + ELSEWHERE_MS)));
    }

    /// What doesn't wait brings the chat's others with it (a call); and an
    /// event's reminder waits for nothing.
    #[test]
    fn what_never_waits_comes_at_once() {
        let mut s = FoldState::default();
        let reminder = Notification { event: Some("e1".into()), group: "g1".into(), title: "Movie night".into(), sent_at: 2, wait: true, ..Default::default() };
        let f = fold(&mut s, vec![waiting("g1", 1), reminder], None, T);
        assert_eq!((f.shown.iter().map(|s| s.tag.as_str()).collect::<Vec<_>>(), f.wake_at), (vec!["event:e1"], Some(T + ELSEWHERE_MS)));
        let f = fold(&mut s, vec![note("g1", "#general", "Ada", "📞 Incoming voice call", 3)], None, T + 1_000);
        assert_eq!((titles(&f), f.wake_at), (vec![("#general".into(), "Ada: 📞 Incoming voice call (+1 more)".into())], None));
        // A chat that just alerted has both to wait for: the later counts.
        let f = fold(&mut s, vec![waiting("g1", 4)], None, T + 2_000);
        assert_eq!(f.wake_at, Some(T + 7_000));
        assert_eq!(fold(&mut s, vec![], None, T + 7_000).shown.len(), 1);
    }

    /// The clock is put back an hour, or forward: shown rather than held.
    #[test]
    fn a_clock_that_jumps_never_holds_one_for_long() {
        const LATER: u64 = T + 7_200_000;
        for now in [LATER - 3_600_000, LATER + 3_600_000] {
            let mut s = FoldState::default();
            fold(&mut s, vec![waiting("g1", 1)], None, LATER);
            let f = fold(&mut s, vec![], None, now);
            assert_eq!((f.shown.len(), f.wake_at), (1, None), "{now}");
        }
        // Back by a little: at most the wait again.
        let mut s = FoldState::default();
        fold(&mut s, vec![waiting("g1", 1)], None, T);
        fold(&mut s, vec![], None, T + 4_000);
        assert_eq!(fold(&mut s, vec![], None, T + 1_000).wake_at, Some(T + ELSEWHERE_MS));
    }

    /// Told of twice (as an app starts, by what it missed and as it comes):
    /// counted once.
    #[test]
    fn a_message_told_of_twice_counts_once() {
        let mut s = FoldState::default();
        fold(&mut s, vec![hi("g1", 1), hi("g1", 2)], None, T);
        let f = fold(&mut s, vec![hi("g1", 2), hi("g1", 1)], None, T + 10_000);
        assert_eq!((f.shown, f.wake_at), (vec![], None));
        assert_eq!(titles(&fold(&mut s, vec![hi("g1", 3)], None, T + 20_000)), [("#general".into(), "Ada: m3 (+2 more)".into())]);
    }

    /// A notification from before a restart, whose tag is all that's
    /// known: it goes once nothing in its chat is unread, not before.
    #[test]
    fn one_from_before_a_restart_goes_with_the_last_unread() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![read_to("g1", 5, 2)], None, T);
        assert_eq!((f.gone, f.shown), (vec![], vec![]));
        let f = fold(&mut s, vec![read_to("g1", 9, 0)], None, T);
        assert_eq!((f.gone, f.shown), (vec!["g1".to_string()], vec![]));
        assert_eq!(s, FoldState::default(), "nothing's kept of a chat that only was read");
        // What an app asks for as it starts (`read_chats`) can cross a
        // newer message: that one stays.
        fold(&mut s, vec![hi("g1", 10)], None, T);
        let f = fold(&mut s, vec![read_to("g1", 9, 0)], None, T + 10);
        assert_eq!((f.gone, f.shown), (vec![], vec![]));
    }

    /// The one for many chats says what came, not what's unread: reading
    /// one of them leaves it, and it goes with the last.
    #[test]
    fn a_summary_goes_when_every_chat_it_told_of_is_read() {
        let mut s = FoldState::default();
        let batch: Vec<_> = (0..6).map(|i| hi(&format!("g{i}"), i + 1)).collect();
        assert_eq!(fold(&mut s, batch, None, T).shown[0].tag, "summary");
        for i in 0..5 {
            let f = fold(&mut s, vec![read_to(&format!("g{i}"), i + 1, 0)], None, T + 1_000);
            assert!(!f.gone.contains(&"summary".to_string()) && f.shown.is_empty(), "{f:?}");
        }
        // The last has a newer message by then, with its own notification:
        // read up to what the summary told of, that one stays.
        fold(&mut s, vec![hi("g5", 20)], None, T + 10_000);
        let f = fold(&mut s, vec![read_to("g5", 6, 1)], None, T + 11_000);
        assert_eq!(f.gone, ["summary"]);
        assert_eq!((titles(&f), f.shown[0].quiet), (vec![("#general".into(), "Ada: m20".into())], true));
    }

    /// Only the chat's own notification goes: a reply of ours that failed
    /// there still says so, and an event's reminder there stays.
    #[test]
    fn reading_a_chat_leaves_its_failed_reply_and_reminders() {
        let mut s = FoldState::default();
        let reminder = Notification { event: Some("e1".into()), group: "g1".into(), title: "Movie night".into(), sent_at: 2, ..Default::default() };
        let f = fold(&mut s, vec![hi("g1", 1), reminder.clone()], None, T);
        assert_eq!(f.shown.iter().map(|s| s.tag.as_str()).collect::<Vec<_>>(), ["event:e1", "g1"]);
        assert_eq!(fold(&mut s, vec![read_to("g1", 1, 0)], None, T + 1_000).gone, ["g1"]);
        // Read in the same gathering as the reminder comes: it's shown.
        let f = fold(&mut s, vec![reminder, read_to("g1", 1, 0)], None, T + 2_000);
        assert_eq!((f.shown[0].tag.as_str(), f.gone), ("event:e1", vec!["g1".to_string()]));
    }

    mod any_order {
        use super::*;
        use proptest::prelude::*;

        #[derive(Clone, Debug)]
        enum Step {
            /// A message in this chat, sent this long ago by its clock;
            /// with another of our devices in use, or not.
            Message(u8, u64, bool),
            /// This much of what the chat has is read (of ten).
            Read(u8, u64),
            /// The gathering is over; this much later.
            Fold(u64),
        }

        fn step() -> impl Strategy<Value = Step> {
            prop_oneof![
                4 => (0u8..7, prop_oneof![4 => Just(0u64), 1 => 1u64..40], any::<bool>()).prop_map(|(g, late, wait)| Step::Message(g, late, wait)),
                3 => (0u8..7, 1u64..=10).prop_map(|(g, n)| Step::Read(g, n)),
                3 => prop_oneof![Just(100u64), 1_000u64..8_000].prop_map(Step::Fold),
            ]
        }

        proptest! {
            /// Whatever comes in whatever order: nothing up says only what's
            /// read, every count is of unread messages, and nothing unread
            /// is lost (it's up, held till `wake_at`, or in a summary). A
            /// chat alerts exactly when it may: five seconds after its last
            /// alert, and after its first unread message that waits for our
            /// other device, or at once with one that doesn't.
            #[test]
            fn whats_up_is_unread_and_whats_unread_is_up(steps in prop::collection::vec(step(), 1..80)) {
                let mut s = FoldState::default();
                let (mut now, mut clock) = (T, 1_000u64);
                let mut batch = vec![];
                // Each chat's messages and its marker, and what's on screen.
                let mut chats: BTreeMap<String, (Vec<u64>, u64)> = BTreeMap::new();
                let mut up: BTreeMap<String, Shown> = BTreeMap::new();
                let mut told: BTreeMap<String, u64> = BTreeMap::new();
                // Each message not alerted for yet: when it came, if it waits;
                // and when each chat last alerted.
                let mut unsaid: BTreeMap<(String, u64), Option<u64>> = BTreeMap::new();
                let mut alerted: BTreeMap<String, u64> = BTreeMap::new();
                for step in steps.into_iter().chain([Step::Fold(0), Step::Fold(PER_CHAT_MS)]) {
                    match step {
                        Step::Message(g, late, wait) => {
                            clock += 1;
                            let (g, at) = (format!("g{g}"), clock * 100 - late * 100 - u64::from(late > 0));
                            let (all, read) = chats.entry(g.clone()).or_default();
                            // Never two at one time in a chat, nor one that
                            // comes read (core counts neither as unread).
                            if at <= *read || all.contains(&at) {
                                continue;
                            }
                            all.push(at);
                            batch.push(Notification { read_up_to: *read, wait, ..hi(&g, at) });
                        }
                        Step::Read(g, tenths) => {
                            let g = format!("g{g}");
                            let Some((all, read)) = chats.get_mut(&g) else { continue };
                            let mut times = all.clone();
                            times.sort();
                            let Some(to) = times.get((times.len() * tenths as usize).div_ceil(10).max(1) - 1) else { continue };
                            *read = (*read).max(*to);
                            batch.push(read_to(&g, *read, times.iter().filter(|t| *t > read).count() as u32));
                        }
                        Step::Fold(later) => {
                            now += later;
                            for n in batch.iter().filter(|n: &&Notification| n.read.is_none()) {
                                unsaid.insert((n.group.clone(), n.sent_at), n.wait.then_some(now));
                            }
                            unsaid.retain(|(g, at), _| *at > chats[g].1);
                            let f = fold(&mut s, std::mem::take(&mut batch), None, now);
                            for t in &f.gone {
                                up.remove(t);
                            }
                            prop_assert!(f.wake_at.is_none_or(|w| w > now && w <= now + 5_000), "wakes at {:?}, now {now}", f.wake_at);
                            let burst = f.shown.iter().any(|n| n.tag == "summary");
                            for g in chats.keys() {
                                let waiting: Vec<Option<u64>> = unsaid.range((g.clone(), 0)..=(g.clone(), u64::MAX)).map(|(_, w)| *w).collect();
                                let may = alerted.get(g).is_none_or(|at| now - at >= PER_CHAT_MS) && waiting.iter().any(|w| w.is_none_or(|came| now - came >= ELSEWHERE_MS));
                                let did = f.shown.iter().any(|n| n.tag == *g && !n.quiet) || (burst && !waiting.is_empty() && s.chats[g].held == 0);
                                prop_assert_eq!(did, may, "{}: {:?} at {}, last {:?}", g, waiting, now, alerted.get(g));
                                if did {
                                    alerted.insert(g.clone(), now);
                                    unsaid.retain(|(of, _), _| of != g);
                                }
                            }
                            for n in f.shown {
                                if n.quiet {
                                    prop_assert!(up.contains_key(&n.tag), "quiet, with none up");
                                }
                                if n.tag == "summary" {
                                    told = chats.iter().map(|(g, (all, _))| (g.clone(), all.iter().copied().max().unwrap_or(0))).collect();
                                }
                                up.insert(n.tag.clone(), n);
                            }
                            for (g, (all, read)) in &chats {
                                let mut unread: Vec<u64> = all.iter().copied().filter(|t| t > read).collect();
                                unread.sort();
                                let held = s.chats.get(g).map_or(0, |c| c.held as usize);
                                prop_assert!(held == 0 || f.wake_at.is_some(), "held for good");
                                if let Some(n) = up.get(g) {
                                    prop_assert!(!unread.is_empty(), "{g} is read, and still up: {n:?}");
                                    prop_assert!(n.messages.iter().any(|m| m.at > *read), "{g}: nothing it says is unread: {n:?}");
                                    if held == 0 && !told.contains_key(g) {
                                        prop_assert!(n.messages.iter().all(|m| m.at > *read), "{g}: {n:?}, read to {read}");
                                        let more = if unread.len() > 1 { format!(" (+{} more)", unread.len() - 1) } else { String::new() };
                                        prop_assert!(n.body.ends_with(&more) && (more != "" || !n.body.contains("more")), "{g}: {} of {unread:?}", n.body);
                                    }
                                } else if held == 0 && !unread.is_empty() {
                                    prop_assert!(up.contains_key("summary"), "{g}: unread, and nowhere");
                                }
                            }
                            if up.contains_key("summary") {
                                prop_assert!(chats.iter().any(|(_, (all, read))| all.iter().any(|t| t > read)), "the summary's chats are all read");
                            }
                        }
                    }
                }
                prop_assert_eq!(fold(&mut s, vec![], None, now + PER_CHAT_MS).wake_at, None);
            }

            /// The clock put forward or back at any time: nothing is held
            /// longer than five seconds from the last look, or lost.
            #[test]
            fn no_clock_holds_a_message_for_long(steps in prop::collection::vec((0u8..3, any::<bool>(), prop_oneof![4 => 100i64..3_000, 1 => -90_000i64..90_000]), 1..40)) {
                let (mut s, mut now) = (FoldState::default(), T);
                for (at, (g, wait, later)) in steps.into_iter().enumerate() {
                    now = now.saturating_add_signed(later);
                    let f = fold(&mut s, vec![Notification { wait, ..hi(&format!("g{g}"), at as u64 + 1) }], None, now);
                    prop_assert!(f.wake_at.is_none_or(|w| w <= now + 5_000), "{:?} at {now}", f.wake_at);
                    prop_assert!(f.wake_at.is_some() || s.chats.values().all(|c| c.held == 0));
                }
                let f = fold(&mut s, vec![], None, now + 5_000);
                prop_assert_eq!(f.wake_at, None);
                prop_assert!(s.chats.values().all(|c| c.held == 0));
            }
        }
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
