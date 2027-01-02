//! Reactions to our own messages, as notifications (see
//! docs/design/notifications.md, Reactions to your messages). Which ones
//! notify is decided here, and what the notification says; `notify_fold`
//! has when it's shown.
//!
//! The engine remembers which reactions nobody has looked at yet, message
//! by message, and tells the apps all of them each time that changes, never
//! only the new one: the notification always says what's there now,
//! whoever took theirs back meanwhile. It's kept with the state, as a
//! phone's app seldom runs from the reaction to the read. It isn't an
//! unread count: no chat or badge counts these.
//!
//! What someone has on a message is what the chat shows
//! (`ReactionState::summarize`), compared before and after each event. In a
//! server one press comes as two of them, Signal's real emoji and our
//! custom one, in either order; the notification follows from "✨" to
//! ":party:" as the chat's chips do.

use super::*;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use crate::views::Reacted;
use std::collections::VecDeque;

pub const TITLE: Word = word!("Reactions to your messages");
pub const NOTE: Word = word!("Where a reaction to something you wrote notifies you. Muted chats stay quiet. Only on this device.");

/// One made longer ago than this isn't news: back after a week away, a
/// message still is, who liked what isn't.
pub const STALE_MS: u64 = 24 * 60 * 60 * 1000;
/// Messages of ours, and reactions to one, remembered till they're looked at.
const MESSAGES: usize = 100;
const ON_ONE: usize = 200;
/// Those looked at last, whose notifications may be up still where no app
/// was there to take them down.
const CLEARED: usize = 100;
/// As much of our message as its notification quotes.
const QUOTE: usize = 60;
/// More people than this, and the rest are a number.
const NAMED: usize = 3;
/// Different emoji shown.
const EMOJI: usize = 6;

/// Where reactions to our messages notify. Discord and Signal both do it
/// everywhere; in a busy server that's a buzz for every 👍, so it's off
/// there unless it's asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactionNotify {
    Everywhere,
    #[default]
    Plain,
    Never,
}

impl ReactionNotify {
    pub const ALL: [ReactionNotify; 3] = [ReactionNotify::Everywhere, ReactionNotify::Plain, ReactionNotify::Never];

    pub fn label(self) -> &'static str {
        match self {
            ReactionNotify::Everywhere => tr!("Everywhere", in "which reactions to your messages notify you"),
            ReactionNotify::Plain => tr!("Direct messages and groups"),
            ReactionNotify::Never => tr!("Never", in "which reactions to your messages notify you"),
        }
    }

    fn is_default(&self) -> bool {
        *self == Default::default()
    }
}

/// A choice of the setting, for both apps' lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: ReactionNotify,
    pub label: &'static str,
    pub on: bool,
}

/// The reactions to one message of ours that nobody has looked at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Unseen {
    group: GroupId,
    sent_at: u64,
    /// Who with what, in the order they came.
    by: Vec<(Aci, ReactionEmoji)>,
    /// When it started to wait for our other device (`Notification::wait`),
    /// till the app has had its time to show it (engine/elsewhere.rs).
    #[serde(default, skip_serializing_if = "is_zero")]
    owed: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// The setting, and what's unseen.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReactionNotes {
    #[serde(default, skip_serializing_if = "ReactionNotify::is_default")]
    notify: ReactionNotify,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    on: VecDeque<Unseen>,
    /// Messages whose reactions have been looked at, or are gone, and when.
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    cleared: VecDeque<(GroupId, u64, u64)>,
    /// Those the last run ended before it could show.
    #[serde(skip)]
    before: BTreeSet<(GroupId, u64)>,
}

impl ReactionNotes {
    pub fn is_empty(&self) -> bool {
        self.notify.is_default() && self.on.is_empty() && self.cleared.is_empty()
    }

    /// As saved, in the next run.
    pub(super) fn restored(mut self) -> Self {
        self.before = self.on.iter().filter(|u| u.owed != 0).map(|u| (u.group, u.sent_at)).collect();
        self
    }

    fn at(&self, group: &GroupId, sent_at: u64) -> Option<usize> {
        self.on.iter().position(|u| u.sent_at == sent_at && u.group == *group)
    }
}

/// None left on `sent_at` of ours in `group`: its notification goes.
fn gone(group: &GroupId, sent_at: u64) -> Notification {
    Notification { group: group.to_base64(), sent_at, reacted: Some(Reacted::Gone), ..Default::default() }
}

