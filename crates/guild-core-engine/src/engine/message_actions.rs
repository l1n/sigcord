//! What we may do to a message where it is (see DESIGN.md, The message
//! view): decided here once, so the apps offer the same actions, and only
//! ones core then carries out. Each app once had its own list, and they
//! drifted: the phone offered Edit on a photo's caption (an edit that
//! would have gone out without the photo) and Create thread where we
//! couldn't post; both offered Pin while timed out.

use super::*;
use crate::client_error::ClientError;
use crate::views::MessageActions;

/// Whether we may post and react in a chat: one rule for the channel
/// list's `can_send` and `can_react` (`channels_view`) and each message's
/// actions, so the composer and a message's menu never disagree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChatRights {
    pub send: bool,
    pub react: bool,
}

/// What we may do in a chat just now.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChatPowers {
    /// We've left its Signal group (or were taken out): nothing we send
    /// reaches it. Not known to be out isn't left: a group we've only
    /// just made may not be heard of yet.
    pub left: bool,
    /// Not timed out: a timeout holds everything but reading (Discord's),
    /// pins too.
    pub free: bool,
    pub send: bool,
    pub react: bool,
    /// A server channel (else a plain group or 1:1 chat).
    pub server: bool,
    /// A server's text or announcement channel, where threads hang.
    pub threads: bool,
}

impl From<Hold> for ClientError {
    fn from(h: Hold) -> Self {
        match h {
            Hold::TimedOut { until } => ClientError::TimedOut { until },
            Hold::Slowmode { wait } => ClientError::Slowmode { wait },
            Hold::Rules => ClientError::RulesFirst,
            Hold::Onboarding => ClientError::OnboardFirst,
            Hold::NoSend => ClientError::NoSend,
            Hold::NotJoined { server } => ClientError::NotJoined { server },
            Hold::AdminsOnly { server } => ClientError::AdminsOnly { server },
            Hold::Ended { server } => ClientError::GroupEnded { server },
            Hold::Blocked => ClientError::Invalid(crate::dm_words::BLOCKED_THEM.into()),
            Hold::AgeGate => ClientError::AgeGate,
            Hold::NoReact => ClientError::NoReact,
        }
    }
}

impl Engine {
    /// Whether we may post and react in server channel `c` of `m`: no
    /// [`Self::channel_send_hold`] or [`Self::channel_react_hold`].
    pub(crate) fn channel_rights(&self, m: &Manifest, c: &Channel) -> ChatRights {
        ChatRights { send: self.channel_send_hold(m, c).is_none(), react: self.channel_react_hold(m, c).is_none() }
    }

    /// Why we may not post in server channel `c` of `m`, if we may not,
    /// the first reason found: its Signal group ended (nothing else to wait
    /// for), a timeout, the rules and onboarding, its
    /// permissions, not yet in its Signal group, and an announcement
    /// channel is its Signal admins'. The channel list's `can_send` is
    /// none of these, and core's refusal of a send names the one found
    /// (`Client::may_post`), so the two never disagree.
    pub(crate) fn channel_send_hold(&self, m: &Manifest, c: &Channel) -> Option<Hold> {
        if self.has_ended(&c.group.id) {
            return Some(Hold::Ended { server: true });
        }
        if let Some(until) = m.timed_out(&self.me, self.wall()) {
            return Some(Hold::TimedOut { until });
        }
        if m.must_agree(&self.me) {
            return Some(Hold::Rules);
        }
        if m.must_onboard(&self.me) {
            return Some(Hold::Onboarding);
        }
        if !m.permissions_in(&self.me, c).contains(Permissions::SEND_MESSAGES) {
            return Some(Hold::NoSend);
        }
        let info = self.groups.get(&c.group.id);
        if !info.is_some_and(|i| i.members.contains(&self.me)) {
            return Some(Hold::NotJoined { server: true });
        }
        if c.kind == ChannelKind::Announcement && !info.is_some_and(|i| i.admins.contains(&self.me)) {
            return Some(Hold::AdminsOnly { server: true });
        }
        None
    }

