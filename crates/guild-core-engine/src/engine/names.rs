//! A contact as the backend tells of it: someone new's name comes some
//! time after their first message (docs/design/names.md), and everything
//! that showed them by "User ab12cd" till then has to hear of it.

use super::*;

impl Engine {
    pub(super) fn contact_told(&mut self, mut contact: Contact) -> Vec<Change> {
        let who = contact.aci.clone();
        let old = self.contacts.get(&who);
        // Signal's list has someone known only by account without a name:
        // that's no reason to forget the one we found.
        if contact.name.trim().is_empty() {
            contact.name = old.map(|c| c.name.clone()).unwrap_or_default();
        }
        // Every sync tells of every contact again.
        if old == Some(&contact) {
            return vec![];
        }
        let was = self.display_name(&who, None);
        self.contacts.insert(who.clone(), contact);
        let mut changes = vec![Change::Servers];
        let name = self.display_name(&who, None);
        if name != was {
            // Whatever is open may show them: its list, its messages (a
            // quote, a mention, someone who left), a chat's header.
            changes.push(Change::Members { server: HOME.into() });
            changes.extend(self.servers.keys().map(|s| Change::Members { server: s.0.clone() }));
            if self.may_be_up(&who) {
                self.notes.push(Notification { author: who.0.clone(), author_name: name, renamed: Some(was), ..Default::default() });
            }
            self.reactions_renamed(&who);
        }
        changes
    }

    /// Whether a notification may name them: something's unread in a chat
    /// they're in. (Else hundreds of contacts told at once, after linking,
    /// would each send a word nobody needs.)
    fn may_be_up(&self, who: &Aci) -> bool {
        self.activity.iter().any(|(g, a)| a.unread > 0 && (dm_peer(g).as_ref() == Some(who) || self.groups.get(g).is_some_and(|i| i.members.contains(who))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new name reaches every server's lists and open channel, and core
    /// says it once. A notification hears of it only where one may be up.
    #[test]
    fn a_new_name_reaches_every_list_once() {
        let (me, ada) = (aci(1), aci(2));
        let mut e = Engine::new(me.clone());
        let m = Manifest::new("Night Owls", me, GroupRef { id: GroupId([1; 32]), master_key: None });
        let sid = m.server_id.clone();
        e.servers.insert(sid.clone(), ServerState::new(m));
        let named = |name: &str| BackendEvent::Contact { contact: Contact { aci: ada.clone(), name: name.into(), number: None } };
        let all = vec![Change::Servers, Change::Members { server: HOME.into() }, Change::Members { server: sid.0 }];
        assert_eq!(e.handle(named("Ada")).0, all);
        assert_eq!(e.handle(named("Ada")).0, vec![]);
        assert_eq!(e.handle(named("Grace")).0, all);
        assert_eq!(e.take_notifications(), vec![], "nothing of hers is unread");
        let hello = BackendEvent::Message { group: dm_group_of(&ada), author: ada.clone(), sent_at: 1, body: "hello".into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: Default::default() };
        e.handle(hello);
        e.take_notifications();
        e.handle(named("Ada"));
        let told: Vec<_> = e.take_notifications().into_iter().map(|n| (n.author, n.renamed, n.author_name)).collect();
        assert_eq!(told, [(ada.0.clone(), Some("Grace".to_string()), "Ada".to_string())]);
    }

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    fn dm_group_of(who: &Aci) -> GroupId {
        crate::ids::dm_group(who).expect("an account's id")
    }

    #[test]
    fn our_name_beats_the_phones_card_for_us_and_outlives_a_restart() {
        use crate::backend::Contact;
        let me = crate::ids::Aci::new("me");
        let card = || BackendEvent::Contact { contact: Contact { aci: me.clone(), name: "Me (old)".into(), number: None } };
        let mut e = Engine::new(me.clone());
        e.handle(card());
        assert_eq!(e.display_name(&me, None), "Me (old)");
        let changes = e.set_my_name(Some("Ada Lovelace".into()));
        assert!(changes.contains(&Change::Profile { who: me.clone() }) && changes.contains(&Change::Servers));
        // The phone's contact card for us comes again, stale.
        e.handle(card());
        assert_eq!(e.display_name(&me, None), "Ada Lovelace");
        let mut again = Engine::new(me.clone());
        again.restore(serde_json::from_value(serde_json::to_value(e.snapshot()).unwrap()).unwrap());
        assert_eq!(again.display_name(&me, None), "Ada Lovelace");
        // The same name (only the photo changed), or none: just the photo.
        assert_eq!(again.set_my_name(Some("Ada Lovelace".into())), vec![Change::Profile { who: me.clone() }]);
        assert_eq!(again.set_my_name(None), vec![Change::Profile { who: me }]);
    }
}