/// "Ada and Linus reacted 👍 ❤️ to “see you at…”". Nobody is named in a
/// 1:1 chat, whose notification has their name above already. `to`: our
/// message, in its words or what it is; none where it isn't said.
fn body(people: &[String], emoji: &[String], to: Option<&str>) -> String {
    let emoji = emoji[..emoji.len().min(EMOJI)].join(" ");
    if people.is_empty() {
        return match to {
            Some(message) => tr!("Reacted {emoji} to {message}"),
            None => tr!("Reacted {emoji} to your message"),
        };
    }
    let names = match people.len() {
        n if n > NAMED => tr_n!(n = n - (NAMED - 1), "{names} and 1 other", "{names} and {n} others", in "the first who reacted to a message, and how many more did", names = lang::commas(&people[..NAMED - 1])),
        _ => lang::list(people),
    };
    match to {
        Some(message) => tr!("{names} reacted {emoji} to {message}"),
        None => tr!("{names} reacted {emoji} to your message"),
    }
}

/// Our words, short and on one line, in quotes.
fn quoted(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(QUOTE) {
        Some((i, _)) => in_quotes(&format!("{}…", line[..i].trim_end())),
        None => in_quotes(&line),
    }
}

fn in_quotes(message: &str) -> String {
    tr!("“{message}”", in "the words of a message, quoted in a sentence")
}

impl Engine {
    pub fn reaction_notify(&self) -> ReactionNotify {
        self.reaction_notes.notify
    }

    pub fn reaction_notify_choices(&self) -> Vec<Choice> {
        ReactionNotify::ALL.into_iter().map(|id| Choice { id, label: id.label(), on: id == self.reaction_notes.notify }).collect()
    }

    /// On this device only. Notifications of chats it no longer covers go.
    pub fn set_reaction_notify(&mut self, to: ReactionNotify) {
        if self.reaction_notes.notify == to {
            return;
        }
        self.reaction_notes.notify = to;
        self.state_dirty = true;
        let out: Vec<(GroupId, u64)> = self.reaction_notes.on.iter().filter(|u| !self.reactions_notify_in(&u.group)).map(|u| (u.group, u.sent_at)).collect();
        self.reactions_seen(|g, t| out.contains(&(*g, t)));
    }

    fn reactions_notify_in(&self, g: &GroupId) -> bool {
        match self.reaction_notes.notify {
            ReactionNotify::Everywhere => true,
            ReactionNotify::Plain => self.is_plain(g),
            ReactionNotify::Never => false,
        }
    }

    /// What `who` has on `target`, taken before an event of theirs changes
    /// it ([`Self::reacted`] then compares). None where there's nothing to
    /// tell: someone else's message, or our own reaction (from here or
    /// another device).
    pub(super) fn reactions_before(&self, target: &MessageRef, who: &Aci) -> Option<Vec<ReactionEmoji>> {
        (target.author == self.me && who != &self.me).then(|| self.on_message_by(target, who))
    }

    /// The same for a server's own reactions, which come as control events.
    pub(super) fn reactions_before_control(&self, ev: &ControlEvent, who: &Aci) -> Option<(MessageRef, Vec<ReactionEmoji>)> {
        match ev {
            ControlEvent::Reaction { target, .. } | ControlEvent::SuperReaction { target, .. } => Some((target.clone(), self.reactions_before(target, who)?)),
            _ => None,
        }
    }

    fn on_message_by(&self, target: &MessageRef, who: &Aci) -> Vec<ReactionEmoji> {
        let from_disk;
        let state = match (self.reactions.get(target), &self.store) {
            (Some(s), _) => s,
            (None, Some(store)) if !self.removed.contains(target) => {
                from_disk = store.reactions(std::slice::from_ref(target)).pop();
                let Some((_, s)) = &from_disk else { return vec![] };
                s
            }
            _ => return vec![],
        };
        let all = state.summarize(&self.me, self.server_of_group(&target.group));
        all.into_iter().filter(|s| s.users.contains(who) || s.burst.contains(who)).map(|s| s.emoji).collect()
    }

