//! Reactions to our messages, folded (see docs/design/notifications.md,
//! Reactions to your messages): one notification for each message, beside
//! its chat's. Core says all that's on the message each time something
//! changes ([`Reacted`]), so there's nothing to add up here, only when to
//! show it and whether it may make a sound:
//!
//! - The first reaction to a message alerts, but no more often than a chat
//!   may; the ones after it, and those too soon after the chat's last
//!   alert, are posted without a sound ([`Shown::silent`]). Not held back
//!   as a message is: nobody waits for an answer to a 👍.
//! - The first waits while another of our devices is in use, as a message
//!   does. Read there meanwhile, it's never shown.
//! - One taken back, or someone's new name, changes what's up in its place
//!   ([`Shown::quiet`]). With none left, it goes.
//! - More than [`BURST`] messages at once become one: "Reactions to 7 of
//!   your messages / In Friends and Ada".

use super::*;
use crate::views::Reacted;

/// A message's reactions' tag starts so: the chat's group follows, then
/// when our message was sent.
const TAG: &str = "reactions:";
/// The tag of the one for many messages.
pub(super) const MANY: &str = "reactions";

fn tag_of(group: &str, sent_at: u64) -> String {
    format!("{TAG}{group}:{sent_at}")
}

/// The chat and the message (its time; it's ours) a reactions' tag is for.
pub fn tag_message(tag: &str) -> Option<(&str, u64)> {
    let (group, at) = tag.strip_prefix(TAG)?.rsplit_once(':')?;
    Some((group, at.parse().ok()?))
}

/// What's kept between folds: nothing of what's up, which core says anew.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reactions {
    /// The first ones waiting for our other device, by tag, and when each
    /// came.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    held: BTreeMap<String, (Shown, u64)>,
    /// When a chat's reactions last alerted, by group.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    alerted: BTreeMap<String, u64>,
    /// The messages the last one for many told of, with their chats' names,
    /// and when that alerted.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    many: BTreeMap<String, String>,
    #[serde(default)]
    many_at: u64,
}

impl Reactions {
    pub fn is_empty(&self) -> bool {
        *self == Default::default()
    }

    /// As `fold` treats the chats: times ahead of us are from before the
    /// clock was put back, and the chat in front is being looked at.
    pub fn start(&mut self, open: Option<&str>, now: u64) {
        self.held.values_mut().filter(|(_, came)| *came > now).for_each(|(_, came)| *came = 0);
        self.held.retain(|_, (s, _)| s.group.as_deref() != open || open.is_none());
        self.alerted.retain(|_, at| *at <= now && !passed(*at, PER_CHAT_MS, now));
        self.many_at = if self.many_at > now { 0 } else { self.many_at };
    }

    /// `n` says what a message of ours has now. `new`: what this fold is to
    /// show, in order.
    pub fn take(&mut self, n: Notification, what: Reacted, open: Option<&str>, now: u64, new: &mut Vec<(Shown, Reacted)>, gone: &mut Vec<String>) {
        let tag = tag_of(&n.group, n.sent_at);
        let before = new.iter().position(|(s, _)| s.tag == tag).map(|i| new.remove(i).1);
        if what == Reacted::Gone {
            self.held.remove(&tag);
            if self.many.remove(&tag).is_some() && self.many.is_empty() {
                gone.push(MANY.into());
            }
            if !gone.contains(&tag) {
                gone.push(tag);
            }
            return;
        }
        // In front, there's nothing to say. But one still up from before
        // (the chat isn't read till its newest message is reached, say)
        // mustn't stay behind.
        let what = if Some(n.group.as_str()) == open { Reacted::Again } else { what };
        let wait = n.wait;
        let s = Shown {
            tag: tag.clone(),
            chat: n.title.clone(),
            title: n.title,
            body: n.body,
            group: Some(n.group),
            server: n.server,
            direct: n.direct,
            message: Some(n.sent_at),
            ..Default::default()
        };
        match self.held.get_mut(&tag) {
            // It waits on, saying what's there by then.
            Some((held, _)) if what != Reacted::New || wait => *held = s,
            None if what == Reacted::New && wait && before.is_none() => {
                self.held.insert(tag, (s, now));
            }
            _ => {
                self.held.remove(&tag);
                new.push((s, before.map_or(what, |b| b.max(what))));
            }
        }
    }

