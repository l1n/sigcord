//! 1:1 chats a newly linked device learns of from Signal itself, so they
//! come back as Signal Desktop shows them (see DESIGN.md, History transfer
//! when linking, and Signal's chat organisation): a 1:1 chat the phone
//! pinned shows even with no messages here yet, and someone Signal has as
//! accepted (our profile shared with them, on the storage service) is never
//! a message request. People with no chat aren't listed: they're in the
//! contacts, to start one.

use super::*;

impl Engine {
    /// Take what a reading of Signal's storage says about 1:1 chats.
    /// Whether a chat appeared or someone became accepted.
    pub(super) fn adopt_signal_chats(&mut self, org: &crate::chats::ChatOrganisation) -> bool {
        let mut changed = false;
        for g in org.pinned.iter().filter(|g| dm_peer(g).is_some()) {
            changed |= self.ensure_dm(g);
        }
        for peer in org.accepted.iter().filter_map(dm_peer) {
            if peer != self.me && self.accepted.insert(peer) {
                self.state_dirty = true;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chats::ChatOrganisation;
    use crate::ids::dm_group;

    fn aci(n: u8) -> Aci {
        Aci(uuid::Uuid::from_bytes([n; 16]).to_string())
    }

    fn home_chats(e: &Engine) -> Vec<ChannelView> {
        e.channels_view(HOME).categories.into_iter().flat_map(|c| c.channels).collect()
    }

    #[test]
    fn pinned_dms_show_and_accepted_people_are_not_requests() {
        let me = aci(1);
        let mut e = Engine::new(me.clone());
        let (bo, cy, dee) = (aci(2), aci(3), aci(4));
        let (to_bo, to_cy, to_dee) = (dm_group(&bo).unwrap(), dm_group(&cy).unwrap(), dm_group(&dee).unwrap());
        // Cy wrote first, before linking: a request until Signal says otherwise.
        assert!(e.ensure_dm(&to_cy));
        assert!(e.is_request(&to_cy));
        let org = ChatOrganisation {
            // A pinned group is the group list's to add, not ours.
            pinned: vec![to_bo, GroupId([9; 32])],
            accepted: vec![to_bo, to_cy, to_dee],
            ..Default::default()
        };
        let ch = e.set_chat_organisation(org.clone());
        assert!(ch.contains(&Change::Channels { server: HOME.into() }));
        let listed: Vec<String> = home_chats(&e).into_iter().map(|c| c.group).collect();
        assert!(listed.contains(&to_bo.to_base64()), "pinned, with no messages yet");
        assert!(listed.contains(&to_cy.to_base64()));
        assert!(!listed.contains(&to_dee.to_base64()), "accepted, but no chat to show: a contact to start one with");
        assert_eq!(listed.len(), 2);
        assert!(!e.is_request(&to_bo) && !e.is_request(&to_cy));
        assert!(home_chats(&e).iter().all(|c| !c.request));
        // The same reading again changes nothing.
        assert!(e.set_chat_organisation(org).is_empty());
    }

    #[test]
    fn accepted_people_count_even_when_the_reading_is_otherwise_unchanged() {
        let me = aci(1);
        let mut e = Engine::new(me.clone());
        let bo = aci(2);
        let to_bo = dm_group(&bo).unwrap();
        e.set_chat_organisation(ChatOrganisation { accepted: vec![to_bo], ..Default::default() });
        // Forgotten here (say, a restored backup from before), while Signal's
        // reading stays the same: the next reading still accepts them.
        e.accepted.clear();
        e.ensure_dm(&to_bo);
        assert!(e.is_request(&to_bo));
        assert!(!e.set_chat_organisation(ChatOrganisation { accepted: vec![to_bo], ..Default::default() }).is_empty());
        assert!(!e.is_request(&to_bo));
        // Note to Self is never a request, and isn't added to the list.
        let mine = dm_group(&me).unwrap();
        e.set_chat_organisation(ChatOrganisation { accepted: vec![mine], ..Default::default() });
        assert!(!e.accepted.contains(&me));
    }

    #[test]
    fn a_transferred_dm_shows_even_when_none_of_its_messages_are_kept() {
        let me = aci(1);
        let mut e = Engine::new(me.clone());
        let to_bo = dm_group(&aci(2)).unwrap();
        // The importer lists a 1:1 chat whose messages had all disappeared
        // with an empty batch.
        let ch = e.transferred(to_bo, vec![]);
        assert_eq!(ch, vec![Change::Channels { server: HOME.into() }]);
        assert!(home_chats(&e).iter().any(|c| c.group == to_bo.to_base64() && c.kind == "dm"));
        // Again: nothing new.
        assert!(e.transferred(to_bo, vec![]).is_empty());
        // An empty batch for a group adds nothing.
        assert!(e.transferred(GroupId([7; 32]), vec![]).is_empty());
    }
}
