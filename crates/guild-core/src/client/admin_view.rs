//! A server's admin views for the apps (see `admin_view.rs`): what we may
//! do to a member, the role editor, and who from our contacts we could
//! invite. Read from what we hold: no network.

use super::*;
use crate::admin_view::{self, InviteCandidate, MemberActions, RoleEditor};

impl Client {
    /// What we may do to `who` in `server`: kick, ban, time out, nickname,
    /// and which roles we may give or take. Outside a server, none of
    /// those. And their menu's rows (person_menu.rs), in either.
    pub fn member_actions(&self, server: &ServerId, who: &Aci) -> MemberActions {
        let e = self.inner.engine.lock().unwrap();
        let mut a = match e.manifest(server) {
            Some(m) => {
                let mut a = admin_view::member_actions(m, e.me(), who, &e.display_name(who, Some(m)), now_ms());
                // The box holds their nickname alone; empty shows their
                // Signal name (crate::menu_words::nickname_form).
                let current = m.members.get(who).and_then(|x| x.nickname.as_deref());
                a.nickname_form = a.nickname.then(|| crate::menu_words::nickname_form(a.me, &m.name, &e.display_name(who, None), current));
                a
            }
            None => MemberActions { aci: who.0.clone(), me: who == e.me(), ..Default::default() },
        };
        a.blocked = e.is_blocked(who);
        a.introduce = e.can_introduce(who);
        a.invite_to = e.invite_servers(who);
        // The engine's lock, then the map's: the order everywhere.
        (a.buzz, a.share_location) = self.map_person_rows(&e, who);
        a.rows = crate::person_menu::rows(&a, e.manifest(server).is_some());
        a
    }

    /// The role editor for a new role (`None`) or one of `server`'s.
    pub fn role_editor(&self, server: &ServerId, role: Option<&RoleId>) -> CResult<RoleEditor> {
        let e = self.inner.engine.lock().unwrap();
        let m = e.manifest(server).ok_or(ClientError::NoServer)?;
        if role.is_some_and(|r| m.role(r).is_none()) {
            return Err(ClientError::Invalid(word!("no such role").into()));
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