    /// `who` had `before` on `target`, a message of ours, and has just
    /// changed that, with something sent at `at`.
    pub(super) fn reacted(&mut self, target: &MessageRef, who: &Aci, before: &[ReactionEmoji], at: u64) {
        let after = self.on_message_by(target, who);
        let mut fresh: Vec<ReactionEmoji> = after.iter().filter(|e| !before.contains(e)).cloned().collect();
        if !fresh.is_empty() && !self.reaction_heard(target, who, at) {
            fresh.clear();
        }
        let (g, sent_at) = (target.group, target.sent_at);
        if self.reaction_notes.at(&g, sent_at).is_none() {
            // The picture of an emoji whose stand-in they had here already
            // (a bridge's: bridges-fletcher-emoji.md) isn't news.
            let m = self.server_of_group(&g);
            fresh.retain(|e| matches!(e, ReactionEmoji::Unicode(_)) || !before.contains(&ReactionEmoji::Unicode(fallback_for(e, m))));
            if fresh.is_empty() {
                return;
            }
            if self.reaction_notes.on.len() >= MESSAGES {
                let oldest = self.reaction_notes.on.front().map(|u| (u.group, u.sent_at));
                self.reactions_seen(|g, t| Some((*g, t)) == oldest);
            }
            self.reaction_notes.cleared.retain(|(c, t, _)| (*c, *t) != (g, sent_at));
            self.reaction_notes.on.push_back(Unseen { group: g, sent_at, by: vec![], owed: 0 });
        }
        let Some(i) = self.reaction_notes.at(&g, sent_at) else { return };
        let old = self.reaction_notes.on[i].by.clone();
        let mut by = old.clone();
        by.retain(|(a, e)| a != who || after.contains(e));
        for e in fresh {
            if by.len() < ON_ONE && !by.iter().any(|(a, x)| a == who && *x == e) {
                by.push((who.clone(), e));
            }
        }
        if by == old {
            return;
        }
        let what = match &old[..] {
            [] => Reacted::New,
            // One for another, too: ✨ was :party: all along, or they
            // changed their mind.
            _ if by.iter().any(|x| !old.contains(x)) => Reacted::More,
            _ => Reacted::Again,
        };
        self.reaction_notes.on[i].by = by;
        self.state_dirty = true;
        self.tell_reacted(i, what);
    }

    /// Whether a reaction by `who` to `target` notifies: as a message of
    /// theirs in that chat would (`notification_of`), and by our setting.
    fn reaction_heard(&self, target: &MessageRef, who: &Aci, at: u64) -> bool {
        let g = &target.group;
        self.reactions_notify_in(g)
            && now_ms().saturating_sub(at) <= STALE_MS
            && !self.is_blocked(who)
            && !self.never_notifies(g)
            && !self.is_request(g)
            && matches!(self.level_of(g), NotifyLevel::All | NotifyLevel::Default)
            && !self.is_muted(g)
            && !self.my_presence.do_not_disturb()
            && self.profile_lets(g, crate::notify_profiles::Kind::Reaction)
            && self.lookup(target).is_some_and(|m| !m.deleted)
    }

    /// Tell the apps what message `i` has now.
    fn tell_reacted(&mut self, i: usize, what: Reacted) {
        let u = &self.reaction_notes.on[i];
        let (group, sent_at) = (u.group, u.sent_at);
        let Some(mut note) = self.reacted_note(u, what) else {
            self.reactions_seen(|g, t| (g, t) == (&group, sent_at));
            return;
        };
        // The last run may have told of it (engine/saving.rs): only kept,
        // so what comes next is right.
        if self.is_quiet() {
            return;
        }
        let now = now_ms();
        note.wait = what == Reacted::New && self.used_elsewhere(now);
        if note.wait {
            self.reaction_notes.on[i].owed = now;
        }
        self.notes.push(note);
    }

    /// None with nobody left on it, or our message gone.
    fn reacted_note(&self, u: &Unseen, what: Reacted) -> Option<Notification> {
        let target = MessageRef { group: u.group, author: self.me.clone(), sent_at: u.sent_at };
        let msg = self.lookup(&target).filter(|m| !m.deleted)?;
        let manifest = self.server_of_group(&u.group);
        let direct = dm_peer(&u.group).is_some();
        let (mut people, mut emoji): (Vec<&Aci>, Vec<String>) = (vec![], vec![]);
        for (who, e) in u.by.iter().filter(|(who, _)| !self.is_blocked(who)) {
            if !people.contains(&who) {
                people.push(who);
            }
            let label = e.label();
            if !emoji.contains(&label) {
                emoji.push(label);
            }
        }
        let last = people.last()?.0.clone();
        let names: Vec<String> = if direct { vec![] } else { people.iter().map(|p| self.display_name(p, manifest)).collect() };
        // The way every message's text gets into a notification
        // (`notification_of`): what hides it there hides it here.
        let words = !msg.view_once && msg.poll.is_none() && !rich::plain(&msg.body, &msg.ranges, &|_| "@".into()).trim().is_empty();
        let to = match self.preview(&msg, manifest) {
            _ if self.flagged_for_notice(&u.group, &msg, manifest) => None,
            p if p.is_empty() => None,
            p if words => Some(quoted(&p)),
            p => Some(p),
        };
        Some(Notification {
            group: u.group.to_base64(),
            server: self.locate(&u.group).map(|(s, _)| s.manifest.server_id.0.clone()),
            title: self.place_title(&u.group),
            author: last,
            body: body(&names, &emoji, to.as_deref()),
            sent_at: u.sent_at,
            direct,
            read_up_to: self.activity.get(&u.group).map_or(0, |a| a.read_up_to),
            reacted: Some(what),
            ..Default::default()
        })
    }