    /// What to post of `new` and of what has waited long enough. `chat_at`:
    /// when a chat's messages last alerted.
    pub fn show(&mut self, new: Vec<(Shown, Reacted)>, chat_at: impl Fn(&str) -> u64, now: u64) -> Vec<Shown> {
        let due: Vec<String> = self.held.iter().filter(|(_, (_, came))| passed(*came, ELSEWHERE_MS, now)).map(|(t, _)| t.clone()).collect();
        let mut all: Vec<(Shown, Reacted)> = due.iter().filter_map(|t| self.held.remove(t)).map(|(s, _)| (s, Reacted::New)).collect();
        all.extend(new);
        let mut out = vec![];
        if all.iter().filter(|(_, w)| *w == Reacted::New).count() > BURST {
            let (first, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, w)| *w == Reacted::New);
            out.push(self.for_many(first.into_iter().map(|(s, _)| s), now));
            all = rest;
        }
        for (mut s, what) in all {
            let group = s.group.clone().unwrap_or_default();
            match what {
                Reacted::New => {
                    let last = self.alerted.get(&group).copied().unwrap_or(0).max(chat_at(&group));
                    s.silent = !passed(last, PER_CHAT_MS, now);
                    if !s.silent {
                        self.alerted.insert(group, now);
                    }
                }
                Reacted::More => s.silent = true,
                Reacted::Again | Reacted::Gone => s.quiet = true,
            }
            out.push(s);
        }
        out
    }

    fn for_many(&mut self, first: impl Iterator<Item = Shown>, now: u64) -> Shown {
        // Back after a while, they come in several goes: it counts on, and
        // sounds once.
        let silent = !passed(self.many_at, PER_CHAT_MS, now);
        for s in first {
            self.alerted.insert(s.group.unwrap_or_default(), now);
            self.many.insert(s.tag, s.chat);
        }
        self.many_at = now;
        let mut chats: Vec<&str> = vec![];
        for c in self.many.values() {
            if !chats.contains(&c.as_str()) {
                chats.push(c);
            }
        }
        let title = tr_n!(n = self.many.len(), "Reactions to {n} of your messages");
        Shown { tag: MANY.into(), title, body: in_chats(&chats), silent, ..Default::default() }
    }

    pub fn wake_at(&self) -> Option<u64> {
        self.held.values().map(|(_, came)| came.saturating_add(ELSEWHERE_MS)).min()
    }
}

