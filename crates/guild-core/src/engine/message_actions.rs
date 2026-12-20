//! What we may do to a message where it is (see DESIGN.md, The message
//! view): decided here once, so the apps offer the same actions, and only
//! ones core then carries out. Each app once had its own list, and they
//! drifted: the phone offered Edit on a photo's caption (an edit that
//! would have gone out without the photo) and Create thread where we
//! couldn't post; both offered Pin while timed out.

use super::*;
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
pub(crate) struct ChatPowers {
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

impl Engine {
    /// Whether we may post and react in server channel `c` of `m`. A
    /// timeout holds both (Client::react refuses it too); the rules and
    /// onboarding hold posting; an announcement channel is its Signal
    /// admins'. Neither until we're in its Signal group.
    pub(crate) fn channel_rights(&self, m: &Manifest, c: &Channel) -> ChatRights {
        let info = self.groups.get(&c.group.id);
        let joined = info.is_some_and(|i| i.members.contains(&self.me));
        let admin = info.is_some_and(|i| i.admins.contains(&self.me));
        let p = m.permissions_in(&self.me, c);
        let free = m.timed_out(&self.me, self.wall()).is_none();
        ChatRights {
            send: joined
                && free
                && p.contains(Permissions::SEND_MESSAGES)
                && !m.must_agree(&self.me)
                && !m.must_onboard(&self.me)
                && (c.kind != ChannelKind::Announcement || admin),
            react: joined && free && p.contains(Permissions::ADD_REACTIONS),
        }
    }

    /// Whether we may post and react in a plain Signal group or 1:1 chat:
    /// as members, and an announcement-only group's posts are its admins'.
    pub(crate) fn group_rights(&self, info: Option<&GroupInfo>) -> ChatRights {
        let joined = info.is_some_and(|i| i.members.contains(&self.me));
        let admin = info.is_some_and(|i| i.admins.contains(&self.me));
        ChatRights { send: joined && info.is_some_and(|g| !g.announcement_only || admin), react: joined }
    }

    /// What we may do in `group`: [`Self::channel_rights`] or
    /// [`Self::group_rights`], and what the message menu needs besides.
    pub(crate) fn chat_powers(&self, group: &GroupId) -> ChatPowers {
        let info = self.groups.get(group);
        let left = info.is_some_and(|i| !i.members.contains(&self.me));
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
            can_edit: !chat.left && Self::editable(&self.me, msg, webhook || crosspost),
            can_delete: !chat.left && (mine || self.groups.get(group).is_some_and(|g| g.admins.contains(&self.me))),
            can_pin: !chat.left && chat.free,
            can_thread: chat.send && chat.threads && !msg.view_once && !has_thread,
            // A webhook's post has no member behind it to report (a
            // crosspost has: the one who carried it, as both apps had it).
            can_report: chat.server && !mine && !webhook,
            can_react: chat.react,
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
