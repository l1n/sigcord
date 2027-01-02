//! Signal groups an admin has ended (docs/design/ended-groups.md): what
//! comes into one afterwards, and what of ours went too late for anyone to
//! have it. Signal's servers take a message to such a group (it's sealed
//! sender); Signal's apps drop it on arrival.

use super::*;
use crate::client_error::ClientError;
use crate::outbox::{SendStage, SendingView};

/// When a group ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// By Signal's clock (ms).
    pub at: u64,
    /// Ours from before, by their times, that only went after it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub late: BTreeSet<u64>,
}

#[derive(Default)]
pub(super) struct Ends {
    pub(super) groups: BTreeMap<GroupId, Ended>,
    /// This run's sends that went later than their time says: (chat, its
    /// time, when it went). The end of a group may only be heard after.
    late: std::collections::VecDeque<(GroupId, u64, u64)>,
}

/// How much later than its time a message goes for it to be noted (ms).
const LATER: u64 = 2_000;
/// How many of those are remembered.
const REMEMBERED: usize = 200;

impl Engine {
    /// An admin ended its Signal group.
    pub fn has_ended(&self, group: &GroupId) -> bool {
        self.groups.get(group).is_some_and(|i| i.ended)
    }

    /// The end of `group` came, sent at `at`.
    pub(super) fn group_ended(&mut self, group: GroupId, at: u64) -> Vec<Change> {
        let late = self.ended.late.iter().filter(|(g, _, went)| *g == group && *went > at).map(|(_, sent_at, _)| *sent_at).collect();
        self.ended.groups.entry(group).or_insert(Ended { at, late });
        self.state_dirty = true;
        vec![Change::Messages { group }, Change::Servers]
    }

    /// Our message of `sent_at` has just gone.
    pub(super) fn went(&mut self, group: GroupId, sent_at: u64) {
        let now = self.wall();
        if let Some(e) = self.ended.groups.get_mut(&group) {
            if now > e.at && e.late.insert(sent_at) {
                self.state_dirty = true;
            }
        } else if now > sent_at + LATER {
            self.ended.late.push_back((group, sent_at, now));
            if self.ended.late.len() > REMEMBERED {
                self.ended.late.pop_front();
            }
        }
    }

    /// `ev` is somebody else's, sent into a group after it ended, which
    /// Signal's apps drop. Not a server's control traffic, which isn't
    /// shown and keeps everyone's view of a server in step.
    pub(super) fn after_the_end(&self, ev: &BackendEvent) -> bool {
        let (group, author, at) = match ev {
            BackendEvent::Message { body, .. } if control::is_control_body(body) => return false,
            BackendEvent::Message { group, author, sent_at, .. } => (group, author, *sent_at),
            BackendEvent::Reaction { group, author, at, .. } => (group, author, *at),
            BackendEvent::Typing { group, author, .. } => return author != &self.me && self.has_ended(group),
            _ => return false,
        };
        author != &self.me && self.ended.groups.get(group).is_some_and(|e| at > e.at)
    }

    /// Our message of `sent_at` went into `group` after it ended: nobody
    /// has it.
    pub fn unheard(&self, group: &GroupId, sent_at: u64) -> bool {
        self.ended.groups.get(group).is_some_and(|e| sent_at > e.at || e.late.contains(&sent_at))
    }

    /// Delete such a message, here alone. `None`: it isn't one.
    pub fn drop_unheard(&mut self, group: &GroupId, sent_at: u64) -> Option<Vec<Change>> {
        let r = MessageRef { group: *group, author: self.me.clone(), sent_at };
        if !self.unheard(group, sent_at) || self.lookup(&r).is_none() {
            return None;
        }
        for list in [self.messages.get_mut(group), self.pending.get_mut(group)].into_iter().flatten() {
            list.retain(|m| m.author != r.author || m.sent_at != sent_at);
        }
        Some(self.erased_now([r].into()))
    }

    /// Such a message's row: not sent, with nothing to do but delete it.
    pub(super) fn unheard_view(&self, group: &GroupId, msg: &StoredMessage) -> Option<SendingView> {
        if msg.author != self.me || msg.deleted || msg.call.is_some() || !self.unheard(group, msg.sent_at) {
            return None;
        }
        let why = ClientError::GroupEnded { server: self.locate(group).is_some() }.user_text(self.wall());
        Some(SendingView { stage: SendStage::Failed, error: Some(why), file_gone: true, ..Default::default() })
    }
}

#[cfg(test)]
#[path = "ended/tests.rs"]
mod tests;
