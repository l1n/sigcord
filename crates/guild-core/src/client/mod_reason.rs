//! Kick, ban and time out with Discord's optional reason, which rides on
//! the change for the audit log (see `mod_reason.rs`). `kick`, `ban` and
//! `timeout_member` are these without one.

use super::*;
use crate::mod_reason::{clean, ChangeReason};

impl Client {
    /// Kick `who`, saying why (empty: no reason).
    pub async fn kick_with_reason(&self, server: &ServerId, who: &Aci, reason: &str) -> CResult<()> {
        self.edit(server, |m| {
            if m.members.remove(who).is_none() {
                return Err(ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()));
            }
            m.removed.insert(who.clone());
            m.reason = ChangeReason(clean(reason));
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Ban `who`, saying why (empty: no reason).
    pub async fn ban_with_reason(&self, server: &ServerId, who: &Aci, reason: &str) -> CResult<()> {
        self.edit(server, |m| {
            if m.members.remove(who).is_some() {
                m.removed.insert(who.clone());
            }
            m.bans.insert(who.clone());
            m.reason = ChangeReason(clean(reason));
            Ok(())
        })
        .await
        .map(|_| ())
    }

    /// Time `who` out until `until` (ms), or lift it with None, saying why
    /// (empty: no reason). They can still read; our apps won't let them
    /// post or react.
    pub async fn timeout_with_reason(&self, server: &ServerId, who: &Aci, until: Option<u64>, reason: &str) -> CResult<()> {
        self.edit(server, |m| {
            let mm = m.members.get_mut(who).ok_or_else(|| ClientError::Invalid(word!("not a member", in "why something in a server didn't work: this person isn't in it").into()))?;
            mm.timeout_until = until;
            m.reason = ChangeReason(clean(reason));
            Ok(())
        })
        .await
        .map(|_| ())
    }
}