    /// Why we may not react in server channel `c` of `m`: a timeout
    /// (Client::react refuses it too), its permissions, or not yet in its
    /// Signal group. An announcement channel takes reactions from
    /// everyone, as Signal's announcement-only groups do.
    pub(crate) fn channel_react_hold(&self, m: &Manifest, c: &Channel) -> Option<Hold> {
        if self.has_ended(&c.group.id) {
            return Some(Hold::Ended { server: true });
        }
        if let Some(until) = m.timed_out(&self.me, self.wall()) {
            return Some(Hold::TimedOut { until });
        }
        if !m.permissions_in(&self.me, c).contains(Permissions::ADD_REACTIONS) {
            return Some(Hold::NoReact);
        }
        if !self.groups.get(&c.group.id).is_some_and(|i| i.members.contains(&self.me)) {
            return Some(Hold::NotJoined { server: true });
        }
        None
    }

    /// Whether we may post and react in a plain Signal group or 1:1 chat:
    /// no [`Self::group_send_hold`], and as a member.
    pub(crate) fn group_rights(&self, info: Option<&GroupInfo>) -> ChatRights {
        ChatRights { send: self.group_send_hold(info).is_none(), react: self.group_react_hold(info).is_none() }
    }

    /// Why we may not post in a plain Signal group or 1:1 chat: we're not
    /// in it (any more), or it's announcement-only and we're not its
    /// admin. One not heard of yet holds nothing: a group or 1:1 chat
    /// we've only just made may not be, and Signal says (as a
    /// notification's Reply had it).
    /// A hold in the words core refuses a send with, for a view's
    /// `send_refusal`.
    pub(crate) fn refusal_words(&self, hold: Option<Hold>) -> Option<String> {
        hold.map(|h| ClientError::from(h).user_text(self.wall()))
    }

    pub(crate) fn group_send_hold(&self, info: Option<&GroupInfo>) -> Option<Hold> {
        let info = info?;
        if self.with_blocked(&info.group.id) {
            return Some(Hold::Blocked);
        }
        if info.ended {
            return Some(Hold::Ended { server: false });
        }
        if !info.members.contains(&self.me) {
            return Some(Hold::NotJoined { server: false });
        }
        if info.announcement_only && !info.admins.contains(&self.me) {
            return Some(Hold::AdminsOnly { server: false });
        }
        None
    }

    /// Why we may not react in a plain Signal group or 1:1 chat: only
    /// when it has ended or we're not in it.
    pub(crate) fn group_react_hold(&self, info: Option<&GroupInfo>) -> Option<Hold> {
        let info = info?;
        if info.ended {
            return Some(Hold::Ended { server: false });
        }
        (!info.members.contains(&self.me)).then_some(Hold::NotJoined { server: false })
    }

    /// Why we may not post in `group` now, as its `can_send` has it
    /// (without the age gate and slowmode, which the channel list shows
    /// apart: [`Self::posting_hold`] adds them). A server's control group
    /// holds what its server does: a timeout, the rules, onboarding.
    pub fn send_hold(&self, group: &GroupId) -> Option<Hold> {
        match self.locate(group) {
            Some((s, Some(c))) => self.channel_send_hold(&s.manifest, c),
            Some((s, None)) => {
                let m = &s.manifest;
                if let Some(until) = m.timed_out(&self.me, self.wall()) {
                    return Some(Hold::TimedOut { until });
                }
                if m.must_agree(&self.me) {
                    return Some(Hold::Rules);
                }
                m.must_onboard(&self.me).then_some(Hold::Onboarding)
            }
            // Also where the chat isn't listed.
            None if self.with_blocked(group) => Some(Hold::Blocked),
            None => self.group_send_hold(self.groups.get(group)),
        }
    }

