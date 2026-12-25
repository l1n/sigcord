//! How each payload travels (docs/design/friend-map.md, Urgent and not):
//! what may wake a friend's phones, what waits for them, and what's only for
//! a device that's connected now.

use super::wire::Payload;
use super::Out;
use crate::ids::Aci;

pub use crate::backend::Carry;

/// How `p` goes. A trip's first location and a burst's first count are urgent
/// too, which only their sender can tell.
pub fn of(p: &Payload) -> Carry {
    match p {
        Payload::Loc(l) if l.tr.as_ref().is_some_and(|t| t.end) => Carry::Urgent,
        // Late, a live location is an old one, and "watching" untrue.
        Payload::Loc(l) if l.lv => Carry::Now,
        Payload::Watch { .. } | Payload::Shake => Carry::Now,
        Payload::Buzz | Payload::Stop | Payload::Ask { .. } | Payload::Answer { .. } => Carry::Urgent,
        _ => Carry::Quiet,
    }
}

impl Out {
    pub(super) fn send(to: Aci, payload: Payload) -> Out {
        Out::Send { to, carry: of(&payload), payload }
    }
}
