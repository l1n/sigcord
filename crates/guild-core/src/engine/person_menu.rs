//! What a person's menu asks of what we hold (see `crate::person_menu`).

use super::*;
use crate::admin_view::Can;
use crate::person_menu::InviteServer;

impl Engine {
    /// Whether Introduce is offered for `who`: not ourselves, nor someone
    /// blocked.
    pub fn can_introduce(&self, who: &Aci) -> bool {
        who != &self.me && !self.blocked.contains(who)
    }

    /// The servers Invite to Server offers for `who`, in the rail's order:
    /// where we may invite, and they're neither a member nor banned
    /// (`Client::invite` refuses both). None for ourselves or someone
    /// blocked.
    pub fn invite_servers(&self, who: &Aci) -> Vec<InviteServer> {
        if !self.can_introduce(who) {
            return vec![];
        }
        let mut v: Vec<InviteServer> = self
            .servers
            .values()
            .map(|s| &s.manifest)
            .filter(|m| m.is_member(&self.me) && Can::of(m, &self.me).invite && !m.members.contains_key(who) && !m.bans.contains(who))
            .map(|m| InviteServer { id: m.server_id.0.clone(), name: m.name.clone(), icon_emoji: m.icon_emoji.clone() })
            .collect();
        v.sort_by_key(|s| s.name.to_lowercase());
        v
    }
}