    /// Why we may not react in `group` now, if we may not: what its
    /// `can_react` says no to, or its age gate (its messages aren't
    /// shown). A server's control group holds only a timeout, as before.
    /// An archived thread's messages are asked apart
    /// ([`Self::in_archived_thread`]).
    pub fn react_hold(&self, group: &GroupId) -> Option<Hold> {
        let hold = match self.locate(group) {
            Some((s, Some(c))) => self.channel_react_hold(&s.manifest, c),
            Some((s, None)) => s.manifest.timed_out(&self.me, self.wall()).map(|until| Hold::TimedOut { until }),
            None => self.group_react_hold(self.groups.get(group)),
        };
        hold.or_else(|| self.age_gated(group).then_some(Hold::AgeGate))
    }

    /// Whether `r` is a message inside an archived thread (not its root,
    /// which is the channel's): read-only until someone unarchives it, so
    /// nothing takes a reaction or an edit there ([`crate::views::message::read_only`]).
    pub fn in_archived_thread(&self, r: &MessageRef) -> bool {
        let Some(m) = self.server_of_group(&r.group) else { return false };
        let roots = self.thread_roots(m, &r.group);
        if roots.is_empty() {
            return false;
        }
        let Some(msg) = self.lookup(r) else { return false };
        let id = self.thread_of(&r.group, &roots, &msg, &mut std::collections::HashMap::new());
        id.and_then(|id| m.threads.get(&id)).is_some_and(|t| t.archived)
    }

    /// Whether a reply to `r` would land in an archived thread: `r` is in
    /// one, or is its root (a reply to the root is in the thread). Nothing
    /// takes a reply there, from the thread's composer or the channel's.
    pub fn reply_lands_archived(&self, r: &MessageRef) -> bool {
        let root_archived = self
            .server_of_group(&r.group)
            .and_then(|m| {
                let ch = m.channel_by_group(&r.group)?;
                m.threads.values().find(|t| t.channel == ch.id && t.root_author == r.author && t.root_sent_at == r.sent_at)
            })
            .is_some_and(|t| t.archived);
        root_archived || self.in_archived_thread(r)
    }

    /// What we may do in `group`: [`Self::channel_rights`] or
    /// [`Self::group_rights`], and what the message menu needs besides.
    pub fn chat_powers(&self, group: &GroupId) -> ChatPowers {
        let info = self.groups.get(group);
        // Ended: no edit, delete or pin reaches anyone there either.
        let left = info.is_some_and(|i| i.ended || !i.members.contains(&self.me));
        match self.locate(group) {
            Some((s, Some(c))) => {
                let m = &s.manifest;
                let r = self.channel_rights(m, c);
                ChatPowers {
                    left,
                    free: m.timed_out(&self.me, self.wall()).is_none(),
                    send: r.send,
                    react: r.react,
                    server: true,
                    threads: matches!(c.kind, ChannelKind::Text | ChannelKind::Announcement) && !c.forum && !c.media,
                }
            }
            // A server's control group: nothing of ours to act on.
            Some((_, None)) => ChatPowers { left: true, ..Default::default() },
            None => {
                let r = self.group_rights(info);
                ChatPowers { left, free: true, send: r.send, react: r.react, server: false, threads: false }
            }
        }
    }

