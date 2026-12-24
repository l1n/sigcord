//! What core refuses before anything goes out, by the rule the views
//! draw from (see DESIGN.md, The message view): a chat's `can_send` and
//! `can_react` (engine/message_actions.rs), a message's actions, and the
//! composer's `upload_refusal`. A send the view says can't be made is
//! refused here, in core's words, with nothing sent; one Signal refuses
//! anyway (the chat changed meanwhile, or we hadn't heard) gets core's
//! words too ([`Client::send_refusal`]), never the backend's English.
//!
//! Before, only the timeout, the rules, onboarding, a channel's
//! permissions and slowmode were refused here. A send into an
//! announcement channel (or an announcement-only group) we don't run, a
//! group we're not in, an age-gated channel, an archived thread or a
//! forum's chat went to the backend: the mock said "not allowed: only
//! admins can send to this group" in a notification, and on real Signal,
//! whose servers can't check announcement-only groups (sealed sender) and
//! whose libraries we use don't either, it went (Signal's apps drop it on
//! arrival, as core now does: engine/announce_only.rs).

use super::*;
use crate::engine::Hold;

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
            Hold::AgeGate => ClientError::AgeGate,
            Hold::NoReact => ClientError::NoReact,
        }
    }
}

impl Client {
    /// Whether we may react to `target` (or take ours back, with `add`
    /// false): the chat's `can_react`, its age gate, and not in an
    /// archived thread (the message's own `can_react`). Taking a reaction
    /// back needs no permission to add one, as on Discord.
    pub(super) fn may_react(&self, target: &MessageRef, add: bool) -> CResult<()> {
        self.not_yet_sent(target)?;
        let e = self.inner.engine.lock().unwrap();
        match e.react_hold(&target.group) {
            Some(Hold::NoReact) if !add => {}
            Some(h) => return Err(h.into()),
            None => {}
        }
        if e.in_archived_thread(target) {
            return Err(ClientError::ThreadArchived);
        }
        Ok(())
    }

    /// A forum's or media channel's chat takes posts, not loose messages
    /// or files: refused unless it replies to something (in a post's
    /// thread). The composer isn't there, and the file refusal is the
    /// composer's own (`upload_refusal`).
    pub(super) fn posts_only(&self, group: &GroupId, files: bool, reply: bool) -> CResult<()> {
        if !reply && self.inner.engine.lock().unwrap().is_forum(group) {
            return Err(ClientError::PostsOnly { files });
        }
        Ok(())
    }

    /// Whether a file (a voice note, a GIF, view-once media) may go here
    /// now, `reply` or not: in the order `upload_refusal` asks, where we
    /// may post, then not loose in a forum.
    pub(super) fn may_post_files(&self, group: &GroupId, reply: bool) -> CResult<()> {
        self.may_post(group)?;
        self.posts_only(group, true, reply)
    }

    /// A reply to `r` would land in an archived thread (it's in one, or is
    /// its root), whose composer is closed and whose messages offer no
    /// Reply: refused.
    pub(super) fn reply_open(&self, r: &MessageRef) -> CResult<()> {
        if self.inner.engine.lock().unwrap().reply_lands_archived(r) {
            return Err(ClientError::ThreadArchived);
        }
        Ok(())
    }

    /// We're no longer in the chat's Signal group (or a server channel's,
    /// not yet): nothing we send reaches it, so a pin, a delete or a vote
    /// is refused as a message is (the messages' `can_pin` and
    /// `can_delete` say no there too).
    pub(super) fn in_chat(&self, group: &GroupId) -> CResult<()> {
        let e = self.inner.engine.lock().unwrap();
        if e.chat_powers(group).left {
            return Err(ClientError::NotJoined { server: e.locate(group).is_some() });
        }
        Ok(())
    }

    /// Starting a thread on `root`: where we may post (the message's
    /// `can_thread`), whatever slowmode says, as a thread isn't a message.
    pub(super) fn may_start_thread(&self, root: &MessageRef) -> CResult<()> {
        let e = self.inner.engine.lock().unwrap();
        if let Some(h) = e.send_hold(&root.group) {
            return Err(h.into());
        }
        if e.age_gated(&root.group) {
            return Err(ClientError::AgeGate);
        }
        Ok(())
    }

