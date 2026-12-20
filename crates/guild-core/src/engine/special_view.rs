//! The lines a shared contact, payment, gift badge, story reply or reaction,
//! or a newer Signal's message shows (crate::special), with the names this
//! engine knows: the bubble, notifications and list previews, and quotes of
//! them.

use super::*;
use crate::special::{same_number, Names, SpecialView};

impl Engine {
    fn special_names<'a>(
        &'a self,
        group: Option<&GroupId>,
        msg: &StoredMessage,
        manifest: Option<&'a Manifest>,
        name_of: &'a dyn Fn(&Aci) -> String,
        is_me: &'a dyn Fn(&Aci) -> bool,
        owner: &'a dyn Fn(&str) -> Option<Aci>,
    ) -> Names<'a> {
        Names {
            mine: msg.author == self.me,
            author_name: self.display_name(&msg.author, manifest),
            peer_name: group.and_then(dm_peer).filter(|p| p != &self.me).map(|p| self.dm_name(&p)),
            is_me,
            name_of,
            number_owner: owner,
        }
    }

    /// The Signal account a contact card's number belongs to, among the
    /// contacts our phone shares (no lookup on Signal's servers: that would
    /// tell them whose number we were sent).
    pub(crate) fn number_owner(&self, number: &str) -> Option<Aci> {
        let mut found = self.contacts.values().filter(|c| c.number.as_deref().is_some_and(|n| same_number(number, n)));
        let first = found.next()?;
        // Two contacts match a national number: don't guess.
        found.next().is_none().then(|| first.aci.clone())
    }

    pub(crate) fn special_view(&self, group: &GroupId, msg: &StoredMessage, manifest: Option<&Manifest>) -> Option<SpecialView> {
        let s = msg.special.as_ref()?;
        let name_of = |a: &Aci| self.display_name(a, manifest);
        let is_me = |a: &Aci| a == &self.me;
        let owner = |n: &str| self.number_owner(n);
        let mut v = s.view(&self.special_names(Some(group), msg, manifest, &name_of, &is_me, &owner));
        // A story reply opens its story while we hold it.
        v.story = self.story_link(s);
        Some(v)
    }

    /// Its one line, for notifications and previews.
    pub(crate) fn special_summary(&self, msg: &StoredMessage, manifest: Option<&Manifest>) -> Option<String> {
        let s = msg.special.as_ref()?;
        let name_of = |a: &Aci| self.display_name(a, manifest);
        let is_me = |a: &Aci| a == &self.me;
        let none = |_: &str| None;
        Some(s.view(&self.special_names(None, msg, manifest, &name_of, &is_me, &none)).summary)
    }

    /// A quote of one (Signal sends no text for it): its line, if we
    /// still hold the original.
    pub(crate) fn quoted_special(&self, group: &GroupId, q: &crate::backend::Quote, manifest: Option<&Manifest>) -> Option<String> {
        let r = MessageRef { group: *group, author: q.author.clone(), sent_at: q.sent_at };
        let m = self.held_message(&r).filter(|m| !m.deleted)?;
        self.special_summary(m, manifest)
    }
}