    /// The reactions to these messages of ours have been looked at, or went
    /// with them. The messages, for our other devices to hear it: Signal's
    /// apps name a reaction read by the message it's on.
    pub(super) fn reactions_seen(&mut self, which: impl Fn(&GroupId, u64) -> bool) -> Vec<MessageRef> {
        if !self.reaction_notes.on.iter().any(|u| which(&u.group, u.sent_at)) {
            return vec![];
        }
        let now = now_ms();
        let (seen, left): (VecDeque<Unseen>, VecDeque<Unseen>) = std::mem::take(&mut self.reaction_notes.on).into_iter().partition(|u| which(&u.group, u.sent_at));
        self.reaction_notes.on = left;
        for u in &seen {
            self.reaction_notes.cleared.push_back((u.group, u.sent_at, now));
            self.notes.push(gone(&u.group, u.sent_at));
        }
        while self.reaction_notes.cleared.len() > CLEARED {
            self.reaction_notes.cleared.pop_front();
        }
        self.state_dirty = true;
        seen.into_iter().map(|u| MessageRef { group: u.group, author: self.me.clone(), sent_at: u.sent_at }).collect()
    }

    /// These messages expired.
    pub(super) fn reactions_gone_with(&mut self, messages: &BTreeSet<MessageRef>) {
        let me = self.me.clone();
        self.reactions_seen(|g, t| messages.contains(&MessageRef { group: *g, author: me.clone(), sent_at: t }));
    }

    /// Every one in a chat that has been read to its end.
    pub(super) fn chat_reactions_seen(&mut self, group: &GroupId) -> Vec<MessageRef> {
        self.reactions_seen(|g, _| g == group)
    }

    /// `who` is called something else now: say again, in place, what names
    /// them.
    pub(super) fn reactions_renamed(&mut self, who: &Aci) {
        for i in 0..self.reaction_notes.on.len() {
            let u = &self.reaction_notes.on[i];
            if u.by.iter().any(|(a, _)| a == who) {
                if let Some(note) = self.reacted_note(u, Reacted::Again) {
                    self.notes.push(note);
                }
            }
        }
    }

    /// For [`Engine::settle_owed`]: the apps have shown these by now.
    pub(super) fn settle_reactions(&mut self, now: u64, shown_by: u64) {
        for u in self.reaction_notes.on.iter_mut().filter(|u| u.owed != 0) {
            let before = self.reaction_notes.before.contains(&(u.group, u.sent_at));
            if !before && now.checked_sub(u.owed).is_none_or(|ago| ago >= shown_by) {
                u.owed = 0;
                self.state_dirty = true;
            }
        }
    }

