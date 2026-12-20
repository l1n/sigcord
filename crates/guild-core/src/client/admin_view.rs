//! A server's admin views for the apps (see `admin_view.rs`): what we may
//! do to a member, the role editor, and who from our contacts we could
//! invite. Read from what we hold: no network.

use super::*;
use crate::admin_view::{self, InviteCandidate, MemberActions, RoleEditor};

impl Client {
    /// What we may do to `who` in `server`: kick, ban, time out, nickname,
    /// and which roles we may give or take. Nothing outside a server.
    pub fn member_actions(&self, server: &ServerId, who: &Aci) -> MemberActions {
        let e = self.inner.engine.lock().unwrap();
        match e.manifest(server) {
            Some(m) => admin_view::member_actions(m, e.me(), who, &e.display_name(who, Some(m)), now_ms()),
            None => MemberActions { aci: who.0.clone(), me: who == e.me(), ..Default::default() },
        }
    }

    /// The role editor for a new role (`None`) or one of `server`'s.
    pub fn role_editor(&self, server: &ServerId, role: Option<&RoleId>) -> CResult<RoleEditor> {
        let e = self.inner.engine.lock().unwrap();
        let m = e.manifest(server).ok_or(ClientError::NoServer)?;
        if role.is_some_and(|r| m.role(r).is_none()) {
            return Err(ClientError::Invalid("no such role".into()));
        }
        Ok(admin_view::role_editor(m, e.me(), role))
    }

    /// Our contacts who could be invited to `server`, in the invite list's
    /// order, matching `query` (a name, or a number's digits).
    pub async fn invite_candidates(&self, server: &ServerId, query: &str) -> CResult<Vec<InviteCandidate>> {
        let contacts = self.contacts().await;
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        Ok(admin_view::invite_candidates(&m, &self.me(), &contacts, query))
    }
}