impl FoldState {
    /// How many reactions wait, for the engine's tests.
    #[doc(hidden)]
    pub fn reactions_wait(&self) -> usize {
        self.reactions.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_000_000;

    fn on(group: &str, sent_at: u64, what: Reacted, body: &str) -> Notification {
        Notification { group: group.into(), title: format!("#{group}"), sent_at, body: body.into(), reacted: Some(what), ..Default::default() }
    }

    fn shown(f: &Folded) -> Vec<(&str, &str, bool, bool)> {
        f.shown.iter().map(|s| (s.tag.as_str(), s.body.as_str(), s.silent, s.quiet)).collect()
    }

    /// The first alerts; the next says more without a sound; one taken back
    /// changes it in place; with none left it goes.
    #[test]
    fn one_alert_a_message() {
        let mut s = FoldState::default();
        let f = fold(&mut s, vec![on("g1", 5, Reacted::New, "a")], None, T);
        assert_eq!(shown(&f), [("reactions:g1:5", "a", false, false)]);
        assert_eq!((f.shown[0].group.as_deref(), f.shown[0].message, f.shown[0].reply), (Some("g1"), Some(5), false));
        let f = fold(&mut s, vec![on("g1", 5, Reacted::More, "a b")], None, T + 60_000);
        assert_eq!(shown(&f), [("reactions:g1:5", "a b", true, false)]);
        let f = fold(&mut s, vec![on("g1", 5, Reacted::Again, "b")], None, T + 120_000);
        assert_eq!(shown(&f), [("reactions:g1:5", "b", false, true)]);
        let f = fold(&mut s, vec![on("g1", 5, Reacted::Gone, "")], None, T + 180_000);
        assert_eq!((f.gone.as_slice(), f.shown.len()), (&["reactions:g1:5".to_string()][..], 0));
        // Gathered together, it's one, as loud as the first.
        let f = fold(&mut s, vec![on("g1", 5, Reacted::New, "a"), on("g1", 5, Reacted::More, "a b"), on("g1", 5, Reacted::Again, "b")], None, T + 240_000);
        assert_eq!(shown(&f), [("reactions:g1:5", "b", false, false)]);
        assert!(fold(&mut s, vec![], None, T + 250_000).wake_at.is_none());
        assert!(s.reactions.is_empty(), "nothing is kept");
    }

    /// A chat's reactions alert no more often than its messages, and not
    /// right after one of those. They never hold a message back.
    #[test]
    fn no_more_often_than_a_chat_may() {
        let mut s = FoldState::default();
        let hi = |at: u64| Notification { group: "g1".into(), title: "#g1".into(), body: format!("m{at}"), sent_at: at, ..Default::default() };
        let f = fold(&mut s, vec![on("g1", 5, Reacted::New, "a"), on("g1", 6, Reacted::New, "b"), on("g2", 7, Reacted::New, "c")], None, T);
        assert_eq!(f.shown.iter().map(|s| s.silent).collect::<Vec<_>>(), [false, true, false]);
        let f = fold(&mut s, vec![hi(10), on("g1", 8, Reacted::New, "d")], None, T + 1_000);
        assert_eq!(f.shown.iter().map(|s| (s.body.as_str(), s.silent)).collect::<Vec<_>>(), [("m10", false), ("d", true)]);
        let f = fold(&mut s, vec![on("g1", 9, Reacted::New, "e")], None, T + PER_CHAT_MS + 500);
        assert!(f.shown[0].silent, "the message's alert was later");
        let f = fold(&mut s, vec![on("g1", 11, Reacted::New, "f")], None, T + PER_CHAT_MS + 1_000);
        assert!(!f.shown[0].silent);
    }

    #[test]
    fn not_for_the_chat_in_front() {
        let mut s = FoldState::default();
        let wait = Notification { wait: true, ..on("g1", 5, Reacted::New, "a") };
        assert_eq!(fold(&mut s, vec![wait], None, T).wake_at, Some(T + ELSEWHERE_MS));
        let f = fold(&mut s, vec![on("g1", 6, Reacted::New, "b"), on("g2", 7, Reacted::New, "c")], Some("g1"), T + 1);
        assert_eq!(shown(&f), [("reactions:g1:6", "b", false, true), ("reactions:g2:7", "c", false, false)], "only in the place of one that's up");
        assert_eq!(fold(&mut s, vec![], None, T + ELSEWHERE_MS).shown, vec![], "nor what waited");
        // Its notification still goes when it's read.
        assert_eq!(fold(&mut s, vec![on("g1", 5, Reacted::Gone, "")], Some("g1"), T + 9_000).gone, ["reactions:g1:5"]);
    }

    /// Back after a while: one for them all, counting on as more come, gone
    /// once they've all been looked at.
    #[test]
    fn many_at_once_are_one() {
        let mut s = FoldState::default();
        let f = fold(&mut s, (1..=5).map(|t| on(if t < 3 { "g1" } else { "g2" }, t, Reacted::New, "x")).collect(), None, T);
        let one = |f: &Folded| f.shown.iter().map(|s| (s.tag.clone(), s.title.clone(), s.body.clone(), s.silent)).collect::<Vec<_>>();
        assert_eq!(one(&f), [("reactions".to_string(), "Reactions to 5 of your messages".to_string(), "In #g1 and #g2".to_string(), false)]);
        assert_eq!((tag_chat("reactions"), tag_message("reactions")), (None, None));
        let f = fold(&mut s, (6..=10).map(|t| on("g3", t, Reacted::New, "x")).collect(), None, T + 500);
        assert_eq!(one(&f), [("reactions".to_string(), "Reactions to 10 of your messages".to_string(), "In #g1, #g2 and #g3".to_string(), true)]);
        let read = |t: u64| on(if t < 3 { "g1" } else if t < 6 { "g2" } else { "g3" }, t, Reacted::Gone, "");
        assert!(!fold(&mut s, (1..=9).map(read).collect(), None, T + 9_000).gone.contains(&"reactions".to_string()));
        assert!(fold(&mut s, vec![read(10)], None, T + 9_500).gone.contains(&"reactions".to_string()));
    }

    #[test]
    fn a_tag_reads_back() {
        let tag = tag_of("g1+/=", 1_700_000_000_000);
        assert_eq!(tag_message(&tag), Some(("g1+/=", 1_700_000_000_000)));
        assert_eq!(tag_chat(&tag), Some("g1+/="));
        for other in ["g1+/=", "reply-failed:g1+/=", "event:e1", "summary", "reactions", "reactions:g1", "reactions:g1:x"] {
            assert_eq!(tag_message(other), None, "{other}");
        }
    }

    /// The phone keeps the state as JSON.
    #[test]
    fn the_state_survives_json() {
        let mut s = FoldState::default();
        let wait = Notification { wait: true, ..on("g1", 5, Reacted::New, "a") };
        fold(&mut s, vec![wait, on("g2", 6, Reacted::New, "b")], None, T);
        let back: FoldState = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        // And one from before reactions were in it.
        assert_eq!(serde_json::from_str::<FoldState>("{}").unwrap(), FoldState::default());
        let n: Notification = serde_json::from_str(&serde_json::to_string(&on("g1", 5, Reacted::More, "a")).unwrap()).unwrap();
        assert_eq!(n.reacted, Some(Reacted::More));
    }
}