    /// What we may do to `msg` in `group`. `webhook` and `crosspost`: a
    /// webhook's or a followed channel's post (its author only carried
    /// it); `has_thread`: a thread hangs off it already. Ephemeral answers
    /// and messages still sending get none (their own strip has what they
    /// need): see [`MessageView::actions`].
    pub(crate) fn message_actions(&self, group: &GroupId, msg: &StoredMessage, webhook: bool, crosspost: bool, has_thread: bool) -> MessageActions {
        if msg.deleted || msg.call.is_some() {
            return MessageActions::default();
        }
        let chat = self.chat_powers(group);
        let mine = msg.author == self.me;
        MessageActions {
            can_reply: chat.send,
            can_reply_privately: self.answers_privately(group, msg, webhook || crosspost),
            can_edit: !chat.left && Self::editable(&self.me, msg, webhook || crosspost),
            can_delete: !chat.left && (mine || self.groups.get(group).is_some_and(|g| g.admins.contains(&self.me))),
            can_pin: !chat.left && chat.free,
            can_thread: chat.send && chat.threads && !msg.view_once && !has_thread,
            // A webhook's post has no member behind it to report (a
            // crosspost has: the one who carried it, as both apps had it).
            can_report: chat.server && !mine && !webhook,
            can_react: chat.react,
            // Ours never count as unread, so there'd be nothing to mark;
            // a thread's are taken out in its view.
            can_mark_unread: !mine && !self.age_gated(group),
            can_forward: Self::forwards(msg) && !self.age_gated(group),
            // Kept here, so no right to post is needed; nothing of
            // view-once media is kept.
            save_gifs: if msg.view_once { vec![] } else { (0..msg.attachments.len()).filter(|&i| crate::media::saveable_gif(&msg.attachments[i])).collect() },
        }
    }

    /// Ours, and only text: what an edit can replace (it carries text
    /// alone, so a message with files, a sticker, a poll, view-once media
    /// or Signal's special content stays as sent), and not someone's post
    /// we only carried.
    fn editable(me: &Aci, msg: &StoredMessage, relayed: bool) -> bool {
        &msg.author == me
            && !msg.deleted
            && !relayed
            && msg.call.is_none()
            && msg.sticker.is_none()
            && msg.poll.is_none()
            && !msg.view_once
            && msg.attachments.is_empty()
            && msg.special.is_none()
    }

    /// Whether we may edit our message `r` (what [`crate::client::Client::edit_message`]
    /// checks: the view's `can_edit`). Not one we can't find.
    pub fn may_edit(&self, r: &MessageRef) -> bool {
        let Some(msg) = self.lookup(r) else { return false };
        let relayed = self.server_of_group(&r.group).is_some_and(|m| self.crosspost_of(m, &r.group, &msg).is_some() || self.webhook_of(m, &r.group, &msg).is_some());
        !self.chat_powers(&r.group).left && Self::editable(&self.me, &msg, relayed)
    }

    /// Whether we may delete `r` for everyone: ours, or anyone's as an
    /// admin of its Signal group.
    pub fn may_delete(&self, r: &MessageRef) -> bool {
        r.author == self.me || self.groups.get(&r.group).is_some_and(|g| g.admins.contains(&self.me))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(content_type: &str, gif: bool) -> Attachment {
        Attachment { id: content_type.into(), content_type: content_type.into(), gif, ..Default::default() }
    }

    fn post(e: &mut Engine, g: GroupId, sent_at: u64, attachments: Vec<Attachment>, view_once: bool) {
        e.handle(BackendEvent::Message {
            group: g,
            author: Aci("ada".into()),
            sent_at,
            body: String::new(),
            quote: None,
            sticker: None,
            attachments,
            edit_of: None,
            meta: MessageMeta { view_once, ..Default::default() },
        });
    }

    /// Every GIF of a message is offered to save, as the computer stars
    /// each: not just the first, as the phone offered. Not view-once media.
    #[test]
    fn each_gif_may_be_saved() {
        let mut e = Engine::new(Aci("me".into()));
        let g = GroupId([7; 32]);
        post(&mut e, g, 1, vec![att("image/png", false), att("image/gif", false), att("video/mp4", true), att("video/mp4", false), att("image/webp", true)], false);
        post(&mut e, g, 2, vec![att("image/gif", false)], true);
        post(&mut e, g, 3, vec![att("text/plain", false)], false);
        let saves: Vec<(u64, Vec<usize>)> = e.messages_view(&g, 10, None).into_iter().map(|m| (m.sent_at, m.actions.save_gifs)).collect();
        assert_eq!(saves, [(1, vec![1, 2, 4]), (2, vec![]), (3, vec![])]);
    }
}