    /// A send's error, in core's words when Signal refused it: whatever
    /// the chat now says holds us (it changed while the send was on its
    /// way, say: the group went announcement-only), else that Signal
    /// didn't allow it. The backend's own words go to the log. Anything
    /// else is left as it is.
    pub(crate) fn send_refusal(&self, group: &GroupId, e: impl Into<ClientError>) -> ClientError {
        self.refusal(group, Attempt::Send, e)
    }

    /// [`Self::send_refusal`] for something other than a message (a pin,
    /// a delete, a vote): Signal's refusal names what didn't go, so a
    /// refused pin doesn't say "Couldn't send".
    pub(crate) fn refusal(&self, group: &GroupId, what: Attempt, e: impl Into<ClientError>) -> ClientError {
        match e.into() {
            ClientError::Backend(BackendError::Forbidden(why)) => {
                tracing::warn!("Signal refused a send: {why}");
                let hold = {
                    let e = self.inner.engine.lock().unwrap();
                    e.send_hold(group).or_else(|| e.age_gated(group).then_some(Hold::AgeGate))
                };
                match hold {
                    Some(h) => h.into(),
                    None => ClientError::SendRefused { what, cause: BackendError::Forbidden(why) },
                }
            }
            e => e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockNetwork;

    /// Signal's refusal of a send, in core's words: what the chat now
    /// says holds us if anything does, else that Signal didn't allow it;
    /// anything but a refusal as it was.
    #[tokio::test]
    async fn signals_refusal_in_cores_words() {
        let net = MockNetwork::new();
        let (a, b) = (net.account("A"), net.account("B"));
        let you = Client::start(std::sync::Arc::new(b.clone()), ClientOptions::default()).await;
        let g = a.create_group("Notices", "", &[you.me()]).await.unwrap().id;
        let knows = |on: bool| you.group_info(&g).is_some_and(|i| i.members.contains(&you.me()) && i.announcement_only == on);
        let start = std::time::Instant::now();
        while !knows(false) {
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "never heard of the group");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let refused = || BackendError::Forbidden("only admins can send to this group".into());
        assert!(matches!(you.send_refusal(&g, refused()), ClientError::SendRefused { what: Attempt::Send, cause: BackendError::Forbidden(_) }));
        // Not a message: what didn't go, in its own words.
        for (what, said) in [
            (Attempt::Pin, "Couldn't pin it: Signal didn't allow it."),
            (Attempt::Unpin, "Couldn't unpin it: Signal didn't allow it."),
            (Attempt::Delete, "Couldn't delete it: Signal didn't allow it."),
            (Attempt::Edit, "Couldn't edit it: Signal didn't allow it."),
            (Attempt::Vote, "Couldn't vote: Signal didn't allow it."),
            (Attempt::EndPoll, "Couldn't end the poll: Signal didn't allow it."),
            (Attempt::React, "Couldn't react: Signal didn't allow it."),
        ] {
            let e = you.refusal(&g, what, refused());
            assert_eq!((e.code(), e.user_text(0), e.to_string()), (Some("send_refused"), said.to_string(), said.to_string()), "{what:?}");
        }
        assert!(matches!(you.send_refusal(&g, BackendError::Other("connection lost".into())), ClientError::Backend(BackendError::Other(_))));
        assert!(matches!(you.send_refusal(&g, ClientError::Slowmode { wait: 3 }), ClientError::Slowmode { wait: 3 }));
        a.update_group(&g, GroupChange { announcement_only: Some(true), ..Default::default() }).await.unwrap();
        while !knows(true) {
            assert!(start.elapsed() < std::time::Duration::from_secs(60), "never heard it's admins only");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(matches!(you.send_refusal(&g, refused()), ClientError::AdminsOnly { server: false }));
        assert!(matches!(you.refusal(&g, Attempt::Pin, refused()), ClientError::AdminsOnly { server: false }), "what holds us, whatever it was");
    }
}
