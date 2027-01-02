//! Stickers, GIFs and contacts (app/share_contact.rs) go at one press, in
//! reply to the message the composer says. That closes once core has them, and stays if they're refused, as
//! on the phone (docs/design/composing.md).

use super::*;
use super::paste::Stage;
use guild_core::ClientError;

impl GuildApp {
    /// The message that composer replies to, if it says one.
    pub(super) fn replying_at(&self, at: Stage) -> Option<MessageRef> {
        match at {
            Stage::Channel => self.reply.as_ref().map(|r| r.target.clone()),
            Stage::Thread => self.thread.as_ref()?.reply.as_ref().map(|r| r.target.clone()),
        }
    }

    /// [`Self::run`] for one of them, from that composer: `send` gets the
    /// message it replies to, if any.
    pub(super) fn run_reply<F>(&mut self, at: Stage, cx: &mut Context<Self>, send: impl FnOnce(Client, Option<MessageRef>) -> F)
    where
        F: std::future::Future<Output = Result<u64, ClientError>> + Send + 'static,
    {
        let reply = self.replying_at(at);
        let (went, gone) = tokio::sync::oneshot::channel();
        let to = reply.clone();
        self.run(cx, move |c| {
            let sent = send(c, to);
            async move {
                let at = sent.await?;
                let _ = went.send(());
                Ok(at)
            }
        });
        if reply.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            if gone.await.is_err() {
                return;
            }
            let _ = this.update(cx, |a, cx| a.replied(at, reply, cx));
        })
        .detach();
    }

    /// The reply to that message went: it's done with, unless they've gone
    /// on to reply to another.
    pub(super) fn replied(&mut self, at: Stage, to: Option<MessageRef>, cx: &mut Context<Self>) {
        if to.is_none() || self.replying_at(at) != to {
            return;
        }
        match at {
            Stage::Channel => self.reply = None,
            Stage::Thread => {
                if let Some(t) = self.thread.as_mut() {
                    t.reply = None;
                }
            }
        }
        cx.notify();
    }
}
