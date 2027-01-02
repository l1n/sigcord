//! Signal's spam check, for our messages on their way out (see DESIGN.md,
//! Spam checks). A send that meets it fails in the outbox with Verify; the
//! apps show the captcha, and answering it sends those messages again
//! under their own timestamps, as Signal's apps resend what was held up.

use super::*;
use crate::challenge::{parse_captcha, Challenge};
use crate::outbox::Outbox;

/// A send failed with `e`: if it was the spam check, keep the challenge
/// (the newest token is the one to answer) and say whether a captcha would
/// let it through.
pub(super) fn held_up(ob: &mut Outbox, e: &BackendError) -> bool {
    let BackendError::Challenge(c) = e else { return false };
    tracing::info!(captcha = c.captcha(), options = c.options.len(), "Signal asked for a spam check");
    ob.challenge = Some(c.clone());
    c.captcha()
}

impl Client {
    /// The spam check Signal asked for and nobody has answered yet.
    pub fn challenge(&self) -> Option<Challenge> {
        self.inner.outbox.lock().unwrap().challenge.clone()
    }

    /// Answer Signal's spam check: `token` is the challenge's, `captcha`
    /// what the captcha page opened (`signalcaptcha://…`, or the answer
    /// alone). Once Signal takes it, every message that failed on the
    /// check goes again, oldest first, under its own timestamp. Returns
    /// how many.
    pub async fn answer_challenge(&self, token: &str, captcha: &str) -> CResult<usize> {
        let answer = parse_captcha(captcha).ok_or_else(|| ClientError::Invalid("that isn't the check's answer: it's the signalcaptcha:// link the page opens at the end".into()))?;
        if token.trim().is_empty() {
            return Err(ClientError::Invalid(word!("Signal isn't asking for a check.", in "Signal checks sometimes that a person is there, not a program").into()));
        }
        if let Err(e) = self.inner.backend.answer_challenge(token, &answer).await {
            tracing::warn!("the spam check wasn't accepted: {e}");
            return Err(e.into());
        }
        self.unfinished_checked();
        self.repair_checked();
        let mut held: Vec<(u64, GroupId)> = {
            let mut ob = self.inner.outbox.lock().unwrap();
            // A newer one stays to be answered.
            if ob.challenge.as_ref().is_some_and(|c| c.token == token) {
                ob.challenge = None;
            }
            ob.items.iter().filter(|p| p.view.failed() && p.view.verify).map(|p| (p.sent_at, p.group)).collect()
        };
        // In the order they were written, so each chat's line keeps it.
        held.sort();
        let mut sent = 0;
        for (at, g) in held {
            match self.retry_send(&g, at) {
                Ok(()) => sent += 1,
                // No posting here any more, say: it stays failed, with
                // Retry, since the check is done.
                Err(e) => {
                    tracing::info!("a message held up by the spam check can't go again: {e}");
                    let view = {
                        let mut ob = self.inner.outbox.lock().unwrap();
                        ob.get_mut(&g, at).map(|p| {
                            p.view.verify = false;
                            p.view.clone()
                        })
                    };
                    if let Some(sending) = view {
                        self.save_send(&g, at);
                        self.emit(vec![Change::Upload { group: g, sent_at: at, sending }, Change::Messages { group: g }]);
                    }
                }
            }
        }
        tracing::info!(sent, "spam check answered");
        Ok(sent)
    }
}
