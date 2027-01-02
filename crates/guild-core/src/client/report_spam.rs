//! Signal's "Report spam" (see DESIGN.md, Reporting), as Signal's apps do
//! it: in a 1:1 chat it reports the other person, in a group whoever added
//! us; Signal's server gets their account and the server GUIDs of up to
//! three of their newest messages to us, and nothing of what they said.
//! "Report spam and block" then blocks them with the block we already have.
//! Our other devices are told with Signal's own SPAM / BLOCK_AND_SPAM sync.

use super::*;
use crate::report::{spam_text, SpamReported, SpamTarget};

impl Client {
    /// Who "Report spam" here would report, and what Signal would get;
    /// None when there's no one (our own Note to Self, a group whose
    /// inviter the backend doesn't know, or one we made).
    pub async fn spam_target(&self, group: &GroupId) -> CResult<Option<SpamTarget>> {
        let me = self.me();
        let (who, in_group) = match dm_peer(group) {
            Some(peer) => (peer, false),
            None => {
                if self.inner.engine.lock().unwrap().group(group).is_none() {
                    return Err(ClientError::Invalid(word!("There's no such chat.").into()));
                }
                match self.inner.backend.group_inviter(group).await? {
                    Some(a) => (a, true),
                    None => return Ok(None),
                }
            }
        };
        if who == me {
            return Ok(None);
        }
        let (name, n) = {
            let mut e = self.inner.engine.lock().unwrap();
            (e.display_name(&who, None), e.spam_guids(group, &who).len())
        };
        let text = spam_text(&name, n, in_group);
        Ok(Some(SpamTarget { who: who.0, name, messages: n, group: in_group, text }))
    }

    /// Report spam to Signal from this chat, then block them if asked.
    /// With no message ids kept (messages from before this device kept
    /// them), Signal's apps send nothing, and nor do we; the block still
    /// happens.
    pub async fn report_spam(&self, group: &GroupId, block: bool) -> CResult<SpamReported> {
        let target = self.spam_target(group).await?.ok_or_else(|| ClientError::Invalid(word!("There's no one here to report.").into()))?;
        let who = Aci(target.who.clone());
        let guids = self.inner.engine.lock().unwrap().spam_guids(group, &who);
        if !guids.is_empty() {
            self.inner.backend.report_spam(&who, &guids).await?;
        }
        // Our other devices hear it as Signal's apps tell them: one SPAM or
        // BLOCK_AND_SPAM naming this chat. A group's "and block" blocks
        // whoever added us, not the group, so there the block goes on its
        // own and the group's sync stays SPAM.
        let dm = !target.group;
        let synced = self.inner.backend.spam_reported(group, block && dm).await;
        if block && dm {
            // That sync was the block, as set_blocked's would be.
            synced?;
            let ch = self.inner.engine.lock().unwrap().set_blocked(&who, true);
            self.emit(ch);
        } else {
            // The report stands; only our other devices' note of it is lost.
            if let Err(e) = synced {
                tracing::warn!("spam report: our other devices weren't told: {e}");
            }
            if block {
                self.set_blocked(&who, true).await?;
            }
        }
        let text = match (guids.is_empty(), block) {
            (false, false) => tr!("Reported as spam").to_string(),
            (false, true) => tr!("Reported as spam and blocked").to_string(),
            (true, false) => tr!("Nothing went to Signal: this device kept no message IDs from {name}.", name = target.name),
            (true, true) => tr!("Blocked. Nothing went to Signal: this device kept no message IDs from {name}.", name = target.name),
        };
        Ok(SpamReported { reported: guids.len(), blocked: block, text })
    }
}
