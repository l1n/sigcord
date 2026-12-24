//! Inviting someone by a click, and what's said about it (see DESIGN.md,
//! A person's menu): the click reaches someone else, so it gets an answer.

use super::*;
use crate::person_menu::{invited_notice, Invited};

/// How long the answer waits for Signal's groups: past it, they're
/// invited and the rest goes on by itself.
const WAIT: Duration = Duration::from_secs(4);

impl Client {
    /// [`Client::invite`], and what to say of it: "Invited Ada to Night
    /// Owls.", or that Signal asks them first, or hasn't let them in yet.
    pub async fn invite_told(&self, server: &ServerId, who: &Aci, sync: bool) -> CResult<String> {
        self.invite(server, who, sync).await?;
        let ours = self.manifest(server).is_some_and(|m| m.wants_signal_admin(&self.me()));
        if ours {
            // On its own task: giving up the wait mustn't stop a change
            // half way.
            let (c, sid) = (self.clone(), server.clone());
            let pass = self.inner.rt.spawn(async move {
                let _ = c.reconcile_due(&sid).await;
                // One already under way goes around again for us.
                while c.inner.reconciling.lock().unwrap().contains_key(&sid) && !c.stopped() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            });
            if tokio::time::timeout(WAIT, pass).await.is_err() {
                return Ok(self.invited(server, who, Invited::Done).await);
            }
        }
        let how = if ours { self.how_invited(server, who) } else { Invited::ByAnAdmin };
        Ok(self.invited(server, who, how).await)
    }

    async fn invited(&self, server: &ServerId, who: &Aci, how: Invited) -> String {
        let name = self.manifest(server).map(|m| m.name).unwrap_or_default();
        // Someone new, whose name hasn't come: asked for, rather than
        // "Invited User 79f6e6".
        let theirs = if self.contact_name(who).is_empty() { self.profile_name(who).await } else { String::new() };
        let who = if theirs.is_empty() { self.name_of(who) } else { theirs };
        invited_notice(&who, &name, how)
    }

    /// What Signal's groups say of someone we just put in a server.
    fn how_invited(&self, server: &ServerId, who: &Aci) -> Invited {
        let trouble: Vec<GroupId> = self.inner.repairs.lock().unwrap().get(server).map(|r| r.trouble.keys().copied().collect()).unwrap_or_default();
        let e = self.inner.engine.lock().unwrap();
        let Some(m) = e.manifest(server) else { return Invited::Done };
        let groups = || std::iter::once(m.control_group.id).chain(m.channels.iter().map(|c| c.group.id)).filter_map(|g| e.group(&g));
        if groups().any(|g| g.members.contains(who)) {
            Invited::Done
        } else if groups().any(|g| g.pending.contains(who)) {
            Invited::Asked
        } else if !trouble.is_empty() {
            Invited::NotYet
        } else {
            Invited::Done
        }
    }
}
