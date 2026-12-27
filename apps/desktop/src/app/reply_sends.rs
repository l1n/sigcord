//! Stickers and GIFs go at one press, in reply to the message the composer
//! says. That closes once core has them, and stays if they're refused, as
//! on the phone (docs/design/composing.md).

use super::*;
use guild_core::ClientError;

impl GuildApp {
    /// [`Self::run`] for one of them: `send` gets the message it replies
    /// to, if any.
    pub(super) fn run_reply<F>(&mut self, cx: &mut Context<Self>, send: impl FnOnce(Client, Option<MessageRef>) -> F)
    where
        F: std::future::Future<Output = Result<u64, ClientError>> + Send + 'static,
    {
        let reply = self.reply.as_ref().map(|r| r.target.clone());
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
            let _ = this.update(cx, |a, cx| {
                // Unless they've gone on to reply to another.
                if a.reply.as_ref().map(|r| &r.target) == reply.as_ref() {
                    a.reply = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
