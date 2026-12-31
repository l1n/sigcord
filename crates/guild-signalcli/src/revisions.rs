//! Which groups to read again with listGroups after an envelope.
//!
//! signal-cli marks a group message "UPDATE" only when it carries the
//! signed group change. presage doesn't attach one, so a change made from
//! sigcord's phones or desktop arrives as an ordinary "DELIVER" message at
//! a newer revision, and read only by "UPDATE" we'd miss it (a group gone
//! announcement-only, say) until the next start. signal-cli has saved the
//! group's new state by the time it hands us the message, so we read the
//! group again whenever a message names a revision we haven't seen. The
//! first message of a group each run counts: what we listed at start may
//! be older.

use crate::parse::Mapped;
use guild_core_signal::ids::GroupId;
use std::collections::HashMap;

#[derive(Default)]
pub struct Revisions(HashMap<GroupId, u64>);

impl Revisions {
    /// The groups to read again for `m`, each once, with whether signal-cli
    /// marked it changed (an update or someone leaving) rather than only
    /// at a revision new to us.
    pub fn to_read(&mut self, m: &Mapped) -> Vec<(GroupId, bool)> {
        let mut out: Vec<(GroupId, bool)> = m.group_changed.iter().map(|g| (*g, true)).collect();
        for (g, rev) in &m.revisions {
            let new = self.0.get(g).is_none_or(|seen| rev > seen);
            if new {
                self.0.insert(*g, *rev);
                if !out.iter().any(|(o, _)| o == g) {
                    out.push((*g, false));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::envelope;
    use guild_core_signal::ids::Aci;
    use serde_json::json;

    const G: &str = "Pmpi+EfPWmsxiomLe9Nx2XF9HOE483p6iKiFj65iMwI=";

    fn msg(kind: &str, rev: u64) -> Mapped {
        envelope(
            &json!({"sourceUuid": "a", "timestamp": 10, "dataMessage": {"timestamp": 10, "message": "hi",
                "groupInfo": {"groupId": G, "type": kind, "revision": rev}}}),
            &Aci("me".into()),
        )
    }

    /// A presage client's change (no signed change: "DELIVER" at a newer
    /// revision) is read again, as an "UPDATE" is; the same revision isn't.
    #[test]
    fn a_new_revision_is_read_again_without_an_update_mark() {
        let g = GroupId::from_base64(G).unwrap();
        let mut r = Revisions::default();
        assert_eq!(r.to_read(&msg("DELIVER", 4)), vec![(g, false)], "the first this run");
        assert!(r.to_read(&msg("DELIVER", 4)).is_empty());
        assert_eq!(r.to_read(&msg("DELIVER", 5)), vec![(g, false)], "a sigcord phone's change");
        assert_eq!(r.to_read(&msg("UPDATE", 6)), vec![(g, true)], "once, marked");
        assert!(r.to_read(&msg("DELIVER", 5)).is_empty(), "an older message in the queue");
        assert_eq!(r.to_read(&msg("UPDATE", 6)), vec![(g, true)], "marked ones always");
    }
}