    /// For [`Engine::read_chats`]: those looked at lately, when maybe
    /// nothing here could take their notification down.
    pub(super) fn reactions_gone(&self, since: u64) -> impl Iterator<Item = Notification> + '_ {
        self.reaction_notes.cleared.iter().filter(move |(_, _, at)| *at >= since).map(|(g, t, _)| gone(g, *t))
    }

    /// For [`Engine::notes_at_start`]: what the last run still owed, once.
    pub(super) fn reactions_owed(&mut self, now: u64) -> Vec<Notification> {
        let before = std::mem::take(&mut self.reaction_notes.before);
        let mut out = vec![];
        for (g, sent_at) in before {
            let Some(i) = self.reaction_notes.at(&g, sent_at) else { continue };
            self.reaction_notes.on[i].owed = now;
            self.state_dirty = true;
            out.extend(self.reacted_note(&self.reaction_notes.on[i], Reacted::New));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify_fold::{fold, tag_message, FoldState, Shown, ELSEWHERE_MS, PER_CHAT_MS};
    use proptest::prelude::*;

    const G: GroupId = GroupId([7; 32]);

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }

    fn msg(g: GroupId, author: &str, sent_at: u64, body: &str, meta: MessageMeta) -> BackendEvent {
        BackendEvent::Message { group: g, author: aci(author), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta }
    }

    /// Us, with `names` known, and one message of ours in G, sent at 5.
    fn engine(names: &[&str]) -> Engine {
        let mut e = Engine::new(aci("me"));
        for n in names {
            e.contacts.insert(aci(n), Contact { aci: aci(n), name: format!("{}{}", n[..1].to_uppercase(), &n[1..]), number: None });
        }
        e.record_sent(G, 5, &OutgoingMessage { body: "see you at the usual place".into(), ..Default::default() });
        e.take_notifications();
        e
    }

    fn react_at(e: &mut Engine, g: GroupId, on: (&str, u64), who: &str, emoji: &str, remove: bool, at: u64) {
        let target = MessageRef { group: g, author: aci(on.0), sent_at: on.1 };
        e.handle(BackendEvent::Reaction { group: g, author: aci(who), target, emoji: emoji.into(), remove, at });
    }

    fn react(e: &mut Engine, who: &str, emoji: &str) {
        react_at(e, G, ("me", 5), who, emoji, false, now_ms());
    }

    fn unreact(e: &mut Engine, who: &str, emoji: &str) {
        react_at(e, G, ("me", 5), who, emoji, true, now_ms());
    }

    fn told(e: &mut Engine) -> Vec<(Reacted, String)> {
        e.take_notifications().into_iter().filter_map(|n| Some((n.reacted?, n.body))).collect()
    }

    fn says(what: Reacted, body: &str) -> (Reacted, String) {
        (what, body.into())
    }

    #[test]
    fn all_of_them_each_time_and_none_at_the_end() {
        let mut e = engine(&["ada", "linus"]);
        react(&mut e, "ada", "👍");
        react(&mut e, "linus", "❤️");
        react(&mut e, "ada", "👍");
        react(&mut e, "ada", "❤️");
        assert_eq!(
            told(&mut e),
            [
                says(Reacted::New, "Ada reacted 👍 to “see you at the usual place”"),
                says(Reacted::More, "Ada and Linus reacted 👍 ❤️ to “see you at the usual place”"),
                says(Reacted::More, "Linus and Ada reacted ❤️ to “see you at the usual place”"),
            ],
            "the same again says nothing"
        );
        unreact(&mut e, "linus", "👍");
        assert_eq!(told(&mut e), [], "not one they have");
        unreact(&mut e, "linus", "❤️");
        unreact(&mut e, "ada", "❤️");
        assert_eq!(told(&mut e), [says(Reacted::Again, "Ada reacted ❤️ to “see you at the usual place”"), says(Reacted::Gone, "")]);
        // It doesn't count anywhere.
        assert_eq!(e.activity.get(&G).map_or(0, |a| a.unread), 0);
    }

    #[test]
    fn what_doesnt_notify() {
        let quiet = |what: &str, set: &dyn Fn(&mut Engine)| {
            let mut e = engine(&["ada"]);
            set(&mut e);
            react(&mut e, "ada", "👍");
            assert_eq!(told(&mut e), [], "{what}");
        };
        let muted = NotifySetting { muted_until: Some(u64::MAX), ..Default::default() };
        quiet("muted", &|e| drop(e.set_notify(&G.to_base64(), muted)));
        for level in [NotifyLevel::Nothing, NotifyLevel::Mentions] {
            quiet("by its level", &|e| drop(e.set_notify(&G.to_base64(), NotifySetting { level, ..Default::default() })));
        }
        quiet("Do Not Disturb", &|e| (e.my_presence.share, e.my_presence.state) = (true, crate::presence::PresenceState::Dnd));
        quiet("hidden plain chats", &|e| drop(e.set_hide_plain(true)));
        quiet("turned off", &|e| e.set_reaction_notify(ReactionNotify::Never));
        quiet("blocked", &|e| drop(e.set_blocked(&aci("ada"), true)));
        quiet("our message deleted", &|e| drop(e.handle(BackendEvent::Delete { group: G, author: aci("me"), target_sent_at: 5 })));

        let mut e = engine(&["ada"]);
        e.handle(msg(G, "bo", 6, "hi", Default::default()));
        e.take_notifications();
        react(&mut e, "me", "👍");
        react_at(&mut e, G, ("bo", 6), "ada", "👍", false, now_ms());
        react_at(&mut e, G, ("me", 99), "ada", "👍", false, now_ms());
        react_at(&mut e, G, ("me", 5), "ada", "👍", false, now_ms() - STALE_MS - 60_000);
        assert_eq!(told(&mut e), [], "ours, to someone else's, to nothing here, and an old one");
        react_at(&mut e, G, ("me", 5), "bo", "👍", false, now_ms() - STALE_MS + 60_000);
        assert_eq!(told(&mut e).len(), 1);
    }

    /// Every way a chat is read, and a read of the message itself, which is
    /// how Signal's apps say a reaction was.
    #[test]
    fn reading_the_chat_takes_them_down_and_tells_our_other_devices() {
        let ours = MessageRef { group: G, author: aci("me"), sent_at: 5 };
        let mut e = engine(&["ada"]);
        react(&mut e, "ada", "👍");
        assert_eq!(e.mark_read(&G), [ours.clone()]);
        assert_eq!(told(&mut e).last(), Some(&says(Reacted::Gone, "")));
        assert_eq!(e.mark_read(&G), []);
        react(&mut e, "ada", "❤️");
        assert_eq!(told(&mut e), [says(Reacted::New, "Ada reacted ❤️ to “see you at the usual place”")], "only what's new");
        assert_eq!(e.read_by_acting(&G, 5), [ours]);
        assert_eq!(told(&mut e), [says(Reacted::Gone, "")]);

        react(&mut e, "ada", "👍");
        e.handle(BackendEvent::ReadSync { reads: vec![(aci("me"), 5)] });
        assert_eq!(told(&mut e).pop(), Some(says(Reacted::Gone, "")));
        // A read that leaves some of the chat unread hasn't seen its end.
        react(&mut e, "ada", "❤️");
        for t in [now_ms(), now_ms() + 1] {
            e.handle(msg(G, "ada", t, "hi", Default::default()));
        }
        let first = e.messages[&G][1].sent_at;
        e.handle(BackendEvent::ReadSync { reads: vec![(aci("ada"), first)] });
        assert_eq!(told(&mut e).len(), 1);
        e.handle(BackendEvent::ReadSync { reads: vec![(aci("ada"), first + 1)] });
        assert_eq!(told(&mut e), [says(Reacted::Gone, "")]);
    }

    #[test]
    fn it_goes_with_the_message_the_chat_and_the_setting() {
        for end in 0..3 {
            let mut e = engine(&["ada"]);
            react(&mut e, "ada", "👍");
            told(&mut e);
            match end {
                0 => drop(e.handle(BackendEvent::Delete { group: G, author: aci("me"), target_sent_at: 5 })),
                1 => e.erase_group(&G),
                _ => e.set_reaction_notify(ReactionNotify::Never),
            }
            assert_eq!(told(&mut e), [says(Reacted::Gone, "")], "{end}");
        }
        // One that disappears: once its time is up.
        let mut e = engine(&["ada"]);
        e.record_sent(G, 6, &OutgoingMessage { body: "soon gone".into(), expire_timer: Some(1), ..Default::default() });
        react_at(&mut e, G, ("me", 6), "ada", "👍", false, now_ms());
        assert_eq!(told(&mut e).len(), 1);
        e.expire(u64::MAX);
        assert_eq!(told(&mut e), [says(Reacted::Gone, "")]);
    }

    #[test]
    fn what_it_calls_the_message() {
        let mut e = engine(&["ada"]);
        let mut said = |out: OutgoingMessage, g: GroupId, at: u64| {
            e.record_sent(g, at, &out);
            react_at(&mut e, g, ("me", at), "ada", "🎉", false, now_ms());
            told(&mut e).pop().unwrap().1
        };
        let text = |s: &str| OutgoingMessage { body: s.into(), ..Default::default() };
        assert_eq!(said(text("one\ntwo  three"), G, 10), "Ada reacted 🎉 to “one two three”");
        assert_eq!(said(text(&"long words ".repeat(20)), G, 11), format!("Ada reacted 🎉 to “{}…”", "long words ".repeat(20)[..60].trim_end()));
        let dm = dm_group(&Aci("a0000000-0000-4000-8000-00000000000a".into())).unwrap();
        assert_eq!(said(text("hi"), dm, 12), "Reacted 🎉 to “hi”", "its title is their name");
        assert_eq!(body(&["Ada".into(), "Bo".into(), "Cy".into()], &["👍".into()], Some("x")), "Ada, Bo and Cy reacted 👍 to x");
        assert_eq!(body(&["Ada".into(), "Bo".into(), "Cy".into(), "Di".into()], &["👍".into()], Some("x")), "Ada, Bo and 2 others reacted 👍 to x");
    }

    /// Someone new is named once their name is known, in place.
    #[test]
    fn a_name_found_later() {
        let mut e = engine(&["ada"]);
        react(&mut e, "bobbins", "👍");
        assert_eq!(told(&mut e), [says(Reacted::New, "User bobbin reacted 👍 to “see you at the usual place”")]);
        e.handle(BackendEvent::Contact { contact: Contact { aci: aci("bobbins"), name: "Bo".into(), number: None } });
        assert_eq!(told(&mut e), [says(Reacted::Again, "Bo reacted 👍 to “see you at the usual place”")]);
    }

    /// One that waited for our other device as the app ended is told again,
    /// once; one looked at meanwhile takes down what's still up.
    #[test]
    fn a_restart() {
        let again = |e: &Engine| {
            let mut n = Engine::new(aci("me"));
            n.restore(serde_json::from_value(serde_json::to_value(e.snapshot()).unwrap()).unwrap());
            n
        };
        let mut e = engine(&["ada"]);
        e.device_used();
        react(&mut e, "ada", "👍");
        assert!(e.take_notifications()[0].wait);
        let mut n = again(&e);
        let at_start = |e: &mut Engine| -> Vec<Reacted> { e.notes_at_start(now_ms()).into_iter().filter_map(|n| n.reacted).collect() };
        assert_eq!(at_start(&mut n), [Reacted::New]);
        assert_eq!(at_start(&mut n), [], "once");
        n.settle_owed(now_ms() + 60_000);
        assert_eq!(at_start(&mut again(&n)), [], "it had its time");
        n.mark_read(&G);
        assert_eq!(at_start(&mut again(&n)), [Reacted::Gone]);
        assert_eq!(n.read_chats().iter().filter(|n| n.reacted.is_some()).count(), 1);
    }

    /// Reactions, reads, a deletion, the app restarted, notifications swept
    /// away and looked at as time goes on: what's up always says exactly
    /// what's on the message and hasn't been looked at, or nothing where
    /// that's nothing.
    #[derive(Clone, Debug)]
    enum Op {
        React { who: usize, on: usize, emoji: usize, remove: bool },
        Read,
        ReadElsewhere(usize),
        Delete(usize),
        DeviceUsed,
        Say,
        Look(u64),
        Open(bool),
        Sweep(usize),
        Restart,
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            12 => (0..3usize, 0..3usize, 0..3usize, any::<bool>()).prop_map(|(who, on, emoji, remove)| Op::React { who, on, emoji, remove }),
            1 => Just(Op::Read),
            2 => (0..3usize).prop_map(Op::ReadElsewhere),
            1 => (0..3usize).prop_map(Op::Delete),
            2 => Just(Op::DeviceUsed),
            2 => Just(Op::Say),
            6 => (0..7_000u64).prop_map(Op::Look),
            1 => any::<bool>().prop_map(Op::Open),
            2 => (0..3usize).prop_map(Op::Sweep),
            1 => Just(Op::Restart),
        ]
    }

    const WHO: [&str; 3] = ["ada", "bo", "cy"];
    const EMOJIS: [&str; 3] = ["👍", "❤️", "😂"];
    const OURS: [u64; 3] = [5, 6, 7];

    proptest! {
        #[test]
        fn what_is_up_is_what_remains(ops in proptest::collection::vec(op(), 1..60)) {
            let mut e = engine(&WHO);
            for t in &OURS[1..] {
                e.record_sent(G, *t, &OutgoingMessage { body: format!("m{t}"), ..Default::default() });
            }
            let mut state = FoldState::default();
            // By our message: what's up, and what should be.
            let mut up: BTreeMap<u64, Shown> = BTreeMap::new();
            let mut has: BTreeMap<(u64, usize), usize> = BTreeMap::new();
            let mut unseen: BTreeMap<u64, Vec<(usize, usize)>> = BTreeMap::new();
            // Not shown: skipped in the chat in front, or swept away, till
            // something new.
            let mut away: BTreeSet<u64> = BTreeSet::new();
            let (mut deleted, mut open, mut now) = (BTreeSet::new(), false, 10_000_000u64);
            let alerted: std::cell::RefCell<Vec<u64>> = Default::default();
            let look = |e: &mut Engine, state: &mut FoldState, up: &mut BTreeMap<u64, Shown>, open: bool, now: u64| {
                let f = fold(state, e.take_notifications(), open.then(|| G.to_base64()).as_deref(), now);
                for (_, t) in f.gone.iter().filter_map(|t| tag_message(t)) {
                    up.remove(&t);
                }
                for s in f.shown.into_iter().filter(|s| s.message.is_some()) {
                    let t = s.message.unwrap();
                    assert_eq!(tag_message(&s.tag), Some((G.to_base64().as_str(), t)));
                    if !s.silent && !s.quiet {
                        alerted.borrow_mut().push(now);
                    }
                    if !s.quiet || up.contains_key(&t) {
                        up.insert(t, s);
                    }
                }
                f.wake_at
            };
            for o in ops.iter().cloned().chain([Op::Open(false), Op::Look(20_000), Op::Look(20_000)]) {
                match o {
                    Op::React { who, on, emoji, remove } => {
                        let t = OURS[on];
                        react_at(&mut e, G, ("me", t), WHO[who], EMOJIS[emoji], remove, now_ms());
                        if remove && has.get(&(t, who)) != Some(&emoji) || !remove && has.get(&(t, who)) == Some(&emoji) {
                            continue;
                        }
                        let u = unseen.entry(t).or_default();
                        u.retain(|(w, _)| *w != who);
                        if remove {
                            has.remove(&(t, who));
                        } else {
                            has.insert((t, who), emoji);
                            if !deleted.contains(&t) {
                                u.push((who, emoji));
                                away.remove(&t);
                            }
                        }
                    }
                    Op::Read => {
                        e.mark_read(&G);
                        unseen.clear();
                    }
                    Op::ReadElsewhere(on) => {
                        e.handle(BackendEvent::ReadSync { reads: vec![(aci("me"), OURS[on])] });
                        // Nobody else's message is unread, or all are read
                        // with it, unless one came after.
                        if e.activity.get(&G).is_none_or(|a| a.unread == 0) {
                            unseen.clear();
                        }
                        unseen.remove(&OURS[on]);
                    }
                    Op::Delete(on) => {
                        e.handle(BackendEvent::Delete { group: G, author: aci("me"), target_sent_at: OURS[on] });
                        deleted.insert(OURS[on]);
                        unseen.remove(&OURS[on]);
                    }
                    Op::DeviceUsed => e.device_used(),
                    Op::Say => {
                        let t = now_ms().max(e.newest_at(&G) + 1);
                        e.handle(msg(G, "ada", t, "hi", Default::default()));
                    }
                    Op::Look(ms) => {
                        now += ms;
                        look(&mut e, &mut state, &mut up, open, now);
                    }
                    Op::Open(o) => {
                        look(&mut e, &mut state, &mut up, open, now);
                        if o {
                            // What waits is dropped, as it's in sight.
                            look(&mut e, &mut state, &mut up, true, now);
                            away.extend(unseen.iter().filter(|(t, u)| !u.is_empty() && !up.contains_key(t)).map(|(t, _)| *t));
                        }
                        open = o;
                    }
                    Op::Sweep(on) => {
                        look(&mut e, &mut state, &mut up, open, now);
                        if up.remove(&OURS[on]).is_some() {
                            away.insert(OURS[on]);
                        }
                    }
                    Op::Restart => {
                        look(&mut e, &mut state, &mut up, open, now);
                        e.settle_owed(now_ms() + 60_000 * u64::from(state.reactions_wait() == 0));
                        let s = e.snapshot();
                        e = Engine::new(aci("me"));
                        e.restore(serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap());
                        state = FoldState::default();
                        // Nobody knows when the last run's app alerted.
                        alerted.borrow_mut().clear();
                        let start = e.notes_at_start(now_ms());
                        e.notes.extend(start);
                    }
                }
                if open {
                    // Whatever comes while it's in front isn't shown.
                    look(&mut e, &mut state, &mut up, open, now);
                    away.extend(unseen.iter().filter(|(t, u)| !u.is_empty() && !up.contains_key(t)).map(|(t, _)| *t));
                }
            }
            unseen.retain(|_, u| !u.is_empty());
            for t in OURS {
                let want = unseen.get(&t).map(|u| {
                    let (mut people, mut emoji) = (vec![], vec![]);
                    for (w, x) in u {
                        let name = format!("{}{}", WHO[*w][..1].to_uppercase(), &WHO[*w][1..]);
                        if !people.contains(&name) { people.push(name); }
                        if !emoji.contains(&EMOJIS[*x].to_string()) { emoji.push(EMOJIS[*x].to_string()); }
                    }
                    body(&people, &emoji, Some(&if t == 5 { "“see you at the usual place”".into() } else { format!("“m{t}”") }))
                });
                let got = up.get(&t).map(|s| s.body.clone());
                if want.is_some() && away.contains(&t) && got.is_none() {
                    continue;
                }
                prop_assert_eq!(got, want, "on {}", t);
            }
            let alerted = alerted.into_inner();
            prop_assert!(alerted.windows(2).all(|w| w[1] >= w[0] + PER_CHAT_MS), "alerts at {:?}", alerted);
        }
    }

    #[test]
    fn while_our_phone_is_in_use_it_waits() {
        let mut e = engine(&["ada"]);
        e.device_used();
        react(&mut e, "ada", "👍");
        let mut s = FoldState::default();
        let f = fold(&mut s, e.take_notifications(), None, 1_000_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(1_000_000 + ELSEWHERE_MS)));
        react(&mut e, "ada", "❤️");
        let f = fold(&mut s, e.take_notifications(), None, 1_002_000);
        assert_eq!((f.shown.len(), f.wake_at), (0, Some(1_000_000 + ELSEWHERE_MS)), "it says more, when it's time");
        let f = fold(&mut s, vec![], None, 1_000_000 + ELSEWHERE_MS);
        assert_eq!(f.shown.iter().map(|s| (s.body.as_str(), s.silent)).collect::<Vec<_>>(), [("Ada reacted ❤️ to “see you at the usual place”", false)]);
        e.mark_read(&G);
        let f = fold(&mut s, e.take_notifications(), None, 1_010_000);
        assert!(f.gone.contains(&format!("reactions:{}:5", G.to_base64())));
    }
}
