//! The days we wrote to or called someone, from our 1:1 chat with them
//! (`friend_map::closeness`).

use super::*;
use crate::friend_map::closeness::{day, Days};

impl Engine {
    /// Since `from` (ms).
    pub fn days_with(&self, who: &Aci, from: u64) -> Days {
        let mut d = Days::default();
        let Some(list) = crate::ids::dm_group(who).and_then(|g| self.messages.get(&g)) else { return d };
        for m in list.iter().rev().take_while(|m| m.sent_at >= from) {
            let on = day(m.sent_at);
            match &m.call {
                Some(c) if c.state == "answered" => d.called.insert(on),
                // One nobody picked up is no talk.
                Some(_) => continue,
                None if m.author == self.me => d.we_wrote.insert(on),
                None => d.they_wrote.insert(on),
            };
        }
        d
    }
}
