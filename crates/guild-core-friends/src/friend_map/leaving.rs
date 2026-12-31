//! A location on its way out ([`MapState::leaving`]).
//!
//! The map is saved every few seconds, so of a location that went just before
//! the app was closed for good, the next run would know nothing: sharing
//! nothing by then, or held by a rule, it would leave that friend with it and
//! never say Stop. So who's about to have what is on disk before it goes. The
//! next run takes it as something they have, though it may not have got out:
//! a Stop too many says nothing.

use super::wire::Payload;
use super::{FriendMap, Out};
use crate::ids::Aci;

impl FriendMap {
    /// Before `outs` go: whether to save first.
    pub fn leave(&mut self, outs: &[Out], now: u64) -> bool {
        let mut any = false;
        for o in outs {
            match o {
                Out::Send { to, payload: Payload::Loc(l), .. } => {
                    self.state.leaving.insert(to.clone(), (now, l.clone()));
                }
                // `told` says that they'll have it.
                Out::Send { payload: Payload::Ghost, .. } => {}
                _ => continue,
            }
            any = true;
        }
        self.dirty |= any;
        any
    }

    /// It went, or won't. One that left after it is still on its way.
    pub fn left(&mut self, to: &Aci, payload: &Payload) {
        if let Payload::Loc(l) = payload {
            if self.state.leaving.get(to).is_some_and(|x| x.1 == *l) {
                self.state.leaving.remove(to);
                self.dirty = true;
            }
        }
    }

    /// What the last run was sending as it ended.
    pub(super) fn leaving_resume(&mut self) {
        for (f, l) in std::mem::take(&mut self.state.leaving) {
            self.state.told.insert(f.clone());
            self.state.gates.had.insert(f, l);
        }
    }
}
