//! What the engine has for the apps' notifications: new messages, and chats
//! read since (engine/read_notes.rs). Everything that reads a chat tells it
//! before it lets go of the engine, so no message slips in between and the
//! apps hear all of it in the order it happened.

use super::*;

impl Client {
    pub(super) fn tell_notes(&self, e: &mut Engine) {
        for n in e.take_notifications() {
            let _ = self.inner.notes.send(n);
        }
    }

    /// What an app folds first once it listens: chats read when nothing
    /// here could take their notification down, and messages the last run
    /// ended before showing (engine/elsewhere.rs; those once), and
    /// scheduled messages that weren't sent (client/scheduled.rs).
    pub fn notes_at_start(&self) -> Vec<Notification> {
        let mut out = self.inner.engine.lock().unwrap().notes_at_start(now_ms());
        out.extend(self.untold_scheduled());
        out
    }

    /// Every chat with nothing unread, as `notifications` would say it had
    /// just been read: for an app that fell behind (`Lagged`), as one's
    /// reading may be among what it missed.
    pub fn read_chats(&self) -> Vec<Notification> {
        self.inner.engine.lock().unwrap().read_chats()
    }

    /// Where reactions to our messages notify, for the setting's list.
    pub fn reaction_notify_choices(&self) -> Vec<crate::engine::reaction_notes::Choice> {
        self.inner.engine.lock().unwrap().reaction_notify_choices()
    }

    pub fn set_reaction_notify(&self, to: crate::engine::reaction_notes::ReactionNotify) {
        let mut e = self.inner.engine.lock().unwrap();
        e.set_reaction_notify(to);
        self.tell_notes(&mut e);
    }
}
